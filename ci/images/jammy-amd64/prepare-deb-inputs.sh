#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
# Reuse the runtime and materials already published in the reviewed RPM inputs.
# Both targets select the same x86_64 linux profile. The RPM baseline is excluded.
input=$1
output=$2
recipe=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
(
    cd -- "$input"
    tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --format=gnu \
        --mode='u+rwX,go+rX,go-w' -cf "$output" \
        -C "$recipe" deb-depends.txt -C "$PWD" materials runtime
)
