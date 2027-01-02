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
import tempfile

import distribution_packages as distribution

legacy = importlib.import_module('complete-packages')
ROOT = distribution.ROOT
# Reused runtime source and dependency pins, not an approval of a new build. A version
# whose engines changed brings its own pins; the others reuse the 0.8.2 ones.
INPUT_LEDGER = ROOT / 'packaging' / f'distribution-{distribution.VERSION}' / 'inputs-ledger.json'
if not INPUT_LEDGER.is_file():
    INPUT_LEDGER = ROOT / 'packaging/distribution-0.8.2/REDISTRIBUTION-02-RECEIPTS-DRAFT.json'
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


def loader_report(root, runtime_root=None):
    runtime_root = (runtime_root or root).resolve()
    camilla_lib = runtime_root / 'lib/camilla'
    env_base = dict(os.environ)
    for key in ('LD_LIBRARY_PATH', 'LD_PRELOAD', 'LD_AUDIT'):
        env_base.pop(key, None)
    errors = []
    manifest_file = runtime_root / 'manifest.json'
    manifest = json.loads(manifest_file.read_bytes()) if manifest_file.is_file() else {}
    x86 = manifest.get('target') == 'x86_64-unknown-linux-gnu'
    eq_lib = runtime_root / 'lib/homologation-eq'
    report = {}
    for path in sorted(root.rglob('*')):
        if not path.is_file():
            continue
        with path.open('rb') as stream:
            if stream.read(4) != b'\x7fELF':
                continue
        resolved_path = path.resolve()
        relative = (resolved_path.relative_to(runtime_root)
                    if resolved_path.is_relative_to(runtime_root) else None)
        camilla = relative is not None and (
            relative == Path('camilladsp') or relative.parts[:2] in (
                ('lib', 'camilla'), ('lib', 'pipewire-0.3'), ('lib', 'spa-0.2')))
        env = dict(env_base)
        mpd_module = (relative is not None and relative.parent == Path('lib')
                      and relative.name.startswith('libpipewire-module-'))
        section = relative.parts[:2] if relative is not None else ()
        eq = x86 and (relative == Path('mpd-eq') or section == ('lib', 'homologation-eq'))
        private = runtime_root / 'lib'
        expected_dirs = [private]
        if camilla:
            expected_dirs = [camilla_lib]
            if x86 and section == ('lib', 'pipewire-0.3'):
                # The installed RUNPATH is absolute. Resolve its staged counterpart.
                expected_dirs.append(runtime_root / 'lib/pipewire-0.3')
            env['LD_LIBRARY_PATH'] = ':'.join(map(str, expected_dirs))
        elif eq:
            expected_dirs = [eq_lib, private]
            if section == ('lib', 'homologation-eq'):
                # Standalone EQ DSOs do not inherit the executable's DT_RPATH.
                env['LD_LIBRARY_PATH'] = str(eq_lib)
        elif mpd_module or (x86 and relative is not None and relative.parent == Path('lib')):
            # Standalone ldd lacks the MPD parent's inherited DT_RPATH.
            env['LD_LIBRARY_PATH'] = str(private)
        engines = {Path('mpd-direct'), Path('mpd-eq'), Path('camilladsp')}
        flags = ['-r'] if x86 and relative in engines else []
        result = subprocess.run(['ldd', *flags, path.absolute()], env=env, text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        output = result.stdout
        if result.returncode or 'not found' in output or 'undefined symbol' in output:
            errors.append(f'{path}: ldd status={result.returncode}\n{output}')
        if relative is not None:
            for name, resolved in re.findall(r'^\s*(\S+) => (/\S+)', output, re.M):
                expected = next((directory / name for directory in expected_dirs
                                 if (directory / name).is_file()), None)
                # MPD uses embedded ELF search paths. Camilla and its plugins
                # inherit only the Camilla library directory from the supervisor.
                actual = Path(resolved).resolve()
                equivalent_pipewire = (camilla and name == 'libpipewire-0.3.so.0'
                    and actual == runtime_root / 'lib' / name and expected is not None
                    and legacy.digest(actual) == legacy.digest(expected))
                # The EQ curl's own RUNPATH selects Fedora's system SSH2 provider.
                eq_system_ssh2 = eq_system_ssh2_from_system_rpm(
                    eq, name, actual, runtime_root)
                if (expected is not None and actual != expected.resolve()
                        and not equivalent_pipewire and not eq_system_ssh2):
                    errors.append(f'{path}: {name} resolved to {resolved}, expected {expected}')
        try:
            report[str(path.relative_to(root))] = {
                'loader': output, 'context': 'camilla' if camilla else 'mpd' if mpd_module else 'default',
                'dynamic': legacy.run('readelf', '-dW', path),
                'versions': legacy.run('readelf', '-VW', path),
            }
        except subprocess.CalledProcessError as error:
            errors.append(f'{path}: {error}')
    if errors:
        raise ValueError('ELF dependency validation failed:\n' + '\n'.join(errors))
    return report


def rpm_owns_system_libssh2(actual):
    try:
        owner = subprocess.run(
            ['rpm', '-qf', '--qf', '%{NAME}\\n', str(actual)], text=True,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    except OSError:
        return False
    return owner.returncode == 0 and set(owner.stdout.splitlines()) == {'libssh2'}


def eq_system_ssh2_from_system_rpm(eq, name, actual, runtime_root):
    if not eq or name != 'libssh2.so.1' or actual.is_relative_to(runtime_root):
        return False
    in_usr_lib = actual.is_relative_to(Path('/usr/lib'))
    in_usr_lib64 = actual.is_relative_to(Path('/usr/lib64'))
    if not (in_usr_lib or in_usr_lib64):
        return False
    # Jammy retains the existing /usr/lib exception. Fedora paths must be
    # owned by the system libssh2 RPM; private Sonante files never qualify.
    if Path('/etc/fedora-release').is_file():
        return rpm_owns_system_libssh2(actual)
    return in_usr_lib and not in_usr_lib64


RUNTIME_PATH = Path('usr/lib/sonante/runtimes/v1')


def declared_arm64_depends(reviewed):
    """The repository-owned ARM64 Depends line for versions that need the system libpipewire.

    It must be exactly the reviewed input line plus the system provider, so the
    historical reviewed ledger stays the single source of every other dependency."""
    provider = distribution.ARM64_SYSTEM_PIPEWIRE[distribution.VERSION]
    path = legacy.checked_file(ROOT / 'packaging' / f'distribution-{distribution.VERSION}' / 'deb-depends-arm64.txt')
    declared = path.read_text().strip()
    if declared != f"{reviewed['deb_depends']}, {provider}":
        raise ValueError('ARM64 Depends must be the reviewed line plus ' + provider)
    return declared


def reviewed_deb_dependencies(target, inputs, reviewed):
    path = legacy.checked_file(inputs / 'deb-depends.txt')
    depends = path.read_text().strip()
    if not re.match(r'[a-z0-9]', depends):
        raise ValueError('Expected a DEB package relationship')
    if target == 'deb-arm64' and distribution.VERSION in distribution.ARM64_SYSTEM_PIPEWIRE:
        declared = declared_arm64_depends(reviewed)
        # The pinned input archive carries either the reviewed line or the declared one.
        if depends not in (declared, reviewed['deb_depends']):
            raise ValueError('Input deb-depends.txt differs from the reviewed ARM64 Depends')
        depends = declared
    distribution.validate_deb_dependencies(target, {
        'deb_depends': depends,
        'alsa_card_profile_package': reviewed.get('alsa_card_profile_package'),
    })
    return depends


def provision_deb(target, inputs):
    ledger = json.loads(INPUT_LEDGER.read_text())
    depends = reviewed_deb_dependencies(target, inputs, ledger['targets'][target])
    def inventory():
        result = legacy.run('dpkg-query', '-W', '-f=${binary:Package}\t${Version}\n')
        return dict(row.split('\t', 1) for row in result.splitlines())
    before = inventory()
    subprocess.run(['apt-get', 'update'], check=True)
    subprocess.run(['apt-get', '-y', '--no-install-recommends', '--no-remove',
                    'satisfy', depends], check=True)
    after = inventory()
    for name, version in sorted(after.items()):
        if before.get(name) != version:
            print(f'{name}: {before.get(name, "new")} -> {version}')


def stage_inputs(target, inputs, output):
    arch, profile = distribution.TARGETS[target]
    descriptor, manifest = distribution.runtime.descriptor(arch, profile)
    ledger = json.loads(INPUT_LEDGER.read_text())
    reviewed = ledger['targets'][target]
    output.mkdir()
    materials = output / 'materials'
    materials.mkdir()
    receipt = {
        'schema': 1, 'version': distribution.VERSION, 'target': target, 'manifest_sha256': hashlib.sha256(descriptor).hexdigest(),
        'binaries': manifest['binaries'],
        'materials': reviewed['materials'], 'source_archives': reviewed['source_archives'],
        'notices': reviewed['notices'],
    }
    for name in receipt['materials']:
        shutil.copyfile(inputs / 'materials' / name, materials / name)
    distribution.validate_materials(receipt, materials, target, receipt['manifest_sha256'],
                                    manifest['binaries'], legacy)
    if target.startswith('deb-'):
        receipt['deb_depends'] = reviewed_deb_dependencies(target, inputs, reviewed)
        if target == 'deb-arm64':
            receipt['alsa_card_profile_package'] = reviewed['alsa_card_profile_package']
    else:
        baseline_target = 'fedora' if target.startswith('rpm-') else 'arch'
        pin = json.loads((ROOT / 'packaging/complete-packages.json').read_text())['packages'][baseline_target]
        legacy.checked_file(inputs / 'baseline', pin)
        shutil.copyfile(inputs / 'baseline', output / 'baseline')
    distribution.stage_runtime(target, inputs / 'runtime', output / 'layout')
    return arch, profile, descriptor, receipt


def preflight(target, inputs, output):
    output.mkdir()
    staged = output / 'staged'
    _, _, _, receipt = stage_inputs(target, inputs, staged)
    # Material delivery is checked before any application exists. Keep this
    # explicitly distinct from the final phase-A approval receipt.
    receipt['receipt_kind'] = 'preflight-materials-only'
    (staged / 'materials/preflight-receipt.json').write_text(
        json.dumps(receipt, indent=2, sort_keys=True) + '\n')
    report = loader_report(staged / 'layout' / RUNTIME_PATH)
    (staged / 'elf-report.json').write_text(json.dumps(report, indent=2) + '\n')
    archive = output / 'transport.tar'
    subprocess.run(['tar', '-C', staged, '-cf', archive, '.'], check=True)
    restored = output / 'restored'
    unpack(archive, restored)
    def inventory(root):
        return {path.relative_to(root): (legacy.digest(path), path.stat().st_mode & 0o111)
                for path in root.rglob('*') if path.is_file()}
    if inventory(staged) != inventory(restored):
        raise ValueError('Distribution transport changed staged files')
    print(f'Preflight {target}: {len(report)} ELFs resolved and transport verified')


def finalize_candidate(candidate, image, run_id, archive, runner_uid, runner_gid):
    candidate = Path(candidate)
    archive = Path(archive)
    if not re.fullmatch(r'[a-zA-Z0-9./:_-]+@sha256:[0-9a-f]{64}', image):
        raise ValueError('Invalid build image identity')
    if not re.fullmatch(r'[1-9][0-9]*', str(run_id)):
        raise ValueError('Invalid workflow run identity')
    for name, value in (('image.txt', image), ('run-id.txt', str(run_id))):
        path = candidate / name
        with path.open('x') as stream:
            stream.write(value + '\n')
        path.chmod(0o644)
    subprocess.run(['tar', '-C', candidate, '-cf', archive, '.'], check=True)
    archive.chmod(0o644)
    legacy.checked_file(archive)
    verify_runner_access(candidate, archive, int(runner_uid), int(runner_gid))
    print(f'Candidate transport SHA-256: {legacy.digest(archive)}')


def verify_runner_access(candidate, archive, uid, gid):
    if uid <= 0 or gid < 0 or os.geteuid() != 0:
        raise ValueError('Permission-boundary check requires root and an unprivileged runner identity')
    pid = os.fork()
    if pid == 0:
        try:
            os.setgroups([])
            os.setgid(gid)
            os.setuid(uid)
            with Path(archive).open('rb') as stream:
                stream.read(1)
            try:
                (Path(candidate) / '.runner-write-check').touch(exist_ok=False)
            except PermissionError:
                os._exit(0)
            os._exit(3)
        except BaseException:
            os._exit(4)
    _, status = os.waitpid(pid, 0)
    if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
        raise ValueError('Runner cannot read transport or can write container-owned candidate')


def preflight_container_boundary(runner_uid, runner_gid):
    with tempfile.TemporaryDirectory(prefix='sonante-boundary-', dir='/work') as temporary:
        root = Path(temporary)
        os.chown(root, runner_uid, runner_gid)
        root.chmod(0o700)
        candidate = root / 'candidate'
        candidate.mkdir(mode=0o755)
        (candidate / 'sonante').write_bytes(b'diagnostic-fixture')
        (candidate / 'sonante').chmod(0o644)
        archive = root / 'candidate.tar'
        finalize_candidate(candidate, 'ghcr.io/example/build@sha256:' + 'a' * 64,
                           '1', archive, runner_uid, runner_gid)
        extracted = root / 'extracted'
        unpack(archive, extracted)
        if (extracted / 'sonante').read_bytes() != b'diagnostic-fixture':
            raise ValueError('Runner boundary fixture transport mismatch')


def prepare(target, inputs, output, app, probe, commit):
    arch, profile, descriptor, receipt = stage_inputs(target, inputs, output)
    app_copy = output / 'sonante'
    probe_copy = output / 'probe'
    copies = {
        'application': copy_build_output(app, app_copy, 'application'),
        'probe': copy_build_output(probe, probe_copy, 'probe'),
    }
    receipt.update(receipt_kind='phase-a-build', application_sha256=copies['application']['sha256'],
                   probe_sha256=copies['probe']['sha256'], source_commit=commit,
                   build_output_copies=copies)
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
    report = loader_report(output, output / 'layout' / RUNTIME_PATH)
    (output / 'elf-report.json').write_text(json.dumps(report, indent=2) + '\n')
    (output / 'materials/receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True) + '\n')


def verify(target, candidate, source_commit):
    receipt = json.loads((candidate / 'materials/receipt.json').read_text())
    if receipt['target'] != target or receipt['source_commit'] != source_commit:
        raise ValueError('Candidate source or target mismatch')
    if receipt.get('version') != distribution.VERSION or receipt.get('receipt_kind') != 'phase-a-build':
        raise ValueError('Candidate build receipt version or kind mismatch')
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
        ('provision-deb', provision_deb, [('target', str), ('inputs', Path)]),
        ('preflight', preflight, [('target', str), ('inputs', Path), ('output', Path)]),
        ('finalize', finalize_candidate,
         [('candidate', Path), ('image', str), ('run_id', str), ('archive', Path),
          ('runner_uid', int), ('runner_gid', int)]),
        ('preflight-container-boundary', preflight_container_boundary,
         [('runner_uid', int), ('runner_gid', int)]),
        ('prepare', prepare, [('target', str), ('inputs', Path), ('output', Path),
                              ('app', Path), ('probe', Path), ('commit', str)]),
        ('verify', verify, [('target', str), ('candidate', Path), ('source_commit', str)]),
        ('installed', lambda root: print(json.dumps(loader_report(root), indent=2)), [('root', Path)]),
        ('deliver-materials', lambda receipt, packages, delivery:
         distribution.copy_delivery_materials(receipt, packages, delivery, legacy),
         [('receipt', Path), ('packages', Path), ('delivery', Path)]),
    ):
        command = commands.add_parser(name)
        command.set_defaults(function=function, names=[key for key, _ in arguments])
        for key, kind in arguments:
            command.add_argument(key, type=kind)
    args = parser.parse_args()
    args.function(*(getattr(args, key) for key in args.names))


if __name__ == '__main__':
    main()
