#!/usr/bin/env bash
set -euo pipefail

. /etc/os-release
[[ $ID == fedora && $VERSION_ID == 44 && $(uname -m) == x86_64 ]]
if rpm -q sonante >/dev/null 2>&1 || [[ -e /usr/lib/sonante/runtimes/v1 ]]; then
    echo "The Fedora preflight image must not contain a previously installed Sonante runtime" >&2
    exit 1
fi
dnf -y install curl python3 binutils tar rpm
rpm=/work/sonante-0.7.4-1.x86_64.rpm
curl --fail --silent --show-error --location --proto "=https" --proto-redir "=https" \
    --max-time 600 --max-filesize 200000000 --output "$rpm" \
    https://github.com/tiagoalam/Sonante/releases/download/v0.7.4/sonante-0.7.4-1.x86_64.rpm
printf "%s  %s\n" ca53742ffa4911f97bcfe015251e75e93763defd91dc7a0b45baf5207640ee79 "$rpm" | sha256sum -c
mapfile -t rpm_requires < <(rpm -qp --requires "$rpm" | sed "/^rpmlib(/d")
((${#rpm_requires[@]} > 0))
printf "%s\n" "${rpm_requires[@]}" > /work/rpm-system-requires.txt
dnf -y install "${rpm_requires[@]}"
if rpm -q sonante >/dev/null 2>&1; then
    echo "The old Sonante RPM must not be installed in the Fedora preflight image" >&2
    exit 1
fi
python3 scripts/ci-distribution.py preflight rpm-x86_64 /work/inputs /work/preflight-fedora44
runtime=/work/preflight-fedora44/staged/layout/usr/lib/sonante/runtimes/v1
printf "%s  %s\n" 54d16979912ab62282350dd2dc5dceb5b73b13e27bb02792087aff752d16f6e9 "$runtime/lib/libbz2.so.1.0" | sha256sum -c
ldd -r "$runtime/mpd-direct" | tee /work/mpd-direct-fedora44.ldd
ldd -r "$runtime/mpd-eq" | tee /work/mpd-eq-fedora44.ldd
LD_LIBRARY_PATH="$runtime/lib/camilla" ldd -r "$runtime/camilladsp" | tee /work/camilladsp-fedora44.ldd
if grep -E "not found|undefined symbol" /work/mpd-direct-fedora44.ldd /work/mpd-eq-fedora44.ldd /work/camilladsp-fedora44.ldd; then
    echo "Fedora runtime contains unresolved libraries or symbols" >&2
    exit 1
fi
"$runtime/mpd-direct" --version >/work/mpd-direct-fedora44.version
"$runtime/mpd-eq" --version >/work/mpd-eq-fedora44.version
LD_LIBRARY_PATH="$runtime/lib/camilla" "$runtime/camilladsp" --version >/work/camilladsp-fedora44.version
receipt=/work/preflight-fedora44/staged/materials/preflight-receipt.json
receipt_kind=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["receipt_kind"])' "$receipt")
if [[ $receipt_kind != preflight-materials-only ]]; then
    echo "Expected a preflight materials-only receipt, got: $receipt_kind" >&2
    exit 1
fi
mkdir -p /work/material-delivery/packages
cp /work/inputs/materials/*.tar.zst /work/material-delivery/packages/
python3 scripts/ci-distribution.py deliver-materials "$receipt" \
    /work/material-delivery/packages /work/material-delivery/delivery
(cd /work/material-delivery/delivery && sha256sum -- *)
