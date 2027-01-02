import argparse
import hashlib
import importlib
import json
import os
import platform
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
distribution = importlib.import_module('distribution_packages')
legacy = importlib.import_module('complete-packages')


def native_aarch64_available():
    return (platform.machine().lower() in ('aarch64', 'arm64')
            and all(shutil.which(tool) for tool in ('cc', 'readelf')))


class DistributionPackagesTest(unittest.TestCase):
    def test_assembly_requires_a_new_reviewed_build_receipt(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            profiles = root / 'packaging' / f'distribution-{distribution.VERSION}'
            profiles.mkdir(parents=True)
            approval = profiles / 'redistribution.json'
            receipt = root / 'receipt.json'
            args = argparse.Namespace(target='deb-amd64', layout_only=False,
                                      receipt=receipt, app=root / 'app')
            ledger = {'schema': 1, 'version': distribution.VERSION, 'approved_receipts': {}}
            with patch.object(distribution, 'ROOT', root):
                approval.write_text(json.dumps(ledger))
                receipt.write_text(json.dumps({'version': distribution.VERSION,
                                               'receipt_kind': 'phase-a-build'}))
                with self.assertRaisesRegex(ValueError, 'No matching reviewed'):
                    distribution.assemble(args, legacy)
                for fields in [{'version': '0.8.2'}, {'version': distribution.VERSION,
                                                      'receipt_kind': 'preflight-materials-only'}]:
                    receipt.write_text(json.dumps(fields))
                    ledger['approved_receipts']['deb-amd64'] = legacy.digest(receipt)
                    approval.write_text(json.dumps(ledger))
                    with self.assertRaisesRegex(ValueError, 'phase A build receipt'):
                        distribution.assemble(args, legacy)

    def test_distribution_manifest_contract(self):
        # The runtime descriptor bytes are pinned per release directory. The 0.8.6 ARM64
        # descriptor is new (corrected homologation manifest); x86_64 stays 0.8.5-identical.
        profiles = {
            'deb-amd64': ('x86_64', '', '7ad349ea6326c4d0d6358d5d504585819cd30fa10f1b3ce1792d12d259ccfda5'),
            'deb-arm64': ('aarch64', '', 'e2c21b67f8937128271a825c14caa42b808b19711397b795f70aff1e8e4a2976'),
            'arch-x86_64': ('x86_64', 'arch', 'e0ce4a59e4b5b3280f6fed13c685d45f73b749f469d13e85ff3f1bd71de5273e'),
            'rpm-x86_64': ('x86_64', 'fedora', 'a580131a127a242936e8e690f0ad361f45097fbee8eff0f419b08324f7a444ad'),
        }
        rust = Path('src-tauri/src/installed_runtimes.rs').read_text()
        build = Path('scripts/ci-distribution.sh').read_text()
        descriptor_directory = f'packaging/distribution-{distribution.VERSION}/'
        selectors = dict(re.findall(
            r'(?m)^#\[cfg\((.*)\)\]\nconst DISTRIBUTION_MANIFEST:.*'
            rf'include_bytes!\("../../{re.escape(descriptor_directory)}([^"]+)"\);$', rust))
        self.assertEqual(len(selectors), len(profiles))
        self.assertEqual(set(distribution.TARGETS), set(profiles))
        for target, (arch, suffix, pin) in profiles.items():
            with self.subTest(target=target):
                profile = suffix or 'linux'
                self.assertEqual(distribution.TARGETS[target], (arch, profile))
                data, _ = distribution.runtime.descriptor(arch, profile)
                self.assertEqual(hashlib.sha256(data).hexdigest(), pin)
                cfg = ('all(not(debug_assertions), not(any(feature = "homologation-package", '
                       f'feature = "experimental-package")), target_arch = "{arch}"')
                if suffix:
                    feature = 'rpm-runtime-profile' if suffix == 'fedora' else 'arch-runtime-profile'
                    cfg += f', feature = "{feature}"'
                    self.assertIn(f'if [[ $target == {target} ]]; then features+=,{feature}; fi', build)
                elif arch == 'x86_64':
                    cfg += ', not(any(feature = "arch-runtime-profile", feature = "rpm-runtime-profile"))'
                filename = f'{arch}-{suffix}.runtime.json' if suffix else f'{arch}.runtime.json'
                self.assertEqual(selectors.get(cfg + ')'), filename)
        self.assertIn('Ok(&[DISTRIBUTION_MANIFEST])', rust)

    @unittest.skipUnless(os.geteuid() == 0, 'Run in a root-mapped user namespace')
    def test_deb_preinst_checks_existing_runtime_ancestry(self):
        script = distribution.ROOT / 'packaging/distribution-0.8.3/deb-runtime-preinst'
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            usr = root / 'usr'
            lib = usr / 'lib'
            lib.mkdir(parents=True, mode=0o755)
            usr.chmod(0o775)
            lib.chmod(0o775)
            env = dict(os.environ, DPKG_ROOT=directory)

            def preinst(action):
                return subprocess.run(['sh', script, action], env=env,
                                      text=True, capture_output=True)

            for action in ('install', 'upgrade'):
                with self.subTest(action=action):
                    result = preinst(action)
                    self.assertEqual(result.returncode, 1)
                    self.assertIn(f'{usr} (uid=0 mode=775)', result.stderr)
            self.assertEqual(usr.stat().st_mode & 0o777, 0o775)
            usr.chmod(0o755)
            self.assertIn(f'{lib} (uid=0 mode=775)', preinst('install').stderr)
            lib.chmod(0o755)
            self.assertEqual(preinst('install').returncode, 0)
            runtime = lib / 'sonante'
            runtime.symlink_to(lib, target_is_directory=True)
            self.assertIn(f'{runtime} (symbolic link)', preinst('install').stderr)
            runtime.unlink()
            runtime.mkdir()
            runtime.chmod(0o777)
            self.assertIn(f'{runtime} (uid=0 mode=777)', preinst('install').stderr)
            runtime.chmod(0o755)
            self.assertEqual(preinst('upgrade').returncode, 0)

    def build_native_aarch64_application(self, root, descriptor):
        source = root / 'fixture.c'
        app = root / 'fixture-sonante'
        source.write_text(
            'typedef struct ssl_method_st SSL_METHOD;\n'
            'typedef struct ssl_ctx_st SSL_CTX;\n'
            'extern const SSL_METHOD *TLS_method(void);\n'
            'extern SSL_CTX *SSL_CTX_new(const SSL_METHOD *);\n'
            'extern void SSL_CTX_free(SSL_CTX *);\n'
            'extern unsigned long OpenSSL_version_num(void);\n'
            'int main(void) { SSL_CTX *ctx = SSL_CTX_new(TLS_method()); '
            'if (ctx) SSL_CTX_free(ctx); return OpenSSL_version_num() == 0; }\n'
        )
        subprocess.run([
            'cc', str(source), '-Wl,--no-as-needed', '-l:libssl.so.3', '-l:libcrypto.so.3',
            '-o', str(app),
        ], check=True, capture_output=True)
        with app.open('ab') as stream:
            stream.write(descriptor)
            stream.write(b'/index.html')
        dynamic = legacy.run('readelf', '-dW', app)
        versions = legacy.run('readelf', '-VW', app)
        needed = sorted(set(re.findall(r'\(NEEDED\).*?\[([^\]]+)\]', dynamic)))
        required_versions = versions.partition('Version needs section')[2]
        symbols = sorted(set(re.findall(
            r'Name: ((?:GLIBC(?:XX)?|CXXABI|OPENSSL)_[\w.]+)', required_versions)))
        return app, {'needed': needed, 'version_needs': symbols}

    def test_target_selects_expected_profile_without_legacy_eq(self):
        for target, (arch, profile) in distribution.TARGETS.items():
            with self.subTest(target=target):
                descriptor, manifest = distribution.runtime.descriptor(arch, profile)
                self.assertIn(arch.encode(), descriptor)
                self.assertNotIn(manifest['binaries']['mpd-eq'][:10],
                                 ('6b9cb9820c', 'd221749bbc'))
                self.assertEqual('lib/libnettle.so.8' in manifest['resources']['mpd-direct'],
                                 profile == 'arch')

    def test_fedora_profile_isolated_and_pins_bzip_for_both_mpd_engines(self):
        base_path = distribution.ROOT / 'packaging/distribution-0.8.3/x86_64.runtime.json'
        fedora_path = distribution.ROOT / 'packaging/distribution-0.8.3/x86_64-fedora.runtime.json'
        base_bytes = base_path.read_bytes()
        descriptor, manifest = distribution.runtime.descriptor('x86_64', 'fedora')
        self.assertEqual(hashlib.sha256(descriptor).hexdigest(),
                         'a580131a127a242936e8e690f0ad361f45097fbee8eff0f419b08324f7a444ad')
        self.assertEqual(base_path.read_bytes(), base_bytes)
        self.assertEqual(hashlib.sha256(base_bytes).hexdigest(),
                         '59c3c4158331cdd13a54a4963b4659249d3c66b6546df710554773346e33d0c6')
        bzip = '54d16979912ab62282350dd2dc5dceb5b73b13e27bb02792087aff752d16f6e9'
        self.assertEqual(manifest['distribution_profile'], 'fedora')
        for engine in ('mpd-direct', 'mpd-eq'):
            self.assertEqual(manifest['resources'][engine]['lib/libbz2.so.1.0'], bzip)
            self.assertEqual(manifest['binaries'][engine], json.loads(base_bytes)['binaries'][engine])
        self.assertNotIn('lib/libbz2.so.1.0', json.loads(base_bytes)['resources']['mpd-direct'])
        self.assertNotIn('lib/libbz2.so.1.0', json.loads(base_bytes)['resources']['mpd-eq'])
        self.assertEqual(manifest['resources']['camilladsp'],
                         json.loads(base_bytes)['resources']['camilladsp'])

    def test_delivery_copies_every_receipt_archive_and_notice(self):
        with tempfile.TemporaryDirectory(prefix='sonante-distribution-delivery-') as directory:
            root = Path(directory)
            materials = root / 'materials'
            packages = root / 'packages'
            delivery = root / 'delivery'
            materials.mkdir()
            packages.mkdir()
            files = {
                'runtime.tar.zst': b'runtime source archive',
                'fedora-source.tar.zst': b'fedora source archive',
                'common-copyright.txt': b'common copyright',
                'bzip-copyright.txt': b'bzip copyright',
            }
            for name, data in files.items():
                (materials / name).write_bytes(data)
            for name in ('runtime.tar.zst', 'fedora-source.tar.zst'):
                shutil.copyfile(materials / name, packages / name)
            receipt = {
                'schema': 1, 'target': 'rpm-x86_64', 'manifest_sha256': 'fixture',
                'binaries': {'mpd-direct': 'engine-pin'},
                'materials': {name: hashlib.sha256(data).hexdigest()
                              for name, data in files.items()},
                'source_archives': ['runtime.tar.zst', 'fedora-source.tar.zst'],
                'notices': ['common-copyright.txt', 'bzip-copyright.txt'],
            }
            receipt_path = materials / 'receipt.json'
            receipt_path.write_text(json.dumps(receipt))
            copied = distribution.copy_delivery_materials(receipt_path, packages, delivery, legacy)
            self.assertEqual(set(copied), set(files))
            self.assertEqual({p.name for p in delivery.iterdir()}, set(files))
            for name, data in files.items():
                self.assertEqual((delivery / name).read_bytes(), data)
            (packages / 'fedora-source.tar.zst').write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'source archive hash mismatch'):
                distribution.copy_delivery_materials(receipt_path, packages, root / 'bad', legacy)

    def test_layout_dispatch_is_architecture_specific(self):
        with patch.object(distribution.runtime, 'stage') as stage:
            distribution.stage_runtime('deb-arm64', Path('in'), Path('out'))
            stage.assert_called_once_with('aarch64', 'linux', Path('in'), Path('out'))

    def test_receipt_binds_profile_and_material_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            files = {'sources.tar.zst': b'sources', 'notice.txt': b'notice'}
            for name, data in files.items():
                (root / name).write_bytes(data)
            pins = {'mpd-eq': 'fixture'}
            receipt = {'schema': 1, 'target': 'deb-arm64', 'manifest_sha256': 'fixture',
                       'binaries': pins, 'materials': {n: hashlib.sha256(d).hexdigest() for n, d in files.items()},
                       'source_archives': ['sources.tar.zst'], 'notices': ['notice.txt']}
            distribution.validate_materials(receipt, root, 'deb-arm64', 'fixture', pins, legacy)
            with self.assertRaisesRegex(ValueError, 'does not match'):
                distribution.validate_materials(receipt, root, 'deb-amd64', 'fixture', pins, legacy)
            (root / 'notice.txt').write_bytes(b'tampered')
            with self.assertRaisesRegex(ValueError, 'hash mismatch'):
                distribution.validate_materials(receipt, root, 'deb-arm64', 'fixture', pins, legacy)

    def test_unapproved_receipt_blocks_before_staging(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            receipt = root / 'receipt.json'
            receipt.write_text('{}')
            output = root / 'out'
            result = subprocess.run([
                sys.executable, str(distribution.ROOT / 'scripts/complete-packages.py'), 'distribution',
                '--target', 'deb-arm64', '--runtime', str(root), '--output', str(output),
                '--receipt', str(receipt), '--app', str(root / 'sonante'),
            ], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('No matching reviewed redistribution receipt', result.stderr)
            self.assertFalse(output.exists())

    @unittest.skipUnless(native_aarch64_available(), 'Native AArch64 compiler and readelf required')
    def test_deb_arm64_application_validation_uses_native_aarch64_elf(self):
        descriptor, _ = distribution.runtime.descriptor('aarch64', 'linux')
        with tempfile.TemporaryDirectory(prefix='sonante-arm64-app-check-') as directory:
            root = Path(directory)
            app, reviewed = self.build_native_aarch64_application(root, descriptor)
            self.assertIn('libssl.so.3', reviewed['needed'])
            self.assertIn('libcrypto.so.3', reviewed['needed'])
            self.assertTrue(any(item.startswith('OPENSSL_3.') for item in reviewed['version_needs']))
            distribution.validate_application(app, 'aarch64', descriptor, reviewed, legacy)

            wrong_arch = root / 'wrong-architecture'
            data = bytearray(app.read_bytes())
            data[18:20] = (62).to_bytes(2, 'little')
            wrong_arch.write_bytes(data)
            with self.assertRaisesRegex(ValueError, 'Wrong application ELF architecture'):
                distribution.validate_application(wrong_arch, 'aarch64', descriptor, reviewed, legacy)

    @unittest.skipUnless(native_aarch64_available(), 'Native AArch64 compiler and readelf required')
    def test_deb_arm64_requires_reviewed_alsa_profile_before_staging(self):
        descriptor, manifest = distribution.runtime.descriptor('aarch64', 'linux')
        with tempfile.TemporaryDirectory(prefix='sonante-arm64-receipt-gate-') as directory:
            root = Path(directory)
            materials = root / 'materials'
            materials.mkdir()
            app, reviewed = self.build_native_aarch64_application(root, descriptor)
            material_bytes = {'sources.tar.zst': b'fixture corresponding sources',
                              'copyrights.txt': b'fixture license notices'}
            for name, data in material_bytes.items():
                (materials / name).write_bytes(data)
            receipt = {
                'schema': 1,
                'target': 'deb-arm64',
                'version': distribution.VERSION, 'receipt_kind': 'phase-a-build',
                'manifest_sha256': hashlib.sha256(descriptor).hexdigest(),
                'binaries': manifest['binaries'],
                'application_sha256': legacy.digest(app),
                'application_elf': reviewed,
                'materials': {name: hashlib.sha256(data).hexdigest()
                              for name, data in material_bytes.items()},
                'source_archives': ['sources.tar.zst'],
                'notices': ['copyrights.txt'],
                'deb_depends': 'alsa-utils, libc6, libwebkit2gtk-4.1-0, libasound2, '
                               'libssl3t64 (>= 3.2.0)',
                'alsa_card_profile_package': 'alsa-ucm-conf',
            }
            receipt_path = materials / 'receipt.json'
            receipt_path.write_text(json.dumps(receipt))

            distribution_root = root / 'repo'
            config = distribution_root / 'packaging/distribution-0.8.3'
            config.mkdir(parents=True)
            (config / 'redistribution.json').write_text(json.dumps({
                'schema': 1, 'version': distribution.VERSION,
                'approved_receipts': {'deb-arm64': legacy.digest(receipt_path)},
            }))
            output = root / 'output'
            args = type('Args', (), {
                'target': 'deb-arm64',
                'runtime': root / 'unused-runtime',
                'output': output,
                'receipt': receipt_path,
                'app': app,
                'revision': '1',
                'layout_only': False,
                'baseline': None,
            })()
            with patch.object(distribution, 'ROOT', distribution_root):
                with self.assertRaisesRegex(ValueError, 'ARM64 needs a reviewed ALSA card-profile provider'):
                    distribution.assemble(args, legacy)
            self.assertFalse(output.exists())

    def test_deb_arm64_depends_covers_private_curl_openssl_floor(self):
        valid = {
            'deb_depends': 'alsa-ucm-conf, libc6, libwebkit2gtk-4.1-0, libasound2, '
                           'libssl3t64 (>= 3.2.0), libpipewire-0.3-0t64',
            'alsa_card_profile_package': 'alsa-ucm-conf',
        }
        distribution.validate_deb_dependencies('deb-arm64', valid)
        for depends in (
            'alsa-ucm-conf, libc6, libwebkit2gtk-4.1-0, libasound2, libssl3t64 (>= 3.0.0), libpipewire-0.3-0t64',
            'alsa-ucm-conf, libc6, libwebkit2gtk-4.1-0, libasound2, libssl3, libpipewire-0.3-0t64',
        ):
            with self.subTest(depends=depends), self.assertRaisesRegex(
                    ValueError, 'libssl3t64 >= 3.2.0'):
                distribution.validate_deb_dependencies('deb-arm64', {
                    **valid, 'deb_depends': depends,
                })

    def test_deb_arm64_086_requires_the_system_libpipewire_only_for_that_version(self):
        base = ('alsa-ucm-conf, libc6, libwebkit2gtk-4.1-0, libasound2, '
                'libssl3t64 (>= 3.2.0)')
        receipt = {'deb_depends': base, 'alsa_card_profile_package': 'alsa-ucm-conf'}
        # 0.8.2-0.8.5 shipped a private libpipewire and validate exactly as before.
        for version in ('0.8.2', '0.8.3', '0.8.4', '0.8.5'):
            with self.subTest(version=version):
                distribution.validate_deb_dependencies('deb-arm64', receipt, version=version)
                distribution.validate_deb_dependencies(
                    'deb-arm64', {**receipt, 'deb_depends': base + ', libpipewire-0.3-0t64'},
                    version=version)
        for depends in (base, base + ', pipewire', base + ', libpipewire-0.3-0t64-extra'):
            with self.subTest(depends=depends), self.assertRaisesRegex(
                    ValueError, 'ARM64 0.8.6 needs libpipewire-0.3-0t64'):
                distribution.validate_deb_dependencies(
                    'deb-arm64', {**receipt, 'deb_depends': depends}, version='0.8.6')
        for depends in (base + ', libpipewire-0.3-0t64', base + ', libpipewire-0.3-0t64 (>= 1.4)'):
            distribution.validate_deb_dependencies(
                'deb-arm64', {**receipt, 'deb_depends': depends}, version='0.8.6')
        # The other targets and the other ARM64 checks are not relaxed.
        distribution.validate_deb_dependencies(
            'deb-amd64', {'deb_depends': 'libc6, libwebkit2gtk-4.1-0, libasound2, libssl3'},
            version='0.8.6')
        with self.assertRaisesRegex(ValueError, 'libssl3t64 >= 3.2.0'):
            distribution.validate_deb_dependencies(
                'deb-arm64', {**receipt, 'deb_depends': base.replace('(>= 3.2.0)', '(>= 3.0.0)')
                              + ', libpipewire-0.3-0t64'}, version='0.8.6')

    @unittest.skipUnless(native_aarch64_available() and shutil.which('dpkg-deb'),
                         'Native AArch64 compiler, readelf and dpkg-deb required')
    def test_deb_arm64_fixture_assembly_checks_metadata_payload_and_modes(self):
        descriptor, manifest = distribution.runtime.descriptor('aarch64', 'linux')
        with tempfile.TemporaryDirectory(prefix='sonante-arm64-deb-fixture-') as directory:
            root = Path(directory)
            repository = root / 'repository'
            materials = repository / 'materials'
            materials.mkdir(parents=True)
            app, reviewed = self.build_native_aarch64_application(root, descriptor)

            source_files = {
                'sonante-arch/sonante.desktop': b'fixture desktop file',
                'src-tauri/icons/icon.png': b'fixture icon bytes',
                'packaging/debian-copyright': b'fixture copyright',
                'LICENSE': b'fixture license',
                'THIRD_PARTY_NOTICES': b'fixture notices',
                'packaging/distribution-0.8.3/deb-runtime-preinst': (
                    distribution.ROOT / 'packaging/distribution-0.8.3/deb-runtime-preinst'
                ).read_bytes(),
            }
            for name, data in source_files.items():
                path = repository / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
            material_files = {
                'sources.tar.zst': b'fixture source archive',
                'copyrights.txt': b'fixture runtime notices',
            }
            for name, data in material_files.items():
                (materials / name).write_bytes(data)
            receipt = {
                'schema': 1,
                'target': 'deb-arm64',
                'version': distribution.VERSION, 'receipt_kind': 'phase-a-build',
                'manifest_sha256': hashlib.sha256(descriptor).hexdigest(),
                'binaries': manifest['binaries'],
                'application_sha256': legacy.digest(app),
                'application_elf': reviewed,
                'materials': {name: hashlib.sha256(data).hexdigest()
                              for name, data in material_files.items()},
                'source_archives': ['sources.tar.zst'],
                'notices': ['copyrights.txt'],
                'deb_depends': 'alsa-ucm-conf, libc6 (>= 2.39), libwebkit2gtk-4.1-0, '
                               'libasound2t64, libssl3t64 (>= 3.2.0)',
                'alsa_card_profile_package': 'alsa-ucm-conf',
            }
            receipt_path = materials / 'receipt.json'
            receipt_path.write_text(json.dumps(receipt))
            config = repository / 'packaging/distribution-0.8.3'
            (config / 'redistribution.json').write_text(json.dumps({
                'schema': 1, 'version': distribution.VERSION,
                'approved_receipts': {'deb-arm64': legacy.digest(receipt_path)},
            }))

            def stage_native_fixture(architecture, profile, source, destination):
                self.assertEqual((architecture, profile), ('aarch64', 'linux'))
                destination.mkdir(parents=True)
                runtime_root = destination / distribution.runtime.INSTALL_ROOT
                for name in sorted(manifest['binaries']):
                    path = runtime_root / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    elf = bytearray(64)
                    elf[:7] = b'\x7fELF\x02\x01\x01'
                    elf[18:20] = (183).to_bytes(2, 'little')
                    path.write_bytes(elf)
                    path.chmod(0o755)
                resources = {
                    name for group in manifest['resources'].values() for name in group
                }
                for name in sorted(resources):
                    path = runtime_root / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(b'fixture runtime resource')
                    path.chmod(0o644)
                manifest_path = runtime_root / 'manifest.json'
                manifest_path.write_bytes(descriptor)
                manifest_path.chmod(0o644)
                (destination / 'DISTRIBUTION_BLOCKED').write_text('test fixture\n')
                return hashlib.sha256(descriptor).hexdigest()

            output = root / 'candidate-output'
            args = type('Args', (), {
                'target': 'deb-arm64',
                'runtime': root / 'unused-runtime',
                'output': output,
                'receipt': receipt_path,
                'app': app,
                'revision': '1',
                'layout_only': False,
                'baseline': None,
            })()
            real_legacy_run = legacy.run

            def fixture_legacy_run(*command):
                if command[:2] == ('git', '-C') and Path(command[2]) == repository:
                    return '1\n'
                return real_legacy_run(*command)

            with patch.object(distribution, 'ROOT', repository), \
                    patch.object(distribution.runtime, 'stage', side_effect=stage_native_fixture), \
                    patch.object(legacy, 'run', side_effect=fixture_legacy_run):
                result = distribution.assemble(args, legacy)

            package = Path(result['package'])
            self.assertTrue(package.is_file())
            control = root / 'control'
            subprocess.run(['dpkg-deb', '-e', package, control], check=True)
            preinst = control / 'preinst'
            self.assertEqual(preinst.stat().st_mode & 0o777, 0o755)
            self.assertEqual(preinst.read_bytes(), source_files[
                'packaging/distribution-0.8.3/deb-runtime-preinst'])
            self.assertEqual(legacy.run('dpkg-deb', '-f', package, 'Architecture').strip(), 'arm64')
            self.assertEqual(legacy.run('dpkg-deb', '-f', package, 'Version').strip(), '0.8.3-1')
            self.assertIn('libssl3t64 (>= 3.2.0)',
                          legacy.run('dpkg-deb', '-f', package, 'Depends'))
            self.assertIn('libxss1', legacy.run('dpkg-deb', '-f', package, 'Depends'))
            payload, _ = legacy.inspect_package(package, 'ubuntu')
            self.assertEqual(payload['usr/bin/sonante']['sha256'], legacy.digest(app))
            self.assertEqual(payload['usr/share/licenses/sonante/runtimes/copyrights.txt']['sha256'],
                             hashlib.sha256(material_files['copyrights.txt']).hexdigest())
            self.assertEqual(payload['usr/share/doc/sonante/runtime-source-receipt.json']['sha256'],
                             legacy.digest(receipt_path))
            self.assertEqual(legacy.digest(output / 'sources.tar.zst'),
                             hashlib.sha256(material_files['sources.tar.zst']).hexdigest())
