import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import origin_sync


class OriginSyncTests(unittest.TestCase):
    def test_candidate_must_be_named_release_with_exact_git_ids(self):
        with tempfile.TemporaryDirectory() as root:
            base = Path(root)
            releases = base / 'releases'
            candidate = releases / 'one'
            candidate.mkdir(parents=True)
            (candidate / 'release.json').write_text(json.dumps({
                'commit': 'a' * 40, 'website_tree': 'b' * 40}))
            current = base / 'current'
            current.symlink_to(candidate, target_is_directory=True)
            with patch.object(origin_sync, 'CURRENT', current), patch.object(origin_sync, 'DEPLOY_RELEASES', releases):
                self.assertEqual(origin_sync.read_candidate(), (candidate, 'a' * 40, 'b' * 40))
                (candidate / 'release.json').write_text(json.dumps({'commit': '../bad', 'website_tree': 'b' * 40}))
                with self.assertRaisesRegex(ValueError, 'invalid deploy commit'):
                    origin_sync.read_candidate()
                outside = base / 'outside'
                outside.mkdir()
                current.unlink()
                current.symlink_to(outside, target_is_directory=True)
                with self.assertRaisesRegex(ValueError, 'outside'):
                    origin_sync.read_candidate()

    def test_caddy_change_requires_operator_review(self):
        with tempfile.TemporaryDirectory() as root:
            base = Path(root)
            config = base / 'Caddyfile'
            approved = base / 'approved.sha256'
            content = b'        root * /srv/flaremp-origin/releases/' + b'a' * 64 + b'\n'
            config.write_bytes(content)
            approved.write_text(hashlib.sha256(content).hexdigest() + '\n')
            with patch.object(origin_sync, 'CADDY', config), patch.object(origin_sync, 'APPROVED_CADDY_SHA', approved):
                self.assertEqual(origin_sync.current_caddy(), (content, 'a' * 64))
                config.write_bytes(content + b'# unexpected\n')
                with self.assertRaisesRegex(ValueError, 'changed outside'):
                    origin_sync.current_caddy()

    def test_git_main_must_equal_deployed_commit(self):
        with patch.object(origin_sync, 'run', side_effect=[b'', b'b' * 40 + b'\n']):
            with self.assertRaisesRegex(ValueError, 'differs from fetched main'):
                origin_sync.reviewed_manifest('a' * 40, 'c' * 40)


if __name__ == '__main__':
    unittest.main()
