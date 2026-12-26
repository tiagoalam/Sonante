# Sonante 0.9.3 build and package provenance

The four application candidates were built from source commit `f8adba66cba18c1a734f801d5ea224d3d60fab2f`. The approved build receipts were admitted to `packaging/distribution-0.9.3/redistribution.json` in gate commit `fa3aadc330df55e6aadb96a624bc2f115d4f0508` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 51944766437 | `b0128b86bddba21c2078dcb4cd68a58267ccf0b1a91cf581b1a8360e6002f656` | 51955743349 | `5c6e904f22ca3bfc9af56ae37bf388c52c4554188c5dccb222a1214c32818414` |
| deb-arm64 | 51944769948 | `a4f99390116812982d276bf21d3072b6c33392ebcbf3ecfab8916b0fd33ef75e` | 51955746415 | `e1f2ad08fb17f9dce6e3024839bbd44df7656fb02b89903d5aefa55afdd374b8` |
| rpm-x86_64 | 51944773014 | `8e516f78a8b5f785a0a52eba4ead0aa494ddddbcd4a813980f31bda99268f686` | 51955749687 | `08ecec173cc7a42a0d6a98b912ccedfe7c5d60463a88cad43bd81245fcda68d7` |
| arch-x86_64 | 51944775768 | `d0fda48223852c109cc1e5655bfe78020c4851b706e0b0bc74677093c1034848` | 51955752645 | `d138c64bc8f6a2a7f51fd49c42232d82b197a448f54125fbffce7bff7c0e16ed` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.9.3` are byte copies of the 0.9.2 ones.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
