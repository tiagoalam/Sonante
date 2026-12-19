# 0.8.6 ARM64 runtime descriptor

`aarch64.runtime.json` is new for 0.8.6. It was derived on an aarch64 Debian 13 host in a
fresh directory with:

    python3 -I scripts/relocate-aarch64-runtimes.py <homologation runtime> <fresh dir> \
        --pinned-manifest packaging/aarch64-homologation-runtimes.json

Input: the ARM64 homologation manifest `packaging/aarch64-homologation-runtimes.json`
(SHA-256 `add6a1ea35c331a054f33b55b924e02ae170529a5970809a27dcad30b747a356`), the bundle
whose `manifest.json` is byte-identical to it. Output descriptor SHA-256:
`e3d8b23445256df6e46706987b62a25627f77f71faeb1b354bb4b729ecc2f3e0`.

`scripts/verify-aarch64-runtime-loader.py <derived> --run --hide-prefix <build prefix>`
passed on that host: every RPATH/RUNPATH is `$ORIGIN`-relative (50 ELF files), `mpd-direct`
and `mpd-eq` load the system `libpipewire-0.3.so.0`, no bundled copy is shipped, and
CamillaDSP keeps its isolated client under `lib/camilla`.

Difference from `distribution-0.8.5/aarch64.runtime.json`: the three binary hashes and every
other resource hash are unchanged; `lib/libpipewire-0.3.so.0` is no longer listed for
`mpd-direct` and `mpd-eq`; `build_provenance.input_manifest_sha256` now names the manifest
above.

The derivation and loader-check scripts and the homologation manifest belong to the private
development repository and are not part of this public tree; the descriptor and its SHA-256 are.

## System dependency

The engines still link `libpipewire-0.3.so.0`, so the ARM64 DEB depends on the system library
(Debian 13: `libpipewire-0.3-0t64`). The DEB `Depends` line is declared in
`deb-depends-arm64.txt`: the reviewed ARM64 line from the 0.8.2 input ledger plus
`libpipewire-0.3-0t64`. The packaging scripts accept the ARM64 0.8.6 package only when its
`Depends` carries that provider.
