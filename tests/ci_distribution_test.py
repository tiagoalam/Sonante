import hashlib
import importlib
import io
import json
import os
from pathlib import Path
import sys
import tarfile
import subprocess
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
ci = importlib.import_module('ci-distribution')


class DistributionCITest(unittest.TestCase):
    def test_preflight_writes_a_distinct_materials_only_receipt(self):
        receipt = {
            'schema': 1, 'target': 'rpm-x86_64', 'manifest_sha256': 'fixture',
            'binaries': {'mpd-direct': 'engine-pin'},
            'materials': {'sources.tar.zst': 'a' * 64, 'notice.txt': 'b' * 64},
            'source_archives': ['sources.tar.zst'], 'notices': ['notice.txt'],
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def stage_inputs(target, inputs, output):
                (output / 'materials').mkdir(parents=True)
                (output / 'layout/usr/lib/sonante/runtimes/v1').mkdir(parents=True)
                return 'x86_64', 'fedora', b'fixture', receipt.copy()

            with patch.object(ci, 'stage_inputs', side_effect=stage_inputs), \
                 patch.object(ci, 'loader_report', return_value={}):
                ci.preflight('rpm-x86_64', root / 'inputs', root / 'preflight')

            materials = root / 'preflight/staged/materials'
            self.assertTrue((materials / 'preflight-receipt.json').is_file())
            self.assertFalse((materials / 'receipt.json').exists())
            written = json.loads((materials / 'preflight-receipt.json').read_text())
            self.assertEqual(written['receipt_kind'], 'preflight-materials-only')
            self.assertNotIn('application_sha256', written)
            self.assertNotIn('source_commit', written)

    def test_eq_system_ssh2_accepts_usr_lib64_only_when_owned_by_rpm(self):
        runtime_root = Path('/work/preflight/staged/runtime')
        library = Path('/usr/lib64/libssh2.so.1.1.0')
        owned = subprocess.CompletedProcess([], 0, 'libssh2\n', '')
        with patch.object(ci.Path, 'is_file', return_value=True), \
             patch.object(ci.subprocess, 'run', return_value=owned) as run:
            self.assertTrue(ci.eq_system_ssh2_from_system_rpm(
                True, 'libssh2.so.1', library, runtime_root))
            self.assertEqual(run.call_args.args[0], [
                'rpm', '-qf', '--qf', '%{NAME}\\n', str(library)])

        with patch.object(ci.Path, 'is_file', return_value=False), \
             patch.object(ci.subprocess, 'run', return_value=owned) as run:
            self.assertFalse(ci.eq_system_ssh2_from_system_rpm(
                True, 'libssh2.so.1', library, runtime_root))
            run.assert_not_called()

        with patch.object(ci.subprocess, 'run', return_value=owned) as run:
            self.assertFalse(ci.eq_system_ssh2_from_system_rpm(
                False, 'libssh2.so.1', library, runtime_root))
            self.assertFalse(ci.eq_system_ssh2_from_system_rpm(
                True, 'libcurl.so.4', library, runtime_root))
            self.assertFalse(ci.eq_system_ssh2_from_system_rpm(
                True, 'libssh2.so.1', runtime_root / 'lib/libssh2.so.1', runtime_root))
            run.assert_not_called()

        unowned = subprocess.CompletedProcess([], 1, '', 'file is not owned by any package')
        wrong_owner = subprocess.CompletedProcess([], 0, 'sonante\n', '')
        with patch.object(ci.Path, 'is_file', return_value=True):
            for result in (unowned, wrong_owner):
                with self.subTest(owner=result.stdout), patch.object(ci.subprocess, 'run', return_value=result):
                    self.assertFalse(ci.eq_system_ssh2_from_system_rpm(
                        True, 'libssh2.so.1', library, runtime_root))

    @unittest.skipUnless(os.geteuid() == 0, 'Container-root ownership check requires root')
    def test_container_finalization_is_readable_without_runner_write_access(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            candidate = root / 'candidate'
            candidate.mkdir(mode=0o755)
            (candidate / 'sonante').write_bytes(b'app fixture')
            (candidate / 'sonante').chmod(0o644)
            archive = root / 'candidate.tar'
            ci.finalize_candidate(candidate, 'ghcr.io/test/build@sha256:' + 'a' * 64,
                                  '123', archive, 65534, 65534)
            self.assertEqual(archive.stat().st_uid, 0)
            self.assertEqual(archive.stat().st_mode & 0o777, 0o644)
            self.assertTrue((candidate / 'image.txt').is_file())
            self.assertTrue((candidate / 'run-id.txt').is_file())

    def test_provision_preserves_version_constraints_and_rejects_shell_input(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            ledger = root / 'REDISTRIBUTION-02-RECEIPTS-DRAFT.json'
            ledger.write_text(json.dumps({'targets': {
                'deb-arm64': {'alsa_card_profile_package': 'alsa-ucm-conf'},
            }}))
            depends = ('alsa-ucm-conf, libasound2t64, libc6 (>= 2.39), '
                       'libwebkit2gtk-4.1-0, libssl3t64 (>= 3.2.0), '
                       'libjack-jackd2-0 (>= 1.9) | libjack-0.125')
            path = root / 'deb-depends.txt'
            path.write_text(depends + '\n')
            # This fixture exercises the 0.8.5 contract: no system libpipewire entry.
            with (patch.object(ci, 'INPUT_LEDGER', ledger),
                  patch.object(ci.distribution, 'VERSION', '0.8.5'),
                  patch.object(ci.legacy, 'run', return_value='libc6:arm64\t2.41\n'),
                  patch.object(ci.subprocess, 'run') as run):
                ci.provision_deb('deb-arm64', root)
                self.assertEqual(run.call_args.args[0][-2:], ['satisfy', depends])
                self.assertIn('--no-remove', run.call_args.args[0])
                for invalid in ('-y ' + depends, depends + '; echo unsafe'):
                    run.reset_mock()
                    path.write_text(invalid)
                    with self.assertRaises(ValueError):
                        ci.provision_deb('deb-arm64', root)
                    run.assert_not_called()

    def reviewed_arm64(self):
        ledger = json.loads(ci.INPUT_LEDGER.read_text())
        entry = ledger['targets']['deb-arm64']
        if 'deb_depends' not in entry:
            self.skipTest('the sanitized public input ledger does not carry the reviewed deb_depends')
        return entry

    def write_inputs(self, root, text):
        (root / 'deb-depends.txt').write_text(text + '\n')

    def test_arm64_086_depends_is_the_reviewed_line_plus_the_system_libpipewire(self):
        reviewed = self.reviewed_arm64()
        declared = ci.declared_arm64_depends(reviewed)
        self.assertEqual(declared, reviewed['deb_depends'] + ', libpipewire-0.3-0t64')
        self.assertNotIn('libpipewire', reviewed['deb_depends'])
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            # The reviewed input archive line and the declared line are both accepted
            # and both resolve to the declared line.
            for text in (reviewed['deb_depends'], declared):
                self.write_inputs(root, text)
                self.assertEqual(ci.reviewed_deb_dependencies('deb-arm64', root, reviewed), declared)
            self.write_inputs(root, reviewed['deb_depends'] + ', libpipewire-0.3-0t64, unreviewed-extra')
            with self.assertRaisesRegex(ValueError, 'differs from the reviewed ARM64 Depends'):
                ci.reviewed_deb_dependencies('deb-arm64', root, reviewed)

    def test_arm64_086_depends_file_must_match_the_reviewed_ledger(self):
        reviewed = self.reviewed_arm64()
        with tempfile.TemporaryDirectory() as directory:
            fake = Path(directory)
            profile = fake / 'packaging' / f'distribution-{ci.distribution.VERSION}'
            profile.mkdir(parents=True)
            for text in (reviewed['deb_depends'], reviewed['deb_depends'] + ', libpipewire-0.3-0t64, extra'):
                (profile / 'deb-depends-arm64.txt').write_text(text + '\n')
                with patch.object(ci, 'ROOT', fake), self.assertRaisesRegex(
                        ValueError, 'reviewed line plus libpipewire-0.3-0t64'):
                    ci.declared_arm64_depends(reviewed)

    def test_other_targets_and_versions_keep_their_reviewed_dependencies(self):
        reviewed = self.reviewed_arm64()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write_inputs(root, reviewed['deb_depends'])
            with patch.object(ci.distribution, 'VERSION', '0.8.5'):
                self.assertEqual(ci.reviewed_deb_dependencies('deb-arm64', root, reviewed),
                                 reviewed['deb_depends'])

    def test_loader_checks_private_contexts_and_reports_all_failures(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'manifest.json').write_text(json.dumps({
                'target': 'x86_64-unknown-linux-gnu',
            }))
            soname = 'libpipewire-0.3.so.0'
            mpd_provider = root / 'lib' / soname
            camilla_provider = root / 'lib/camilla' / soname
            for provider in (mpd_provider, camilla_provider):
                provider.parent.mkdir(parents=True, exist_ok=True)
                provider.write_bytes(b'provider')
            paths = ['mpd-direct', 'mpd-eq', 'camilladsp',
                     'lib/libpipewire-module-test.so',
                     'lib/pipewire-0.3/module.so', 'lib/spa-0.2/plugin.so']
            for name in paths:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b'\x7fELF')
            contexts = {}
            failures = set()
            undefined_symbols = set()
            loader_flags = {}

            def ldd(args, *, env, **kwargs):
                path_arg = next(arg for arg in args[1:] if isinstance(arg, Path))
                path = path_arg.relative_to(root).as_posix()
                contexts[path] = env.get('LD_LIBRARY_PATH')
                loader_flags[path] = args[1:-1]
                provider = (mpd_provider if path in paths[:4] else camilla_provider)
                if path in undefined_symbols:
                    return subprocess.CompletedProcess(args, 0, 'undefined symbol: fixture\n')
                resolved = 'not found' if path in failures else str(provider)
                return subprocess.CompletedProcess(args, 0, f'  {soname} => {resolved}\n')

            with patch.object(ci.subprocess, 'run', side_effect=ldd), patch.object(ci.legacy, 'run'):
                self.assertEqual(set(ci.loader_report(root)), set(paths))
                self.assertEqual([contexts[name] for name in paths],
                                 [None, None, str(camilla_provider.parent), str(mpd_provider.parent),
                                  f"{camilla_provider.parent}:{root / 'lib/pipewire-0.3'}",
                                  str(camilla_provider.parent)])
                self.assertEqual([loader_flags[name] for name in paths[:3]],
                                 [['-r'], ['-r'], ['-r']])
                failures.update(paths[-2:])
                with self.assertRaises(ValueError) as caught:
                    ci.loader_report(root)
                for name in failures:
                    self.assertIn(name, str(caught.exception))
                failures.clear()
                undefined_symbols.add('mpd-eq')
                with self.assertRaises(ValueError) as caught:
                    ci.loader_report(root)
                self.assertIn('undefined symbol: fixture', str(caught.exception))
                undefined_symbols.clear()
                camilla_provider.write_bytes(b'different provider')
                with self.assertRaisesRegex(ValueError, 'camilladsp: .* expected'):
                    ci.loader_report(root)

    def test_cargo_hard_link_outputs_are_copied_with_hash_and_single_link(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'target/release').mkdir(parents=True)
            (root / 'candidate').mkdir()
            for role, name, data in (
                ('application', 'sonante', b'cargo executable bytes'),
                ('probe', 'runtime_resources_probe', b'cargo probe bytes'),
            ):
                with self.subTest(role=role):
                    cargo_output = root / 'target/release' / name
                    cargo_output.write_bytes(data)
                    cargo_cache_link = root / f'{name}-cache-link'
                    os.link(cargo_output, cargo_cache_link)
                    self.assertEqual(cargo_output.lstat().st_nlink, 2)
                    with self.assertRaisesRegex(ValueError, 'Expected a regular input file'):
                        ci.legacy.checked_file(cargo_output)

                    independent_copy = root / 'candidate' / name
                    copied = ci.copy_build_output(cargo_output, independent_copy, role)

                    self.assertEqual(cargo_output.read_bytes(), independent_copy.read_bytes())
                    self.assertEqual(copied['source_type'], 'regular')
                    self.assertEqual(copied['source_nlink'], 2)
                    self.assertEqual(copied['copy_type'], 'regular')
                    self.assertEqual(copied['copy_nlink'], 1)
                    self.assertEqual(copied['sha256'], hashlib.sha256(data).hexdigest())
                    self.assertEqual(independent_copy.lstat().st_nlink, 1)
                    ci.legacy.checked_file(independent_copy)

    def test_build_output_copy_rejects_symlinks_and_special_files_with_diagnostics(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            regular = root / 'regular'
            regular.write_bytes(b'input')
            link = root / 'symlink'
            link.symlink_to(regular)
            with self.assertRaisesRegex(ValueError, r'file_type=symlink nlink=1'):
                ci.copy_build_output(link, root / 'copy-link', 'probe')

            fifo = root / 'fifo'
            os.mkfifo(fifo)
            with self.assertRaisesRegex(ValueError, r'file_type=fifo nlink=1'):
                ci.copy_build_output(fifo, root / 'copy-fifo', 'probe')

            existing = root / 'existing-copy'
            existing.write_bytes(b'preserve')
            with self.assertRaises(FileExistsError):
                ci.copy_build_output(regular, existing, 'probe')
            self.assertEqual(existing.read_bytes(), b'preserve')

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
            application = b'application'
            probe = b'probe'
            (root / 'sonante').write_bytes(application)
            (root / 'probe').write_bytes(probe)
            (root / 'materials/receipt.json').write_text(json.dumps({
                'source_commit': 'commit', 'target': 'deb-arm64',
                'version': ci.distribution.VERSION, 'receipt_kind': 'phase-a-build',
                'application_sha256': hashlib.sha256(application).hexdigest(),
                'probe_sha256': hashlib.sha256(probe).hexdigest(),
                'build_output_copies': {
                    role: {'source_type': 'regular', 'source_nlink': 2,
                           'copy_type': 'regular', 'copy_nlink': 1,
                           'sha256': hashlib.sha256(data).hexdigest()}
                    for role, data in (('application', application), ('probe', probe))
                },
            }))
            ci.verify('deb-arm64', root, 'commit')
            for target, commit in [('deb-amd64', 'commit'), ('deb-arm64', 'other')]:
                with self.assertRaisesRegex(ValueError, 'source or target'):
                    ci.verify(target, root, commit)
            receipt_path = root / 'materials/receipt.json'
            original = receipt_path.read_text()
            for change in [{'version': '0.8.2'}, {'receipt_kind': 'preflight-materials-only'}]:
                receipt_path.write_text(json.dumps({**json.loads(original), **change}))
                with self.assertRaisesRegex(ValueError, 'receipt version or kind'):
                    ci.verify('deb-arm64', root, 'commit')
            receipt_path.write_text(original)
            (root / 'probe').write_bytes(b'different')
            with self.assertRaisesRegex(ValueError, 'probe copy identity'):
                ci.verify('deb-arm64', root, 'commit')
