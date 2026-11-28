# Sonante 0.7.4 source, provenance and verification

This directory keeps the release records versioned in the public repository. Following the 0.7.2 publication method, the release page is intended to contain only the three Linux installers and `SHA256SUMS.txt`; the source, build and validation records are kept here.

## Planned download assets

- `sonante_0.7.4-1_amd64.deb`
- `sonante-0.7.4-1.x86_64.rpm`
- `sonante-0.7.4-1-x86_64.pkg.tar.zst`
- `SHA256SUMS.txt`

The checksum file covers only the three installer packages. Download the matching package and checksum file, then run `sha256sum -c SHA256SUMS.txt` in the same directory.

## Corresponding source

The public `v0.7.4` tag and its generated source archive are intended to provide the application, Linux package build inputs, `LICENSE`, third-party notices, locked dependency manifests and scripts. The approved Linux packages were built from approved candidate commit `0cc4310f97181e40be142d11b103f696f8b36ce3`; the public snapshot preserves the public `v0.7.2` history and carries forward the package-relevant functional sources. The CI-generated source archives from the build checkout are not reused because they contain internal paths excluded from the public source snapshot. See [public source provenance](PUBLIC-SOURCE-PROVENANCE.json).

The application is distributed under GPL-3.0-only; see the repository `LICENSE` and `THIRD_PARTY_NOTICES`. Bundled runtime components retain their own license files and corresponding-source materials.

The packages carry pinned MPD/CamillaDSP runtime components and compatible support libraries. Their corresponding source materials remain publicly downloadable from the prior `v0.5.5` source release and are recorded with exact public URLs, lengths and SHA-256 values in [SOURCE-MATERIALS.json](SOURCE-MATERIALS.json). License notices and package copyright files are retained.

## Build and validation records

- [Build receipt](BUILD-RECEIPT.json)
- [Source-material manifest](SOURCE-MATERIALS.json)
- [CI and manual validation](CI-VALIDATION.md)
- [Public source provenance](PUBLIC-SOURCE-PROVENANCE.json)
- [Package checksums](SHA256SUMS.txt)

The receipts identify the approved build commit and package hashes. The public tag provides corresponding application and package source; source materials for pinned runtime components are separately available from the URLs in the manifest. The available checks are not a general bit-perfect claim or a universal compatibility guarantee.
