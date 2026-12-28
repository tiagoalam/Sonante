#!/usr/bin/env python3
"""Assemble complete Linux installers from a clean checkout and its CI binaries.

Pinned public installers supply unchanged runtimes/licenses, never an application.
No application, audio engine, package installation or user profile is executed.
"""
import argparse
from contextlib import contextmanager
import gzip
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
RUNTIME = 'usr/lib/sonante/runtimes/v1/'
MAX_FILE = 128 * 1024 * 1024
MAX_PAYLOAD = 400 * 1024 * 1024
VARIANTS = ('ubuntu', 'fedora', 'arch')
MPD_DIRECT_BASELINE_SHA256 = '7bf2a6c96fad672ee6a056335c1b8054a71107975c637b76f549751b43d0d4b1'
MPD_DIRECT_DOP_SHA256 = '63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc'
DOP_SOURCE_SIDECAR = {
    'filename': 'runtime-source-materials-consumer-clock-dop-tail.tar.zst',
    'sha256': '3dcc805de5a31a6522e23d5cc5e01c4cf574d6d7f59f8d0062c42fc2a30ed96a',
    'bytes': 261809589,
    'delivery': 'private-runtime-bundle',
}
# Exact Ubuntu Jammy package inputs used only for the Ubuntu/Arch compatibility
# overlay. These fixed origins and hashes prevent a profile edit from silently
# changing the copied ABI payload.
COMPATIBILITY_INPUT_PINS = {
    'libshout3_2.4.5-1build3_amd64.deb': {
        'url': 'https://us.archive.ubuntu.com/ubuntu/pool/main/libs/libshout/libshout3_2.4.5-1build3_amd64.deb',
        'sha256': 'f86e092281d9bb7083aeea388d0830a15fec24b29ec26f17cc63e879f1fce5c7',
        'bytes': 54468,
    },
    'libssh2-1_1.10.0-3ubuntu0.1_amd64.deb': {
        'url': 'https://snapshot.ubuntu.com/ubuntu/20260922T090000Z/pool/universe/libs/libssh2/libssh2-1_1.10.0-3ubuntu0.1_amd64.deb',
        'sha256': '349febf164139d7b0433e16cfb91b763bc1a87c806b1fa9e584ac57e827f9d71',
        'bytes': 109942,
    },
    'libsndio7.0_1.8.1-1.1_amd64.deb': {
        'url': 'https://us-east-1.clouds.archive.ubuntu.com/ubuntu/ubuntu/pool/universe/s/sndio/libsndio7.0_1.8.1-1.1_amd64.deb',
        'sha256': '80cde4ad8d384bf34022b0b40071081c8a211fdca2edd81ca310eb99b46ef742',
        'bytes': 29346,
    },
    'libtheora0_1.1.1+dfsg.1-15ubuntu4_amd64.deb': {
        'url': 'https://archive.ubuntu.com/ubuntu/pool/main/libt/libtheora/libtheora0_1.1.1+dfsg.1-15ubuntu4_amd64.deb',
        'sha256': '549485bfe7ad431b387aa084fd0e088b025feb3dcdb77a5a1d130b29a62875dd',
        'bytes': 209030,
    },
}
# No new application SONAME is implicitly approved for any distribution.
REVIEWED_NEW_NEEDED = {
    'ubuntu': frozenset(),
    'fedora': frozenset(),
    'arch': frozenset(),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def verify_application_needed(variant, needed, previous_needed):
    require(variant in REVIEWED_NEW_NEEDED, 'Unknown package variant: ' + str(variant))
    new = set(needed) - set(previous_needed)
    unreviewed = new - REVIEWED_NEW_NEEDED[variant]
    require(not unreviewed,
            'Unreviewed application ELF dependencies for ' + variant
            + '; candidate=' + ','.join(sorted(needed))
            + '; baseline=' + ','.join(sorted(previous_needed))
            + '; new=' + ','.join(sorted(new))
            + '; rejected=' + ','.join(sorted(unreviewed))
            + '; reviewed=' + ','.join(sorted(REVIEWED_NEW_NEEDED[variant])))


def verify_openssl3(needed, version_info):
    required = {'libcrypto.so.3', 'libssl.so.3'}
    require(required <= set(needed),
            'Application must require both OpenSSL 3 SONAMEs; needed=' + ','.join(sorted(needed)))
    require(not ({'libcrypto.so.4', 'libssl.so.4'} & set(needed)),
            'Application must not require OpenSSL 4')
    versions = set(re.findall(r'\bOPENSSL_[A-Za-z0-9_.]+', version_info))
    parsed = []
    for value in versions:
        match = re.fullmatch(r'OPENSSL_(\d+(?:\.\d+)+)', value)
        require(match is not None, 'Unclassified OpenSSL symbol ABI: ' + value)
        parsed.append(tuple(map(int, match.group(1).split('.'))))
    require(bool(parsed) and max(parsed) <= (3, 5, 9),
            'Application exceeds the OpenSSL 3.5.9 compatibility ABI; found='
            + ','.join(sorted(versions)))


def digest(path, algorithm='sha256'):
    value = hashlib.new(algorithm)
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            value.update(block)
    return value.hexdigest()


def safe_name(raw):
    require(isinstance(raw, str) and 0 < len(raw) <= 4096
            and not re.search(r'[\\\x00-\x1f\x7f]', raw), 'Invalid archive path')
    path = PurePosixPath(raw)
    require(not path.is_absolute() and '..' not in path.parts, 'Archive traversal')
    return str(path)


def checked_file(path, expected=None):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, 'Expected a regular input file')
    if expected is not None:
        require(info.st_size == expected['bytes'] and digest(path) == expected['sha256'],
                'Pinned input size/SHA256 mismatch: ' + path.name)
    return path


def approved_input(entry):
    name = safe_name(entry.get('filename'))
    if name == DOP_SOURCE_SIDECAR['filename']:
        return all(entry.get(key) == value for key, value in DOP_SOURCE_SIDECAR.items())
    pin = COMPATIBILITY_INPUT_PINS.get(name)
    if pin:
        return all(entry.get(key) == value for key, value in pin.items())
    expected_release = 'https://github.com/tiagoalam/Sonante/releases/download/v0.5.5/' + name
    return entry.get('url') == expected_release


@contextmanager
def archive_stream(command):
    with subprocess.Popen(command, stdout=subprocess.PIPE) as child:
        try:
            yield child.stdout
            while child.stdout.read(1024 * 1024):
                pass
            require(child.wait() == 0, 'Archive reader failed')
        finally:
            if child.poll() is None:
                child.kill()
            child.wait()


def package_command(path, variant):
    return (['dpkg-deb', '--fsys-tarfile', str(path)] if variant == 'ubuntu'
            else ['bsdtar', '-cf', '-', '--format=gnutar', '@' + str(path)])


def read_payload(stream, stage=None, arch=False):
    """Verify actual encoded members; never let tar extract links or special files."""
    files, metadata, seen = {}, {}, set()
    total = 0
    with tarfile.open(fileobj=stream, mode='r|') as archive:
        for item in archive:
            name = safe_name(item.name)
            require(name not in seen, 'Duplicate package entry')
            seen.add(name)
            require(item.uid == item.gid == 0 and not item.mode & 0o7022,
                    'Unsafe package ownership/mode')
            extra = arch and name in {'.PKGINFO', '.MTREE'}
            require(name in {'.', 'usr'} or name.startswith('usr/') or extra,
                    'Unexpected package path')
            if item.isdir():
                require(not extra, 'Invalid Arch metadata')
                if stage and name != '.':
                    (stage / name).mkdir(parents=True, exist_ok=True)
                    (stage / name).chmod(0o755)
                continue
            require(item.isfile() and 0 <= item.size <= MAX_FILE, 'Links/special or oversized file')
            total += item.size
            require(total <= MAX_PAYLOAD, 'Package exceeds payload bound')
            source = archive.extractfile(item)
            value = hashlib.sha256()
            size = 0
            target = None
            data = bytearray() if extra else None
            if stage and not extra:
                path = stage / name
                path.parent.mkdir(parents=True, exist_ok=True)
                target = path.open('xb')
            try:
                for block in iter(lambda: source.read(1024 * 1024), b''):
                    size += len(block)
                    value.update(block)
                    if target:
                        target.write(block)
                    if data is not None:
                        require(size <= 1024 * 1024, 'Oversized Arch metadata')
                        data.extend(block)
            finally:
                if target:
                    target.close()
            require(size == item.size, 'Truncated package file')
            entry = {'sha256': value.hexdigest(), 'bytes': size, 'mode': item.mode}
            if extra:
                metadata[name] = {'entry': entry, 'data': bytes(data)}
            else:
                files[name] = entry
                if stage:
                    (stage / name).chmod(item.mode)
    return files, metadata


def inspect_package(path, variant, stage=None):
    with archive_stream(package_command(path, variant)) as stream:
        return read_payload(stream, stage, variant == 'arch')


def fetch_input(entry, directory, runtime_bundles=None):
    name = safe_name(entry['filename'])
    require(PurePosixPath(name).name == name, 'Input filename must be a basename')
    require(approved_input(entry), 'Unapproved runtime input origin or pin')
    target = directory / name
    if entry.get('delivery') == 'private-runtime-bundle':
        require(runtime_bundles is not None,
                'The pinned DoP source sidecar must be supplied with the private runtime bundles')
        source = checked_file(Path(runtime_bundles) / name, entry)
        shutil.copyfile(source, target)
        target.chmod(0o644)
        return checked_file(target, entry)
    if target.exists() or target.is_symlink():
        return checked_file(target, entry)
    temporary = directory / (name + '.part')
    require(not temporary.exists() and not temporary.is_symlink(), 'Interrupted download retained; use a fresh inputs directory')
    request = urllib.request.Request(entry['url'], headers={'User-Agent': 'Sonante-complete-packages/1'})
    with urllib.request.urlopen(request, timeout=60) as response, temporary.open('xb') as output:
        require(response.geturl().startswith('https://'), 'Insecure download redirect')
        size = 0
        for block in iter(lambda: response.read(1024 * 1024), b''):
            size += len(block)
            require(size <= entry['bytes'], 'Download exceeds pinned size')
            output.write(block)
    checked_file(temporary, entry)
    temporary.rename(target)
    return target


def verify_checksums(directory, filename):
    rows = checked_file(directory / filename).read_text().splitlines()
    require(bool(rows), 'Missing candidate checksums')
    names = set()
    for row in rows:
        parts = row.split(None, 1)
        require(len(parts) == 2 and re.fullmatch('[a-f0-9]{64}', parts[0]), 'Malformed candidate checksum')
        name = safe_name(parts[1].lstrip('*'))
        require(PurePosixPath(name).name == name and name not in names, 'Unsafe/duplicate checksum filename')
        names.add(name)
        require(digest(checked_file(directory / name)) == parts[0], 'Candidate checksum mismatch')
    return names


def source_material_records(sources):
    """Validate and normalize the required provenance contract for external sources."""
    require(isinstance(sources, list) and sources, 'Missing corresponding source materials')
    rows = []
    for entry in sources:
        require(isinstance(entry, dict), 'Invalid corresponding source record')
        name = safe_name(entry.get('filename'))
        require(PurePosixPath(name).name == name, 'Source material filename must be a basename')
        if name == DOP_SOURCE_SIDECAR['filename']:
            require(all(entry.get(key) == value for key, value in DOP_SOURCE_SIDECAR.items()),
                    'Unapproved DoP corresponding-source sidecar identity')
            rows.append({key: DOP_SOURCE_SIDECAR[key]
                         for key in ('filename', 'sha256', 'bytes', 'delivery')})
            continue
        expected_url = 'https://github.com/tiagoalam/Sonante/releases/download/v0.5.5/' + name
        pin = COMPATIBILITY_INPUT_PINS.get(name)
        if pin is not None:
            require(all(entry.get(key) == value for key, value in pin.items()),
                    'Unapproved corresponding source origin or pin')
            expected_url = pin['url']
        else:
            require(entry.get('url') == expected_url, 'Unapproved corresponding source origin')
        require(re.fullmatch('[a-f0-9]{64}', str(entry.get('sha256', ''))) is not None,
                'Malformed corresponding source checksum')
        require(type(entry.get('bytes')) is int and 0 < entry['bytes'] <= MAX_FILE * 8,
                'Invalid corresponding source size')
        rows.append({'filename': name, 'url': expected_url, 'sha256': entry['sha256'],
                     'bytes': entry['bytes']})
    return rows


def compatibility_specs(inputs, variant):
    """Return only reviewed libraries for this output profile and verify their source pins."""
    rows = inputs.get('compatibility_libraries', [])
    require(isinstance(rows, list), 'Invalid compatibility library records')
    sources = {row.get('filename'): row for row in inputs.get('sources', []) if isinstance(row, dict)}
    selected = []
    seen_runtime, seen_sources = set(), set()
    for entry in rows:
        require(isinstance(entry, dict), 'Invalid compatibility library record')
        name = safe_name(entry.get('filename'))
        require(name in COMPATIBILITY_INPUT_PINS and approved_input(entry),
                'Compatibility library source is not a pinned Ubuntu package')
        require(set(entry.get('variants', [])) == {'ubuntu', 'arch'},
                'Compatibility libraries are restricted to Ubuntu and Arch')
        source = sources.get(name)
        require(source is not None and all(source.get(key) == entry.get(key)
                                           for key in ('filename', 'url', 'sha256', 'bytes')),
                'Compatibility input differs from corresponding source materials')
        for field in ('runtime_path', 'license_destination', 'archive_library', 'license_source'):
            value = safe_name(entry.get(field))
            require(not value.startswith('/') and '..' not in PurePosixPath(value).parts,
                    'Unsafe compatibility library path')
        require(re.fullmatch(r'lib[a-zA-Z0-9_.+-]+\.so(?:\.\d+)+', entry.get('soname', '')),
                'Invalid compatibility library SONAME')
        require(re.fullmatch('[a-f0-9]{64}', entry.get('library_sha256', ''))
                and re.fullmatch('[a-f0-9]{64}', entry.get('license_sha256', '')),
                'Invalid compatibility library/license hash')
        require(entry['runtime_path'] not in seen_runtime and name not in seen_sources,
                'Duplicate compatibility library identity')
        seen_runtime.add(entry['runtime_path']); seen_sources.add(name)
        if variant in entry['variants']:
            selected.append(entry)
    require(variant == 'fedora' or len(selected) == len(COMPATIBILITY_INPUT_PINS),
            'Incomplete Ubuntu/Arch compatibility library set')
    require(variant != 'fedora' or not selected, 'Fedora compatibility profile must remain unchanged')
    required_names = {entry['filename'] for entry in selected}
    declared = set(inputs.get('sources_by_variant', {}).get(variant, []))
    require(required_names <= declared, 'Compatibility packages are absent from variant source materials')
    return selected


def write_source_materials_manifest(output, sources, verified_inputs):
    """Record hash-pinned source inputs without duplicating large downloads."""
    rows = source_material_records(sources)
    for entry in rows:
        checked_file(verified_inputs / entry['filename'], entry)
    manifest = {'schema': 1,
                'delivery': 'Each source input is pinned by SHA256 and byte length; the DoP runtime source sidecar is supplied with the private runtime bundle.',
                'sources': rows}
    path = output / 'SOURCE-MATERIALS.json'
    path.write_text(json.dumps(manifest, indent=2) + '\n')
    return path.name


def extract_application(package, variant, output):
    found = False
    with archive_stream(package_command(package, variant)) as stream:
        with tarfile.open(fileobj=stream, mode='r|') as archive:
            for item in archive:
                name = safe_name(item.name)
                if name != 'usr/bin/sonante':
                    continue
                require(not found and item.isfile() and 0 < item.size <= MAX_FILE,
                        'Missing/duplicate/invalid CI application')
                with output.open('xb') as target:
                    shutil.copyfileobj(archive.extractfile(item), target)
                found = True
    require(found, 'CI package has no application')
    output.chmod(0o755)
    return output


def run(*args):
    return subprocess.check_output([str(v) for v in args], text=True)


def elf_info(path, arch_application=False):
    header = run('readelf', '-h', path)
    require('ELF64' in header and 'X86-64' in header, 'Expected ELF64 x86_64')
    dynamic, versions = run('readelf', '-d', path), run('readelf', '--version-info', path)
    require('GLIBC_PRIVATE' not in versions, 'Private GLIBC ABI')
    result = {}
    for namespace, limit in [('GLIBC', (2, 35)), ('GLIBCXX', (3, 4, 30)), ('CXXABI', (1, 3, 13))]:
        names = set(re.findall(r'\b' + namespace + r'_[A-Za-z0-9_.]+', versions))
        if namespace == 'GLIBC' and 'GLIBC_ABI_DT_RELR' in names:
            names.remove('GLIBC_ABI_DT_RELR')
            names.add('GLIBC_2.36')
        require(all(re.fullmatch(namespace + r'_\d+(?:\.\d+)+', value) for value in names), 'Unknown symbol ABI')
        values = [tuple(map(int, value.split('_', 1)[1].split('.'))) for value in names]
        if values:
            highest = max(values)
            ceiling = (2, 43) if arch_application and namespace == 'GLIBC' else limit
            require(highest <= ceiling, 'ELF exceeds ABI ceiling: ' + namespace + '_' + '.'.join(map(str, highest)))
            result[namespace] = '.'.join(map(str, highest))
    return result, set(re.findall(r'\(NEEDED\).*?\[([^\]]+)\]', dynamic))


def verify_runtime(stage, descriptor):
    pins = json.loads(descriptor)
    require(pins['schema'] == 2 and pins['install_root'] == '/' + RUNTIME.rstrip('/'), 'Unsupported runtime manifest')
    runtime = stage / RUNTIME
    require((runtime / 'manifest.json').read_bytes() == descriptor, 'Installed/compiled descriptor mismatch')
    expected = dict(pins['binaries'])
    for group in pins['resources'].values():
        for name, sha in group.items():
            require(name not in expected or expected[name] == sha, 'Conflicting runtime pins')
            expected[name] = sha
    actual = {str(p.relative_to(runtime)) for p in runtime.rglob('*') if p.is_file()}
    require(actual == set(expected) | {'manifest.json'}, 'Incomplete/extra runtime files')
    for name, sha in expected.items():
        path = checked_file(runtime / safe_name(name))
        require(digest(path) == sha, 'Runtime hash mismatch')
        require(path.stat().st_mode & 0o7777 == (0o755 if name in pins['binaries'] else 0o644), 'Runtime mode mismatch')


def descriptor_files(descriptor):
    pins = json.loads(descriptor)
    files = dict(pins['binaries'])
    for resources in pins['resources'].values():
        for name, sha in resources.items():
            require(name not in files or files[name] == sha, 'Conflicting runtime resource hashes')
            files[name] = sha
    files['manifest.json'] = hashlib.sha256(descriptor).hexdigest()
    return files


def verify_runtime_payload_manifest(stage, descriptor, payload):
    """Check the final admitted runtime profile and its pinned documentation."""
    pins = descriptor_files(descriptor)
    runtime = stage / RUNTIME
    expected_paths = {RUNTIME + name for name in pins}
    payload_paths = {name for name in payload if name.startswith(RUNTIME)}
    actual_paths = {str(path.relative_to(stage)) for path in runtime.rglob('*') if path.is_file()}
    require(actual_paths == expected_paths and payload_paths == expected_paths,
            'Runtime payload manifest file set differs from the admitted profile')
    checked_paths = expected_paths
    license_root = 'usr/share/licenses/sonante/runtimes/'
    expected_licenses = {str(path.relative_to(stage)) for path in (stage / license_root).rglob('*') if path.is_file()}
    payload_licenses = {name for name in payload if name.startswith(license_root)}
    require(expected_licenses == payload_licenses,
            'Runtime license payload file set differs from its profile manifest')
    checked_paths |= expected_licenses
    for name in ('usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt',
                 'usr/share/doc/sonante/runtime-inventory.json'):
        require(name in payload, 'Runtime payload manifest omits ' + name)
        checked_paths.add(name)
    for name in checked_paths:
        entry = payload.get(name)
        require(isinstance(entry, dict), 'Runtime payload manifest omits ' + name)
        path = stage / safe_name(name)
        require(path.is_file() and entry.get('sha256') == digest(path)
                and entry.get('bytes') == path.stat().st_size
                and entry.get('mode') == (path.stat().st_mode & 0o7777),
                'Runtime payload manifest hash/size/mode mismatch: ' + name)
        if name.startswith(RUNTIME):
            relative = name[len(RUNTIME):]
            require(entry['sha256'] == pins[relative],
                    'Runtime payload hash differs from the admitted descriptor: ' + name)


def verify_runtime_candidate_bundle(stage, descriptor, sources):
    """Require a separately staged, complete private runtime matching the target pins."""
    stage = Path(stage)
    require(stage.is_dir() and not stage.is_symlink(), 'Private runtime candidate stage missing')
    verifier_path = ROOT / 'scripts/verify-private-runtime-stage.py'
    spec = importlib.util.spec_from_file_location('verify_private_runtime_candidate', verifier_path)
    verifier = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(verifier)
    verifier.verify(stage)
    verify_runtime(stage, descriptor)
    inventory = json.loads((stage / 'usr/share/doc/sonante/runtime-inventory.json').read_text())
    sidecars = [inventory['source_sidecar'], *inventory.get('additional_source_sidecars', [])]
    for sidecar in sidecars:
        require(any(all(source.get(key) == sidecar.get(key) for key in ('filename', 'sha256', 'bytes'))
                    for source in sources), 'Runtime source sidecar is absent from packaged source inputs')
    return stage / RUNTIME / 'mpd-direct'


def compatibility_package_members(package, entry):
    """Read two pinned regular files from a .deb without extracting links or special files."""
    checked_file(package, entry)
    fields = run('dpkg-deb', '-f', package)
    def field(name):
        match = re.search(r'(?m)^' + re.escape(name) + r':\s*(.+)$', fields)
        require(match is not None, 'Compatibility package lacks ' + name)
        return match.group(1).strip()
    require(field('Package') == entry['package'] and field('Version') == entry['version'],
            'Compatibility package identity mismatch')
    require(field('Architecture') == 'amd64', 'Compatibility package architecture mismatch')
    source = field('Source')
    source_match = re.fullmatch(r'([a-z0-9+.-]+)(?:\s+\(([^()]+)\))?', source)
    require(source_match is not None and source_match.group(1) == entry['source_package'],
            'Compatibility source package mismatch')
    require(source_match.group(2) in (None, entry['source_version']),
            'Compatibility source version mismatch')
    wanted = {entry['archive_library'], entry['license_source']}
    found, seen = {}, set()
    with archive_stream(['dpkg-deb', '--fsys-tarfile', package]) as stream:
        with tarfile.open(fileobj=stream, mode='r|') as archive:
            for item in archive:
                name = safe_name(item.name)
                require(name not in seen, 'Duplicate compatibility package member')
                seen.add(name)
                require(item.uid == item.gid == 0, 'Unsafe compatibility package ownership')
                if item.isdir():
                    require(not item.mode & 0o7022, 'Unsafe compatibility package directory mode')
                    continue
                if item.issym():
                    target = PurePosixPath(item.linkname)
                    require(not target.is_absolute() and '..' not in target.parts,
                            'Unsafe compatibility package symlink')
                    continue
                require(item.isfile() and not item.mode & 0o7022,
                        'Unsupported compatibility package member type or mode')
                if name in wanted:
                    require(0 < item.size <= MAX_FILE and name not in found,
                            'Invalid compatibility package member')
                    value = archive.extractfile(item).read(item.size + 1)
                    require(len(value) == item.size, 'Truncated compatibility package member')
                    found[name] = value
    require(set(found) == wanted, 'Pinned compatibility library/license missing from package')
    require(hashlib.sha256(found[entry['archive_library']]).hexdigest() == entry['library_sha256'],
            'Compatibility library hash mismatch')
    require(hashlib.sha256(found[entry['license_source']]).hexdigest() == entry['license_sha256'],
            'Compatibility license hash mismatch')
    return found


def verify_compatibility_elf(path, entry):
    dynamic = run('readelf', '-d', path)
    sonames = re.findall(r'\(SONAME\).*?\[([^\]]+)\]', dynamic)
    require(sonames == [entry['soname']], 'Compatibility library SONAME mismatch')
    require(not re.search(r'\((?:RPATH|RUNPATH)\)', dynamic),
            'Compatibility library contains an unreviewed runtime search path')
    _, needed = elf_info(path)
    require(not ({'libssl.so.4', 'libcrypto.so.4'} & needed),
            'Compatibility library requires prohibited OpenSSL 4')
    openssl_needed = {name for name in needed if name in {'libssl.so.3', 'libcrypto.so.3'}}
    versions = set(re.findall(r'\bOPENSSL_[A-Za-z0-9_.]+', run('readelf', '--version-info', path)))
    for version in versions:
        match = re.fullmatch(r'OPENSSL_(\d+(?:\.\d+)+)', version)
        require(match is not None and tuple(map(int, match.group(1).split('.'))) <= (3, 5, 9),
                'Compatibility library exceeds the OpenSSL 3 ABI contract')
    if versions:
        require(bool(openssl_needed), 'OpenSSL symbols are used without OpenSSL 3 SONAMEs')


def reconcile_runtime_profile(stage, files, variant, baseline_descriptor, target_descriptor,
                              compatibility_libraries=(), compatibility_inputs=None,
                              runtime_candidate=None, source_rows=()):
    """Apply the reviewed runtime overlay and one explicitly pinned Direct upgrade."""
    verify_runtime(stage, baseline_descriptor)
    baseline = descriptor_files(baseline_descriptor)
    target = descriptor_files(target_descriptor)
    removed = set(baseline) - set(target)
    added = set(target) - set(baseline)
    changed = {name for name in set(baseline) & set(target) if baseline[name] != target[name]}
    direct_changed = baseline.get('mpd-direct') != target.get('mpd-direct')
    if direct_changed:
        require(baseline.get('mpd-direct') == MPD_DIRECT_BASELINE_SHA256
                and target.get('mpd-direct') == MPD_DIRECT_DOP_SHA256,
                'Unapproved MPD Direct identity transition')
        require(runtime_candidate is not None,
                'The homologated MPD Direct runtime bundle is required for this profile')
    compatibility_files = {entry['runtime_path']: entry['library_sha256']
                           for entry in compatibility_libraries}
    compatibility_inputs = compatibility_inputs or {}
    expected_changed = ({'manifest.json'} if baseline_descriptor != target_descriptor else set())
    if direct_changed:
        expected_changed.add('mpd-direct')
    if variant == 'ubuntu':
        require(removed == {'lib/libnettle.so.8'} and added == set(compatibility_files)
                and changed == expected_changed,
                'Ubuntu runtime profile differs beyond the reviewed compatibility overlay')
    elif variant == 'arch':
        require(not removed and added == set(compatibility_files)
                and changed == (expected_changed if compatibility_files or direct_changed else set()),
                'Arch runtime profile differs beyond the reviewed compatibility overlay')
    else:
        require(not compatibility_libraries and not removed and not added and changed == expected_changed,
                'Fedora runtime profile must remain byte-identical to its baseline')
    candidate_direct = None
    if direct_changed:
        candidate_direct = verify_runtime_candidate_bundle(runtime_candidate, target_descriptor, source_rows)
    runtime = stage / RUNTIME
    for name in removed:
        checked_file(runtime / safe_name(name)).unlink()
        files.pop(RUNTIME + name, None)
    if baseline_descriptor != target_descriptor:
        path = runtime / 'manifest.json'
        path.write_bytes(target_descriptor)
        path.chmod(0o644)
        files[RUNTIME + 'manifest.json'] = {
            'sha256': hashlib.sha256(target_descriptor).hexdigest(),
            'bytes': len(target_descriptor), 'mode': 0o644,
        }
    for entry in compatibility_libraries:
        source = compatibility_inputs.get(entry['filename'])
        require(source is not None, 'Compatibility package input missing: ' + entry['filename'])
        members = compatibility_package_members(source, entry)
        runtime_path = runtime / safe_name(entry['runtime_path'])
        license_path = stage / safe_name(entry['license_destination'])
        require(not runtime_path.exists() and not runtime_path.is_symlink()
                and not license_path.exists() and not license_path.is_symlink(),
                'Compatibility payload would overwrite a pinned package file')
        runtime_path.parent.mkdir(parents=True, exist_ok=True)
        runtime_path.write_bytes(members[entry['archive_library']])
        runtime_path.chmod(0o644)
        verify_compatibility_elf(runtime_path, entry)
        license_path.parent.mkdir(parents=True, exist_ok=True)
        license_path.write_bytes(members[entry['license_source']])
        license_path.chmod(0o644)
        for path, value in [(RUNTIME + entry['runtime_path'], runtime_path),
                            (entry['license_destination'], license_path)]:
            files[path] = {'sha256': digest(value), 'bytes': value.stat().st_size, 'mode': 0o644}
    if candidate_direct is not None:
        direct_path = runtime / 'mpd-direct'
        shutil.copyfile(checked_file(candidate_direct), direct_path)
        direct_path.chmod(0o755)
        files[RUNTIME + 'mpd-direct'] = {
            'sha256': digest(direct_path), 'bytes': direct_path.stat().st_size, 'mode': 0o755,
        }
    verify_runtime(stage, target_descriptor)


def update_runtime_inventory(stage, files, variant, compatibility_libraries, target_descriptor,
                             runtime_candidate=None):
    path = stage / 'usr/share/doc/sonante/runtime-inventory.json'
    inventory = json.loads(path.read_text())
    require(isinstance(inventory.get('system_libraries'), list)
            and isinstance(inventory.get('arch_packages'), list),
            'Runtime inventory lacks system dependency fields')
    system_libraries = {library for entry in compatibility_libraries
                        for library in entry.get('system_libraries', [])}
    inventory['system_libraries'] = sorted(set(inventory['system_libraries']) | system_libraries)
    inventory['runtime_sha256'] = json.loads(target_descriptor)['binaries']
    if runtime_candidate is not None:
        source_inventory = json.loads(
            (Path(runtime_candidate) / 'usr/share/doc/sonante/runtime-inventory.json').read_text())
        inventory['source_sidecar'] = source_inventory['source_sidecar']
        if 'additional_source_sidecars' in source_inventory:
            inventory['additional_source_sidecars'] = source_inventory['additional_source_sidecars']
        else:
            inventory.pop('additional_source_sidecars', None)
    if variant == 'ubuntu':
        inventory['system_libraries'] = sorted(set(inventory['system_libraries']) | {'libnettle.so.8'})
        inventory['arch_packages'] = sorted(set(inventory['arch_packages']) | {'nettle'})
    elif variant == 'arch':
        packages = {package for entry in compatibility_libraries
                    for package in entry.get('arch_packages', [])}
        inventory['arch_packages'] = sorted(set(inventory['arch_packages']) | packages)
    inventory['private_compatibility_libraries'] = [
        {key: entry[key] for key in ('package', 'version', 'source_package', 'source_version',
                                     'filename', 'url', 'sha256', 'bytes', 'soname',
                                     'runtime_path', 'library_sha256', 'license_destination',
                                     'license_sha256', 'system_libraries', 'arch_packages',
                                     'ubuntu_packages')}
        for entry in compatibility_libraries
    ]
    inventory.setdefault('package_dependencies_by_variant', {})[variant] = sorted({
        package for entry in compatibility_libraries
        for package in entry.get('arch_packages' if variant == 'arch' else 'ubuntu_packages', [])
    })
    data = (json.dumps(inventory, indent=2) + '\n').encode()
    path.write_bytes(data)
    path.chmod(0o644)
    files['usr/share/doc/sonante/runtime-inventory.json'] = {
        'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data), 'mode': 0o644,
    }


def deb_control(base, version, revision, stage):
    text = run('dpkg-deb', '-f', base)
    require(re.search(r'^Package: sonante$', text, re.M) and re.search(r'^Architecture: amd64$', text, re.M), 'DEB identity')
    require('libc6 (>= 2.35)' in text and 'libwebkit2gtk-4.1-0 (>= 2.40)' in text, 'DEB ABI requirements')
    text = remove_control_dependency(text, 'Depends', 'mpd')
    for bundled in ('libshout3', 'libssh2-1', 'libsndio7.0'):
        text = remove_control_dependency(text, 'Depends', bundled)
    for dependency in ('libnettle8 | libnettle8t64', 'libasound2', 'libbsd0', 'libcairo2',
                       'libogg0', 'libspeex1', 'libssl3', 'libvorbis0a', 'libxss1', 'zlib1g'):
        text = ensure_control_dependency(text, 'Depends', dependency)
    require(not re.search(r'(?m)^(?:Depends|Recommends):.*\bwireplumber\b', text), 'Required WirePlumber is not supported')
    require(not re.search(r'(?m)^Depends:.*(?:^|[,| ])mpd(?::[a-z0-9-]+)?(?:\s|,|$)', text),
            'System MPD must not be required; Sonante owns a pinned private runtime')
    text, count = re.subn(r'^Version: .+$', 'Version: ' + version + '-' + revision, text, flags=re.M)
    require(count == 1, 'DEB version field')
    text = re.sub(r'^Installed-Size: .*\n?', '', text, flags=re.M)
    size = sum(p.stat().st_size for p in stage.rglob('*') if p.is_file())
    return text.rstrip() + '\nInstalled-Size: ' + str((size + 1023) // 1024) + '\n'


def rpm_dependency_is(requirement, package):
    return requirement == package or requirement.startswith(package + ' ')


def rpm_dependency_fields(requires, recommends):
    return (''.join('Requires: ' + value + '\n' for value in sorted(requires))
            + ''.join('Recommends: ' + value + '\n' for value in sorted(recommends)))


def rpm_dependencies(base_requires, elf_requires):
    requires = {line for line in base_requires if not line.startswith('rpmlib(')}
    requires = {line for line in requires
                if not rpm_dependency_is(line, 'mpd')
                and not rpm_dependency_is(line, 'wireplumber')}
    requires.update(elf_requires)
    # Loaded while running, to keep the screen on, so no ELF entry names it.
    requires.add('libXss.so.1()(64bit)')
    recommends = {'xdg-desktop-portal-gtk', 'wireplumber'}
    return requires, recommends


def verify_rpm_optional_wireplumber(requires, recommends):
    require(not any(rpm_dependency_is(line, 'wireplumber') for line in requires),
            'WirePlumber must not be required')
    require(any(rpm_dependency_is(line, 'wireplumber') for line in recommends),
            'WirePlumber must be recommended for PipeWire volume integration')


def remove_control_dependency(control, field, package):
    """Remove a named package from a Debian comma/alternative dependency field."""
    lines = control.splitlines()
    starts = [index for index, line in enumerate(lines) if line.startswith(field + ':')]
    require(len(starts) == 1, 'Expected one ' + field + ' control field')
    start = starts[0]
    end = start + 1
    while end < len(lines) and lines[end][:1].isspace():
        end += 1
    value = lines[start].split(':', 1)[1]
    value += ' ' + ' '.join(line.strip() for line in lines[start + 1:end])
    groups = []
    for group in value.split(','):
        alternatives = []
        for alternative in group.split('|'):
            match = re.match(r'\s*([a-z0-9][a-z0-9+.-]*(?::[a-z0-9-]+)?)', alternative, re.I)
            base_name = match.group(1).split(':', 1)[0].lower() if match else ''
            if base_name != package.lower():
                alternatives.append(alternative.strip())
        if alternatives:
            groups.append(' | '.join(alternatives))
    lines[start:end] = [field + ': ' + ', '.join(groups)]
    return '\n'.join(lines) + ('\n' if control.endswith('\n') else '')


def ensure_control_dependency(control, field, dependency):
    """Add a complete Debian dependency group, retaining existing alternatives."""
    lines = control.splitlines()
    starts = [index for index, line in enumerate(lines) if line.startswith(field + ':')]
    require(len(starts) == 1, 'Expected one ' + field + ' control field')
    start = starts[0]
    end = start + 1
    while end < len(lines) and lines[end][:1].isspace():
        end += 1
    value = lines[start].split(':', 1)[1]
    value += ' ' + ' '.join(line.strip() for line in lines[start + 1:end])
    groups = [group.strip() for group in value.split(',') if group.strip()]
    wanted = {part.strip().split(' ', 1)[0].split(':', 1)[0].lower()
              for part in dependency.split('|')}
    for group in groups:
        names = {part.strip().split(' ', 1)[0].split(':', 1)[0].lower()
                 for part in group.split('|')}
        require(not names & wanted or names == wanted,
                'Incomplete existing dependency alternative group')
        if names == wanted:
            return control
    groups.append(dependency)
    lines[start:end] = [field + ': ' + ', '.join(groups)]
    return '\n'.join(lines) + ('\n' if control.endswith('\n') else '')


def verify_deb_controls(package, expected=None):
    data = subprocess.check_output(['dpkg-deb', '--ctrl-tarfile', str(package)])
    values = {}
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        for item in archive:
            name = safe_name(item.name)
            require(item.uid == item.gid == 0 and not item.mode & 0o7022, 'Unsafe DEB control')
            if item.isdir():
                require(name == '.', 'Unexpected control directory')
                continue
            require(item.isfile() and name in {'control', 'md5sums'} and name not in values and item.size <= 1024 * 1024,
                    'DEB installer scripts/invalid control forbidden')
            values[name] = archive.extractfile(item).read()
    require(set(values) == {'control', 'md5sums'}, 'Incomplete DEB controls')
    if expected:
        require(values == expected, 'Encoded DEB control changed')


def build_deb(base, stage, output, version, revision):
    controls = {'control': deb_control(base, version, revision, stage).encode(),
                'md5sums': ''.join(digest(p, 'md5') + '  ' + str(p.relative_to(stage)) + '\n'
                                   for p in sorted(stage.rglob('*')) if p.is_file()).encode()}
    control_dir = stage / 'DEBIAN'
    control_dir.mkdir(mode=0o755)
    for name, data in controls.items():
        (control_dir / name).write_bytes(data)
        (control_dir / name).chmod(0o644)
    # The CLI thread option requires dpkg 1.21.9; Jammy's older dpkg accepts
    # this environment variable and retains its ordinary compressor behavior.
    subprocess.run(['dpkg-deb', '--build', '--root-owner-group', '-Zxz', '-z6', str(stage), str(output)],
                   env={**os.environ, 'DPKG_DEB_THREADS_MAX': '2'}, check=True)
    require(run('dpkg-deb', '-f', output, 'Version').strip() == version + '-' + revision, 'Encoded DEB version')
    verify_deb_controls(output, controls)


def write_tar(path, stage, names, epoch, include_dirs=False):
    if include_dirs:
        directories = {str(parent) for name in names for parent in PurePosixPath(name).parents if str(parent) != '.'}
        names = set(names) | directories
    with tarfile.open(path, 'w', format=tarfile.GNU_FORMAT) as archive:
        for name in sorted(names):
            file = stage / name
            item = archive.gettarinfo(str(file), arcname=name)
            require(item.isfile() or include_dirs and item.isdir(), 'Invalid payload entry')
            item.uid = item.gid = 0
            item.uname = item.gname = 'root'
            item.mtime = epoch
            if item.isfile():
                with file.open('rb') as stream:
                    archive.addfile(item, stream)
            else:
                archive.addfile(item)


def build_rpm(base, stage, output, work, version, revision, epoch):
    require(not run('rpm', '-qp', '--scripts', base).strip(), 'Base RPM scriptlets forbidden')
    base_requires = set(run('rpm', '-qp', '--requires', base).splitlines())
    spec = importlib.util.spec_from_file_location('rpm_elf_deps', ROOT / 'scripts/rpm-elf-deps.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    app = stage / 'usr/bin/sonante'
    elf_requires = module.requirements(run('readelf', '-d', app), run('readelf', '--version-info', app))
    requires, recommends = rpm_dependencies(base_requires, elf_requires)
    require({'nettle >= 3.10', '(webkit2gtk4.1 >= 2.40)', 'pipewire-utils'} <= requires,
            'Fedora requirements missing')
    files = sorted(str(p.relative_to(stage)) for p in stage.rglob('*') if p.is_file())
    payload = work / 'payload.tar'
    write_tar(payload, stage, files, epoch)
    text = ('Name: sonante\nVersion: ' + version + '\nRelease: ' + revision + '\n'
            'Summary: Sonante music player for Local, Plex and Subsonic libraries\n'
            'License: GPL-3.0-only AND GPL-2.0-or-later AND (GPL-3.0-only OR MPL-2.0)\n'
            'URL: https://github.com/tiagoalam/Sonante\nBuildArch: x86_64\nAutoReqProv: no\n'
            'Conflicts: sonante-bin, sonante-private\nObsoletes: sonante-bin < ' + version + ', sonante-private < ' + version + '\n'
            + rpm_dependency_fields(requires, recommends)
            + '%global debug_package %{nil}\n%global __os_install_post %{nil}\nSource0: payload.tar\n'
            '%description\nMusic player for Local libraries, Plex, and compatible Subsonic/OpenSubsonic servers with pinned Fedora audio runtimes.\n'
            '%prep\n%build\n%install\nmkdir -p %{buildroot}\ntar -xf %{SOURCE0} -C %{buildroot}\n'
            '%files\n%defattr(-,root,root,-)\n' + ''.join('/' + name + '\n' for name in files))
    recipe = work / 'sonante.spec'
    recipe.write_text(text)
    top = work / 'rpm-build'
    top.mkdir()
    command = ['rpmbuild']
    for key, value in {'_topdir': top, '_sourcedir': work, '_buildhost': 'sonante-build',
                       '_build_id_links': 'none', '_binary_payload': 'w6.xzdio', '_smp_build_ncpus': '2',
                       '_binary_filedigest_algorithm': '8'}.items():
        command += ['--define', key + ' ' + str(value)]
    subprocess.run(command + ['-bb', str(recipe)], env={**os.environ, 'SOURCE_DATE_EPOCH': str(epoch)}, check=True)
    candidates = list((top / 'RPMS').rglob('*.rpm'))
    require(len(candidates) == 1, 'Unexpected RPM outputs')
    shutil.copyfile(candidates[0], output)
    require(run('rpm', '-qp', '--queryformat', '%{NAME}\n%{VERSION}-%{RELEASE}\n%{ARCH}\n', output)
            == 'sonante\n' + version + '-' + revision + '\nx86_64\n', 'Encoded RPM identity')
    require(not run('rpm', '-qp', '--scripts', output).strip(), 'RPM scriptlets forbidden')
    require(not any('.so' in line.split()[0] for line in run('rpm', '-qp', '--provides', output).splitlines() if line), 'Private RPM SONAME Provides forbidden')
    final_requires = set(run('rpm', '-qp', '--requires', output).splitlines())
    final_recommends = set(run('rpm', '-qp', '--recommends', output).splitlines())
    verify_rpm_optional_wireplumber(final_requires, final_recommends)
    require(requires <= final_requires, 'RPM requirements changed')


def verify_rpm_header(package, expected):
    query = '[%{FILENAMES}\t%{FILESIZES}\t%{FILEMODES}\t%{FILEUSERNAME}\t%{FILEGROUPNAME}\t%{FILEDIGESTS}\n]'
    rows = run('rpm', '-qp', '--queryformat', query, package)
    actual = {}
    for line in rows.splitlines():
        name, size, mode, user, group, sha = line.split('\t')
        require(name.startswith('/') and user == group == 'root' and stat.S_ISREG(int(mode)), 'Unsafe RPM header file')
        name = safe_name(name[1:])
        require(name not in actual, 'Duplicate RPM header file')
        actual[name] = {'sha256': sha, 'bytes': int(size), 'mode': int(mode) & 0o7777}
    require(actual == expected, 'RPM header/payload digest mismatch')


def arch_info(previous, version, revision, glibc, size, epoch):
    allowed = {'pkgname', 'pkgbase', 'xdata', 'url', 'arch', 'license', 'replaces', 'conflict', 'depend', 'optdepend', 'provides'}
    lines = []
    for line in previous.splitlines():
        key, sep, value = line.partition(' = ')
        if sep and key in allowed:
            if key == 'depend' and value.split(':', 1)[0] == 'mpd':
                continue
            if key == 'depend' and value in {'libshout', 'libssh2', 'sndio'}:
                continue
            # Arch is removing gcc-libs; the split packages below replace it.
            if key == 'depend' and re.split('[<>=]', value, maxsplit=1)[0] == 'gcc-libs':
                continue
            if key == 'depend' and value.startswith('glibc>='):
                value = 'glibc>=' + glibc
            if key == 'depend' and value == 'openssl':
                lines.extend(['depend = libcrypto.so=3-64', 'depend = libssl.so=3-64'])
                continue
            lines.append(key + ' = ' + value)
    # libxss is loaded while running, to keep the screen on.
    # libgomp stays for libvidstab; libgcc and libstdc++ for the application and the engines.
    required_system = {'alsa-lib', 'libbsd', 'cairo', 'libgcc', 'libgomp', 'libogg', 'libstdc++', 'libvorbis',
                       'libxss', 'speex', 'zlib'}
    lines.extend('depend = ' + package for package in sorted(required_system - {
        line.partition(' = ')[2] for line in lines if line.startswith('depend = ')
    }))
    require({'pkgname = sonante', 'arch = x86_64', 'depend = glibc>=' + glibc,
             'depend = webkit2gtk-4.1>=2.40', 'depend = pipewire',
             *('depend = ' + package for package in required_system)} <= set(lines), 'Arch required metadata')
    require('depend = mpd' not in lines, 'System MPD must not be required; Sonante owns a pinned private runtime')
    require('depend = wireplumber' not in lines, 'Required WirePlumber is not supported')
    require({'depend = libcrypto.so=3-64', 'depend = libssl.so=3-64'} <= set(lines),
            'Arch package must declare both OpenSSL 3 SONAME runtime requirements')
    require(not any(line.startswith('depend = openssl') for line in lines),
            'Arch package must depend on OpenSSL SONAMEs, not a version-specific package')
    lines += ['pkgver = ' + version + '-' + revision, 'pkgdesc = Local, Plex and Subsonic music player with pinned audio runtimes',
              'builddate = ' + str(epoch), 'packager = Tiago Alam', 'size = ' + str(size)]
    return '\n'.join(lines) + '\n'


def build_arch(previous, stage, output, work, version, revision, glibc, epoch):
    files = sorted(str(p.relative_to(stage)) for p in stage.rglob('*') if p.is_file())
    (stage / '.PKGINFO').write_text(arch_info(previous, version, revision, glibc,
                                          sum((stage / name).stat().st_size for name in files), epoch))
    (stage / '.PKGINFO').chmod(0o644)
    for path in sorted(stage.rglob('*'), key=lambda p: len(p.parts), reverse=True):
        os.utime(path, (epoch, epoch))
    mtree = subprocess.check_output(['bsdtar', '--uid', '0', '--gid', '0', '-cf', '-', '--format=mtree',
                                     '--options=!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link',
                                     '-C', str(stage), '.PKGINFO', 'usr'])
    (stage / '.MTREE').write_bytes(gzip.compress(mtree, mtime=0))
    (stage / '.MTREE').chmod(0o644)
    payload = work / 'arch-payload.tar'
    write_tar(payload, stage, files + ['.PKGINFO', '.MTREE'], epoch, include_dirs=True)
    with output.open('xb') as stream:
        subprocess.run(['zstd', '-q', '-T2', '-10', '-c', str(payload)], stdout=stream, check=True)


def source_identity(candidate_commit=None):
    def git(*args):
        return subprocess.check_output(['git', *args], cwd=ROOT, text=True).strip()
    require(not git('status', '--porcelain=v1', '--untracked-files=normal'), 'Complete packages require a clean source checkout')
    tool_commit = git('rev-parse', 'HEAD')
    commit = tool_commit if candidate_commit is None else candidate_commit
    require(re.fullmatch(r'[0-9a-f]{40}', commit) is not None, 'Candidate source must be a full Git SHA')
    require(git('cat-file', '-t', commit) == 'commit', 'Candidate source commit is unavailable')
    if candidate_commit is not None:
        require(subprocess.run(['git', 'merge-base', '--is-ancestor', commit, tool_commit], cwd=ROOT).returncode == 0,
                'Candidate source must be an ancestor of the clean packaging checkout')
        # The packaging revision may advance after candidate binaries were built. Files
        # copied into the installer must still be byte-identical to that binary's source.
        unchanged = ['package.json', 'src-tauri/Cargo.toml', 'src-tauri/tauri.conf.json',
                     'sonante-arch/PKGBUILD', 'packaging/private-runtimes.json',
                     'packaging/arch-private-runtimes.json',
                     'packaging/qualified-0.5.4/ubuntu-arch.runtime.json',
                     'packaging/qualified-0.5.4/fedora.runtime.json', 'LICENSE', 'AUTHORS',
                     'THIRD_PARTY_NOTICES', 'sonante-arch/sonante.desktop',
                     'src-tauri/icons/32x32.png', 'src-tauri/icons/128x128.png',
                     'src-tauri/icons/128x128@2x.png', 'src-tauri/icons/icon.png']
        result = subprocess.run(['git', 'diff', '--quiet', commit, tool_commit, '--', *unchanged], cwd=ROOT)
        require(result.returncode == 0, 'Installer source assets changed since the candidate was compiled')
        version = json.loads(git('show', commit + ':package.json'))['version']
        epoch = int(git('show', '-s', '--format=%ct', commit))
        tree = git('rev-parse', commit + '^{tree}')
    else:
        version = json.loads((ROOT / 'package.json').read_text())['version']
        epoch = int(git('show', '-s', '--format=%ct', commit))
        tree = git('rev-parse', commit + '^{tree}')
    require(re.fullmatch(r'\d+\.\d+\.\d+', version), 'Unsupported package version')
    return {'commit': commit, 'tree': tree, 'epoch': epoch, 'version': version, 'assembler_commit': tool_commit}


def source_archive(output, identity, revision, descriptor=None):
    suffix = '-fedora' if descriptor else ''
    name = 'sonante-' + identity['version'] + '-' + revision + suffix + '-sources.tar.gz'
    count = 0
    with (output / name).open('xb') as target, gzip.GzipFile(filename='', mode='wb', fileobj=target, mtime=0) as zipped:
        with tarfile.open(fileobj=zipped, mode='w|') as result, archive_stream(['git', '-C', str(ROOT), 'archive', '--format=tar', identity['commit']]) as stream:
            with tarfile.open(fileobj=stream, mode='r|') as source:
                for item in source:
                    path = safe_name(item.name)
                    top = path.split('/')[0]
                    require(top not in {'AGENTS.md', 'AGENTS.override.md', 'MAINTAINER_AGENTS.md', 'PROJECT_STATE.md', 'LEIA-ME-PRIMEIRO.md',
                                        'desenvolvimento', 'pacotes', '.cargo', '.codex', '.agents', '.aws',
                                        'config.json', 'favorites.json', 'playlists.json', 'queue_cache.json', 'mpd.conf', 'mpd-v2.db', 'runtime'}
                            and not top.startswith('PROJECT_HISTORY_')
                            and (not top.startswith('.env') or top == '.env.example'), 'Private source input forbidden')
                    if item.isdir():
                        continue
                    require(item.isfile() and item.size <= MAX_FILE, 'Unsupported source entry')
                    data = descriptor if descriptor and path == 'packaging/private-runtimes.json' else source.extractfile(item).read()
                    entry = tarfile.TarInfo('sonante-' + identity['version'] + '-' + revision + '/' + path)
                    entry.uid = entry.gid = 0
                    entry.uname = entry.gname = 'root'
                    entry.mode, entry.mtime, entry.size = item.mode, identity['epoch'], len(data)
                    result.addfile(entry, io.BytesIO(data))
                    count += 1
    require(count > 0, 'Empty source archive')
    return name


def assemble(variant, inputs, candidates, work, output, identity, revision, runtime_candidate=None):
    entry = inputs['packages'][variant]
    base = checked_file(work.parent / 'inputs' / entry['filename'], entry)
    task = work / variant
    task.mkdir(mode=0o755)
    stage = task / 'stage'
    stage.mkdir(mode=0o755)
    if variant == 'ubuntu':
        verify_deb_controls(base)
    files, metadata = inspect_package(base, variant, stage)
    require(len(files) == entry['payload_files'] and 'usr/bin/sonante' in files, 'Baseline payload inventory changed')
    if variant == 'arch':
        require(metadata.keys() == {'.PKGINFO', '.MTREE'}, 'Arch installer metadata/scripts changed')
    for directory in stage.rglob('*'):
        if directory.is_dir():
            directory.chmod(0o755)
    descriptor_path = safe_name(entry['descriptor'])
    require(descriptor_path.startswith('packaging/'), 'Invalid descriptor source path')
    descriptor = checked_file(ROOT / descriptor_path).read_bytes()
    require(hashlib.sha256(descriptor).hexdigest() == entry['descriptor_sha256'], 'Runtime descriptor pin changed')
    payload_manifest = None
    if 'runtime_payload_manifest' in entry:
        payload_path = safe_name(entry['runtime_payload_manifest'])
        require(payload_path.startswith('packaging/'), 'Invalid runtime payload manifest source path')
        payload_bytes = checked_file(ROOT / payload_path).read_bytes()
        require(hashlib.sha256(payload_bytes).hexdigest() == entry.get('runtime_payload_manifest_sha256'),
                'Runtime payload manifest pin changed')
        payload_manifest = json.loads(payload_bytes)
    baseline_path = safe_name(entry['baseline_descriptor'])
    require(baseline_path.startswith('packaging/'), 'Invalid baseline descriptor source path')
    baseline_descriptor = checked_file(ROOT / baseline_path).read_bytes()
    require(hashlib.sha256(baseline_descriptor).hexdigest() == entry['baseline_descriptor_sha256'],
            'Baseline runtime descriptor pin changed')
    compatibility_libraries = inputs.get('compatibility_libraries', [])
    compatibility_inputs = {entry['filename']: work.parent / 'inputs' / entry['filename']
                            for entry in compatibility_libraries}
    reconcile_runtime_profile(stage, files, variant, baseline_descriptor, descriptor,
                              compatibility_libraries, compatibility_inputs,
                              runtime_candidate, inputs['sources'])
    if payload_manifest is None:
        require(json.loads(baseline_descriptor)['binaries']['mpd-direct']
                == json.loads(descriptor)['binaries']['mpd-direct'],
                'A changed MPD Direct identity requires a pinned runtime payload manifest')
    update_runtime_inventory(stage, files, variant, compatibility_libraries, descriptor,
                             runtime_candidate)
    inventory = json.loads((stage / 'usr/share/doc/sonante/runtime-inventory.json').read_text())
    require(inventory['distribution_ready'] and not inventory['source_trees_installed'], 'Runtime distribution record is incomplete')
    require(inventory.get('runtime_sha256') == json.loads(descriptor)['binaries'],
            'Runtime inventory hashes differ from the admitted descriptor')
    sidecars = [inventory['source_sidecar'], *inventory.get('additional_source_sidecars', [])]
    for source in sidecars:
        require(any(all(value[key] == source[key] for key in ['filename', 'sha256', 'bytes']) for value in inputs['sources']), 'Runtime corresponding-source identity missing')
    _, previous_needed = elf_info(stage / 'usr/bin/sonante', variant == 'arch')
    verify_openssl3(previous_needed, run('readelf', '--version-info', stage / 'usr/bin/sonante'))
    directory = candidates / variant
    app = task / 'sonante'
    if variant == 'fedora':
        names = verify_checksums(directory, 'SHA256SUMS.txt')
        require({'sonante', 'source-commit.txt', 'manifest.json'} <= names, 'Fedora candidate provenance missing')
        require((directory / 'source-commit.txt').read_text().strip() == identity['commit'], 'Foreign Fedora source commit')
        require((directory / 'manifest.json').read_bytes() == descriptor, 'Wrong Fedora candidate descriptor')
        shutil.copyfile(checked_file(directory / 'sonante'), app)
    else:
        names = verify_checksums(directory, 'SHA256SUMS-' + variant + '.txt')
        packages = list(directory.glob('*.deb' if variant == 'ubuntu' else '*.pkg.tar.zst'))
        require(len(packages) == 1 and packages[0].name in names, 'Ambiguous/unverified CI candidate')
        require('source-commit.txt' in names and (directory / 'source-commit.txt').read_text().strip() == identity['commit'], 'Foreign CI source commit')
        if variant == 'ubuntu':
            require(run('dpkg-deb', '-f', packages[0], 'Version').strip() == identity['version'], 'Wrong Ubuntu candidate version')
        else:
            require('pkgver = ' + identity['version'] + '-' + revision + '\n' in run('bsdtar', '-xOf', packages[0], '.PKGINFO'), 'Wrong Arch candidate version')
        extract_application(packages[0], variant, app)
    require(descriptor in checked_file(app).read_bytes(), 'Application compiled descriptor mismatch')
    _, needed = elf_info(app, variant == 'arch')
    require(bool(needed), 'Application has no dynamic library requirements')
    verify_openssl3(needed, run('readelf', '--version-info', app))
    verify_application_needed(variant, needed, previous_needed)
    shutil.copyfile(app, stage / 'usr/bin/sonante')
    (stage / 'usr/bin/sonante').chmod(0o755)
    updates = {'usr/share/licenses/sonante/LICENSE': 'LICENSE', 'usr/share/doc/sonante/AUTHORS': 'AUTHORS',
               'usr/share/doc/sonante/THIRD_PARTY_NOTICES': 'THIRD_PARTY_NOTICES',
               'usr/share/doc/sonante/PRIVATE_RUNTIME_SOURCES.txt': 'packaging/PRIVATE_RUNTIME_SOURCES.txt',
               'usr/share/applications/sonante.desktop': 'sonante-arch/sonante.desktop',
               **{'usr/share/icons/hicolor/' + size + '/apps/sonante.png': 'src-tauri/icons/' + icon
                  for size, icon in [('32x32', '32x32.png'), ('128x128', '128x128.png'), ('256x256', '128x128@2x.png'), ('512x512', 'icon.png')]}}
    for name, source in updates.items():
        require(name in files, 'Missing application presentation/license file')
        shutil.copyfile(checked_file(ROOT / source), stage / name)
        (stage / name).chmod(0o644)
    # The payload manifest pins the completed profile. Validate after the
    # inventory is regenerated and the repository's source notice is installed.
    if payload_manifest is not None:
        verify_runtime_payload_manifest(stage, descriptor, payload_manifest)
    elf = {}
    for name in files:
        path = stage / name
        with path.open('rb') as stream:
            magic = stream.read(4)
        if magic == b'\x7fELF':
            elf[name] = elf_info(path, variant == 'arch' and name == 'usr/bin/sonante')[0]
    glibc = max((value.get('GLIBC', '0') for value in elf.values()), key=lambda s: tuple(map(int, s.split('.'))))
    source_materials = source_material_records(inputs['sources'])
    receipt = {'schema': 1, 'version': identity['version'], 'revision': revision, 'variant': variant,
               'source_commit': identity['commit'], 'source_tree': identity['tree'],
               'base_installer_sha256': entry['sha256'], 'application_sha256': digest(app),
               'compiled_descriptor_sha256': entry['descriptor_sha256'],
               'runtime_pins_match_target_descriptor': True,
               'updated_runtime_binaries': ['mpd-direct'],
               'minimum_glibc': glibc, 'ELF_files_checked': len(elf),
               'source_materials': source_materials,
               'sources': ['sonante-' + identity['version'] + '-' + revision + ('-fedora' if variant == 'fedora' else '') + '-sources.tar.gz']
                          + [v['filename'] for v in inputs['sources']],
               'validation': 'Encoded payload, dependency, descriptor, runtime hash and ELF ABI checks; no installation or hardware execution.'}
    (stage / 'usr/share/doc/sonante/RELEASE-BUILD.json').write_text(json.dumps(receipt, indent=2) + '\n')
    (stage / 'usr/share/doc/sonante/RELEASE-BUILD.json').chmod(0o644)
    # Every immutable runtime/license must survive byte-for-byte, with no extras.
    mutable = set(updates) | {'usr/bin/sonante', 'usr/share/doc/sonante/RELEASE-BUILD.json',
                              'usr/share/doc/sonante/runtime-inventory.json',
                              RUNTIME + 'mpd-direct'}
    expected = {}
    require({str(p.relative_to(stage)) for p in stage.rglob('*') if p.is_file()} == files.keys(), 'Unexpected staged payload')
    for name, previous in files.items():
        path = stage / name
        current = {'sha256': digest(path), 'bytes': path.stat().st_size, 'mode': path.stat().st_mode & 0o7777}
        require(name in mutable or current == previous, 'Immutable runtime/license changed')
        expected[name] = current
    version, epoch = identity['version'], identity['epoch']
    name = ('sonante_' + version + '-' + revision + '_amd64.deb' if variant == 'ubuntu' else
            'sonante-' + version + '-' + revision + ('.x86_64.rpm' if variant == 'fedora' else '-x86_64.pkg.tar.zst'))
    package = output / name
    if variant == 'ubuntu':
        build_deb(base, stage, package, version, revision)
    elif variant == 'fedora':
        build_rpm(base, stage, package, task, version, revision, epoch)
        verify_rpm_header(package, expected)
    else:
        build_arch(metadata['.PKGINFO']['data'].decode(), stage, package, task, version, revision, glibc, epoch)
    actual, meta = inspect_package(package, variant)
    require(actual == expected, 'Final encoded payload differs from verified staging')
    if variant == 'arch':
        require(meta.keys() == {'.PKGINFO', '.MTREE'}, 'Final Arch metadata incomplete')
        for key in meta:
            require(meta[key]['data'] == (stage / key).read_bytes(), 'Encoded Arch metadata changed')
    receipt.update(package=name, package_sha256=digest(package), package_bytes=package.stat().st_size)
    return receipt


def selected_variants(requested):
    """Return unique requested package formats, defaulting to the historical full set."""
    values = list(VARIANTS if not requested else requested)
    require(bool(values) and len(values) == len(set(values)), 'Package variants must be selected once each')
    require(set(values) <= set(VARIANTS), 'Unknown package variant')
    # Keep deterministic receipt and source archive ordering, regardless of CLI order.
    return [variant for variant in VARIANTS if variant in values]


def inputs_for_variants(inputs, variants):
    require(inputs['schema'] == 1 and set(inputs['packages']) == set(VARIANTS)
            and set(inputs['sources_by_variant']) == set(VARIANTS), 'Unknown complete-package inputs')
    require(isinstance(inputs['sources'], list) and all(
        isinstance(inputs['sources_by_variant'][variant], list) and inputs['sources_by_variant'][variant]
        for variant in VARIANTS), 'Every complete-package variant must declare corresponding source materials')
    sources = {entry.get('filename'): entry for entry in inputs['sources'] if isinstance(entry, dict)}
    require(len(sources) == len(inputs['sources']), 'Duplicate or invalid source material identity')
    require(all(len(inputs['sources_by_variant'][variant]) == len(set(inputs['sources_by_variant'][variant]))
                for variant in VARIANTS), 'A package variant repeats a source material')
    require(all(set(inputs['sources_by_variant'][variant]) <= set(sources) for variant in VARIANTS),
            'A package variant references an unknown source material')
    names = {name for variant in variants for name in inputs['sources_by_variant'][variant]}
    return ({variant: inputs['packages'][variant] for variant in variants},
            [entry for entry in inputs['sources'] if entry['filename'] in names])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidates', type=Path, required=True)
    parser.add_argument('--work-dir', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--revision', default='1')
    parser.add_argument('--runtime-bundles', type=Path,
                        help='Verified runtime stages by ubuntu/fedora/arch; required when Direct identity changes')
    parser.add_argument('--variant', action='append', choices=VARIANTS,
                        help='Assemble only this complete installer; repeat to select several. Default: all.')
    parser.add_argument('--source-commit',
                        help='Use an existing built candidate commit (must be an ancestor of this clean checkout; copied application assets must match it).')
    args = parser.parse_args()
    variants = selected_variants(args.variant)
    require(re.fullmatch('[1-9][0-9]{0,3}', args.revision), 'Invalid package revision')
    identity = source_identity(args.source_commit)
    inputs = json.loads((ROOT / 'packaging/complete-packages.json').read_text())
    selected_packages, selected_source_rows = inputs_for_variants(inputs, variants)
    runtime_update = any(
        json.loads((ROOT / inputs['packages'][variant]['baseline_descriptor']).read_text())['binaries']['mpd-direct']
        != json.loads((ROOT / inputs['packages'][variant]['descriptor']).read_text())['binaries']['mpd-direct']
        for variant in variants
    )
    runtime_bundles = args.runtime_bundles.resolve() if args.runtime_bundles else None
    require(not runtime_update or runtime_bundles is not None,
            'A pinned --runtime-bundles directory is required for the MPD Direct update')
    if runtime_bundles is not None:
        require(not runtime_bundles.is_relative_to(ROOT) and runtime_bundles.is_dir(),
                'Private runtime bundle input must be an existing directory outside the source checkout')
    work, output = args.work_dir.resolve(), args.output.resolve()
    require(not work.exists() and not output.exists(), 'Use fresh work/output directories; prior attempts are preserved')
    require(not work.is_relative_to(ROOT) and not output.is_relative_to(ROOT), 'Build outside the source checkout')
    work.mkdir(parents=True, mode=0o755)
    output.mkdir(parents=True, mode=0o755)
    compatibility_by_variant = {variant: compatibility_specs(inputs, variant) for variant in variants}
    directory = work / 'inputs'
    directory.mkdir(mode=0o755)
    selected_sources = {entry['filename']: entry for entry in selected_source_rows}
    fetch_entries = list(selected_packages.values()) + list(selected_sources.values())
    for entry in fetch_entries:
        fetch_input(entry, directory, runtime_bundles)
    receipts = []
    tasks = work / 'build'
    tasks.mkdir(mode=0o755)
    for variant in variants:
        variant_inputs = {'packages': selected_packages, 'sources': list(selected_sources.values()),
                          'compatibility_libraries': compatibility_by_variant[variant]}
        runtime_candidate = runtime_bundles / variant if runtime_bundles is not None else None
        receipts.append(assemble(variant, variant_inputs, args.candidates.resolve(), tasks, output,
                                 identity, args.revision, runtime_candidate))
    if any(variant != 'fedora' for variant in variants):
        source_archive(output, identity, args.revision)
    if 'fedora' in variants:
        source_archive(output, identity, args.revision,
                       (ROOT / inputs['packages']['fedora']['descriptor']).read_bytes())
    source_materials_manifest = write_source_materials_manifest(output, list(selected_sources.values()), directory)
    require(source_identity(args.source_commit) == identity, 'Source checkout changed during assembly')
    (output / 'BUILD-RECEIPT.json').write_text(json.dumps({'source': identity, 'packages': receipts,
                                                       'source_materials_manifest': source_materials_manifest,
                                                       'installed_or_executed': False}, indent=2) + '\n')
    checks = ''.join(digest(path) + '  ' + path.name + '\n' for path in sorted(output.iterdir()) if path.is_file())
    (output / 'SHA256SUMS.txt').write_text(checks)
    print('Complete ' + ', '.join(variants) + ' installer(s) verified, with corresponding sources and checksums.')


if __name__ == '__main__':
    if sys.argv[1:2] == ['distribution']:
        import distribution_packages
        distribution_packages.main(sys.argv[2:], sys.modules[__name__])
    else:
        main()
