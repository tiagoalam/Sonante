import importlib.util
from pathlib import Path
import tempfile
import unittest


spec = importlib.util.spec_from_file_location(
    'verify_arch_candidate_manifest', 'scripts/verify-arch-candidate-manifest.py'
)
manifest_verifier = importlib.util.module_from_spec(spec)
spec.loader.exec_module(manifest_verifier)


class ArchCandidateManifestTests(unittest.TestCase):
    def make_fixture(self, root: Path, *, executable: bytes) -> Path:
        source = root / 'src' / 'sonante'
        expected = source / 'packaging/distribution-0.8.2/x86_64-arch.runtime.json'
        executable_path = source / 'src-tauri/target/release/sonante'
        expected.parent.mkdir(parents=True, exist_ok=True)
        executable_path.parent.mkdir(parents=True, exist_ok=True)
        expected.write_bytes(b'{"fixture":"arch-runtime"}\n')
        executable_path.write_bytes(executable)
        return source

    def test_accepts_exact_selected_manifest_embedded_as_bytes(self):
        manifest = b'{"fixture":"arch-runtime"}\n'
        with tempfile.TemporaryDirectory() as directory:
            source = self.make_fixture(
                Path(directory), executable=b'prefix' + manifest + b'suffix'
            )
            manifest_verifier.verify(source)

    def test_rejects_different_selected_manifest(self):
        with tempfile.TemporaryDirectory() as directory:
            source = self.make_fixture(
                Path(directory), executable=b'{"fixture":"other"}\n'
            )
            with self.assertRaisesRegex(ValueError, 'not embedded'):
                manifest_verifier.verify(source)

    def test_rejects_manifest_missing_from_executable(self):
        with tempfile.TemporaryDirectory() as directory:
            source = self.make_fixture(Path(directory), executable=b'not embedded')
            with self.assertRaisesRegex(ValueError, 'not embedded'):
                manifest_verifier.verify(source)


if __name__ == '__main__':
    unittest.main()
