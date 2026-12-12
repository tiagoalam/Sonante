#!/usr/bin/env python3
"""Verify that the Arch build selected and embedded the exact runtime manifest."""

import argparse
import json
from pathlib import Path


def verify(source: Path) -> None:
    version = json.loads((source / 'package.json').read_text())['version']
    distribution = source / 'packaging' / f'distribution-{version}' / 'x86_64-arch.runtime.json'
    manifest = distribution.read_bytes()
    executable = (source / 'src-tauri/target/release/sonante').read_bytes()

    if manifest not in executable:
        raise ValueError('Arch runtime manifest is not embedded in the candidate executable.')


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path, help='Sonante source directory used by the Arch build')
    args = parser.parse_args()
    try:
        verify(args.source)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print('Arch runtime manifest selection and embedded bytes verified.')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
