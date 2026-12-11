import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
HELPER = ROOT / 'scripts' / 'download-arch-archive.sh'
URL = 'https://archive.archlinux.org/packages/o/openssl/openssl-3.6.5-1-x86_64.pkg.tar.zst'


class ArchArchiveDownloadTests(unittest.TestCase):
    def run_helper(self, mode, url=URL, destination_name='package.pkg.tar.zst'):
        temporary = tempfile.TemporaryDirectory(prefix='sonante-arch-download-')
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        bindir = root / 'bin'
        bindir.mkdir()
        (bindir / 'curl').write_text(
            '#!/usr/bin/env bash\n'
            'set -euo pipefail\n'
            'printf "%s\\n" "$*" > "$CURL_ARGS"\n'
            'while (($#)); do\n'
            '  if [[ "$1" == --output ]]; then output="$2"; shift 2; else shift; fi\n'
            'done\n'
            'printf partial > "$output"\n'
            'if [[ "$CURL_MODE" == fail ]]; then exit 28; fi\n'
            'printf verified-by-test > "$output"\n'
        )
        (bindir / 'curl').chmod(0o755)
        destination = root / destination_name
        env = os.environ.copy()
        env.update({'PATH': f'{bindir}:{env["PATH"]}', 'CURL_MODE': mode,
                    'CURL_ARGS': str(root / 'curl-args.txt')})
        result = subprocess.run(['bash', str(HELPER), url, str(destination)],
                                capture_output=True, text=True, env=env, check=False)
        return root, destination, result

    def test_success_uses_bounded_retry_and_timeout_options(self):
        root, destination, result = self.run_helper('success')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(destination.read_bytes(), b'verified-by-test')
        args = (root / 'curl-args.txt').read_text()
        for option in ("--proto =https", "--proto-redir =https", '--retry 4',
                       '--retry-connrefused', '--retry-max-time 600',
                       '--connect-timeout 45', '--max-time 300'):
            self.assertIn(option, args)
        self.assertFalse(list(root.glob('.sonante-arch-download.*')))

    def test_unavailable_archive_fails_without_leaving_partial_destination(self):
        root, destination, result = self.run_helper('fail')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('failed after bounded retries', result.stderr)
        self.assertFalse(destination.exists())
        self.assertFalse(list(root.glob('.sonante-arch-download.*')))

    def test_rejects_non_archive_hosts_and_existing_destination(self):
        _, destination, result = self.run_helper('success', 'http://archive.archlinux.org/file')
        self.assertEqual(result.returncode, 2)
        self.assertFalse(destination.exists())

        root, destination, _ = self.run_helper('success')
        result = subprocess.run(['bash', str(HELPER), URL, str(destination)],
                                capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, 2)
        self.assertEqual(destination.read_bytes(), b'verified-by-test')


if __name__ == '__main__':
    unittest.main()
