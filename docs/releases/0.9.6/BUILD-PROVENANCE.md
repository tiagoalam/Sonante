# Sonante 0.9.6 build and package provenance

The four application candidates were built from source commit `e183d5fcc94c790e7b0f11e1e48b8faf3d8c4a8f`. The approved build receipts were admitted to `packaging/distribution-0.9.6/redistribution.json` in gate commit `fb5192180470405148aeba26baf0c0d203296413` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 52380489992 | `d9e7058afb09573161510109f65583e95d49672d11c6264d7158bbd48e50b39f` | 52386633104 | `db164799f8f1c6a89aaa73efac392f9f2ccd5d944a7d1d989344fb7a5d0029da` |
| deb-arm64 | 52380494947 | `e00eda856adb21c9a7880c4c3ed4997bc1b7da1c564d77ef61116cba9717c496` | 52386638296 | `8bec97794337513ac0e8086db8a2d2a66f988977c8158e6e1d5e94314ae3d278` |
| rpm-x86_64 | 52380500070 | `39b1507d97d48a48c94f06704f22588f49074d37181352406297de5d9bf91ea8` | 52386643299 | `471796589c354104cca642924cb777eac02cf8b13e15e1b614f09c691aff9c28` |
| arch-x86_64 | 52380505141 | `aaabf2e53430cdf51463641c723c2ac34a2e9bea3710ff69b1d8388a06f2540c` | 52386648282 | `a80f9e0c3128786c29bb98615d915a87ab0f6a76f86838b739b84f3ee6aa0f11` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.9.6` are byte copies of the 0.9.5 ones. No package gains a dependency beyond those that replace `gcc-libs` in the Arch package (`libgcc`, `libstdc++` and `libgomp`).

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
