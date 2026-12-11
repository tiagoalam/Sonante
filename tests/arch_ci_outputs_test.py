import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


EXPORTER = Path('scripts/export-arch-ci-outputs.sh').resolve()
VERSION = json.loads(Path('package.json').read_text())['version']
REVISION = re.search(r'^pkgrel=([1-9][0-9]*)$', Path('sonante-arch/PKGBUILD').read_text(), re.MULTILINE).group(1)
PACKAGE = f'sonante-{VERSION}-{REVISION}-x86_64.pkg.tar.zst'
AUXILIARY = ('package-info.txt', 'native-abi-arch.txt', 'source-commit.txt')


def write_checksum_file(build: Path) -> None:
    names = (PACKAGE, 'source-commit.txt')
    lines = []
    for name in names:
        digest = hashlib.sha256((build / name).read_bytes()).hexdigest()
        lines.append(f'{digest}  {name}\n')
    (build / 'SHA256SUMS-arch.txt').write_text(''.join(lines))


class ArchCiOutputHandoffTests(unittest.TestCase):
    def make_fixture(self, root: Path, *, package_count: int = 1) -> tuple[Path, Path]:
        build = root / 'build'
        output = root / 'upload'
        build.mkdir(mode=0o700)
        output.mkdir(mode=0o700)
        for index in range(package_count):
            name = PACKAGE if index == 0 else f'extra-{index}.pkg.tar.zst'
            (build / name).write_bytes(f'synthetic package {index}\n'.encode())
        for name in AUXILIARY:
            (build / name).write_text(f'synthetic {name}\n')
        (build / 'private-build-intermediate').write_text('must not be exported\n')
        if package_count == 1:
            write_checksum_file(build)
        else:
            (build / 'SHA256SUMS-arch.txt').write_text('synthetic checksums\n')
        return build, output

    def export(self, build: Path, output: Path) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ['bash', str(EXPORTER), str(build), str(output), str(os.getuid()), str(os.getgid())],
            text=True,
            capture_output=True,
        )

    def test_exports_only_upload_files_with_runner_owned_restricted_permissions(self):
        with tempfile.TemporaryDirectory(prefix='sonante-arch-handoff-') as temporary:
            root = Path(temporary)
            build, output = self.make_fixture(root)
            result = self.export(build, output)
            self.assertEqual(result.returncode, 0, result.stderr)

            expected = {PACKAGE, 'SHA256SUMS-arch.txt', *AUXILIARY}
            self.assertEqual({path.name for path in output.iterdir()}, expected)
            self.assertFalse((output / 'private-build-intermediate').exists())
            self.assertEqual(output.stat().st_uid, os.getuid())
            self.assertEqual(output.stat().st_gid, os.getgid())
            self.assertEqual(output.stat().st_mode & 0o777, 0o700)
            for path in output.iterdir():
                self.assertEqual(path.stat().st_uid, os.getuid())
                self.assertEqual(path.stat().st_gid, os.getgid())
                self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            check = subprocess.run(
                ['sha256sum', '-c', 'SHA256SUMS-arch.txt'],
                cwd=output,
                text=True,
                capture_output=True,
            )
            self.assertEqual(check.returncode, 0, check.stderr)

    def test_rejects_zero_or_multiple_packages_before_export(self):
        for package_count in (0, 2):
            with self.subTest(package_count=package_count), tempfile.TemporaryDirectory() as temporary:
                build, output = self.make_fixture(Path(temporary), package_count=package_count)
                result = self.export(build, output)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f'found {package_count}', result.stderr)
                self.assertEqual(list(output.iterdir()), [])


if __name__ == '__main__':
    unittest.main()
