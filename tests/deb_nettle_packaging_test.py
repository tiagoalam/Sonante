"""Debian system-Nettle profile and unchanged non-DEB profile contracts."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('complete_packages', 'scripts/complete-packages.py')
c = importlib.util.module_from_spec(spec)
spec.loader.exec_module(c)


class DebianSystemNettleTests(unittest.TestCase):
    def setUp(self):
        self.inputs = json.loads(Path('packaging/complete-packages.json').read_text())

    def test_ubuntu_arch_manifest_deltas_are_only_the_reviewed_overlay(self):
        entries = self.inputs['packages']
        base_path = Path(entries['ubuntu']['baseline_descriptor'])
        target_path = Path(entries['ubuntu']['descriptor'])
        base_bytes, target_bytes = base_path.read_bytes(), target_path.read_bytes()
        self.assertEqual(hashlib.sha256(base_bytes).hexdigest(), entries['ubuntu']['baseline_descriptor_sha256'])
        self.assertEqual(hashlib.sha256(target_bytes).hexdigest(), entries['ubuntu']['descriptor_sha256'])
        base, target = json.loads(base_bytes), json.loads(target_bytes)
        self.assertEqual(base['binaries']['mpd-direct'], c.MPD_DIRECT_BASELINE_SHA256)
        self.assertEqual(target['binaries']['mpd-direct'], c.MPD_DIRECT_DOP_SHA256)
        for name in ('mpd-eq', 'camilladsp'):
            self.assertEqual(base['binaries'][name], target['binaries'][name], name + ' identity remains fixed')
        self.assertEqual(base['resources']['mpd-direct']['lib/libnettle.so.8'],
                         base['resources']['mpd-eq']['lib/libnettle.so.8'])
        expected_added = {entry['runtime_path']: entry['library_sha256']
                          for entry in self.inputs['compatibility_libraries']}
        for runtime in ['mpd-direct', 'mpd-eq']:
            before, after = set(base['resources'][runtime]), set(target['resources'][runtime])
            self.assertNotIn('lib/libnettle.so.8', target['resources'][runtime])
            self.assertEqual(before - after, {'lib/libnettle.so.8'})
            self.assertEqual(after - before, set(expected_added))
            for name, sha in expected_added.items():
                self.assertEqual(target['resources'][runtime][name], sha)
        arch = self.inputs['packages']['arch']
        arch_base = json.loads(Path(arch['baseline_descriptor']).read_text())
        arch_target = json.loads(Path(arch['descriptor']).read_text())
        self.assertEqual(arch_base['binaries']['mpd-direct'], c.MPD_DIRECT_BASELINE_SHA256)
        self.assertEqual(arch_target['binaries']['mpd-direct'], c.MPD_DIRECT_DOP_SHA256)
        for name in ('mpd-eq', 'camilladsp'):
            self.assertEqual(arch_base['binaries'][name], arch_target['binaries'][name])
        for runtime in ['mpd-direct', 'mpd-eq']:
            before, after = set(arch_base['resources'][runtime]), set(arch_target['resources'][runtime])
            self.assertEqual(before - after, set())
            self.assertEqual(after - before, set(expected_added))
            self.assertIn('lib/libnettle.so.8', arch_target['resources'][runtime])

    def test_assembler_removes_only_nettle_and_preserves_mpd_hashes(self):
        mpd = b'fixture mpd'
        camilla = b'fixture camilladsp'
        nettle = b'fixture nettle'
        mpd_hash, camilla_hash, nettle_hash = [hashlib.sha256(value).hexdigest() for value in (mpd, camilla, nettle)]
        baseline = json.dumps({'schema': 2, 'install_root': '/' + c.RUNTIME.rstrip('/'),
            'binaries': {'mpd-direct': mpd_hash, 'mpd-eq': mpd_hash, 'camilladsp': camilla_hash},
            'resources': {'mpd-direct': {'lib/libnettle.so.8': nettle_hash},
                          'mpd-eq': {'lib/libnettle.so.8': nettle_hash}}}).encode()
        target = json.dumps({'schema': 2, 'install_root': '/' + c.RUNTIME.rstrip('/'),
            'binaries': {'mpd-direct': mpd_hash, 'mpd-eq': mpd_hash, 'camilladsp': camilla_hash},
            'resources': {}}).encode()
        contents_by_name = {'mpd-direct': mpd, 'mpd-eq': mpd, 'camilladsp': camilla,
                            'lib/libnettle.so.8': nettle}
        pins = json.loads(baseline)
        with tempfile.TemporaryDirectory(prefix='sonante-deb-nettle-') as tmp:
            root = Path(tmp)
            stage = root / 'stage'
            runtime = stage / c.RUNTIME
            runtime.mkdir(parents=True)
            (runtime / 'manifest.json').write_bytes(baseline)
            files = {c.RUNTIME + 'manifest.json': {
                'sha256': hashlib.sha256(baseline).hexdigest(), 'bytes': len(baseline), 'mode': 0o644}}
            for name, digest in c.descriptor_files(baseline).items():
                if name == 'manifest.json':
                    continue
                path = runtime / name
                path.parent.mkdir(parents=True, exist_ok=True)
                contents = contents_by_name[name]
                path.write_bytes(contents)
                path.chmod(0o755 if name in pins['binaries'] else 0o644)
                files[c.RUNTIME + name] = {'sha256': digest, 'bytes': len(contents),
                                           'mode': 0o755 if name in pins['binaries'] else 0o644}
            c.reconcile_runtime_profile(stage, files, 'ubuntu', baseline, target)
            self.assertFalse((runtime / 'lib/libnettle.so.8').exists())
            self.assertEqual((runtime / 'manifest.json').read_bytes(), target)
            self.assertNotIn(c.RUNTIME + 'lib/libnettle.so.8', files)
            for name, digest in pins['binaries'].items():
                self.assertEqual(hashlib.sha256((runtime / name).read_bytes()).hexdigest(), digest)
            self.assertEqual(set(c.descriptor_files(target)),
                             {p.relative_to(runtime).as_posix() for p in runtime.rglob('*') if p.is_file()})

    def test_fedora_descriptor_and_historical_arch_profile_keep_separate_identities(self):
        for variant in ['fedora']:
            entry = self.inputs['packages'][variant]
            base = json.loads(Path(entry['baseline_descriptor']).read_text())
            target = json.loads(Path(entry['descriptor']).read_text())
            self.assertEqual(base['binaries']['mpd-direct'], c.MPD_DIRECT_BASELINE_SHA256)
            self.assertEqual(target['binaries']['mpd-direct'], c.MPD_DIRECT_DOP_SHA256)
            for name in ('mpd-eq', 'camilladsp'):
                self.assertEqual(base['binaries'][name], target['binaries'][name])
        pkgbuild = Path('sonante-arch/PKGBUILD').read_text()
        self.assertIn('tauri -- build --features arch-runtime-profile --no-bundle', pkgbuild)
        historical = Path('packaging/qualified-0.5.4/historical/ubuntu-arch.runtime.json')
        self.assertEqual(hashlib.sha256(historical.read_bytes()).hexdigest(),
                         self.inputs['packages']['arch']['baseline_descriptor_sha256'])
        stage_spec = importlib.util.spec_from_file_location('stage_private_runtimes', 'scripts/stage-private-runtimes.py')
        stage = importlib.util.module_from_spec(stage_spec)
        stage_spec.loader.exec_module(stage)
        arch_manifest = Path('packaging/arch-private-runtimes.json')
        self.assertEqual(stage.approved_manifest(arch_manifest), arch_manifest.resolve())
        self.assertIn('lib/libnettle.so.8', json.loads(arch_manifest.read_text())['resources']['mpd-direct'])
        verifier_spec = importlib.util.spec_from_file_location('verify_private_runtime_stage', 'scripts/verify-private-runtime-stage.py')
        verifier = importlib.util.module_from_spec(verifier_spec)
        verifier_spec.loader.exec_module(verifier)
        self.assertEqual(verifier.approved_profile(arch_manifest.read_bytes()), arch_manifest.resolve())
        with self.assertRaisesRegex(ValueError, 'approved platform profile'):
            stage.approved_manifest('packaging/not-approved.json')

    def test_deb_depends_supports_jammy_and_t64_nettle_package_names(self):
        control = 'Package: sonante\nDepends: libc6 (>= 2.35), libwebkit2gtk-4.1-0 (>= 2.40)\nDescription: fixture\n'
        updated = c.ensure_control_dependency(control, 'Depends', 'libnettle8 | libnettle8t64')
        self.assertIn('libnettle8 | libnettle8t64', updated)
        self.assertEqual(c.ensure_control_dependency(updated, 'Depends', 'libnettle8 | libnettle8t64'), updated)
        folded = 'Package: sonante\nDepends: libc6,\n libwebkit2gtk-4.1-0\nDescription: fixture\n'
        folded_updated = c.ensure_control_dependency(folded, 'Depends', 'libnettle8 | libnettle8t64')
        self.assertIn('Depends: libc6, libwebkit2gtk-4.1-0, libnettle8 | libnettle8t64\n', folded_updated)
        for existing in ['libnettle8', 'libnettle8 | libnettle8t64 | other-package']:
            with self.subTest(existing=existing), self.assertRaisesRegex(ValueError, 'Incomplete existing'):
                c.ensure_control_dependency('Depends: ' + existing + '\n', 'Depends', 'libnettle8 | libnettle8t64')


if __name__ == '__main__':
    unittest.main()
