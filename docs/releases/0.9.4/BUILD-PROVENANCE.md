# Sonante 0.9.4 build and package provenance

The four application candidates were built from source commit `307e7f794c7c9ee62867761b88c5bc39d369cd63`. The approved build receipts were admitted to `packaging/distribution-0.9.4/redistribution.json` in gate commit `97c55a5fcdb589eaacfd6a4853f0dd27c887f228` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 52099492780 | `f7e445a1408d7119006032e5a7a7389eb7960dce00bd70ab33a7dca1450c46c1` | 52104437978 | `d08a369456c5082e56bd0df2a92d4857b59d19b8a0a3895d3efec1a738f3e558` |
| deb-arm64 | 52099509196 | `63f236c1419d453995916982d526eba2962a5b5d4db849685cbc3495fce4d61c` | 52104454984 | `396a2e948c80c5ed6984c305c52a232e2c6c33b6def1dcd737bb82842c5a9ecc` |
| rpm-x86_64 | 52099525572 | `bffcd49c7e7cfc3607e7a98ffcdf44638af5f2276fde2ee32430de37b697b941` | 52104473055 | `2ce4b8645edda8d42d7cf8ea90f5e7cf6ec61ce274f293826f8d0a03744cc0b2` |
| arch-x86_64 | 52099542901 | `17f085693115bc621571f6fc876b7e58b371a44aac8d94c6fe47fd7dd0d71902` | 52104490277 | `ab22055c5db20355cc8d2c11269d73249d8df2d2b8984c4b29f46eb8a83af315` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.9.4` are byte copies of the 0.9.3 ones. The assembly adds libXss to each package's dependencies.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
