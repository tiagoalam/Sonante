# Sonante 0.9.0 build and package provenance

The four application candidates were built from source commit `d23c98002d31363a23c709d363c7e30079dca19c`. The approved build receipts were admitted to `packaging/distribution-0.9.0/redistribution.json` in gate commit `dc866674952893ace73413f1248f0cae0b4b87ad` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 51440892266 | `d0c42dd57182a733a6c7631e93d664f52255b39ca835d37119560508d7910fc7` | 51450610726 | `d2b495afaa90874f79df03c4ea7eb692dab3c2ed013f0b51ffacc9acccf1b0f7` |
| deb-arm64 | 51440898352 | `c810d861b14427bf46f4e860ed9f6a84ac15ad9cb3833139335efd8ed28fa193` | 51450615810 | `71026c165c2a64f74d2f36ae4af9bc1a3772db955c87bc41b838d46a3f7ddc96` |
| rpm-x86_64 | 51440904133 | `a3f7683580fc479dd4bc16aa0562b19673828608ffbdc7b41f6d955945ebc25a` | 51450620959 | `7305e020373597051f587540645fa9ed4f4b09e5119757dd0101c47e40838772` |
| arch-x86_64 | 51440909879 | `8d96872c2f58d65f231a895d115c82aeac6101cb471eac0584bc0a78b59a43cb` | 51450626145 | `1816913513ebbc4d2d502de363faac17a6113421ca9e28d62baf1dab462182d9` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.9.0` are byte copies of the 0.8.9 ones.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
