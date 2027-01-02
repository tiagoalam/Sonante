"""Prepare and assemble Sonante distribution payloads."""
import argparse
import importlib
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

runtime = importlib.import_module('prepare-distribution-runtimes')
ROOT = Path(__file__).resolve().parents[1]
VERSION = runtime.VERSION
# Versions whose ARM64 DEB must declare the system libpipewire, because the MPD
# engines link libpipewire-0.3.so.0 and no private copy is shipped. Earlier
# versions shipped a private copy and keep their reviewed dependency lines.
ARM64_SYSTEM_PIPEWIRE = {'0.8.6': 'libpipewire-0.3-0t64', '0.8.7': 'libpipewire-0.3-0t64', '0.8.8': 'libpipewire-0.3-0t64', '0.8.9': 'libpipewire-0.3-0t64', '0.9.0': 'libpipewire-0.3-0t64', '0.9.1': 'libpipewire-0.3-0t64', '0.9.2': 'libpipewire-0.3-0t64', '0.9.3': 'libpipewire-0.3-0t64', '0.9.4': 'libpipewire-0.3-0t64', '0.9.5': 'libpipewire-0.3-0t64', '0.9.6': 'libpipewire-0.3-0t64', '0.9.7': 'libpipewire-0.3-0t64', '0.9.8': 'libpipewire-0.3-0t64'}
TARGETS = {
    'deb-amd64': ('x86_64', 'linux'),
    'rpm-x86_64': ('x86_64', 'fedora'),
    'arch-x86_64': ('x86_64', 'arch'),
    'deb-arm64': ('aarch64', 'linux'),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def stage_runtime(target, source, output):
    arch, profile = TARGETS[target]
    return runtime.stage(arch, profile, source, output)


def validate_materials(receipt, materials, target, descriptor, binaries, legacy):
    require(receipt.get('schema') == 1 and receipt.get('target') == target
            and receipt.get('manifest_sha256') == descriptor and receipt.get('binaries') == binaries,
            'Redistribution receipt does not match this profile')
    files = receipt['materials']
    archives = receipt['source_archives']
    notices = receipt['notices']
    require(archives and notices and set(files) == set(archives) | set(notices)
            and not (set(archives) & set(notices)), 'Source archives and notices are required')
    for name, digest in files.items():
        require(Path(name).name == name and name not in ('.', '..', 'receipt.json', 'stage', 'rpm-build', 'payload.tar', 'arch-payload.tar', 'sonante.spec') and not name.startswith('sonante_') and not name.endswith(('.rpm', '.pkg.tar.zst', '.deb'))
                and re.fullmatch('[a-f0-9]{64}', digest), 'Invalid material identity')
        legacy.checked_file(materials / name)
        require(legacy.digest(materials / name) == digest, 'Material hash mismatch: ' + name)
    return archives, notices


def copy_delivery_materials(receipt_path, packages, delivery, legacy):
    receipt_path = Path(receipt_path)
    packages = Path(packages)
    delivery = Path(delivery)
    receipt = json.loads(receipt_path.read_bytes())
    archives, notices = validate_materials(
        receipt, receipt_path.parent, receipt['target'], receipt['manifest_sha256'],
        receipt['binaries'], legacy)
    delivery.mkdir(parents=True, exist_ok=True)
    copied = []
    for name in archives:
        source = legacy.checked_file(packages / name)
        if legacy.digest(source) != receipt['materials'][name]:
            raise ValueError('Delivered source archive hash mismatch: ' + name)
        shutil.copyfile(source, delivery / name)
        copied.append(name)
    for name in notices:
        source = legacy.checked_file(receipt_path.parent / name)
        shutil.copyfile(source, delivery / name)
        copied.append(name)
    return copied


def validate_application(app, architecture, descriptor, reviewed, legacy):
    legacy.checked_file(app)
    data = app.read_bytes()
    machine = runtime.MACHINES[architecture]
    require(data[:7] == b'\x7fELF\x02\x01\x01' and int.from_bytes(data[18:20], 'little') == machine,
            'Wrong application ELF architecture')
    require(descriptor in data and b'/index.html' in data, 'Application manifest or production frontend missing')
    dynamic = legacy.run('readelf', '-dW', app)
    versions = legacy.run('readelf', '-VW', app)
    needed = set(re.findall(r'\(NEEDED\).*?\[([^\]]+)\]', dynamic))
    legacy.verify_openssl3(needed, versions)
    required_versions = versions.partition('Version needs section')[2]
    symbols = set(re.findall(r'Name: ((?:GLIBC(?:XX)?|CXXABI|OPENSSL)_[\w.]+)', required_versions))
    require(sorted(needed) == reviewed['needed'] and sorted(symbols) == reviewed['version_needs'],
            'Application ELF dependencies differ from reviewed target ABI')
    require(not any('/' in item for item in needed), 'Application contains absolute ELF dependencies')
    require(not re.search(r'\((?:RPATH|RUNPATH)\).*?\[.*?/(?:home|tmp|build)/', dynamic),
            'Application contains a build search path')


def copy_app(stage, app):
    files = {
        'usr/bin/sonante': app,
        'usr/share/applications/sonante.desktop': ROOT / 'sonante-arch/sonante.desktop',
        'usr/share/icons/hicolor/256x256/apps/sonante.png': ROOT / 'src-tauri/icons/icon.png',
        'usr/share/doc/sonante/copyright': ROOT / 'packaging/debian-copyright',
        'usr/share/licenses/sonante/LICENSE': ROOT / 'LICENSE',
        'usr/share/doc/sonante/THIRD_PARTY_NOTICES': ROOT / 'THIRD_PARTY_NOTICES',
    }
    for name, source in files.items():
        path = stage / name
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, path)
        path.chmod(0o755 if name == 'usr/bin/sonante' else 0o644)


def validate_deb_dependencies(target, receipt, version=None):
    version = version or VERSION
    depends = receipt.get('deb_depends', '')
    require(re.fullmatch(r'[a-z0-9+., |:()><=~\-]+', depends)
            and all(name in depends for name in ('libc6', 'libwebkit2gtk-4.1-0', 'libasound2', 'libssl3')),
            'Reviewed DEB dependencies are required')
    if target == 'deb-arm64':
        packages = depends.split(', ')
        require('alsa' in depends and receipt.get('alsa_card_profile_package') in packages,
                'ARM64 needs a reviewed ALSA card-profile provider')
        require('libssl3t64 (>= 3.2.0)' in packages,
                'ARM64 needs libssl3t64 >= 3.2.0 for the pinned private curl runtime')
        provider = ARM64_SYSTEM_PIPEWIRE.get(version)
        if provider:
            require(any(name == provider or name.startswith(provider + ' (') for name in packages),
                    f'ARM64 {version} needs {provider} for the system libpipewire')


def assemble(args, legacy):
    arch, profile = TARGETS[args.target]
    descriptor, manifest = runtime.descriptor(arch, profile)
    if args.layout_only:
        return {'runtime_manifest_sha256': stage_runtime(args.target, args.runtime, args.output)}
    require(args.receipt and args.app, 'A final redistribution receipt and target Tauri executable are required')
    profiles = ROOT / 'packaging' / f'distribution-{VERSION}'
    approved = json.loads((profiles / 'redistribution.json').read_text())
    require(approved.get('schema') == 1 and approved.get('version') == VERSION,
            'Redistribution approval ledger version mismatch')
    require(approved['approved_receipts'].get(args.target) == legacy.digest(args.receipt),
            'No matching reviewed redistribution receipt for this target')
    receipt = json.loads(args.receipt.read_bytes())
    require(receipt.get('version') == VERSION and receipt.get('receipt_kind') == 'phase-a-build',
            'A phase A build receipt for this release is required')
    archives, notices = validate_materials(receipt, args.receipt.parent, args.target,
                                           hashlib.sha256(descriptor).hexdigest(),
                                           manifest['binaries'], legacy)
    validate_application(args.app, arch, descriptor, receipt['application_elf'], legacy)
    require(legacy.digest(args.app) == receipt['application_sha256'], 'Application hash mismatch')
    require(re.fullmatch('[1-9][0-9]{0,3}', args.revision), 'Invalid package revision')
    if args.target.startswith('deb-'):
        validate_deb_dependencies(args.target, receipt)
        depends = receipt['deb_depends']
        # Loaded while running, to keep the screen on, so the reviewed line does not name it.
        if 'libxss1' not in depends.split(', '):
            depends += ', libxss1'
        if arch == 'x86_64':
            legacy.elf_info(args.app)
    else:
        require(args.baseline is not None, 'A pinned metadata baseline is required for RPM/Arch')
        baseline_profile = 'fedora' if args.target.startswith('rpm-') else 'arch'
        baseline = json.loads((ROOT / 'packaging/complete-packages.json').read_text())['packages'][baseline_profile]
        legacy.checked_file(args.baseline, baseline)
        legacy.elf_info(args.app, args.target.startswith('arch-'))
    stage = args.output / 'stage'
    stage_runtime(args.target, args.runtime, stage)
    (stage / 'DISTRIBUTION_BLOCKED').unlink()
    copy_app(stage, args.app)
    require(legacy.digest(stage / 'usr/bin/sonante') == receipt['application_sha256'], 'Application changed during copy')
    doc = stage / 'usr/share/doc/sonante'
    licenses = stage / 'usr/share/licenses/sonante/runtimes'
    licenses.mkdir(parents=True)
    for name in notices:
        shutil.copyfile(args.receipt.parent / name, licenses / name)
        (licenses / name).chmod(0o644)
    receipt_path = doc / 'runtime-source-receipt.json'
    shutil.copyfile(args.receipt, receipt_path)
    receipt_path.chmod(0o644)
    require(legacy.digest(receipt_path) == approved['approved_receipts'][args.target], 'Receipt changed during copy')
    for name in archives:
        shutil.copyfile(args.receipt.parent / name, args.output / name)
        require(legacy.digest(args.output / name) == receipt['materials'][name], 'Source changed during copy')
    for name in notices:
        require(legacy.digest(licenses / name) == receipt['materials'][name], 'Notice changed during copy')
    for directory in [stage, *(p for p in stage.rglob('*') if p.is_dir())]:
        directory.chmod(0o755)
    version = VERSION
    release = version + '-' + args.revision
    epoch = int(legacy.run('git', '-C', ROOT, 'log', '-1', '--format=%ct').strip())
    if args.target.startswith('deb-'):
        architecture = 'arm64' if arch == 'aarch64' else 'amd64'
        output = args.output / f'sonante_{release}_{architecture}.deb'
        control = stage / 'DEBIAN'
        control.mkdir(mode=0o755)
        control.chmod(0o755)
        (control / 'control').write_text(
            f'Package: sonante\nVersion: {release}\nArchitecture: {architecture}\n'
            'Section: sound\nPriority: optional\nMaintainer: Sonante contributors\n'
            f'Depends: {depends}\n'
            'Conflicts: sonante-bin, sonante-private\nReplaces: sonante-bin, sonante-private\n'
            'Description: Music player for local and network libraries\n'
        )
        (control / 'control').chmod(0o644)
        preinst = control / 'preinst'
        shutil.copyfile(profiles / 'deb-runtime-preinst', preinst)
        preinst.chmod(0o755)
        subprocess.run(['dpkg-deb', '--build', '--root-owner-group', stage, output],
                       env={**os.environ, 'SOURCE_DATE_EPOCH': str(epoch)}, check=True)
        for field, expected in [('Architecture', architecture), ('Version', release)]:
            require(legacy.run('dpkg-deb', '-f', output, field).strip() == expected, 'Encoded DEB metadata mismatch')
    elif args.target.startswith('rpm-'):
        output = args.output / f'sonante-{release}.x86_64.rpm'
        legacy.build_rpm(args.baseline, stage, output, args.output, version, args.revision, epoch)
    else:
        output = args.output / f'sonante-{release}-x86_64.pkg.tar.zst'
        previous = legacy.run('bsdtar', '-xOf', args.baseline, '.PKGINFO')
        abi, _ = legacy.elf_info(args.app, True)
        glibc = max((abi['GLIBC'], '2.35'), key=lambda v: tuple(map(int, v.split('.'))))
        legacy.build_arch(previous, stage, output, args.output, version, args.revision, glibc, epoch)
    variant = 'ubuntu' if args.target.startswith('deb-') else 'fedora' if args.target.startswith('rpm-') else 'arch'
    payload, _ = legacy.inspect_package(output, variant)
    expected = {str(p.relative_to(stage)): p for p in (stage / 'usr').rglob('*') if p.is_file()}
    require(set(payload) == set(expected), 'Packaged file inventory differs from staged payload')
    for name, path in expected.items():
        require(payload[name]['sha256'] == legacy.digest(path)
                and payload[name]['mode'] == path.stat().st_mode & 0o7777,
                'Packaged file hash or mode changed: ' + name)
    return {'package': str(output), 'bytes': output.stat().st_size, 'sha256': legacy.digest(output)}


def main(argv, legacy):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', required=True, choices=TARGETS)
    parser.add_argument('--runtime', required=True, type=lambda s: Path(s).resolve())
    parser.add_argument('--output', required=True, type=lambda s: Path(s).resolve())
    parser.add_argument('--app', type=Path)
    parser.add_argument('--receipt', type=Path)
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--revision', default='1')
    parser.add_argument('--layout-only', action='store_true')
    args = parser.parse_args(argv)
    try:
        print(json.dumps(assemble(args, legacy), indent=2))
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
