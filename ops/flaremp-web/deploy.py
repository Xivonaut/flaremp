#!/usr/bin/env python3
"""Checked, atomic deployment of website/ from a single configured Git branch."""
import argparse
import datetime
import fcntl
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request

PUBLIC_EXTENSIONS = {'.html', '.css', '.js', '.json', '.webp', '.png', '.jpg',
                     '.jpeg', '.svg', '.ico', '.woff', '.woff2', '.txt', '.xml', '.mp4'}
REQUIRED = {'index.html', 'index.de.html', 'development.html', 'development.de.html', 'development-de.css', 'reference-server.html', 'reference-server.de.html', 'reference-server.css', 'reference-server.js', 'reference-robots.txt', 'reference-sitemap.xml', 'site.js', 'site.css',
            'showcase.js', 'showcase-de.js', 'showcase.css', 'status-summary.js', 'scene-motion.js', 'scene-motion.css',
            'object-motion/region-car.js', 'object-motion/coupe-clean-patch.webp', 'object-motion/movement-compare.css',
            'object-motion/plaza-people.js', 'object-motion/plaza-walk.mp4',
            'object-motion/plaza-start.webp', 'object-motion/plaza-arrival.webp', 'object-motion/plaza-quiet.webp',
            'flaremp-logo.webp', 'urban-street-v2.webp', 'urban-aerial-v2.webp',
            'urban-plaza-v2.webp', 'urban-creator-v2.webp',
            'evidence.css', 'technology.css', 'archive.css', 'status.json',
            'flare-bay-harbor.webp', 'favicon.svg', 'robots.txt', 'sitemap.xml',
            'harbor-clear.webp', 'ferry-cutout.webp', 'harbor-arrival.mp4', 'harbor-poster.webp',
            'waterfront-passage.mp4', 'waterfront-poster.webp', 'harbor-evening.mp4', 'evening-poster.webp'}


def command(args, cwd, env, timeout=90):
    # Keep command output bounded in memory; systemd additionally limits file size.
    with tempfile.TemporaryFile() as output:
        expired = None
        try:
            result = subprocess.run(args, cwd=cwd, env=env, stdout=output,
                                    stderr=subprocess.STDOUT, timeout=timeout, check=False)
        except subprocess.TimeoutExpired as error:
            expired = error
        size = output.tell()
        output.seek(max(0, size - 12000))
        text = output.read().decode('utf-8', errors='replace').strip()
    if expired:
        raise RuntimeError(f'{args[0]} timed out after {timeout}s: {text}') from expired
    if result.returncode:
        raise RuntimeError(f'{args[0]} exited {result.returncode}: {text}')
    return text


def extract_website(archive, target):
    total = 0
    with tarfile.open(archive, 'r:') as tar:
        members = tar.getmembers()
        if len(members) > 2000:
            raise RuntimeError('Website exceeds 2000 archive entries')
        for member in members:
            path = PurePosixPath(member.name)
            if path.is_absolute() or '..' in path.parts or any(p.startswith('.') for p in path.parts):
                raise RuntimeError(f'Unsafe archive path: {member.name}')
            if not (member.isfile() or member.isdir()):
                raise RuntimeError(f'Links and special files are not allowed: {member.name}')
            total += member.size
            if member.size > 20 * 1024**2 or total > 80 * 1024**2:
                raise RuntimeError('Website archive exceeds the deployment size limit')
            destination = target.joinpath(*path.parts)
            if member.isdir():
                destination.mkdir(parents=True, exist_ok=True)
            else:
                destination.parent.mkdir(parents=True, exist_ok=True)
                with tar.extractfile(member) as source, destination.open('wb') as output:
                    shutil.copyfileobj(source, output)
                destination.chmod(0o644)


def current_release(root):
    current = root / 'current'
    if current.is_symlink():
        target = current.resolve(strict=True)
        if target.parent != (root / 'releases').resolve():
            raise RuntimeError('current points outside the releases directory')
        return target
    if current.exists():
        raise RuntimeError('current exists but is not a symlink')
    return None


def switch(root, target):
    link = root / '.next'
    link.unlink(missing_ok=True)
    link.symlink_to(target)
    os.replace(link, root / 'current')


def health(config, revision):
    base = config['health_url'].rstrip('/')
    # Ignore ambient proxies for this loopback-only health check.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(base + '/release.json', timeout=8) as response:
        manifest = json.load(response)
        if manifest['commit'] != revision:
            raise RuntimeError('Webserver is serving a different release')
    # Retained releases may predate the public/archival entrypoint split.
    # Inspect the served entrypoint so an explicit rollback can verify that release.
    with opener.open(base + '/', timeout=8) as response:
        entrypoint = response.read(256 * 1024)
        if response.status != 200 or not entrypoint:
            raise RuntimeError('HTTP health check failed for /')
    paths = ['/development.html', '/site.js', '/site.css', '/status.json',
             '/flare-bay-harbor.webp']
    if b'./showcase.js' in entrypoint or b'./showcase.css' in entrypoint:
        paths.extend(['/showcase.js', '/showcase.css', '/status-summary.js',
                      '/urban-street-v2.webp'])
    if b'./index.de.html' in entrypoint:
        paths.extend(['/index.de.html', '/showcase-de.js', '/development.de.html', '/development-de.css'])
    if b'./scene-motion.js' in entrypoint or b'./scene-motion.css' in entrypoint:
        paths.extend(['/scene-motion.js', '/scene-motion.css'])
    if b'./object-motion/region-car.js' in entrypoint:
        paths.extend(['/object-motion/region-car.js', '/object-motion/coupe-clean-patch.webp'])
    if b'./object-motion/plaza-people.js' in entrypoint:
        paths.extend(['/object-motion/plaza-people.js', '/object-motion/plaza-walk.mp4',
                      '/object-motion/plaza-start.webp', '/object-motion/plaza-arrival.webp', '/object-motion/plaza-quiet.webp'])
    if b'./object-motion/movement-compare.css' in entrypoint:
        paths.append('/object-motion/movement-compare.css')
    if b'./reference-server.html' in entrypoint:
        paths.extend(['/reference-server.html', '/reference-server.de.html', '/reference-server.css', '/reference-server.js', '/reference-robots.txt', '/reference-sitemap.xml'])
    for path in paths:
        with opener.open(base + path, timeout=8) as response:
            if response.status != 200 or not response.read(64):
                raise RuntimeError(f'HTTP health check failed for {path}')



def deploy(config, rollback=False, resume=False):
    root = Path(config['root']).resolve()
    state = Path(config['state']).resolve()
    releases = root / 'releases'
    releases.mkdir(parents=True, exist_ok=True)
    state.mkdir(parents=True, exist_ok=True)
    with (state / 'deploy.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        pause = state / 'PAUSED'
        if resume:
            pause.unlink(missing_ok=True)
        previous = current_release(root)
        if rollback:
            if previous is None:
                raise RuntimeError('No deployed release to roll back')
            info = json.loads((previous / 'release.json').read_text())
            target_name = info.get('previous')
            if not target_name or not re.fullmatch(r'[a-zA-Z0-9._-]+', target_name):
                raise RuntimeError('No retained previous release')
            target = (releases / target_name).resolve(strict=True)
            if target.parent != releases.resolve():
                raise RuntimeError('Invalid rollback target')
            pause.touch()  # Prevent the timer immediately deploying the rejected version again.
            switch(root, target)
            try:
                health(config, json.loads((target / 'release.json').read_text())['commit'])
            except Exception:
                switch(root, previous)
                raise
            print(f'Rolled back to {target.name}; automatic deployment paused', flush=True)
            return
        if pause.exists():
            print('Automatic deployment is paused', flush=True)
            return
        env = os.environ.copy()
        env.update({'GIT_TERMINAL_PROMPT': '0', 'GIT_CONFIG_NOSYSTEM': '1',
                    'GIT_CONFIG_GLOBAL': '/dev/null', 'GIT_LFS_SKIP_SMUDGE': '1'})
        if config.get('ssh_command'):
            env['GIT_SSH_COMMAND'] = config['ssh_command']
        repository = state / 'repository.git'
        if not repository.exists():
            command(['git', 'init', '--bare', str(repository)], state, env)
        command(['git', 'config', 'core.hooksPath', '/dev/null'], repository, env)
        branch = config.get('branch', 'main')
        if not re.fullmatch(r'[a-zA-Z0-9/_-]+', branch):
            raise RuntimeError('Invalid configured branch')
        command(['git', 'fetch', '--depth=1', '--no-tags', config['remote'],
                 '+refs/heads/' + branch + ':refs/heads/deploy'], repository, env)
        revision = command(['git', 'rev-parse', 'refs/heads/deploy'], repository, env)
        tree = command(['git', 'rev-parse', revision + ':website'], repository, env)
        old_info = json.loads((previous / 'release.json').read_text()) if previous else {}
        if old_info.get('website_tree') == tree:
            print(f'Website unchanged; serving {old_info["commit"][:12]}', flush=True)
            return
        with tempfile.TemporaryDirectory(prefix='build-', dir=state) as work:
            work = Path(work)
            archive = work / 'website.tar'
            command(['git', 'archive', '--format=tar', '--output=' + str(archive),
                     revision + ':website'], repository, env)
            source = work / 'source'
            source.mkdir()
            extract_website(archive, source)
            if not all((source / relative).is_file() for relative in REQUIRED):
                raise RuntimeError('Required website files are missing')
            json.loads((source / 'status.json').read_text())
            for script in ('site.js', 'showcase.js', 'reference-server.js', 'status-summary.js', 'scene-motion.js', 'object-motion/region-car.js', 'object-motion/plaza-people.js'):
                command([config.get('node', '/usr/bin/node'), '--check', script], source, env)
            tests = command([config.get('node', '/usr/bin/node'), '--test', 'check.mjs'],
                            source, env, timeout=120)
            print(tests[-2500:], flush=True)
            staging = Path(tempfile.mkdtemp(prefix='.staging-', dir=releases))
            try:
                for file in source.rglob('*'):
                    if file.is_file() and file.suffix.lower() in PUBLIC_EXTENSIONS:
                        target = staging / file.relative_to(source)
                        target.parent.mkdir(parents=True, exist_ok=True)
                        shutil.copyfile(file, target)
                        target.chmod(0o644)
                manifest = {'commit': revision, 'website_tree': tree,
                            'deployed_at': datetime.datetime.now(datetime.timezone.utc).isoformat(),
                            'previous': previous.name if previous else None}
                (staging / 'release.json').write_text(json.dumps(manifest, indent=2) + '\n')
                staging.chmod(0o755)
                release = releases / (revision[:12] + '-' + staging.name.removeprefix('.staging-'))
                staging.rename(release)
                switch(root, release)
                try:
                    health(config, revision)
                except Exception:
                    if previous:
                        switch(root, previous)
                    else:
                        (root / 'current').unlink()
                    raise
                print(f'Deployed {revision} from {branch}', flush=True)
            finally:
                if staging.exists():
                    shutil.rmtree(staging)
        # Five releases, always including current and its immediate predecessor.
        retained = sorted((p for p in releases.iterdir() if p.is_dir()
                           and re.fullmatch(r'[0-9a-f]{12}-[a-zA-Z0-9_]+', p.name)),
                          key=lambda p: p.stat().st_mtime, reverse=True)
        protected = {release, previous}
        for old in retained[5:]:
            if old not in protected:
                shutil.rmtree(old)
        command(['git', 'gc', '--auto'], repository, env)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--config', default='/etc/flaremp/deploy.json')
    parser.add_argument('--rollback', action='store_true')
    parser.add_argument('--resume', action='store_true')
    args = parser.parse_args()
    os.umask(0o022)
    with open(args.config) as file:
        config = json.load(file)
    deploy(config, args.rollback, args.resume)


if __name__ == '__main__':
    main()
