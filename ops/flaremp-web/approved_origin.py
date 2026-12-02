#!/usr/bin/env python3
"""Stage explicitly reviewed static bytes; never activate a site or run its code."""
import argparse
import fcntl
import hashlib
import json
import os
import re
import shutil
import stat
import tempfile
from pathlib import Path, PurePosixPath

MAX_FILES = 2000
MAX_FILE = 20 * 1024**2
MAX_TOTAL = 80 * 1024**2
MAX_MANIFEST = 512 * 1024
EXTENSIONS = {'.html', '.css', '.js', '.json', '.webp', '.png', '.jpg', '.jpeg',
              '.svg', '.ico', '.woff', '.woff2', '.txt', '.xml', '.mp4'}
RESERVED = {'account.html', 'account.js', 'account.css', 'release.json',
            'api', 'account-assets'}
DIR_FLAGS = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
FILE_FLAGS = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK


def sha(data):
    return hashlib.sha256(data).hexdigest()


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError('duplicate manifest key')
        result[key] = value
    return result


def validate_path(name):
    if not isinstance(name, str) or len(name) > 180:
        raise ValueError('invalid manifest path')
    parts = name.split('/')
    if (len(parts) > 8 or any(not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._-]{0,80}', p) for p in parts)
            or parts[0].lower() in RESERVED or PurePosixPath(name).suffix.lower() not in EXTENSIONS):
        raise ValueError('invalid or reserved manifest path')
    return parts


def parse_manifest(raw, expected):
    if len(raw) > MAX_MANIFEST or not re.fullmatch(r'[0-9a-f]{64}', expected) or sha(raw) != expected:
        raise ValueError('review manifest digest mismatch')
    m = json.loads(raw, object_pairs_hook=unique_object)
    if (not isinstance(m, dict) or set(m) != {'format', 'commit', 'website_tree', 'files'}
            or type(m['format']) is not int or m['format'] != 1
            or any(not isinstance(m[k], str) or not re.fullmatch(r'[0-9a-f]{40}', m[k]) for k in ('commit', 'website_tree'))
            or not isinstance(m['files'], list) or not 1 <= len(m['files']) <= MAX_FILES):
        raise ValueError('invalid review manifest')
    paths = set()
    total = 0
    for entry in m['files']:
        if not isinstance(entry, dict) or set(entry) != {'path', 'bytes', 'sha256'}:
            raise ValueError('invalid manifest entry')
        validate_path(entry['path'])
        name = entry['path'].lower()
        if (name in paths or type(entry['bytes']) is not int or not 0 <= entry['bytes'] <= MAX_FILE
                or not isinstance(entry['sha256'], str) or not re.fullmatch(r'[0-9a-f]{64}', entry['sha256'])):
            raise ValueError('invalid manifest entry')
        paths.add(name)
        total += entry['bytes']
    if total > MAX_TOTAL or 'index.html' not in {e['path'] for e in m['files']}:
        raise ValueError('invalid manifest size or missing index')
    return m


def read_entry(source_fd, entry):
    parts = validate_path(entry['path'])
    directory = os.dup(source_fd)
    try:
        for component in parts[:-1]:
            child = os.open(component, DIR_FLAGS, dir_fd=directory)
            os.close(directory)
            directory = child
        fd = os.open(parts[-1], FILE_FLAGS, dir_fd=directory)
        with os.fdopen(fd, 'rb') as file:
            before = os.fstat(file.fileno())
            if not stat.S_ISREG(before.st_mode) or before.st_nlink != 1 or before.st_size != entry['bytes']:
                raise ValueError('unexpected source file type or size')
            data = file.read(entry['bytes'] + 1)
            if len(data) != entry['bytes'] or sha(data) != entry['sha256']:
                raise ValueError('source content does not match review')
            return data
    finally:
        os.close(directory)


def trusted_directory(path):
    s = path.lstat()
    if not stat.S_ISDIR(s.st_mode) or s.st_uid != os.geteuid() or s.st_mode & 0o022:
        raise ValueError('publication directory must be operator controlled')


def stage(source, releases, raw, expected):
    m = parse_manifest(raw, expected)
    trusted_directory(releases)
    destination = releases / expected
    releases_fd = os.open(releases, DIR_FLAGS)
    source_fd = None
    temp = None
    try:
        fcntl.flock(releases_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if os.path.lexists(destination):
            raise FileExistsError(destination)
        source_fd = os.open(source, DIR_FLAGS)
        temp = Path(tempfile.mkdtemp(prefix='.review-', dir=releases))
        for entry in m['files']:
            data = read_entry(source_fd, entry)
            target = temp / entry['path']
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open('xb') as f:
                f.write(data)
                f.flush()
                os.fsync(f.fileno())
            target.chmod(0o444)
        # Never trust deploy-user-generated release metadata. This record is
        # derived exclusively from the independently pinned manifest.
        with (temp / 'release.json').open('x') as out:
            json.dump({'commit': m['commit'], 'website_tree': m['website_tree'],
                       'review_manifest_sha256': expected}, out, sort_keys=True)
            out.write('\n')
            out.flush()
            os.fsync(out.fileno())
        (temp / 'release.json').chmod(0o444)
        # Seal every directory before atomically making the reviewed bytes
        # available. No deploy-user-controlled object enters this tree.
        for directory in sorted((p for p in temp.rglob('*') if p.is_dir()), reverse=True) + [temp]:
            directory.chmod(0o555)
            fd = os.open(directory, DIR_FLAGS)
            try:
                os.fsync(fd)
            finally:
                os.close(fd)
        if os.path.lexists(destination):
            raise FileExistsError(destination)
        temp.rename(destination)
        os.fsync(releases_fd)
        return destination
    finally:
        if source_fd is not None:
            os.close(source_fd)
        if temp is not None and temp.exists():
            for directory in [temp] + [p for p in temp.rglob('*') if p.is_dir()]:
                directory.chmod(0o700)
            shutil.rmtree(temp)
        os.close(releases_fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path, help='candidate release directory (not current symlink)')
    parser.add_argument('manifest', type=Path, help='independently reviewed root-owned manifest')
    parser.add_argument('manifest_sha256', help='independently pinned SHA-256 of exact manifest bytes')
    args = parser.parse_args()
    if os.geteuid() != 0:
        parser.error('operator root required')
    releases = Path('/srv/flaremp-origin/releases')
    for directory in (releases, *releases.parents):
        trusted_directory(directory)
    fd = os.open(args.manifest, FILE_FLAGS)
    with os.fdopen(fd, 'rb') as manifest:
        info = os.fstat(manifest.fileno())
        if info.st_uid != 0 or info.st_mode & 0o077 or not stat.S_ISREG(info.st_mode):
            raise ValueError('private root-controlled review manifest required')
        raw = manifest.read(MAX_MANIFEST + 1)
    os.umask(0o077)
    print(stage(args.source, releases, raw, args.manifest_sha256))


if __name__ == '__main__':
    main()
