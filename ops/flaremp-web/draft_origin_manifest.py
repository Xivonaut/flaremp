#!/usr/bin/env python3
"""Generate a review candidate from an exact local Git website tree; not approval."""
import argparse
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys

import approved_origin as origin


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], timeout=20)


def draft(repo, commit):
    if not re.fullmatch(r'[0-9a-f]{40}', commit):
        raise ValueError('exact full commit required')
    if git(repo, 'rev-parse', commit + '^{commit}').decode().strip() != commit:
        raise ValueError('commit mismatch')
    tree = git(repo, 'rev-parse', commit + ':website').decode().strip()
    listing = git(repo, 'ls-tree', '-r', '-l', '-z', tree).split(b'\0')[:-1]
    if not 1 <= len(listing) <= origin.MAX_FILES:
        raise ValueError('website tree entry count out of bounds')
    files = []
    total = 0
    for record in listing:
        metadata, raw_path = record.split(b'\t', 1)
        mode, kind, oid, size = metadata.decode('ascii').split()
        name = raw_path.decode('utf-8')
        if mode not in ('100644', '100755') or kind != 'blob':
            raise ValueError('unexpected website tree entry type')
        if PurePosixPath(name).suffix.lower() not in origin.EXTENSIONS or name.split('/')[0].lower() in origin.RESERVED:
            continue
        origin.validate_path(name)
        size = int(size)
        total += size
        if size > origin.MAX_FILE or total > origin.MAX_TOTAL:
            raise ValueError('website exceeds reviewed origin size bound')
        data = git(repo, 'cat-file', 'blob', oid)
        if len(data) != size:
            raise ValueError('Git blob size mismatch')
        files.append({'path': name, 'bytes': size, 'sha256': origin.sha(data)})
    raw = (json.dumps({'format': 1, 'commit': commit, 'website_tree': tree,
                       'files': sorted(files, key=lambda x: x['path'])}, sort_keys=True, indent=2) + '\n').encode()
    origin.parse_manifest(raw, origin.sha(raw))
    return raw


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('repository', type=Path)
    parser.add_argument('commit')
    args = parser.parse_args()
    sys.stdout.buffer.write(draft(args.repository, args.commit))
