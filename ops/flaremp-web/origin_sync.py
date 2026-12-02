#!/usr/bin/env python3
"""Publish the tested web release through the root-owned, reviewed origin.

The deploy user can propose a release, but cannot change the public origin.
Only an exact Git main website tree whose bytes match that release is copied.
"""

import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import approved_origin
import draft_origin_manifest


CURRENT = Path('/srv/flaremp/current')
DEPLOY_RELEASES = Path('/srv/flaremp/releases')
ORIGIN_RELEASES = Path('/srv/flaremp-origin/releases')
REPO = Path('/var/lib/flaremp-origin/repo')
CADDY = Path('/etc/caddy/flaremp.Caddyfile')
APPROVED_CADDY_SHA = Path('/var/lib/flaremp-origin/approved-caddy.sha256')
LOCK = Path('/run/flaremp-origin-sync/lock')
ORIGIN_LINE = re.compile(rb'(?m)^        root \* /srv/flaremp-origin/releases/([0-9a-f]{64})$')
COMMIT = re.compile(r'[0-9a-f]{40}\Z')


def run(*args, timeout=30):
    return subprocess.check_output(args, timeout=timeout, stderr=subprocess.STDOUT)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read_candidate():
    source = CURRENT.resolve(strict=True)
    if source.parent != DEPLOY_RELEASES or not source.is_dir():
        raise ValueError('deploy release is outside the expected directory')
    record = (source / 'release.json').read_bytes()
    if len(record) > 4096:
        raise ValueError('oversize deploy release metadata')
    release = json.loads(record)
    commit, tree = release['commit'], release['website_tree']
    if not isinstance(commit, str) or not COMMIT.fullmatch(commit):
        raise ValueError('invalid deploy commit')
    if not isinstance(tree, str) or not COMMIT.fullmatch(tree):
        raise ValueError('invalid deploy website tree')
    return source, commit, tree


def reviewed_manifest(commit, tree):
    # Fetch only public main. The deploy user's release metadata is a claim,
    # not proof: both commit and website tree must match Git independently.
    fetched = run('git', '-C', str(REPO), 'fetch', '--depth=1', 'origin', 'main', timeout=60)
    del fetched
    head = run('git', '-C', str(REPO), 'rev-parse', 'FETCH_HEAD').decode().strip()
    if head != commit:
        raise ValueError('deploy commit differs from fetched main')
    raw = draft_origin_manifest.draft(REPO, commit)
    digest = sha(raw)
    manifest = approved_origin.parse_manifest(raw, digest)
    if manifest['website_tree'] != tree:
        raise ValueError('deploy website tree differs from Git')
    return raw, digest, manifest


def verify_staged(path, manifest, digest):
    if not path.is_dir() or path.is_symlink() or path.owner() != 'root':
        raise ValueError('existing origin directory is not root owned')
    for entry in manifest['files']:
        data = (path / entry['path']).read_bytes()
        if len(data) != entry['bytes'] or sha(data) != entry['sha256']:
            raise ValueError('existing origin differs from Git manifest')
    release = json.loads((path / 'release.json').read_text())
    if release.get('review_manifest_sha256') != digest:
        raise ValueError('existing origin manifest digest differs')


def write_atomic(path, data, mode):
    fd, name = tempfile.mkstemp(prefix='.flaremp-sync-', dir=path.parent)
    try:
        with os.fdopen(fd, 'wb') as out:
            os.fchmod(out.fileno(), mode)
            out.write(data)
            out.flush()
            os.fsync(out.fileno())
        os.replace(name, path)
        directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)
    finally:
        if os.path.exists(name):
            os.unlink(name)


def current_caddy():
    content = CADDY.read_bytes()
    expected = APPROVED_CADDY_SHA.read_text().strip()
    if sha(content) != expected:
        raise ValueError('public Caddy import changed outside reviewed publisher')
    matches = ORIGIN_LINE.findall(content)
    if len(matches) != 1:
        raise ValueError('expected exactly one pinned public origin')
    return content, matches[0].decode()


def smoke(commit):
    release = json.loads(run('curl', '--fail', '--silent', '--show-error',
                             '--max-time', '10', '--resolve', 'flaremp.net:443:127.0.0.1',
                             'https://flaremp.net/release.json'))
    if release.get('commit') != commit:
        raise ValueError('public release did not switch to reviewed commit')
    for path in ('/', '/account.html', '/account-assets/app.js'):
        run('curl', '--fail', '--silent', '--show-error', '--output', '/dev/null',
            '--max-time', '10', '--resolve', 'flaremp.net:443:127.0.0.1',
            'https://flaremp.net' + path)


def publish():
    source, commit, tree = read_candidate()
    old_config, old_digest = current_caddy()
    old_release = json.loads((ORIGIN_RELEASES / old_digest / 'release.json').read_text())
    if old_release.get('commit') == commit and old_release.get('website_tree') == tree:
        return 'already published ' + commit
    raw, digest, manifest = reviewed_manifest(commit, tree)
    target = ORIGIN_RELEASES / digest
    if target.exists():
        verify_staged(target, manifest, digest)
    else:
        for directory in (ORIGIN_RELEASES, *ORIGIN_RELEASES.parents):
            approved_origin.trusted_directory(directory)
        approved_origin.stage(source, ORIGIN_RELEASES, raw, digest)
    if read_candidate() != (source, commit, tree):
        raise ValueError('deploy release changed while staging')
    candidate = ORIGIN_LINE.sub(b'        root * /srv/flaremp-origin/releases/' + digest.encode(), old_config)
    if candidate == old_config:
        raise ValueError('public origin was not updated')
    if CADDY.read_bytes() != old_config:
        raise ValueError('public Caddy import changed during sync')
    write_atomic(CADDY, candidate, 0o644)
    try:
        run('caddy', 'validate', '--config', '/etc/caddy/Caddyfile', timeout=30)
        run('systemctl', 'reload', 'caddy', timeout=30)
        smoke(commit)
    except Exception:
        write_atomic(CADDY, old_config, 0o644)
        run('systemctl', 'reload', 'caddy', timeout=30)
        raise
    write_atomic(APPROVED_CADDY_SHA, (sha(candidate) + '\n').encode(), 0o600)
    return 'published ' + commit + ' from manifest ' + digest


def main():
    if os.geteuid() != 0:
        raise PermissionError('operator root required')
    fd = os.open(LOCK, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        print(publish())
    finally:
        os.close(fd)


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        print('origin sync refused: ' + str(error), file=sys.stderr)
        raise
