# Sonante 0.8.3 build provenance

All four applications were compiled at `bfe4f4ae2a6cf81a6ce61f3020e93e174c4057fe`.
Phase B approved the Phase A receipts and assembled the existing binaries at
`3aeeae557ca0d715107db5e3bf9518cc0642c1ce`. The public release snapshot is a separate commit based on public
main. It contains the corresponding Linux application source.

| Profile | Installer | Build run / artifact | Packaging run / artifact |
|---|---|---|---|
| deb-amd64 | `sonante_0.8.3-1_amd64.deb` | 48973276693 / 16617186280 | 48979168004 / 16618626956 |
| deb-arm64 | `sonante_0.8.3-1_arm64.deb` | 48975687618 / 16617713944 | 48979170814 / 16619137021 |
| arch-x86_64 | `sonante-0.8.3-1-x86_64.pkg.tar.zst` | 48975711518 / 16618351007 | 48979173749 / 16618912453 |
| rpm-x86_64 | `sonante-0.8.3-1.x86_64.rpm` | 48975727300 / 16617264725 | 48979176531 / 16618796808 |

The CI runs are recorded by ID. Their original artifacts are not public.
The attached receipts preserve the original bytes. The JSON matrix records their
SHA-256 values, runtime manifest and binary hashes, and package and artifact digests.
The shared runtime source archive retains its original filename because the
qualified engines were reused. Fedora includes its additional source archive and
BZip2 notice.

The four packages passed independent installation checks in CI. The maintainer
also installed the Arch package on CachyOS and the ARM64 DEB on an Orange Pi.
