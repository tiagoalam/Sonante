#!/usr/bin/env python3
"""Prepare and validate local inputs for the manual distribution workflows."""
import argparse
import hashlib
import importlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile

import distribution_packages as distribution

legacy = importlib.import_module('complete-packages')
ROOT = distribution.ROOT
PROFILES = ROOT / 'packaging/distribution-0.8.2'
APP_LIMIT = {'deb-arm64': '2.39', 'deb-amd64': '2.35',
             'rpm-x86_64': '2.35', 'arch-x86_64': '2.43'}


def unpack(archive, output):
    """Accept only regular files and directories in a bounded distribution archive."""
    output.mkdir()
    with tarfile.open(archive, 'r:*') as bundle:
        seen = set()
        total = 0
        for member in bundle:
            name = legacy.safe_name(member.name)
            if name in seen or not (member.isdir() or member.isfile()):
                raise ValueError(f'Invalid archive member: {name}')
            seen.add(name)
            total += member.size
            if len(seen) > 5000 or total > 2 * 1024**3:
                raise ValueError('Distribution input archive exceeds bounds')
            path = output / name
            if member.isdir():
                path.mkdir(parents=True, exist_ok=True)
            else:
                path.parent.mkdir(parents=True, exist_ok=True)
                with path.open('xb') as stream:
                    shutil.copyfileobj(bundle.extractfile(member), stream)
                path.chmod(0o755 if member.mode & 0o111 else 0o644)


def loader_report(root):
    report = {}
    for path in sorted(root.rglob('*')):
        if not path.is_file():
            continue
        with path.open('rb') as stream:
            if stream.read(4) != b'\x7fELF':
                continue
        env = dict(os.environ)
        env.pop('LD_LIBRARY_PATH', None)
        if path.name == 'camilladsp':
            env['LD_LIBRARY_PATH'] = str(path.parent / 'lib/camilla')
        output = subprocess.check_output(['ldd', path], env=env, text=True)
        if 'not found' in output:
            raise ValueError(f'Unresolved ELF dependencies for {path}:\n{output}')
        report[str(path.relative_to(root))] = {
            'loader': output, 'dynamic': legacy.run('readelf', '-dW', path),
            'versions': legacy.run('readelf', '-VW', path),
        }
    return report


def prepare(target, inputs, output, app, probe, commit):
    arch, profile = distribution.TARGETS[target]
    descriptor, manifest = distribution.runtime.descriptor(arch, profile)
    ledger = json.loads((PROFILES / 'REDISTRIBUTION-02-RECEIPTS-DRAFT.json').read_text())
    reviewed = ledger['targets'][target]
    output.mkdir()
    materials = output / 'materials'
    materials.mkdir()
    receipt = {
        'schema': 1, 'target': target, 'manifest_sha256': hashlib.sha256(descriptor).hexdigest(),
        'binaries': manifest['binaries'], 'application_sha256': legacy.digest(app),
        'materials': reviewed['materials'], 'source_archives': reviewed['source_archives'],
        'notices': reviewed['notices'], 'source_commit': commit,
        'probe_sha256': legacy.digest(probe),
    }
    for name in receipt['materials']:
        shutil.copyfile(inputs / 'materials' / name, materials / name)
    distribution.validate_materials(receipt, materials, target, receipt['manifest_sha256'],
                                    manifest['binaries'], legacy)
    if target.startswith('deb-'):
        receipt['deb_depends'] = (inputs / 'deb-depends.txt').read_text().strip()
        if target == 'deb-arm64':
            receipt['alsa_card_profile_package'] = reviewed['alsa_card_profile_package']
        distribution.validate_deb_dependencies(target, receipt)
    else:
        baseline_target = 'fedora' if target.startswith('rpm-') else 'arch'
        pin = json.loads((ROOT / 'packaging/complete-packages.json').read_text())['packages'][baseline_target]
        legacy.checked_file(inputs / 'baseline', pin)
        shutil.copyfile(inputs / 'baseline', output / 'baseline')
    dynamic = legacy.run('readelf', '-dW', app)
    versions = legacy.run('readelf', '-VW', app).partition('Version needs section')[2]
    receipt['application_elf'] = {
        'needed': sorted(set(re.findall(r'\(NEEDED\).*?\[([^\]]+)\]', dynamic))),
        'version_needs': sorted(set(re.findall(r'Name: ((?:GLIBC(?:XX)?|CXXABI|OPENSSL)_[\w.]+)', versions))),
    }
    distribution.validate_application(app, arch, descriptor, receipt['application_elf'], legacy)
    for symbol in receipt['application_elf']['version_needs']:
        if symbol.startswith('GLIBC_') and symbol != 'GLIBC_ABI_DT_RELR':
            if tuple(map(int, symbol[6:].split('.'))) > tuple(map(int, APP_LIMIT[target].split('.'))):
                raise ValueError(f'Application exceeds {target} ABI: {symbol}')
    if arch == 'x86_64':
        legacy.elf_info(app, profile == 'arch')
    distribution.stage_runtime(target, inputs / 'runtime', output / 'layout')
    shutil.copy2(app, output / 'sonante')
    shutil.copy2(probe, output / 'probe')
    report = loader_report(output)
    (output / 'elf-report.json').write_text(json.dumps(report, indent=2) + '\n')
    (materials / 'receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True) + '\n')


def verify(target, candidate, source_commit):
    receipt = json.loads((candidate / 'materials/receipt.json').read_text())
    if receipt['target'] != target or receipt['source_commit'] != source_commit:
        raise ValueError('Candidate source or target mismatch')
    if legacy.digest(candidate / 'probe') != receipt['probe_sha256']:
        raise ValueError('Candidate probe hash mismatch')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    for name, function, arguments in (
        ('unpack', unpack, [('archive', Path), ('output', Path)]),
        ('prepare', prepare, [('target', str), ('inputs', Path), ('output', Path),
                              ('app', Path), ('probe', Path), ('commit', str)]),
        ('verify', verify, [('target', str), ('candidate', Path), ('source_commit', str)]),
        ('installed', lambda root: print(json.dumps(loader_report(root), indent=2)), [('root', Path)]),
    ):
        command = commands.add_parser(name)
        command.set_defaults(function=function, names=[key for key, _ in arguments])
        for key, kind in arguments:
            command.add_argument(key, type=kind)
    args = parser.parse_args()
    args.function(*(getattr(args, key) for key in args.names))


if __name__ == '__main__':
    main()
