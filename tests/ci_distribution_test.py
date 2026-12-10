import hashlib
import importlib
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
ci = importlib.import_module('ci-distribution')


class DistributionCITest(unittest.TestCase):
    def test_unpack_accepts_regular_files_and_rejects_links_and_escape(self):
        cases = [('materials/notice.txt', tarfile.REGTYPE), ('../escape', tarfile.REGTYPE),
                 ('runtime/escape', tarfile.SYMTYPE), ('runtime/link', tarfile.LNKTYPE)]
        for name, kind in cases:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                archive = root / 'input.tar'
                with tarfile.open(archive, 'w') as bundle:
                    member = tarfile.TarInfo(name)
                    member.type = kind
                    member.size = 1 if kind == tarfile.REGTYPE else 0
                    member.linkname = '/outside'
                    bundle.addfile(member, io.BytesIO(b'x'))
                if name == 'materials/notice.txt':
                    ci.unpack(archive, root / 'input')
                    self.assertEqual((root / 'input' / name).read_bytes(), b'x')
                else:
                    with self.assertRaises(ValueError):
                        ci.unpack(archive, root / 'input')

    def test_candidate_requires_exact_target_commit_and_probe(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'materials').mkdir()
            (root / 'probe').write_bytes(b'probe')
            (root / 'materials/receipt.json').write_text(json.dumps({
                'source_commit': 'commit', 'target': 'deb-arm64',
                'probe_sha256': hashlib.sha256(b'probe').hexdigest(),
            }))
            ci.verify('deb-arm64', root, 'commit')
            for target, commit in [('deb-amd64', 'commit'), ('deb-arm64', 'other')]:
                with self.assertRaisesRegex(ValueError, 'source or target'):
                    ci.verify(target, root, commit)
            (root / 'probe').write_bytes(b'different')
            with self.assertRaisesRegex(ValueError, 'probe hash'):
                ci.verify('deb-arm64', root, 'commit')
