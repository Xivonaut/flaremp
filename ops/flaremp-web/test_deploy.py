"""Exercise real Git fetch, Node checks, HTTP serving and rollback in temporary dirs."""
import functools
import http.server
import importlib.util
import io
import json
import shutil
from pathlib import Path
import subprocess
import tarfile
import tempfile
import threading
import unittest

SPEC = importlib.util.spec_from_file_location('deployment', Path(__file__).with_name('deploy.py'))
deployment = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(deployment)


class DeploymentTest(unittest.TestCase):
    def test_reference_language_route_is_checked_for_new_releases(self):
        self.assertIn('index.de.html', deployment.REQUIRED)
        self.assertIn('development.de.html', deployment.REQUIRED)
        self.assertIn('development-de.css', deployment.REQUIRED)
        self.assertIn('showcase-de.js', deployment.REQUIRED)
        self.assertIn('reference-server.de.html', deployment.REQUIRED)
        self.assertIn('reference-robots.txt', deployment.REQUIRED)
        self.assertIn('reference-sitemap.xml', deployment.REQUIRED)
        routing = Path(__file__).with_name('reference.Caddyfile').read_text()
        self.assertIn('@referenceServerGerman path /reference-server.de.html', routing)
        self.assertIn('redir @referenceServerGerman https://reallife.flaremp.net/reference-server.de.html permanent', routing)
        self.assertIn('rewrite @referenceRobots /reference-robots.txt', routing)
        self.assertIn('rewrite @referenceSitemap /reference-sitemap.xml', routing)

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name)
        self.source = self.base / 'source'
        self.source.mkdir()
        self.git('init', '-b', 'main')
        self.git('config', 'user.name', 'Deployment verification')
        self.git('config', 'user.email', 'deployment@example.invalid')
        site = self.source / 'website'
        site.mkdir()
        for name in deployment.REQUIRED:
            (site / name).parent.mkdir(parents=True, exist_ok=True)
            (site / name).write_text('{}' if name.endswith('.json') else '// fixture')
        (site / 'index.html').write_text('<!doctype html><title>Fixture</title>'
                                         '<link rel="stylesheet" href="./showcase.css">'
                                         '<script src="./showcase.js"></script>'
                                         '<link rel="stylesheet" href="./scene-motion.css">'
                                         '<script src="./scene-motion.js"></script>'
                                         '<script src="./object-motion/region-car.js"></script>'
                                         '<link rel="stylesheet" href="./object-motion/movement-compare.css">'
                                         '<script src="./object-motion/plaza-people.js"></script>'
                                         '<a href="./index.de.html">Deutsch</a>'
                                         '<a href="./reference-server.html">Reference server</a>')
        (site / 'check.mjs').write_text("import test from 'node:test'; test('valid',()=>{});\n")
        (site / 'README.md').write_text('must not be published')
        self.commit()
        self.root = self.base / 'public'
        self.root.mkdir()
        root = self.root

        class Handler(http.server.SimpleHTTPRequestHandler):
            fail = False

            def __init__(self, *args, **kwargs):
                super().__init__(*args, directory=str(root / 'current'), **kwargs)

            def log_message(self, *args):
                pass

            def do_GET(self):
                if type(self).fail:
                    self.send_error(503)
                    return
                super().do_GET()

        self.handler = Handler
        self.http = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        self.thread = threading.Thread(target=self.http.serve_forever, daemon=True)
        self.thread.start()
        self.addCleanup(self.http.server_close)
        self.addCleanup(self.http.shutdown)
        self.config = {'root': str(self.root), 'state': str(self.base / 'state'),
                       'remote': str(self.source), 'branch': 'main', 'node': 'node',
                       'health_url': f'http://127.0.0.1:{self.http.server_port}'}

    def git(self, *args):
        return subprocess.check_output(['git', *args], cwd=self.source,
                                       stderr=subprocess.DEVNULL, text=True).strip()

    def commit(self):
        self.git('add', '.')
        self.git('commit', '-m', 'fixture change')
        return self.git('rev-parse', 'HEAD')

    def test_checked_atomic_update_failure_recovery_and_rollback(self):
        first = self.git('rev-parse', 'HEAD')
        deployment.deploy(self.config)
        active = (self.root / 'current').resolve()
        self.assertEqual(json.loads((active / 'release.json').read_text())['commit'], first)
        self.assertFalse((active / 'README.md').exists())
        self.assertFalse((active / 'check.mjs').exists())

        # Core-only commits do not publish or rerun a website release.
        (self.source / 'core.txt').write_text('separate core work')
        self.commit()
        deployment.deploy(self.config)
        self.assertEqual((self.root / 'current').resolve(), active)

        # A failing repository test leaves the previously served release intact.
        check = self.source / 'website' / 'check.mjs'
        check.write_text("throw new Error('intentional test failure');\n")
        self.commit()
        with self.assertRaises(RuntimeError):
            deployment.deploy(self.config)
        self.assertEqual((self.root / 'current').resolve(), active)

        check.write_text("import test from 'node:test'; test('new valid',()=>{});\n")
        self.commit()
        deployment.deploy(self.config)
        second = (self.root / 'current').resolve()
        self.assertNotEqual(second, active)

        # A post-switch HTTP failure automatically restores the old release.
        (self.source / 'website' / 'site.css').write_text('body { color: red; }')
        self.commit()
        self.handler.fail = True
        with self.assertRaises(Exception):
            deployment.deploy(self.config)
        self.assertEqual((self.root / 'current').resolve(), second)
        self.handler.fail = False

        deployment.deploy(self.config, rollback=True)
        self.assertEqual((self.root / 'current').resolve(), active)
        deployment.deploy(self.config)
        self.assertEqual((self.root / 'current').resolve(), active)
        deployment.deploy(self.config, resume=True)
        self.assertNotEqual((self.root / 'current').resolve(), active)

    def test_legacy_rollback_checks_the_retained_entrypoints(self):
        deployment.deploy(self.config)
        active = (self.root / 'current').resolve()
        legacy = self.root / 'releases' / 'retained-legacy'
        shutil.copytree(active, legacy)
        for name in ('showcase.js', 'showcase.css', 'status-summary.js', 'scene-motion.js', 'scene-motion.css'):
            (legacy / name).unlink()
        (legacy / 'index.html').write_text('<!doctype html><title>Legacy</title>'
                                          '<script src="./site.js"></script>')
        legacy_revision = '0' * 40
        (legacy / 'release.json').write_text(json.dumps({'commit': legacy_revision}))
        manifest = json.loads((active / 'release.json').read_text())
        manifest['previous'] = legacy.name
        (active / 'release.json').write_text(json.dumps(manifest))
        deployment.deploy(self.config, rollback=True)
        self.assertEqual((self.root / 'current').resolve(), legacy)
        self.assertFalse((legacy / 'showcase.js').exists())

    def test_rollback_to_the_previous_split_entrypoint_without_motion(self):
        deployment.deploy(self.config)
        active = (self.root / 'current').resolve()
        prior = self.root / 'releases' / 'retained-public-without-motion'
        shutil.copytree(active, prior)
        for name in ('scene-motion.js', 'scene-motion.css'):
            (prior / name).unlink()
        (prior / 'index.html').write_text('<!doctype html><title>Prior</title>'
                                         '<link rel="stylesheet" href="./showcase.css">'
                                         '<script src="./showcase.js"></script>')
        (prior / 'release.json').write_text(json.dumps({'commit': '1' * 40}))
        manifest = json.loads((active / 'release.json').read_text())
        manifest['previous'] = prior.name
        (active / 'release.json').write_text(json.dumps(manifest))
        deployment.deploy(self.config, rollback=True)
        self.assertEqual((self.root / 'current').resolve(), prior)

    def test_nested_object_assets_are_required_without_breaking_prior_rollback(self):
        deployment.deploy(self.config)
        active = (self.root / 'current').resolve()
        patch = self.source / 'website' / 'object-motion' / 'coupe-clean-patch.webp'
        patch.unlink()
        self.commit()
        with self.assertRaises(RuntimeError):
            deployment.deploy(self.config)
        self.assertEqual((self.root / 'current').resolve(), active)
        prior = self.root / 'releases' / 'retained-camera-only'
        shutil.copytree(active, prior)
        shutil.rmtree(prior / 'object-motion')
        (prior / 'index.html').write_text('<!doctype html><title>Prior camera</title>'
                                         '<script src="./showcase.js"></script>'
                                         '<script src="./scene-motion.js"></script>')
        (prior / 'release.json').write_text(json.dumps({'commit': '2' * 40}))
        manifest = json.loads((active / 'release.json').read_text())
        manifest['previous'] = prior.name
        (active / 'release.json').write_text(json.dumps(manifest))
        deployment.deploy(self.config, rollback=True)
        self.assertEqual((self.root / 'current').resolve(), prior)

    def test_comparison_style_is_required_but_prior_object_release_can_roll_back(self):
        deployment.deploy(self.config)
        active = (self.root / 'current').resolve()
        style = self.source / 'website' / 'object-motion' / 'movement-compare.css'
        style.unlink()
        self.commit()
        with self.assertRaises(RuntimeError):
            deployment.deploy(self.config)
        self.assertEqual((self.root / 'current').resolve(), active)
        prior = self.root / 'releases' / 'retained-single-pane-objects'
        shutil.copytree(active, prior)
        (prior / 'object-motion' / 'movement-compare.css').unlink()
        (prior / 'index.html').write_text('<!doctype html><title>Prior object</title>'
                                         '<script src="./showcase.js"></script>'
                                         '<script src="./object-motion/region-car.js"></script>')
        (prior / 'release.json').write_text(json.dumps({'commit': '3' * 40}))
        manifest = json.loads((active / 'release.json').read_text())
        manifest['previous'] = prior.name
        (active / 'release.json').write_text(json.dumps(manifest))
        deployment.deploy(self.config, rollback=True)
        self.assertEqual((self.root / 'current').resolve(), prior)

    def test_reference_site_is_required_but_older_platform_release_can_roll_back(self):
        deployment.deploy(self.config)
        active = (self.root / 'current').resolve()
        (self.source / 'website' / 'reference-server.js').unlink()
        self.commit()
        with self.assertRaises(RuntimeError):
            deployment.deploy(self.config)
        self.assertEqual((self.root / 'current').resolve(), active)
        prior = self.root / 'releases' / 'retained-without-reference'
        shutil.copytree(active, prior)
        for name in ('reference-server.html', 'reference-server.css', 'reference-server.js'):
            (prior / name).unlink()
        (prior / 'index.html').write_text('<!doctype html><title>Prior</title>'
                                         '<script src="./showcase.js"></script>')
        (prior / 'release.json').write_text(json.dumps({'commit': '4' * 40}))
        manifest = json.loads((active / 'release.json').read_text())
        manifest['previous'] = prior.name
        (active / 'release.json').write_text(json.dumps(manifest))
        deployment.deploy(self.config, rollback=True)
        self.assertEqual((self.root / 'current').resolve(), prior)

    def test_new_public_scripts_are_syntax_checked_before_switch(self):
        deployment.deploy(self.config)
        active = (self.root / 'current').resolve()
        for name in ('showcase.js', 'reference-server.js', 'status-summary.js', 'scene-motion.js', 'object-motion/region-car.js', 'object-motion/plaza-people.js'):
            with self.subTest(script=name):
                script = self.source / 'website' / name
                script.write_text('const broken = ;')
                self.commit()
                with self.assertRaises(RuntimeError):
                    deployment.deploy(self.config)
                self.assertEqual((self.root / 'current').resolve(), active)
                script.write_text('// restored fixture')

    def test_archive_rejects_links_and_path_traversal(self):
        for name, kind in (('../outside', tarfile.REGTYPE), ('linked', tarfile.SYMTYPE)):
            with self.subTest(name=name):
                archive = self.base / 'hostile.tar'
                with tarfile.open(archive, 'w') as tar:
                    item = tarfile.TarInfo(name)
                    item.type = kind
                    item.linkname = '/etc/passwd' if kind == tarfile.SYMTYPE else ''
                    tar.addfile(item, io.BytesIO())
                with self.assertRaises(RuntimeError):
                    deployment.extract_website(archive, self.base / 'extract')


if __name__ == '__main__':
    unittest.main()
