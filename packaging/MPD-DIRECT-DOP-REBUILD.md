# Rebuild record: MPD Direct DoP period silence

This record describes the admitted MPD Direct candidate and its corresponding
source sidecar. It does not claim that another build will be byte-identical.

## Source and patch

- MPD 0.24.15, upstream commit `b1c87eb85e9b211369e42433526b55469bf1b6c9`.
- Source sidecar:
  `runtime-source-materials-consumer-clock-dop-tail.tar.zst`, 261.809.589
  bytes, SHA-256
  `3dcc805de5a31a6522e23d5cc5e01c4cf574d6d7f59f8d0062c42fc2a30ed96a`.
- Corrective patch:
  `packaging/mpd-direct-dop-period-silence.patch`, SHA-256
  `90db45ef61a362e0c350f4e77ab70285470b3b695eeefcedd0814d83494533b8`.
- The source sidecar contains the exact previous Direct patches and the DoP
  patch, with a regenerated `SOURCE_MANIFEST.json`. MPD EQ and CamillaDSP source
  and binaries are unchanged.

## Qualified build profile

Use an isolated Ubuntu 22.04 build root with GCC/G++ 11.4.0, Meson 1.3.2,
Ninja 1.10.1, fmt 12.0.0, liburing 2.14 and PipeWire 0.3.48. Preserve the
qualified Meson arguments and runtime dependency map in the source sidecar.
Configure and build only `mpd-direct`, using debugoptimized mode, assertions,
C++20, no LTO, and the existing path-remapping recipe. Do not rebuild MPD EQ,
CamillaDSP, or the desktop app.

From the extracted source archive, apply the patch once in `engines/mpd-direct`:

```sh
git apply --check ../../patches/mpd-direct-dop-period-silence.patch
git apply ../../patches/mpd-direct-dop-period-silence.patch
python3 /build/build-commands/configure-mpd.py mpd-direct
ninja -C /build/mpd-direct/build -j3 mpd
```

The final link must resolve the qualified private `libcurl.so.4` object
directly, SHA-256
`2844a21088f6fd23fcdf37cb581444b01cd0de49f73272362e5e1e9faa68d472`, and keep
RPATH `$ORIGIN/lib:/usr/lib/sonante/runtimes/v1/lib`. Do not use a system curl
development symlink for the final link. Exact build and link logs remain with
the CORE-08E provenance artifacts.

## Admitted identity and ABI

- MPD Direct SHA-256:
  `63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc`.
- Build ID: `cef661fbfab4e3719e3a6d66765abdb6a757618b`.
- Size: 59.940.640 bytes.
- `DT_NEEDED`: 63 entries, same names and order as the qualified reference.
- ABI maximums: GLIBC 2.34, GLIBCXX 3.4.30, CXXABI 1.3.13.
- MPD version, plugin set, codecs, outputs, and feature list match the qualified
  reference. The same binary identity is pinned for Ubuntu/Arch, Arch, and
  Fedora; each profile keeps its own resource map.
- MPD EQ remains
  `6b9cb9820c1704175af312377fae6f20ad80486f69ee17cd190bc6390bc1d5ff` and
  CamillaDSP remains
  `820dc36491dfffb6ccf02afe1b804add6968095bf5e649918c5d523fdabfeb85`.

The final SHA was approved by the owner-run synthetic digital tests. See
`docs/audio-digital-validation.md` for tested PCM, native DSD and DoP cases and
the limits of the ALSA file/null capture. This does not qualify every physical
DAC or declare universal bit-perfect playback.

## Private runtime bundle handoff

The verified stage bundles and transfer archives are retained outside Git at
`~/sonante-core-audit/CORE-08E/artifacts/runtime-bundles-dop-tail-verified/`.
The transfer directory contains these pinned files:

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `mpd-direct-dop-tail-ubuntu.tar.zst` | 101059892 | `ce618febac7ef27e9b1823158d839ff376092153b3d8320bb0400cff4eba426d` |
| `mpd-direct-dop-tail-arch.tar.zst` | 101133145 | `2706f706a9a7b3480cb747a730007655dfa31e705ccfb77f8252e27698ede537` |
| `mpd-direct-dop-tail-fedora.tar.zst` | 100984699 | `2267c12dc0cf34fa0e5d1df438e2caf9dc323f07c9adb93591ae2d3610782bea` |
| `runtime-source-materials-consumer-clock-dop-tail.tar.zst` | 261809589 | `3dcc805de5a31a6522e23d5cc5e01c4cf574d6d7f59f8d0062c42fc2a30ed96a` |

All four files fit the private-release helper's 512 MiB per-asset limit. The
profile archives contain `ubuntu/`, `arch/`, or `fedora/` stage roots. The
source sidecar is the pinned corresponding-source archive itself. Verify the
transfer checksums before extracting and verify each extracted stage with
`scripts/verify-private-runtime-stage.py`.

`scripts/ci-private-release.py` now recognizes a `runtimes` asset group, and
`scripts/complete-packages.py` accepts the extracted root through
`--runtime-bundles`. The current private-release helper still restricts its
repository, branch, and version context to the 0.7.2 test mirror, and the
current packaging workflow does not download this group or pass
`--runtime-bundles`. Therefore this candidate is not yet available to the
0.8.0/0.8.1 packaging workflow. Do not publish the files or claim CI distribution
readiness until an authorized workflow change provides the run-scoped private
transfer for this branch/version and passes the bundle root to the packager.

After that workflow contract is approved, its transfer steps must upload the
four files above as one `runtimes` group, download that same group into a fresh
`RUNNER_TEMP` directory in the packaging job, verify `SHA256SUMS.txt`, extract
the three profile archives into a fresh directory outside the checkout, and
copy the source sidecar into that directory's root. The packager must receive
that directory using `--runtime-bundles`; it verifies the target runtime
descriptor, staging receipt, source sidecar identity, payload hashes, sizes,
modes, licenses, and inventory before it assembles an installer. No private
asset was published and no remote workflow was run during CORE-08F.
