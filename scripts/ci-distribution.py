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
import stat
import subprocess
import sys
import tarfile

import distribution_packages as distribution

legacy = importlib.import_module('complete-packages')
ROOT = distribution.ROOT
PROFILES = ROOT / 'packaging/distribution-0.8.2'
APP_LIMIT = {'deb-arm64': '2.39', 'deb-amd64': '2.35',
             'rpm-x86_64': '2.35', 'arch-x86_64': '2.43'}


def file_type(mode):
    if stat.S_ISREG(mode):
        return 'regular'
    if stat.S_ISLNK(mode):
        return 'symlink'
    if stat.S_ISDIR(mode):
        return 'directory'
    if stat.S_ISFIFO(mode):
        return 'fifo'
    if stat.S_ISSOCK(mode):
        return 'socket'
    if stat.S_ISCHR(mode):
        return 'character-device'
    if stat.S_ISBLK(mode):
        return 'block-device'
    return 'unknown-special'


def copy_build_output(source, destination, label):
    """Make a private, single-link copy of one regular Cargo output."""
    source = Path(source)
    destination = Path(destination)
    source_path_info = source.lstat()
    source_type = file_type(source_path_info.st_mode)
    if not stat.S_ISREG(source_path_info.st_mode):
        raise ValueError(
            f'Rejected {label} build output: file_type={source_type} '
            f'nlink={source_path_info.st_nlink}')

    flags = os.O_RDONLY | os.O_CLOEXEC | os.O_NOFOLLOW
    source_fd = os.open(source, flags)
    destination_fd = None
    destination_created = False
    try:
        source_info = os.fstat(source_fd)
        if (not stat.S_ISREG(source_info.st_mode)
                or (source_info.st_dev, source_info.st_ino)
                != (source_path_info.st_dev, source_path_info.st_ino)):
            raise ValueError(
                f'Changed {label} build output while opening: '
                f'file_type={file_type(source_info.st_mode)} nlink={source_info.st_nlink}')

        destination_fd = os.open(
            destination,
            os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_CLOEXEC | os.O_NOFOLLOW,
            0o600,
        )
        destination_created = True
        source_hash = hashlib.sha256()
        while True:
            chunk = os.read(source_fd, 1024 * 1024)
            if not chunk:
                break
            source_hash.update(chunk)
            view = memoryview(chunk)
            while view:
                written = os.write(destination_fd, view)
                if written <= 0:
                    raise OSError('Could not write the complete build output copy')
                view = view[written:]

        os.fchmod(destination_fd, stat.S_IMODE(source_info.st_mode) & 0o777)
        os.fsync(destination_fd)
        final_source_info = os.fstat(source_fd)
        if (final_source_info.st_size != source_info.st_size
                or final_source_info.st_mtime_ns != source_info.st_mtime_ns
                or final_source_info.st_nlink != source_info.st_nlink):
            raise ValueError(
                f'Changed {label} build output while copying: '
                f'file_type={file_type(final_source_info.st_mode)} '
                f'nlink={final_source_info.st_nlink}')
        copied_info = os.fstat(destination_fd)
        if not stat.S_ISREG(copied_info.st_mode) or copied_info.st_nlink != 1:
            raise ValueError(
                f'Unsafe {label} build copy: file_type={file_type(copied_info.st_mode)} '
                f'nlink={copied_info.st_nlink}')
        source_digest = source_hash.hexdigest()
    except Exception:
        if destination_fd is not None:
            os.close(destination_fd)
            destination_fd = None
        if destination_created:
            destination.unlink(missing_ok=True)
        raise
    finally:
        os.close(source_fd)
        if destination_fd is not None:
            os.close(destination_fd)

    legacy.checked_file(destination)
    copy_digest = legacy.digest(destination)
    if copy_digest != source_digest:
        destination.unlink(missing_ok=True)
        raise ValueError(f'{label} build copy SHA-256 differs from its source')
    result = {
        'source_file': source.name,
        'source_type': source_type,
        'source_nlink': source_path_info.st_nlink,
        'copy_file': destination.name,
        'copy_type': 'regular',
        'copy_nlink': copied_info.st_nlink,
        'sha256': copy_digest,
    }
    print(
        f"Build output copy: role={label} source_type={source_type} "
        f"source_nlink={source_path_info.st_nlink} copy_type=regular "
        f"copy_nlink={copied_info.st_nlink} sha256={copy_digest}",
        file=sys.stderr,
    )
    return result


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
    app_copy = output / 'sonante'
    probe_copy = output / 'probe'
    build_output_copies = {
        'application': copy_build_output(app, app_copy, 'application'),
        'probe': copy_build_output(probe, probe_copy, 'probe'),
    }
    materials = output / 'materials'
    materials.mkdir()
    receipt = {
        'schema': 1, 'target': target, 'manifest_sha256': hashlib.sha256(descriptor).hexdigest(),
        'binaries': manifest['binaries'], 'application_sha256': legacy.digest(app_copy),
        'materials': reviewed['materials'], 'source_archives': reviewed['source_archives'],
        'notices': reviewed['notices'], 'source_commit': commit,
        'probe_sha256': legacy.digest(probe_copy), 'build_output_copies': build_output_copies,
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
    dynamic = legacy.run('readelf', '-dW', app_copy)
    versions = legacy.run('readelf', '-VW', app_copy).partition('Version needs section')[2]
    receipt['application_elf'] = {
        'needed': sorted(set(re.findall(r'\(NEEDED\).*?\[([^\]]+)\]', dynamic))),
        'version_needs': sorted(set(re.findall(r'Name: ((?:GLIBC(?:XX)?|CXXABI|OPENSSL)_[\w.]+)', versions))),
    }
    distribution.validate_application(app_copy, arch, descriptor, receipt['application_elf'], legacy)
    for symbol in receipt['application_elf']['version_needs']:
        if symbol.startswith('GLIBC_') and symbol != 'GLIBC_ABI_DT_RELR':
            if tuple(map(int, symbol[6:].split('.'))) > tuple(map(int, APP_LIMIT[target].split('.'))):
                raise ValueError(f'Application exceeds {target} ABI: {symbol}')
    if arch == 'x86_64':
        legacy.elf_info(app_copy, profile == 'arch')
    distribution.stage_runtime(target, inputs / 'runtime', output / 'layout')
    report = loader_report(output)
    (output / 'elf-report.json').write_text(json.dumps(report, indent=2) + '\n')
    (materials / 'receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True) + '\n')


def verify(target, candidate, source_commit):
    receipt = json.loads((candidate / 'materials/receipt.json').read_text())
    if receipt['target'] != target or receipt['source_commit'] != source_commit:
        raise ValueError('Candidate source or target mismatch')
    copies = receipt.get('build_output_copies')
    if not isinstance(copies, dict):
        raise ValueError('Candidate build output copy diagnostics missing')
    for role, filename, hash_key in (
        ('application', 'sonante', 'application_sha256'),
        ('probe', 'probe', 'probe_sha256'),
    ):
        path = candidate / filename
        legacy.checked_file(path)
        record = copies.get(role, {})
        if (record.get('source_type') != 'regular' or record.get('source_nlink', 0) < 1
                or record.get('copy_type') != 'regular' or record.get('copy_nlink') != 1
                or record.get('sha256') != receipt.get(hash_key)
                or legacy.digest(path) != receipt.get(hash_key)):
            raise ValueError(f'Candidate {role} copy identity mismatch')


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
