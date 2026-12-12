#!/usr/bin/env python3
"""Stage the release runtime payload for a target without building or installing it."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import stat

ROOT = Path(__file__).resolve().parents[1]
VERSION = json.loads((ROOT / 'package.json').read_text())['version']
PROFILES = ROOT / 'packaging' / f'distribution-{VERSION}'
INSTALL_ROOT = Path('usr/lib/sonante/runtimes/v1')
MACHINES = {'x86_64': 62, 'aarch64': 183}


def descriptor(architecture, profile):
    if architecture not in MACHINES or profile not in ('linux', 'arch', 'fedora'):
        raise ValueError('Unsupported runtime target or profile')
    if profile in ('arch', 'fedora') and architecture != 'x86_64':
        raise ValueError('Arch and Fedora runtime profiles are only qualified for x86_64')
    suffix = {'arch': '-arch', 'fedora': '-fedora'}.get(profile, '')
    path = PROFILES / f'{architecture}{suffix}.runtime.json'
    data = path.read_bytes()
    manifest = json.loads(data)
    if manifest['target'] != f'{architecture}-unknown-linux-gnu' or manifest['install_root'] != '/' + INSTALL_ROOT.as_posix():
        raise ValueError('Runtime descriptor does not match target or installation root')
    expected_profile = 'fedora' if profile == 'fedora' else profile
    if architecture == 'x86_64' and manifest.get('distribution_profile') != expected_profile:
        raise ValueError('Runtime descriptor profile does not match selected target')
    return data, manifest


def stage(architecture, profile, source, destination):
    data, manifest = descriptor(architecture, profile)
    files = dict(manifest['binaries'])
    for group in manifest['resources'].values():
        for name, digest in group.items():
            if files.setdefault(name, digest) != digest:
                raise ValueError(f'Conflicting runtime hash: {name}')
    if destination.exists():
        raise ValueError('Use a fresh staging directory')

    for name, expected in sorted(files.items()):
        relative = Path(name)
        path = source / relative
        if relative.is_absolute() or '..' in relative.parts or path.resolve() != path.absolute():
            raise ValueError(f'Unsafe runtime path: {name}')
        mode = path.lstat().st_mode
        if not stat.S_ISREG(mode) or mode & 0o6022:
            raise ValueError(f'Unsafe runtime file: {name}')
        item = path.read_bytes()
        if hashlib.sha256(item).hexdigest() != expected:
            raise ValueError(f'Runtime hash mismatch: {name}')
        is_elf = item.startswith(b'\x7fELF')
        if (name in manifest['binaries'] and not is_elf) or (is_elf and (
            item[4:7] != b'\x02\x01\x01' or int.from_bytes(item[18:20], 'little') != MACHINES[architecture]
        )):
            raise ValueError(f'Wrong ELF architecture: {name}')

    root = destination / INSTALL_ROOT
    root.mkdir(parents=True)
    for name, expected in sorted(files.items()):
        target = root / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source / name, target)
        target.chmod(0o755 if name in manifest['binaries'] else 0o644)
        if hashlib.sha256(target.read_bytes()).hexdigest() != expected:
            raise ValueError(f'Runtime changed during copy: {name}')
    (root / 'manifest.json').write_bytes(data)
    (root / 'manifest.json').chmod(0o644)
    (destination / 'DISTRIBUTION_BLOCKED').write_text(
        'Payload for integration tests. Requires a final corresponding-source and notice receipt.\n'
    )
    return hashlib.sha256(data).hexdigest()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--architecture', choices=tuple(MACHINES), required=True)
    parser.add_argument('--profile', choices=('linux', 'arch'), default='linux')
    parser.add_argument('source', type=Path)
    parser.add_argument('destination', type=Path)
    args = parser.parse_args()
    print(stage(args.architecture, args.profile, args.source.resolve(), args.destination.absolute()))
