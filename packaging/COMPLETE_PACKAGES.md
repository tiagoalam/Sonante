# Complete Linux package assembly

The Linux packaging pipeline builds application inputs for Ubuntu, Fedora and Arch, then `scripts/complete-packages.py` assembles complete DEB, Fedora-profile RPM and native Arch installers. In CI, the staged Arch source is built as the unprivileged `builder` with `makepkg --noconfirm --cleanbuild`; CI inspects the resulting package and supplies it to the complete-package assembler. Running `makepkg` directly produces the compiled application package input, not a standalone user installer. A complete installer includes the pinned MPD and CamillaDSP runtime payload. Distribute only the assembled package.

The assembler checks input commit identity and checksums, compiled runtime descriptors, payload hashes, sizes, modes and metadata. It rejects missing or extra runtime resources, archive traversal, duplicate paths, links, special files, writable payloads, installer scripts and unreviewed application library dependencies. Ubuntu/Fedora objects retain GLIBC 2.35, GLIBCXX 3.4.30 and CXXABI 1.3.13 ceilings. Arch is checked against its GLIBC ceiling and the OpenSSL 3 SONAME and symbol-version contract. Compatibility libraries retain their original SONAMEs; no cross-ABI symlinks are used. Fedora uses its matching runtime descriptor and system Nettle dependency. These checks do not claim byte-reproducible binaries.
## 0.9.8 packages

The 0.9.8 packages (`sonante_0.9.8-1_amd64.deb`, `sonante_0.9.8-1_arm64.deb`,
`sonante-0.9.8-1.x86_64.rpm` and `sonante-0.9.8-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.8` ledger holds the
approved receipts. The runtime descriptors differ from the 0.9.7 ones in the private
libcurl of the engines (8.24.0), so the input archives and the source materials are
new (`packaging/distribution-0.9.8/inputs-ledger.json`). No new system dependency.
Receipts and run IDs are in `docs/releases/0.9.8/BUILD-PROVENANCE.md`.

## 0.9.7 packages

The 0.9.7 packages (`sonante_0.9.7-1_amd64.deb`, `sonante_0.9.7-1_arm64.deb`,
`sonante-0.9.7-1.x86_64.rpm` and `sonante-0.9.7-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.7` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.9.6 ones, with no new system dependency. Receipts and run IDs
are in `docs/releases/0.9.7/BUILD-PROVENANCE.md`.

## 0.9.6 packages

The 0.9.6 packages (`sonante_0.9.6-1_amd64.deb`, `sonante_0.9.6-1_arm64.deb`,
`sonante-0.9.6-1.x86_64.rpm` and `sonante-0.9.6-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.6` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.9.5 ones. The only dependency change is in the Arch package, which asks for
`libgcc`, `libstdc++` and `libgomp` instead of `gcc-libs`. Receipts and run IDs
are in `docs/releases/0.9.6/BUILD-PROVENANCE.md`.

## 0.9.5 packages

The 0.9.5 packages (`sonante_0.9.5-1_amd64.deb`, `sonante_0.9.5-1_arm64.deb`,
`sonante-0.9.5-1.x86_64.rpm` and `sonante-0.9.5-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.5` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.9.4 ones; there is no new system dependency. Receipts and run IDs
are in `docs/releases/0.9.5/BUILD-PROVENANCE.md`.

## 0.9.4 packages

The 0.9.4 packages (`sonante_0.9.4-1_amd64.deb`, `sonante_0.9.4-1_arm64.deb`,
`sonante-0.9.4-1.x86_64.rpm` and `sonante-0.9.4-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.4` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.9.3 ones; libXss is the only new system dependency. Receipts and run IDs
are in `docs/releases/0.9.4/BUILD-PROVENANCE.md`.

## 0.9.3 packages

The 0.9.3 packages (`sonante_0.9.3-1_amd64.deb`, `sonante_0.9.3-1_arm64.deb`,
`sonante-0.9.3-1.x86_64.rpm` and `sonante-0.9.3-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.3` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.9.2 ones. Receipts and run IDs are in `docs/releases/0.9.3/BUILD-PROVENANCE.md`.

## 0.9.2 packages

The 0.9.2 packages (`sonante_0.9.2-1_amd64.deb`, `sonante_0.9.2-1_arm64.deb`,
`sonante-0.9.2-1.x86_64.rpm` and `sonante-0.9.2-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.2` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.9.1 ones. Receipts and run IDs are in `docs/releases/0.9.2/BUILD-PROVENANCE.md`.

## 0.9.1 packages

The 0.9.1 packages (`sonante_0.9.1-1_amd64.deb`, `sonante_0.9.1-1_arm64.deb`,
`sonante-0.9.1-1.x86_64.rpm` and `sonante-0.9.1-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.1` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.9.0 ones. Receipts and run IDs are in `docs/releases/0.9.1/BUILD-PROVENANCE.md`.

## 0.9.0 packages

The 0.9.0 packages (`sonante_0.9.0-1_amd64.deb`, `sonante_0.9.0-1_arm64.deb`,
`sonante-0.9.0-1.x86_64.rpm` and `sonante-0.9.0-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.9.0` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.8.9 ones. Receipts and run IDs are in `docs/releases/0.9.0/BUILD-PROVENANCE.md`.

## 0.8.9 packages

The 0.8.9 packages (`sonante_0.8.9-1_amd64.deb`, `sonante_0.8.9-1_arm64.deb`,
`sonante-0.8.9-1.x86_64.rpm` and `sonante-0.8.9-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.8.9` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.8.8 ones. Receipts and run IDs are in `docs/releases/0.8.9/BUILD-PROVENANCE.md`.

## 0.8.8 packages

The 0.8.8 packages (`sonante_0.8.8-1_amd64.deb`, `sonante_0.8.8-1_arm64.deb`,
`sonante-0.8.8-1.x86_64.rpm` and `sonante-0.8.8-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.8.8` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.8.7 ones. Receipts and run IDs are in `docs/releases/0.8.8/BUILD-PROVENANCE.md`.

## 0.8.7 packages

The 0.8.7 packages (`sonante_0.8.7-1_amd64.deb`, `sonante_0.8.7-1_arm64.deb`,
`sonante-0.8.7-1.x86_64.rpm` and `sonante-0.8.7-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.8.7` ledger holds the
approved receipts. All four runtime descriptors and the ARM64 `Depends` line are byte
copies of the 0.8.6 ones. Receipts and run IDs are in `docs/releases/0.8.7/BUILD-PROVENANCE.md`.

## 0.8.6 packages

The 0.8.6 packages (`sonante_0.8.6-1_amd64.deb`, `sonante_0.8.6-1_arm64.deb`,
`sonante-0.8.6-1.x86_64.rpm` and `sonante-0.8.6-1-x86_64.pkg.tar.zst`) were built and
qualified through the two-phase workflow. The `distribution-0.8.6` ledger holds the
approved receipts. The three x86_64 runtime descriptors are byte copies of the 0.8.5
ones; the ARM64 descriptor is new, derived from the corrected ARM64 manifest (see
`distribution-0.8.6/ARM64-DERIVATION.md`), and the ARM64 package depends on the system
`libpipewire`. Receipts and run IDs are in `docs/releases/0.8.6/BUILD-PROVENANCE.md`.

## Pinned runtime and ABI policy

`packaging/complete-packages.json` records the pinned runtime packages, hashes, descriptors and corresponding-source materials. The Linux profiles reuse the qualified MPD and CamillaDSP engines and their license inventory. Ubuntu and Arch include the checksum-pinned compatibility objects required by those engines, with their original package identity and copyright files. Runtime executables and compatibility libraries are checked against the descriptors during assembly.

The Arch application is linked against OpenSSL 3.x and the package depends on the `libcrypto.so=3-64` and `libssl.so=3-64` SONAME capabilities rather than a package with a particular name. This supports Manjaro's OpenSSL 3.6.5 package and current Arch's `openssl-3` compatibility package while allowing a newer OpenSSL major version to be installed separately. CI checks the Arch package on current Arch and checks the OpenSSL 3.6.5 ABI used by Manjaro Stable; this is not a full Manjaro installation test. The signed Arch Linux Archive build snapshot is pinned to retain the qualified GLIBC baseline. Changing that snapshot or toolchain requires review against the supported ABI ceilings.

Distro-provided system libraries continue to receive distribution security updates; Sonante does not bundle OpenSSL. The MPD engines' sndio output support is retained, while Sonante-managed output routes use ALSA/FIFO. The package supplies the compatible sndio ABI required by the pinned engines.

## Release source and records

For a release, publish the three complete Linux installers and `SHA256SUMS.txt` as release assets. The checksum file covers those three installers. The public Git tag provides the application source, package build inputs, `LICENSE`, third-party notices and locked dependency manifests. Versioned build receipts, source-material manifests, CI validation and provenance records belong under `docs/releases/<version>/`; they are not additional binary assets.

The assembler writes `SOURCE-MATERIALS.json` directly into the selected `--output` directory. It is a provenance manifest, recording immutable public URLs, byte lengths and SHA-256 values for the runtime corresponding-source archives and compatibility-library package inputs used by assembly; it verifies those inputs without copying the source archives into the output. The public, versioned copy for this release is `docs/releases/0.7.4/SOURCE-MATERIALS.json` (the corresponding location for other versions is `docs/releases/<version>/SOURCE-MATERIALS.json`). The runtime source archives remain available from the earlier public source release; their original license files and notices are preserved there and in the package notice inventory. For a public release snapshot, corresponding source is obtained from that public version tag, not from internal CI source archives.

## Local assembly

Use a clean committed checkout and the matching checksum-verified platform inputs. Work and output directories must be fresh and outside the source checkout. Install the platform packaging tools required by the selected formats (`python3`, `binutils`, `dpkg-deb`, RPM tools, `bsdtar` and `zstd` as applicable).

```bash
python3 scripts/complete-packages.py \
  --candidates /absolute/path/to/candidates \
  --work-dir /absolute/path/to/new-work-directory \
  --output /absolute/path/to/new-output-directory
```

By default the assembler produces the complete Ubuntu, Fedora and Arch installers. Add exactly one `--variant ubuntu`, `--variant fedora` or `--variant arch` to assemble a single complete package and its corresponding source-material manifest. Assembly verifies the platform inputs against the selected source commit; it does not install or execute Sonante, MPD or CamillaDSP. Separate installation, loader and representative platform validation are required before release.
