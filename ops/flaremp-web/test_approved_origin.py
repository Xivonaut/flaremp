"""Original POSIX fixture: deploy user can change candidate, never sealed bytes."""
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import tempfile
import unittest

import approved_origin as origin
import draft_origin_manifest as draft


class ApprovedOriginTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name)
        self.source = self.base / 'candidate'
        self.releases = self.base / 'reviewed'
        self.source.mkdir()
        self.releases.mkdir()
        self.files = {'index.html': b'original fixture page', 'assets/site.js': b'original fixture script'}
        for name, value in self.files.items():
            path = self.source / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(value)

    def manifest(self, files=None):
        m = {'format': 1, 'commit': 'a' * 40, 'website_tree': 'b' * 40,
             'files': [{'path': name, 'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}
                       for name, data in (self.files if files is None else files).items()]}
        return json.dumps(m).encode()

    def stage(self, raw=None):
        raw = self.manifest() if raw is None else raw
        return origin.stage(self.source, self.releases, raw, origin.sha(raw))

    def empty(self):
        self.assertEqual(list(self.releases.iterdir()), [])

    def test_exact_bytes_only_and_metadata_no_preview_or_overwrite(self):
        (self.source / 'account.html').write_bytes(b'old preview')
        (self.source / 'release.json').write_bytes(b'candidate metadata')
        (self.source / 'extra.js').write_bytes(b'not reviewed')
        sealed = self.stage()
        self.addCleanup(lambda: [p.chmod(0o700) for p in (sealed, sealed / 'assets')])
        self.assertEqual({str(p.relative_to(sealed)) for p in sealed.rglob('*') if p.is_file()},
                         set(self.files) | {'release.json'})
        self.assertEqual(json.loads((sealed / 'release.json').read_text())['commit'], 'a' * 40)
        for name, content in self.files.items():
            self.assertEqual((sealed / name).read_bytes(), content)
            self.assertEqual(stat.S_IMODE((sealed / name).stat().st_mode), 0o444)
        self.assertEqual(stat.S_IMODE(sealed.stat().st_mode), 0o555)
        (self.source / 'index.html').write_bytes(b'changed later')
        self.assertEqual((sealed / 'index.html').read_bytes(), self.files['index.html'])
        with self.assertRaises(FileExistsError):
            self.stage()

    def test_wrong_digest_and_modified_candidate_reject(self):
        with self.assertRaises(ValueError):
            origin.stage(self.source, self.releases, self.manifest(), '0' * 64)
        (self.source / 'index.html').write_bytes(b'x' * len(self.files['index.html']))
        with self.assertRaises(ValueError):
            self.stage()
        self.empty()

    def test_missing_and_symbolic_directories_reject(self):
        (self.source / 'assets/site.js').unlink()
        with self.assertRaises(FileNotFoundError):
            self.stage()
        (self.source / 'assets').rmdir()
        target = self.base / 'other'
        target.mkdir()
        (target / 'site.js').write_bytes(self.files['assets/site.js'])
        (self.source / 'assets').symlink_to(target, target_is_directory=True)
        with self.assertRaises(OSError):
            self.stage()
        self.empty()

    def test_symbolic_regular_and_hardlinks_reject(self):
        file = self.source / 'assets/site.js'
        file.unlink()
        other = self.base / 'other.js'
        other.write_bytes(self.files['assets/site.js'])
        file.symlink_to(other)
        with self.assertRaises(OSError):
            self.stage()
        file.unlink()
        os.link(other, file)
        with self.assertRaises(ValueError):
            self.stage()
        self.empty()

    def test_invalid_manifest_paths_size_and_duplicates_reject(self):
        for name in ('../outside.js', '/absolute.js', 'a//b.js', 'account.html',
                     'api/unknown.js', 'account-assets/app.js', 'release.json', '.secret.js'):
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.stage(self.manifest({'index.html': b'', name: b''}))
        with self.assertRaises(ValueError):
            self.stage(self.manifest({'index.html': b'', 'INDEX.HTML': b''}))
        with self.assertRaises(ValueError):
            self.stage(self.manifest({'index.html': b'x' * (origin.MAX_FILE + 1)}))
        self.empty()

    def test_untrusted_destination_rejects(self):
        self.releases.chmod(0o777)
        with self.assertRaises(ValueError):
            self.stage()
        self.empty()

    def test_draft_pins_git_tree_not_mutable_worktree(self):
        repo = self.base / 'repo'
        repo.mkdir()
        def git(*args):
            return subprocess.check_output(['git', '-C', str(repo), *args], stderr=subprocess.DEVNULL).decode().strip()
        git('init', '-b', 'main')
        git('config', 'user.name', 'Original fixture')
        git('config', 'user.email', 'fixture@example.invalid')
        site = repo / 'website'
        site.mkdir()
        (site / 'index.html').write_bytes(b'reviewed fixture')
        (site / 'account.html').write_bytes(b'old account preview')
        (site / 'README.md').write_bytes(b'not public')
        git('add', 'website')
        git('commit', '-m', 'fixture')
        commit = git('rev-parse', 'HEAD')
        (site / 'index.html').write_bytes(b'local uncommitted change')
        raw = draft.draft(repo, commit)
        manifest = origin.parse_manifest(raw, origin.sha(raw))
        self.assertEqual(manifest['website_tree'], git('rev-parse', commit + ':website'))
        self.assertEqual(manifest['files'], [{'path': 'index.html', 'bytes': 16, 'sha256': origin.sha(b'reviewed fixture')}])
        with self.assertRaises(ValueError):
            draft.draft(repo, 'main')


if __name__ == '__main__':
    unittest.main()
