"""Complete-installer boundaries, using tiny archives and an unexecuted ELF fixture."""
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('complete_packages', 'scripts/complete-packages.py')
c = importlib.util.module_from_spec(spec)
spec.loader.exec_module(c)


def archive_bytes(entries):
    output = io.BytesIO()
    with tarfile.open(fileobj=output, mode='w') as archive:
        for name, data, options in entries:
            item = tarfile.TarInfo(name)
            item.mode, item.size = 0o644, len(data)
            for key, value in options.items():
                setattr(item, key, value)
            archive.addfile(item, io.BytesIO(data) if item.isfile() else None)
    output.seek(0)
    return output


class CompletePackagingTests(unittest.TestCase):
    def assert_direct_upgrade_only(self, baseline, target):
        self.assertEqual(baseline['binaries']['mpd-direct'], c.MPD_DIRECT_BASELINE_SHA256)
        self.assertEqual(target['binaries']['mpd-direct'], c.MPD_DIRECT_DOP_SHA256)
        for name in ('mpd-eq', 'camilladsp'):
            self.assertEqual(baseline['binaries'][name], target['binaries'][name])

    def test_final_rpm_keeps_wireplumber_as_a_weak_dependency(self):
        base_requires = {
            'rpmlib(CompressedFileNames) <= 3.0.4-1',
            'mpd',
            'wireplumber',
            'wireplumber >= 0.4',
            'pipewire-utils',
            '(webkit2gtk4.1 >= 2.40)',
            'nettle >= 3.10',
        }
        elf_requires = {'libc.so.6()(64bit)'}
        requires, recommends = c.rpm_dependencies(base_requires, elf_requires)

        self.assertEqual(requires, {
            'pipewire-utils', '(webkit2gtk4.1 >= 2.40)', 'nettle >= 3.10', 'libXss.so.1()(64bit)',
            'libc.so.6()(64bit)',
        })
        self.assertEqual(recommends, {'wireplumber', 'xdg-desktop-portal-gtk'})
        self.assertEqual(c.rpm_dependency_fields(requires, recommends),
                         'Requires: (webkit2gtk4.1 >= 2.40)\n'
                         'Requires: libXss.so.1()(64bit)\n'
                         'Requires: libc.so.6()(64bit)\n'
                         'Requires: nettle >= 3.10\n'
                         'Requires: pipewire-utils\n'
                         'Recommends: wireplumber\n'
                         'Recommends: xdg-desktop-portal-gtk\n')

        # The final-header check consumes rpm -qp --requires/--recommends output.
        c.verify_rpm_optional_wireplumber(requires, recommends)
        with self.assertRaisesRegex(ValueError, 'must not be required'):
            c.verify_rpm_optional_wireplumber(requires | {'wireplumber'}, recommends)
        with self.assertRaisesRegex(ValueError, 'must be recommended'):
            c.verify_rpm_optional_wireplumber(requires, {'xdg-desktop-portal-gtk'})

    def test_system_mpd_is_removed_from_final_installer_metadata(self):
        text = ('Package: sonante\nDepends: mpd (>= 0.22), alsa-utils,\n'
                ' libasound2, mpd:any | fallback-mpd, libssl3\nRecommends: webp-loader\n')
        result = c.remove_control_dependency(text, 'Depends', 'mpd')
        self.assertEqual(result, 'Package: sonante\nDepends: alsa-utils, libasound2, fallback-mpd, libssl3\n'
                         'Recommends: webp-loader\n')
        self.assertIn('mpd', text)

        info = ('pkgname = sonante\narch = x86_64\ndepend = mpd\ndepend = alsa-lib\n'
                'depend = mpdclient\ndepend = glibc>=2.35\ndepend = webkit2gtk-4.1>=2.40\n'
                'depend = pipewire\ndepend = openssl\n')
        arch = c.arch_info(info, '0.7.0', '1', '2.35', 10, 123)
        self.assertNotIn('depend = mpd\n', arch)
        self.assertIn('depend = mpdclient\n', arch)

    def test_public_baseline_and_descriptors_match_the_published_profiles(self):
        inputs = json.loads(Path('packaging/complete-packages.json').read_text())
        self.assertEqual(set(inputs['packages']), {'ubuntu', 'fedora', 'arch'})
        self.assertEqual(inputs['baseline_release'], 'v0.5.5')
        for variant, entry in inputs['packages'].items():
            self.assertEqual(entry['url'], 'https://github.com/tiagoalam/Sonante/releases/download/v0.5.5/' + entry['filename'])
            self.assertEqual(hashlib.sha256(Path(entry['descriptor']).read_bytes()).hexdigest(), entry['descriptor_sha256'])
            self.assertEqual(hashlib.sha256(Path(entry['baseline_descriptor']).read_bytes()).hexdigest(), entry['baseline_descriptor_sha256'])
            self.assertEqual(entry['payload_files'], 174 if variant == 'fedora' else 171)
        ubuntu = inputs['packages']['ubuntu']
        baseline = json.loads(Path(ubuntu['baseline_descriptor']).read_text())
        target = json.loads(Path(ubuntu['descriptor']).read_text())
        self.assert_direct_upgrade_only(baseline, target)
        self.assertEqual(set(baseline['resources']['mpd-direct']) - set(target['resources']['mpd-direct']), {'lib/libnettle.so.8'})
        self.assertEqual(set(baseline['resources']['mpd-eq']) - set(target['resources']['mpd-eq']), {'lib/libnettle.so.8'})
        expected_compatibility = {
            entry['runtime_path']: entry['library_sha256']
            for entry in inputs['compatibility_libraries']
        }
        for variant in ['ubuntu', 'arch']:
            entry = inputs['packages'][variant]
            base = json.loads(Path(entry['baseline_descriptor']).read_text())
            new = json.loads(Path(entry['descriptor']).read_text())
            self.assert_direct_upgrade_only(base, new)
            for runtime in ['mpd-direct', 'mpd-eq']:
                self.assertEqual({name: new['resources'][runtime][name] for name in expected_compatibility},
                                 expected_compatibility)
        fedora = inputs['packages']['fedora']
        fedora_base = json.loads(Path(fedora['baseline_descriptor']).read_text())
        fedora_target = json.loads(Path(fedora['descriptor']).read_text())
        self.assert_direct_upgrade_only(fedora_base, fedora_target)
        self.assertEqual(len(inputs['sources']), 7)
        source_sidecar = next(entry for entry in inputs['sources']
                              if entry['filename'] == c.DOP_SOURCE_SIDECAR['filename'])
        self.assertEqual(source_sidecar, c.DOP_SOURCE_SIDECAR)
        self.assertEqual(inputs['sources_by_variant'], {
            'ubuntu': [c.DOP_SOURCE_SIDECAR['filename'],
                       'libshout3_2.4.5-1build3_amd64.deb',
                       'libssh2-1_1.10.0-3ubuntu0.1_amd64.deb',
                       'libsndio7.0_1.8.1-1.1_amd64.deb',
                       'libtheora0_1.1.1+dfsg.1-15ubuntu4_amd64.deb'],
            'fedora': [c.DOP_SOURCE_SIDECAR['filename'],
                       'fedora-compat-source-materials-20261020.3.tar.zst'],
            'arch': [c.DOP_SOURCE_SIDECAR['filename'],
                     'libshout3_2.4.5-1build3_amd64.deb',
                     'libssh2-1_1.10.0-3ubuntu0.1_amd64.deb',
                     'libsndio7.0_1.8.1-1.1_amd64.deb',
                     'libtheora0_1.1.1+dfsg.1-15ubuntu4_amd64.deb'],
        })
        self.assertEqual({name: inputs['packages'][name]['runtime_payload_manifest']
                          for name in c.VARIANTS}, {
            'ubuntu': 'packaging/qualified-0.5.4/ubuntu.payload.json',
            'arch': 'packaging/qualified-0.5.4/arch.payload.json',
            'fedora': 'packaging/qualified-0.5.4/fedora.payload.json',
        })
        for variant,entry in inputs['packages'].items():
            payload_path=Path(entry['runtime_payload_manifest'])
            payload=json.loads(payload_path.read_text())
            self.assertEqual(hashlib.sha256(payload_path.read_bytes()).hexdigest(),
                             entry['runtime_payload_manifest_sha256'])
            target=json.loads(Path(entry['descriptor']).read_text())
            runtime_files=c.descriptor_files(Path(entry['descriptor']).read_bytes())
            for name,sha in runtime_files.items():
                item=payload[c.RUNTIME+name]
                self.assertEqual(item['sha256'],sha)
                self.assertEqual(item['mode'],0o755 if name in target['binaries'] else 0o644)
            self.assertEqual(len(payload),{'ubuntu':178,'arch':179,'fedora':174}[variant])
            self.assertEqual(payload['usr/lib/sonante/runtimes/v1/mpd-direct']['sha256'],
                             c.MPD_DIRECT_DOP_SHA256)

    def test_dop_source_sidecar_is_supplied_from_the_verified_runtime_bundle(self):
        with tempfile.TemporaryDirectory(prefix='sonante-runtime-sidecar-') as tmp:
            root = Path(tmp)
            bundles, inputs = root / 'bundles', root / 'inputs'
            bundles.mkdir(); inputs.mkdir()
            payload = b'prepared source sidecar fixture'
            pin = {'filename': 'runtime-source-materials-consumer-clock-dop-tail.tar.zst',
                   'sha256': hashlib.sha256(payload).hexdigest(), 'bytes': len(payload),
                   'delivery': 'private-runtime-bundle'}
            sidecar = bundles / pin['filename']
            sidecar.write_bytes(payload)
            with patch.object(c, 'DOP_SOURCE_SIDECAR', pin):
                self.assertTrue(c.approved_input(pin))
                c.fetch_input(pin, inputs, bundles)
                self.assertEqual((inputs / pin['filename']).read_bytes(), payload)
                self.assertEqual(c.source_material_records([pin]), [pin])
                invalid = {**pin, 'sha256': '0' * 64}
                with self.assertRaisesRegex(ValueError, 'Unapproved runtime input'):
                    c.fetch_input(invalid, root / 'other-inputs', bundles)

    def test_final_runtime_inventory_uses_the_sidecar_pinned_by_the_candidate_bundle(self):
        with tempfile.TemporaryDirectory(prefix='sonante-runtime-inventory-') as tmp:
            root = Path(tmp)
            package_stage = root / 'package-stage'
            candidate_stage = root / 'candidate-stage'
            package_inventory = package_stage / 'usr/share/doc/sonante/runtime-inventory.json'
            candidate_inventory = candidate_stage / 'usr/share/doc/sonante/runtime-inventory.json'
            package_inventory.parent.mkdir(parents=True)
            candidate_inventory.parent.mkdir(parents=True)
            package_inventory.write_text(json.dumps({
                'system_libraries': [], 'arch_packages': [],
                'source_sidecar': {'filename': 'old.tar.zst', 'sha256': '1' * 64, 'bytes': 1},
            }))
            candidate_sidecar = {'filename': c.DOP_SOURCE_SIDECAR['filename'],
                                 'sha256': c.DOP_SOURCE_SIDECAR['sha256'],
                                 'bytes': c.DOP_SOURCE_SIDECAR['bytes']}
            candidate_inventory.write_text(json.dumps({'source_sidecar': candidate_sidecar}))
            descriptor = json.dumps({'binaries': {'mpd-direct': c.MPD_DIRECT_DOP_SHA256,
                                                   'mpd-eq': '2' * 64,
                                                   'camilladsp': '3' * 64}}).encode()
            files = {}
            c.update_runtime_inventory(package_stage, files, 'fedora', [], descriptor,
                                       candidate_stage)
            result = json.loads(package_inventory.read_text())
            self.assertEqual(result['source_sidecar'], candidate_sidecar)
            self.assertEqual(result['runtime_sha256']['mpd-direct'], c.MPD_DIRECT_DOP_SHA256)
            self.assertEqual(files['usr/share/doc/sonante/runtime-inventory.json']['sha256'],
                             hashlib.sha256(package_inventory.read_bytes()).hexdigest())

    def test_runtime_payload_manifest_checks_exact_files_and_byte_pins(self):
        with tempfile.TemporaryDirectory(prefix='sonante-runtime-payload-') as tmp:
            stage=Path(tmp)
            runtime=stage/c.RUNTIME
            runtime.mkdir(parents=True)
            binary=b'fixture direct runtime'
            descriptor=json.dumps({'schema':2,'install_root':'/'+c.RUNTIME.rstrip('/'),
                'binaries':{'mpd-direct':hashlib.sha256(binary).hexdigest()},'resources':{}}).encode()
            (runtime/'manifest.json').write_bytes(descriptor)
            (runtime/'mpd-direct').write_bytes(binary)
            license_path=stage/'usr/share/licenses/sonante/runtimes/mpd-direct/COPYING'
            license_path.parent.mkdir(parents=True);license_path.write_bytes(b'fixture license')
            docs=stage/'usr/share/doc/sonante';docs.mkdir(parents=True)
            for name,data in [('PRIVATE_RUNTIME_SOURCES.txt',b'sources'),('runtime-inventory.json',b'inventory')]:
                (docs/name).write_bytes(data)
            paths=[c.RUNTIME+'manifest.json',c.RUNTIME+'mpd-direct',
                   'usr/share/licenses/sonante/runtimes/mpd-direct/COPYING',
                   'usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt',
                   'usr/share/doc/sonante/runtime-inventory.json']
            payload={name:{'sha256':c.digest(stage/name),'bytes':(stage/name).stat().st_size,
                           'mode':(stage/name).stat().st_mode&0o7777} for name in paths}
            c.verify_runtime_payload_manifest(stage,descriptor,payload)
            payload['usr/share/doc/sonante/runtime-inventory.json']['mode']=0o600
            with self.assertRaisesRegex(ValueError,'Runtime payload manifest hash/size/mode mismatch'):
                c.verify_runtime_payload_manifest(stage,descriptor,payload)
            payload['usr/share/doc/sonante/runtime-inventory.json']['mode']=0o644
            payload['usr/share/doc/sonante/runtime-inventory.json']['bytes']+=1
            with self.assertRaisesRegex(ValueError,'Runtime payload manifest hash/size/mode mismatch'):
                c.verify_runtime_payload_manifest(stage,descriptor,payload)
            payload['usr/share/doc/sonante/runtime-inventory.json']['bytes']-=1
            payload['usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt']['sha256']='0'*64
            with self.assertRaisesRegex(ValueError,'Runtime payload manifest hash/size/mode mismatch'):
                c.verify_runtime_payload_manifest(stage,descriptor,payload)
            payload['usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt']['sha256']=c.digest(
                stage/'usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt')
            notice=stage/'usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt'
            notice_bytes=notice.read_bytes(); notice.write_bytes(b'altered source notice')
            with self.assertRaisesRegex(ValueError,'hash/size/mode mismatch'):
                c.verify_runtime_payload_manifest(stage,descriptor,payload)
            notice.write_bytes(notice_bytes)
            binary=stage/c.RUNTIME/'mpd-direct'
            binary_bytes=binary.read_bytes(); binary.write_bytes(b'altered runtime')
            with self.assertRaisesRegex(ValueError,'hash/size/mode mismatch'):
                c.verify_runtime_payload_manifest(stage,descriptor,payload)
            binary.write_bytes(binary_bytes)

    def test_runtime_payload_manifest_accepts_only_regenerated_final_docs(self):
        with tempfile.TemporaryDirectory(prefix='sonante-runtime-final-payload-') as tmp:
            root=Path(tmp); descriptor=json.dumps({'schema':2,'install_root':'/'+c.RUNTIME.rstrip('/'),
                'binaries':{'mpd-direct':hashlib.sha256(b'approved runtime').hexdigest()},'resources':{}}).encode()
            baseline_inventory=json.dumps({'system_libraries':[],'arch_packages':[],
                'source_sidecar':{'filename':'sources.tar.zst','sha256':'a'*64,'bytes':12}}).encode()
            final_notice=b'approved runtime source notice\n'
            stages={}
            for name in ('actual','expected'):
                stage=root/name; stages[name]=stage
                runtime=stage/c.RUNTIME; runtime.mkdir(parents=True)
                (runtime/'manifest.json').write_bytes(descriptor)
                (runtime/'mpd-direct').write_bytes(b'approved runtime')
                (runtime/'mpd-direct').chmod(0o755)
                license_path=stage/'usr/share/licenses/sonante/runtimes/mpd-direct/COPYING'
                license_path.parent.mkdir(parents=True); license_path.write_bytes(b'approved license')
                docs=stage/'usr/share/doc/sonante'; docs.mkdir(parents=True)
                (docs/'PRIVATE_RUNTIME_SOURCES.txt').write_bytes(b'old package notice\n')
                (docs/'runtime-inventory.json').write_bytes(baseline_inventory)
            c.update_runtime_inventory(stages['expected'],{},'ubuntu',[],descriptor)
            expected_inventory=(stages['expected']/'usr/share/doc/sonante/runtime-inventory.json').read_bytes()
            stage=stages['actual']; payload={}
            for rel,data,mode in [
                (c.RUNTIME+'manifest.json',descriptor,0o644),
                (c.RUNTIME+'mpd-direct',b'approved runtime',0o755),
                ('usr/share/licenses/sonante/runtimes/mpd-direct/COPYING',b'approved license',0o644),
                ('usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt',final_notice,0o644),
                ('usr/share/doc/sonante/runtime-inventory.json',expected_inventory,0o644),
            ]:
                payload[rel]={'sha256':hashlib.sha256(data).hexdigest(),'bytes':len(data),'mode':mode}
            with self.assertRaisesRegex(ValueError,'Runtime payload manifest hash/size/mode mismatch'):
                c.verify_runtime_payload_manifest(stage,descriptor,payload)
            c.update_runtime_inventory(stage,{},'ubuntu',[],descriptor)
            notice=stage/'usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt'
            notice.write_bytes(final_notice); notice.chmod(0o644)
            c.verify_runtime_payload_manifest(stage,descriptor,payload)
            notice.write_bytes(b'altered final notice')
            with self.assertRaisesRegex(ValueError,'Runtime payload manifest hash/size/mode mismatch'):
                c.verify_runtime_payload_manifest(stage,descriptor,payload)
            notice.write_bytes(final_notice)
            inventory=stage/'usr/share/doc/sonante/runtime-inventory.json'
            inventory.write_bytes(inventory.read_bytes()+b'altered')
            with self.assertRaisesRegex(ValueError,'Runtime payload manifest hash/size/mode mismatch'):
                c.verify_runtime_payload_manifest(stage,descriptor,payload)

    def test_variant_selection_defaults_to_all_and_rejects_duplicates_or_unknowns(self):
        self.assertEqual(c.selected_variants(None), ['ubuntu', 'fedora', 'arch'])
        self.assertEqual(c.selected_variants(['arch', 'ubuntu']), ['ubuntu', 'arch'])
        for request in (['ubuntu', 'ubuntu'], ['unknown']):
            with self.subTest(request=request), self.assertRaises(ValueError):
                c.selected_variants(request)

    def test_runtime_profile_allows_only_the_homologated_direct_upgrade(self):
        baseline = json.dumps({
            'schema': 2, 'install_root': '/' + c.RUNTIME.rstrip('/'),
            'binaries': {'mpd-direct': c.MPD_DIRECT_BASELINE_SHA256,
                         'mpd-eq': '1' * 64, 'camilladsp': '2' * 64},
            'resources': {},
        }).encode()
        target_value = json.loads(baseline)
        target_value['binaries']['mpd-direct'] = c.MPD_DIRECT_DOP_SHA256
        target = json.dumps(target_value).encode()
        with tempfile.TemporaryDirectory(prefix='sonante-runtime-upgrade-') as tmp:
            root = Path(tmp)
            runtime = root / c.RUNTIME
            runtime.mkdir(parents=True)
            (runtime / 'manifest.json').write_bytes(baseline)
            (runtime / 'mpd-direct').write_bytes(b'old direct')
            files = {c.RUNTIME + 'manifest.json': {'sha256': hashlib.sha256(baseline).hexdigest(),
                     'bytes': len(baseline), 'mode': 0o644},
                     c.RUNTIME + 'mpd-direct': {'sha256': hashlib.sha256(b'old direct').hexdigest(),
                     'bytes': len(b'old direct'), 'mode': 0o755}}
            candidate = root / 'candidate-mpd-direct'
            candidate.write_bytes(b'homologated direct')
            rows = [{'filename': 'runtime-source-materials.tar.zst', 'sha256': '3' * 64,
                     'bytes': 123}]
            with patch.object(c, 'verify_runtime'), \
                    patch.object(c, 'verify_runtime_candidate_bundle', return_value=candidate) as verify:
                c.reconcile_runtime_profile(root, files, 'fedora', baseline, target,
                                            runtime_candidate=root / 'fedora', source_rows=rows)
            verify.assert_called_once_with(root / 'fedora', target, rows)
            self.assertEqual((runtime / 'mpd-direct').read_bytes(), b'homologated direct')
            self.assertEqual(files[c.RUNTIME + 'mpd-direct']['sha256'], hashlib.sha256(b'homologated direct').hexdigest())

            unrelated = json.loads(target)
            unrelated['binaries']['mpd-direct'] = '4' * 64
            with patch.object(c, 'verify_runtime'), \
                    patch.object(c, 'verify_runtime_candidate_bundle') as verify:
                with self.assertRaisesRegex(ValueError, 'Unapproved MPD Direct identity transition'):
                    c.reconcile_runtime_profile(root, files, 'fedora', baseline,
                                                json.dumps(unrelated).encode(),
                                                runtime_candidate=root / 'fedora', source_rows=rows)
            verify.assert_not_called()

    def test_platform_inputs_are_independent_and_keep_only_required_source_materials(self):
        runtime = {'filename': 'runtime.tar.zst'}
        fedora = {'filename': 'fedora.tar.zst'}
        inputs = {'schema': 1, 'packages': {name: {'filename': name} for name in c.VARIANTS},
                  'sources': [runtime, fedora],
                  'sources_by_variant': {'ubuntu': ['runtime.tar.zst'],
                                         'fedora': ['runtime.tar.zst', 'fedora.tar.zst'],
                                         'arch': ['runtime.tar.zst']}}
        packages, sources = c.inputs_for_variants(inputs, ['ubuntu'])
        self.assertEqual(set(packages), {'ubuntu'})
        self.assertEqual(sources, [runtime])
        packages, sources = c.inputs_for_variants(inputs, ['arch'])
        self.assertEqual(set(packages), {'arch'})
        self.assertEqual(sources, [runtime])
        packages, sources = c.inputs_for_variants(inputs, ['fedora'])
        self.assertEqual(set(packages), {'fedora'})
        self.assertEqual(sources, [runtime, fedora])
        invalid = {**inputs, 'sources_by_variant': {**inputs['sources_by_variant'], 'arch': ['missing.tar.zst']}}
        with self.assertRaisesRegex(ValueError, 'unknown source material'):
            c.inputs_for_variants(invalid, ['arch'])

    def test_existing_candidate_source_requires_exact_unchanged_installer_assets(self):
        with tempfile.TemporaryDirectory(prefix='sn-complete-candidate-source-') as directory:
            root = Path(directory)
            subprocess.run(['git', 'init', '-q', str(root)], check=True)
            subprocess.run(['git', '-C', str(root), 'config', 'user.name', 'Sonante test'], check=True)
            subprocess.run(['git', '-C', str(root), 'config', 'user.email', 'test@example.invalid'], check=True)
            paths = ['package.json', 'src-tauri/Cargo.toml', 'src-tauri/tauri.conf.json',
                     'sonante-arch/PKGBUILD', 'packaging/private-runtimes.json',
                     'packaging/qualified-0.5.4/ubuntu-arch.runtime.json',
                     'packaging/qualified-0.5.4/fedora.runtime.json', 'LICENSE', 'AUTHORS',
                     'THIRD_PARTY_NOTICES', 'sonante-arch/sonante.desktop',
                     'src-tauri/icons/32x32.png', 'src-tauri/icons/128x128.png',
                     'src-tauri/icons/128x128@2x.png', 'src-tauri/icons/icon.png']
            for name in paths:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text('{"version":"0.7.2"}\n' if name == 'package.json' else 'fixture\n')
            subprocess.run(['git', '-C', str(root), 'add', '.'], check=True)
            subprocess.run(['git', '-C', str(root), 'commit', '-qm', 'candidate source'], check=True)
            candidate = subprocess.check_output(['git', '-C', str(root), 'rev-parse', 'HEAD'], text=True).strip()
            (root / 'packaging-tool.txt').write_text('new assembly tool\n')
            subprocess.run(['git', '-C', str(root), 'add', 'packaging-tool.txt'], check=True)
            subprocess.run(['git', '-C', str(root), 'commit', '-qm', 'packaging tools'], check=True)
            with patch.object(c, 'ROOT', root):
                selected = c.source_identity(candidate)
                self.assertEqual(selected['commit'], candidate)
                self.assertNotEqual(selected['assembler_commit'], candidate)
                (root / 'src-tauri/icons/icon.png').write_text('changed icon\n')
                subprocess.run(['git', '-C', str(root), 'commit', '-qam', 'changed package asset'], check=True)
                with self.assertRaisesRegex(ValueError, 'assets changed'):
                    c.source_identity(candidate)

    def test_payload_hashes_and_modes_are_measured_from_the_archive(self):
        files, meta = c.read_payload(archive_bytes([('usr/bin/sonante', b'application', {'mode': 0o755})]))
        self.assertEqual(files, {'usr/bin/sonante': {'sha256': hashlib.sha256(b'application').hexdigest(), 'bytes': 11, 'mode': 0o755}})
        self.assertEqual(meta, {})

    def test_paths_duplicates_ownership_links_and_installer_scripts_are_rejected(self):
        cases = [('/usr/bin/sonante', {}), ('../usr/bin/sonante', {}), ('usr/../config.json', {}),
                 ('usr\\bin\\sonante', {}), ('usr/bin/sonante\n', {}), ('etc/mpd.conf', {}),
                 ('.INSTALL', {}), ('usr/bin/sonante', {'uid': 1000}), ('usr/bin/sonante', {'mode': 0o666}),
                 ('usr/bin/sonante', {'mode': 0o4755}), ('usr/link', {'type': tarfile.SYMTYPE, 'linkname': '/etc/passwd'}),
                 ('usr/link', {'type': tarfile.LNKTYPE, 'linkname': 'usr/bin/sonante'}),
                 ('usr/fifo', {'type': tarfile.FIFOTYPE})]
        for name, options in cases:
            with self.subTest(name=name, options=options), self.assertRaises(ValueError):
                c.read_payload(archive_bytes([(name, b'x', options)]), arch=True)
        with self.assertRaisesRegex(ValueError, 'Duplicate'):
            c.read_payload(archive_bytes([('usr/a', b'a', {}), ('usr/a', b'a', {})]))

    def test_truncated_and_oversized_payloads_are_rejected(self):
        with self.assertRaises(tarfile.TarError):
            c.read_payload(io.BytesIO(b'truncated'))
        with patch.object(c, 'MAX_FILE', 2), self.assertRaisesRegex(ValueError, 'oversized'):
            c.read_payload(archive_bytes([('usr/a', b'123', {})]))
        with patch.object(c, 'MAX_PAYLOAD', 2), self.assertRaisesRegex(ValueError, 'bound'):
            c.read_payload(archive_bytes([('usr/a', b'12', {}), ('usr/b', b'3', {})]))

    def test_tampered_cached_downloads_and_unsafe_names_do_not_access_network(self):
        with tempfile.TemporaryDirectory(prefix='sn-complete-input-') as directory:
            root = Path(directory)
            (root / 'input').write_bytes(b'wrong')
            entry = {'filename': 'input', 'bytes': 5, 'sha256': '0' * 64, 'url': 'https://invalid.example/input'}
            with patch.object(c.urllib.request, 'urlopen') as request:
                with self.assertRaisesRegex(ValueError, 'origin or pin'):
                    c.fetch_input(entry, root)
                with self.assertRaises(ValueError):
                    c.fetch_input({**entry, 'filename': '../input'}, root)
                with self.assertRaisesRegex(ValueError, 'origin'):
                    c.fetch_input({**entry, 'filename': 'other'}, root)
                request.assert_not_called()

    def test_compatibility_sources_are_exactly_pinned_and_scoped_to_ubuntu_arch(self):
        inputs = json.loads(Path('packaging/complete-packages.json').read_text())
        self.assertEqual({entry['filename'] for entry in c.compatibility_specs(inputs, 'ubuntu')},
                         set(c.COMPATIBILITY_INPUT_PINS))
        self.assertEqual({entry['filename'] for entry in c.compatibility_specs(inputs, 'arch')},
                         set(c.COMPATIBILITY_INPUT_PINS))
        self.assertEqual(c.compatibility_specs(inputs, 'fedora'), [])
        changed = json.loads(json.dumps(inputs))
        changed['compatibility_libraries'][0]['sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'pinned Ubuntu package'):
            c.compatibility_specs(changed, 'arch')

    @unittest.skipUnless(all(shutil.which(tool) for tool in ['dpkg-deb', 'readelf', 'cc']),
                         'Compatibility package/ELF tools required')
    def test_compatibility_deb_extraction_checks_package_identity_soname_and_copyright(self):
        with tempfile.TemporaryDirectory(prefix='sonante-compat-deb-') as directory:
            root = Path(directory)
            stage = root / 'stage'
            library = stage / 'usr/lib/x86_64-linux-gnu/libfixture.so.1.0'
            copyright_file = stage / 'usr/share/doc/libfixture1/copyright'
            library.parent.mkdir(parents=True)
            copyright_file.parent.mkdir(parents=True)
            source = root / 'fixture.c'
            source.write_text('int fixture(void) { return 7; }\n')
            subprocess.run(['cc', '-fPIC', '-shared', str(source), '-Wl,-soname,libfixture.so.1',
                            '-o', str(library)], check=True, capture_output=True)
            copyright_file.write_text('fixture copyright and license terms\n')
            control = stage / 'DEBIAN'
            control.mkdir()
            (control / 'control').write_text(
                'Package: libfixture1\nVersion: 1.0-1\nArchitecture: amd64\n'
                'Maintainer: Fixture <fixture@example.invalid>\nSource: fixture-source\n'
                'Description: synthetic compatibility test\n')
            package = root / 'libfixture1.deb'
            subprocess.run(['dpkg-deb', '--build', '--root-owner-group', str(stage), str(package)],
                           check=True, capture_output=True)
            entry = {
                'filename': package.name, 'bytes': package.stat().st_size, 'sha256': c.digest(package),
                'package': 'libfixture1', 'version': '1.0-1', 'source_package': 'fixture-source',
                'source_version': '1.0-1', 'archive_library': 'usr/lib/x86_64-linux-gnu/libfixture.so.1.0',
                'license_source': 'usr/share/doc/libfixture1/copyright',
                'library_sha256': c.digest(library), 'license_sha256': c.digest(copyright_file),
                'soname': 'libfixture.so.1',
            }
            members = c.compatibility_package_members(package, entry)
            self.assertEqual(members[entry['archive_library']], library.read_bytes())
            self.assertEqual(members[entry['license_source']], copyright_file.read_bytes())
            installed = root / 'libfixture.so.1'
            installed.write_bytes(members[entry['archive_library']])
            self.assertEqual(c.verify_compatibility_elf(installed, entry), None)
            changed = {**entry, 'package': 'other-package'}
            with self.assertRaisesRegex(ValueError, 'identity mismatch'):
                c.compatibility_package_members(package, changed)

    def test_candidate_checksums_reject_changed_data_and_path_escape(self):
        with tempfile.TemporaryDirectory(prefix='sn-complete-sha-') as directory:
            root = Path(directory)
            (root / 'sonante').write_bytes(b'candidate')
            sums = root / 'checksums'
            sums.write_text(c.digest(root / 'sonante') + '  sonante\n')
            self.assertEqual(c.verify_checksums(root, 'checksums'), {'sonante'})
            (root / 'sonante').write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
                c.verify_checksums(root, 'checksums')
            sums.write_text('0' * 64 + '  ../sonante\n')
            with self.assertRaises(ValueError):
                c.verify_checksums(root, 'checksums')

    def test_arch_declares_the_native_application_floor_and_keeps_runtime_dependencies(self):
        original = ('pkgname = sonante\narch = x86_64\npkgver = 0.5.5-10\ndepend = glibc>=2.35\n'
                    'depend = pipewire\ndepend = webkit2gtk-4.1>=2.40\ndepend = openssl\n'
                    'depend = libshout\ndepend = libssh2\ndepend = sndio\noptdepend = wireplumber: Shared volume\n')
        result = c.arch_info(original, '0.5.6', '1', '2.43', 123, 10)
        self.assertIn('pkgver = 0.5.6-1\n', result)
        self.assertIn('depend = glibc>=2.43\n', result)
        self.assertNotIn('glibc>=2.35', result)
        self.assertIn('optdepend = wireplumber: Shared volume\n', result)
        self.assertIn('depend = libcrypto.so=3-64\n', result)
        self.assertIn('depend = libssl.so=3-64\n', result)
        self.assertNotIn('depend = openssl\n', result)
        self.assertNotIn('depend = openssl>=4.0.0\n', result)
        self.assertNotIn('depend = libshout\n', result)
        self.assertNotIn('depend = libssh2\n', result)
        self.assertNotIn('depend = sndio\n', result)
        self.assertIn('depend = libbsd\n', result)
        for missing in ['depend = pipewire\n', 'depend = webkit2gtk-4.1>=2.40\n', 'depend = openssl\n']:
            with self.subTest(missing=missing), self.assertRaises(ValueError):
                c.arch_info(original.replace(missing, ''), '0.5.6', '1', '2.43', 123, 10)

    def test_arch_replaces_gcc_libs_with_the_split_runtime_packages(self):
        # The .PKGINFO of the published sonante-0.9.5-1-x86_64.pkg.tar.zst, unchanged.
        published = Path('tests/fixtures/arch-sonante-0.9.5-1.PKGINFO').read_text()
        depends = lambda text: [line for line in text.splitlines() if line.startswith('depend = ')]
        before = depends(published)
        self.assertIn('depend = gcc-libs>=12', before)
        after = depends(c.arch_info(published, '0.9.5', '1', '2.43', 1, 1))
        self.assertEqual(after, [line for line in before if line != 'depend = gcc-libs>=12'])
        # NEEDED names of every ELF file in that package that gcc-libs used to provide.
        for library, package in {'libgcc_s.so.1': 'libgcc', 'libstdc++.so.6': 'libstdc++',
                                 'libgomp.so.1': 'libgomp'}.items():
            with self.subTest(library=library):
                self.assertIn('depend = ' + package, after)
        # A base without the split names gains each of them once; an unversioned gcc-libs goes too.
        bare = ''.join(line + '\n' for line in published.splitlines()
                       if line not in ('depend = libgcc', 'depend = libstdc++', 'depend = libgomp'))
        rebuilt = depends(c.arch_info(bare.replace('gcc-libs>=12', 'gcc-libs'), '0.9.5', '1', '2.43', 1, 1))
        self.assertEqual(sorted(rebuilt), sorted(after))
        self.assertEqual(len(rebuilt), len(set(rebuilt)))

    def test_application_needed_gate_rejects_unreviewed_openssl4_sonames(self):
        baseline = {'libc.so.6', 'libssl.so.3', 'libcrypto.so.3', 'libwayland-client.so.0'}
        candidate = {'libc.so.6', 'libssl.so.4', 'libcrypto.so.4', 'libwayland-client.so.0'}

        # No change remains valid for every target. OpenSSL 4 is not approved
        # for any candidate; the Arch pipeline must stay on the SONAME-3 pair.
        for variant in ('ubuntu', 'fedora', 'arch'):
            c.verify_application_needed(variant, baseline, baseline)
        for variant in ('ubuntu', 'fedora', 'arch'):
            with self.subTest(variant=variant), self.assertRaisesRegex(ValueError, 'Unreviewed application ELF dependencies'):
                c.verify_application_needed(variant, candidate, baseline)
        with self.assertRaisesRegex(ValueError, 'Unreviewed application ELF dependencies for arch'):
            c.verify_application_needed('arch', baseline | {'libssl.so.4'}, baseline)
        for extra in ({'libunexpected.so.1'}, {'libcrypto.so.4', 'libunexpected.so.1'}):
            with self.subTest(extra=extra), self.assertRaisesRegex(ValueError, 'candidate=.*baseline=.*new='):
                c.verify_application_needed('arch', baseline | extra, baseline)

    def test_arch_recipe_declares_openssl3_sonames_and_pinned_abi_build(self):
        recipe = Path('sonante-arch/PKGBUILD').read_text()
        self.assertIn("'libcrypto.so=3-64'", recipe)
        self.assertIn("'libssl.so=3-64'", recipe)
        self.assertIn("makedepends=('git' 'npm' 'libcrypto.so=3-64' 'libssl.so=3-64' 'rust')", recipe)
        self.assertIn('OPENSSL_VERSION_MAJOR', recipe)
        self.assertIn("lib_dir=\"${root}/usr/lib/openssl-3\"", recipe)
        self.assertIn("include_dir=\"${root}/usr/include/openssl-3\"", recipe)
        self.assertIn("lib_dir=\"${root}/usr/lib\"", recipe)
        self.assertIn("include_dir=\"${root}/usr/include\"", recipe)
        self.assertIn("OPENSSL_LIB_DIR=\"$lib_dir\"", recipe)
        self.assertIn("OPENSSL_INCLUDE_DIR=\"$include_dir\"", recipe)
        self.assertIn("options=('!debug' '!lto')", recipe)
        self.assertNotIn('openssl>=4.0.0', recipe)
        self.assertIn("'libbsd'", recipe)
        self.assertIn('tauri -- build --features arch-runtime-profile --no-bundle', recipe)
        build = Path('scripts/prepare-arch-abi-build.sh').read_text()
        self.assertIn("snapshot='2026/07/24'", build)
        self.assertIn('--ignore=archlinux-keyring', build)
        self.assertIn('SigLevel = Required DatabaseOptional', build)
        self.assertIn('curl git nodejs npm rust', build)
        self.assertIn('--retry 4 --retry-connrefused --retry-delay 5', build)
        self.assertIn('--connect-timeout 45 --max-time 900', build)
        self.assertIn('--retry-max-time 1200', build)
        self.assertNotIn('DisableDownloadTimeout', build)
        self.assertIn('[[ -z "$foreign" ]]', build)
        self.assertIn("'no foreign packages found'", build)
        self.assertIn('Could not verify packages outside the pinned Arch snapshot', build)
        self.assertIn("[[ \"$libc\" == 'glibc 2.43' ]]", build)
        self.assertIn('OpenSSL\\ 3\\.6\\.', build)

    def test_arch_openssl3_gate_requires_complete_soname_and_symbol_pair(self):
        needed = {'libssl.so.3', 'libcrypto.so.3', 'libc.so.6'}
        c.verify_openssl3(needed, 'Version needs: Name: OPENSSL_3.0.0')
        for invalid_needed, versions in [
            ({'libssl.so.4', 'libcrypto.so.4'}, 'Name: OPENSSL_4.0.0'),
            ({'libssl.so.3'}, 'Name: OPENSSL_3.0.0'),
            (needed, 'Name: OPENSSL_3.6.0'),
            (needed, 'Name: OPENSSL_4.0.0'),
            (needed, 'no versioned OpenSSL requirement'),
        ]:
            with self.subTest(needed=invalid_needed, versions=versions), self.assertRaises(ValueError):
                c.verify_openssl3(invalid_needed, versions)

    def test_elf_baseline_rejects_unknown_abi_and_does_not_apply_ubuntu_floor_to_arch_app(self):
        for symbol, arch, accepted in [('GLIBC_2.35', False, True), ('GLIBC_2.43', False, False),
                                       ('GLIBC_2.43', True, True), ('GLIBC_ABI_DT_RELR', False, False),
                                       ('GLIBC_ABI_DT_RELR', True, True), ('GLIBC_PRIVATE', True, False),
                                       ('GLIBC_2.44', True, False), ('GLIBC_UNKNOWN', True, False),
                                       ('GLIBCXX_3.4.31', True, False)]:
            def output(*args):
                return {'-h': 'ELF64 X86-64', '-d': '(NEEDED) [libc.so.6]', '--version-info': symbol}[args[1]]
            with self.subTest(symbol=symbol, arch=arch), patch.object(c, 'run', side_effect=output):
                if accepted:
                    c.elf_info(Path('unexecuted'), arch)
                else:
                    with self.assertRaises(ValueError):
                        c.elf_info(Path('unexecuted'), arch)

    def test_rpm_header_must_match_encoded_payload_digests_and_modes(self):
        expected = {'usr/bin/sonante': {'sha256': 'a' * 64, 'bytes': 10, 'mode': 0o755}}
        row = '/usr/bin/sonante\t10\t33261\troot\troot\t' + 'a' * 64 + '\n'
        with patch.object(c, 'run', return_value=row):
            c.verify_rpm_header(Path('uninstalled.rpm'), expected)
        for changed in [row.replace('root', 'other', 1), row.replace('10\t', '11\t'), row.replace('a' * 64, 'b' * 64), row + row]:
            with self.subTest(row=changed), patch.object(c, 'run', return_value=changed), self.assertRaises(ValueError):
                c.verify_rpm_header(Path('uninstalled.rpm'), expected)

    def test_source_archives_keep_the_tracked_source_and_only_overlay_the_fedora_descriptor(self):
        identity = {'version': '0.5.6', 'commit': 'a' * 40, 'epoch': 1}
        entries = [('package.json', b'{"version":"0.5.6"}', {}), ('packaging/private-runtimes.json', b'standard', {})]
        with tempfile.TemporaryDirectory(prefix='sn-complete-source-') as directory:
            root = Path(directory)
            for overlay in [None, b'fedora']:
                with patch.object(c, 'archive_stream', return_value=archive_bytes(entries)):
                    name = c.source_archive(root, identity, '1', overlay)
                with tarfile.open(root / name) as archive:
                    values = {m.name.split('/', 1)[1]: archive.extractfile(m).read() for m in archive}
                self.assertEqual(values['package.json'], entries[0][1])
                self.assertEqual(values['packaging/private-runtimes.json'], overlay or b'standard')
            with patch.object(c, 'archive_stream', return_value=archive_bytes([('AGENTS.override.md', b'private', {})])):
                with self.assertRaisesRegex(ValueError, 'Private source'):
                    c.source_archive(root, identity, '2')

    def test_source_material_manifest_keeps_pinned_provenance_without_copying_archives(self):
        with tempfile.TemporaryDirectory(prefix='sn-source-manifest-') as directory:
            root = Path(directory)
            output, inputs = root / 'output', root / 'inputs'
            output.mkdir()
            inputs.mkdir()
            content = b'synthetic corresponding source material'
            name = 'runtime-source-fixture.tar.zst'
            (inputs / name).write_bytes(content)
            entry = {'filename': name,
                     'url': 'https://github.com/tiagoalam/Sonante/releases/download/v0.5.5/' + name,
                     'sha256': hashlib.sha256(content).hexdigest(), 'bytes': len(content)}
            manifest_name = c.write_source_materials_manifest(output, [entry], inputs)
            manifest = json.loads((output / manifest_name).read_text())
            self.assertEqual(manifest['sources'], [{key: entry[key] for key in ['filename', 'url', 'sha256', 'bytes']}])
            self.assertFalse((output / name).exists())
            (inputs / name).write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'Pinned input size/SHA256 mismatch'):
                c.write_source_materials_manifest(output, [entry], inputs)

    def test_source_material_manifest_rejects_unapproved_origin(self):
        with tempfile.TemporaryDirectory(prefix='sn-source-manifest-origin-') as directory:
            root = Path(directory)
            output, inputs = root / 'output', root / 'inputs'
            output.mkdir()
            inputs.mkdir()
            name = 'runtime-source-fixture.tar.zst'
            entry = {'filename': name, 'url': 'http://example.invalid/' + name,
                     'sha256': 'a' * 64, 'bytes': 10}
            with self.assertRaisesRegex(ValueError, 'Unapproved corresponding source origin'):
                c.write_source_materials_manifest(output, [entry], inputs)

    def test_source_material_contract_rejects_each_missing_required_field(self):
        entry = {'filename': 'fixture-sources.tar.zst',
                 'url': 'https://github.com/tiagoalam/Sonante/releases/download/v0.5.5/fixture-sources.tar.zst',
                 'sha256': 'a' * 64, 'bytes': 1}
        self.assertEqual(c.source_material_records([entry]), [entry])
        for field in ['filename', 'url', 'sha256', 'bytes']:
            with self.subTest(field=field), self.assertRaises(ValueError):
                c.source_material_records([{key: value for key, value in entry.items() if key != field}])

    @unittest.skipUnless(all(shutil.which(tool) for tool in ['dpkg-deb', 'readelf', 'cc', 'bsdtar', 'zstd']), 'Packaging/readelf/C compiler tools required')
    def test_complete_deb_and_arch_replace_the_application_and_preserve_pinned_runtimes(self):
        # Compile a minimal ELF for its headers/symbols; never launch it or any audio engine.
        with tempfile.TemporaryDirectory(prefix='sn-complete-deb-') as directory:
            root = Path(directory)
            source, inputs_dir, tasks, output = [root / name for name in ['source', 'inputs', 'build', 'output']]
            for path in [source, inputs_dir, tasks, output]:
                path.mkdir()
            pin = hashlib.sha256(b'fixture runtime').hexdigest()
            nettle_pin = hashlib.sha256(b'fixture nettle').hexdigest()
            baseline_descriptor = json.dumps({'schema': 2, 'install_root': '/' + c.RUNTIME.rstrip('/'),
                                     'binaries': {name: pin for name in ['mpd-direct', 'mpd-eq', 'camilladsp']},
                                     'resources': {'mpd-direct': {'lib/libnettle.so.8': nettle_pin},
                                                   'mpd-eq': {'lib/libnettle.so.8': nettle_pin}}}).encode()
            descriptor = json.dumps({'schema': 2, 'install_root': '/' + c.RUNTIME.rstrip('/'),
                                     'binaries': {name: pin for name in ['mpd-direct', 'mpd-eq', 'camilladsp']}, 'resources': {}}).encode()
            (source / 'packaging').mkdir()
            (source / 'packaging/runtime.json').write_bytes(descriptor)
            (source / 'packaging/runtime-baseline.json').write_bytes(baseline_descriptor)
            program = root / 'fixture.c'
            # Build tiny versioned SONAME fixtures rather than linking to the
            # host's OpenSSL (which may be ABI 4). This validates package gates
            # deterministically without executing the ELF.
            library_dir = root / 'openssl-fixtures'
            library_dir.mkdir()
            version_map = root / 'openssl.map'
            version_map.write_text('OPENSSL_3.0.0 { global: *; };\n')
            (root / 'crypto.c').write_text('int crypto_fixture(void) { return 7; }\n')
            (root / 'ssl.c').write_text('extern int crypto_fixture(void); int ssl_fixture(void) { return crypto_fixture(); }\n')
            subprocess.run(['cc', '-fPIC', '-shared', str(root / 'crypto.c'), '-Wl,-soname,libcrypto.so.3',
                            '-Wl,--version-script=' + str(version_map), '-o', str(library_dir / 'libcrypto.so.3')],
                           check=True, capture_output=True)
            subprocess.run(['cc', '-fPIC', '-shared', str(root / 'ssl.c'), '-L' + str(library_dir), '-l:libcrypto.so.3',
                            '-Wl,-soname,libssl.so.3', '-Wl,--version-script=' + str(version_map),
                            '-o', str(library_dir / 'libssl.so.3')], check=True, capture_output=True)
            (library_dir / 'libcrypto.so').symlink_to('libcrypto.so.3')
            (library_dir / 'libssl.so').symlink_to('libssl.so.3')
            program.write_text('extern int ssl_fixture(void); extern int crypto_fixture(void);\n'
                               'int main(void) { return ssl_fixture() + crypto_fixture(); }\n')
            binary = root / 'fixture-elf'
            subprocess.run(['cc', str(program), '-L' + str(library_dir), '-lssl', '-lcrypto',
                            '-Wl,-z,nopack-relative-relocs', '-Wl,-rpath,' + str(library_dir), '-o', str(binary)],
                           check=True, capture_output=True)
            application = binary.read_bytes() + descriptor
            arch_application = binary.read_bytes() + baseline_descriptor
            sources = {'LICENSE': b'fixture license', 'AUTHORS': b'fixture authors', 'THIRD_PARTY_NOTICES': b'fixture notices',
                       'packaging/PRIVATE_RUNTIME_SOURCES.txt': b'fixture runtime source notice',
                       'sonante-arch/sonante.desktop': b'fixture desktop',
                       **{'src-tauri/icons/' + name: b'fixture icon' for name in ['32x32.png', '128x128.png', '128x128@2x.png', 'icon.png']}}
            for name, data in sources.items():
                path = source / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
            sidecar = {'filename': 'fixture-sources',
                       'url': 'https://github.com/tiagoalam/Sonante/releases/download/v0.5.5/fixture-sources',
                       'sha256': 'a' * 64, 'bytes': 1}
            files = {'usr/bin/sonante': application,
                     c.RUNTIME + 'manifest.json': baseline_descriptor,
                     c.RUNTIME + 'lib/libnettle.so.8': b'fixture nettle',
                     **{c.RUNTIME + name: b'fixture runtime' for name in ['mpd-direct', 'mpd-eq', 'camilladsp']},
                     'usr/share/licenses/sonante/LICENSE': b'old fixture license',
                     'usr/share/doc/sonante/AUTHORS': b'old authors', 'usr/share/doc/sonante/THIRD_PARTY_NOTICES': b'old notices',
                     'usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt': b'old runtime source notice',
                     'usr/share/doc/sonante/RELEASE-BUILD.json': b'{}',
                     'usr/share/doc/sonante/runtime-inventory.json': json.dumps({'distribution_ready': True, 'source_trees_installed': False, 'source_sidecar': sidecar,
                         'system_libraries': [], 'arch_packages': []}).encode(),
                     'usr/share/applications/sonante.desktop': b'old desktop',
                     **{'usr/share/icons/hicolor/' + size + '/apps/sonante.png': b'old icon'
                        for size in ['32x32', '128x128', '256x256', '512x512']}}
            expected_inventory_stage = root / 'expected-inventory-stage'
            expected_inventory_path = expected_inventory_stage / 'usr/share/doc/sonante/runtime-inventory.json'
            expected_inventory_path.parent.mkdir(parents=True)
            expected_inventory_path.write_bytes(files['usr/share/doc/sonante/runtime-inventory.json'])
            expected_inventory_path.chmod(0o644)
            c.update_runtime_inventory(expected_inventory_stage, {}, 'ubuntu', [], descriptor)
            runtime_payload_files = {
                c.RUNTIME + 'manifest.json': descriptor,
                **{c.RUNTIME + name: b'fixture runtime'
                   for name in ['mpd-direct', 'mpd-eq', 'camilladsp']},
                'usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt': sources['packaging/PRIVATE_RUNTIME_SOURCES.txt'],
                'usr/share/doc/sonante/runtime-inventory.json': expected_inventory_path.read_bytes(),
            }
            base_inventory_sha256 = hashlib.sha256(files['usr/share/doc/sonante/runtime-inventory.json']).hexdigest()
            runtime_payload_manifest = {
                name: {'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data),
                       'mode': (0o755 if name in {c.RUNTIME + executable
                                                for executable in ['mpd-direct', 'mpd-eq', 'camilladsp']}
                                else 0o644)}
                for name, data in runtime_payload_files.items()
            }
            runtime_payload_manifest_bytes = json.dumps(runtime_payload_manifest, sort_keys=True).encode()
            (source / 'packaging/runtime-payload.json').write_bytes(runtime_payload_manifest_bytes)
            def make_deb(path, version, contents):
                stage = root / (path.name + '-stage')
                stage.mkdir()
                for name, data in contents.items():
                    file = stage / name
                    file.parent.mkdir(parents=True, exist_ok=True)
                    file.write_bytes(data)
                    file.chmod(0o755 if name == 'usr/bin/sonante' or name in {c.RUNTIME + n for n in ['mpd-direct', 'mpd-eq', 'camilladsp']} else 0o644)
                control = stage / 'DEBIAN'
                control.mkdir()
                (control / 'control').write_text('Package: sonante\nVersion: ' + version + '\nArchitecture: amd64\nMaintainer: Fixture\nDepends: libc6 (>= 2.35), libwebkit2gtk-4.1-0 (>= 2.40)\nDescription: fixture\n')
                (control / 'md5sums').write_text(''.join(c.digest(stage / name, 'md5') + '  ' + name + '\n' for name in sorted(contents)))
                subprocess.run(['dpkg-deb', '--build', '--root-owner-group', str(stage), str(path)], check=True, capture_output=True)
            base = inputs_dir / 'baseline.deb'
            make_deb(base, '0.5.5-10', files)
            candidates = root / 'candidates'
            native = candidates / 'ubuntu'
            native.mkdir(parents=True)
            candidate = native / 'candidate.deb'
            make_deb(candidate, '0.5.6', {'usr/bin/sonante': application})
            (native / 'source-commit.txt').write_text('b' * 40 + '\n')
            sums = native / 'SHA256SUMS-ubuntu.txt'
            sums.write_text(''.join(c.digest(p) + '  ' + p.name + '\n' for p in [candidate, native / 'source-commit.txt']))
            entry = {'filename': base.name, 'bytes': base.stat().st_size, 'sha256': c.digest(base), 'payload_files': len(files),
                     'descriptor': 'packaging/runtime.json', 'descriptor_sha256': hashlib.sha256(descriptor).hexdigest(),
                     'baseline_descriptor': 'packaging/runtime-baseline.json',
                     'baseline_descriptor_sha256': hashlib.sha256(baseline_descriptor).hexdigest(),
                     'runtime_payload_manifest': 'packaging/runtime-payload.json',
                     'runtime_payload_manifest_sha256': hashlib.sha256(runtime_payload_manifest_bytes).hexdigest()}
            identity = {'version': '0.5.6', 'commit': 'b' * 40, 'tree': 'c' * 40, 'epoch': 1}
            with patch.object(c, 'ROOT', source):
                receipt = c.assemble('ubuntu', {'packages': {'ubuntu': entry}, 'sources': [sidecar]}, candidates, tasks, output, identity, '1')
            package = output / receipt['package']
            payload, _ = c.inspect_package(package, 'ubuntu')
            self.assertEqual(receipt['version'], '0.5.6')
            self.assertEqual(receipt['revision'], '1')
            self.assertEqual(receipt['application_sha256'], hashlib.sha256(application).hexdigest())
            self.assertEqual(set(payload), set(files) - {c.RUNTIME + 'lib/libnettle.so.8'})
            self.assertEqual(payload[c.RUNTIME + 'mpd-direct']['sha256'], pin)
            self.assertEqual(payload[c.RUNTIME + 'manifest.json']['sha256'], hashlib.sha256(descriptor).hexdigest())
            self.assertEqual(payload['usr/share/licenses/sonante/LICENSE']['sha256'], hashlib.sha256(sources['LICENSE']).hexdigest())
            self.assertEqual(payload['usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt']['sha256'],
                             hashlib.sha256(sources['packaging/PRIVATE_RUNTIME_SOURCES.txt']).hexdigest())
            self.assertEqual(c.run('dpkg-deb', '-f', package, 'Version').strip(), '0.5.6-1')
            self.assertIn('libnettle8 | libnettle8t64', c.run('dpkg-deb', '-f', package, 'Depends'))
            extracted = root / 'deb-extracted'
            subprocess.run(['dpkg-deb', '-x', str(package), str(extracted)], check=True, capture_output=True)
            self.assertFalse((extracted / c.RUNTIME / 'lib/libnettle.so.8').exists())
            self.assertEqual(hashlib.sha256((extracted / c.RUNTIME / 'mpd-direct').read_bytes()).hexdigest(), pin)
            inventory = json.loads((extracted / 'usr/share/doc/sonante/runtime-inventory.json').read_text())
            self.assertIn('libnettle.so.8', inventory['system_libraries'])
            self.assertIn('nettle', inventory['arch_packages'])
            self.assertEqual(payload['usr/share/doc/sonante/runtime-inventory.json']['sha256'],
                             hashlib.sha256((extracted / 'usr/share/doc/sonante/runtime-inventory.json').read_bytes()).hexdigest())
            self.assertEqual(payload['usr/share/doc/sonante/runtime-inventory.json']['sha256'],
                             runtime_payload_manifest['usr/share/doc/sonante/runtime-inventory.json']['sha256'])
            self.assertNotEqual(payload['usr/share/doc/sonante/runtime-inventory.json']['sha256'],
                                base_inventory_sha256)
            c.verify_deb_controls(package)

            # The Arch result is also encoded and reread, including directory entries and its actual glibc floor.
            previous = 'pkgname = sonante\narch = x86_64\ndepend = glibc>=2.35\ndepend = pipewire\ndepend = webkit2gtk-4.1>=2.40\ndepend = openssl\n'
            arch_base_stage = root / 'arch-base-stage'
            arch_base_stage.mkdir()
            c.inspect_package(base, 'ubuntu', arch_base_stage)
            arch_base = inputs_dir / 'baseline.pkg.tar.zst'
            arch_work = root / 'arch-work'
            arch_work.mkdir()
            c.build_arch(previous, arch_base_stage, arch_base, arch_work, '0.5.5', '10', '2.35', 1)
            arch_candidates = root / 'arch-candidates'
            native_arch = arch_candidates / 'arch'
            native_arch.mkdir(parents=True)
            native_stage = root / 'native-arch-stage'
            (native_stage / 'usr/bin').mkdir(parents=True)
            (native_stage / 'usr/bin/sonante').write_bytes(arch_application)
            (native_stage / 'usr/bin/sonante').chmod(0o755)
            candidate_work = root / 'candidate-arch-work'
            candidate_work.mkdir()
            arch_candidate = native_arch / 'candidate.pkg.tar.zst'
            c.build_arch(previous, native_stage, arch_candidate, candidate_work, '0.5.6', '1', '2.35', 1)
            (native_arch / 'source-commit.txt').write_text(identity['commit'] + '\n')
            (native_arch / 'SHA256SUMS-arch.txt').write_text(''.join(c.digest(p) + '  ' + p.name + '\n' for p in [arch_candidate, native_arch / 'source-commit.txt']))
            arch_entry = {**entry, 'filename': arch_base.name, 'bytes': arch_base.stat().st_size, 'sha256': c.digest(arch_base),
                          'descriptor': 'packaging/runtime-baseline.json',
                          'descriptor_sha256': hashlib.sha256(baseline_descriptor).hexdigest()}
            arch_entry.pop('runtime_payload_manifest')
            arch_entry.pop('runtime_payload_manifest_sha256')
            with patch.object(c, 'ROOT', source):
                arch_tasks, arch_output = root / 'arch-build', root / 'arch-output'
                arch_tasks.mkdir()
                arch_output.mkdir()
                result = c.assemble('arch', {'packages': {'arch': arch_entry}, 'sources': [sidecar]}, arch_candidates, arch_tasks, arch_output, identity, '1')
            final_arch = arch_output / result['package']
            payload, metadata = c.inspect_package(final_arch, 'arch')
            self.assertEqual(set(payload), set(files))
            self.assertEqual(payload[c.RUNTIME + 'mpd-direct']['sha256'], pin)
            self.assertEqual(set(metadata), {'.PKGINFO', '.MTREE'})
            self.assertIn('depend = glibc>=' + result['minimum_glibc'] + '\n', metadata['.PKGINFO']['data'].decode())
            arch_metadata = metadata['.PKGINFO']['data'].decode()
            self.assertIn('depend = libcrypto.so=3-64\n', arch_metadata)
            self.assertIn('depend = libssl.so=3-64\n', arch_metadata)
            self.assertNotIn('depend = openssl>=4.0.0\n', arch_metadata)
            with c.archive_stream(c.package_command(final_arch, 'arch')) as stream:
                with tarfile.open(fileobj=stream, mode='r|') as archive:
                    self.assertTrue(any(item.isdir() and item.name == 'usr/bin' for item in archive))


if __name__ == '__main__':
    unittest.main()
