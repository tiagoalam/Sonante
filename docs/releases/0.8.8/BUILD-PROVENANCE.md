# Sonante 0.8.8 build and package provenance

The four application candidates were built from source commit `0d175e973bd01e8697608a98b26b74d41c3374d2`. The approved build receipts were admitted to `packaging/distribution-0.8.8/redistribution.json` in gate commit `f6f2ef5d2e632a24ef61ffb714555b3b3edaaae7` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 50935008602 | `51ecdd270a28ca862b5ef8788bfb701c826e27e44fe666fbe229107c3dc3cd91` | 50944056979 | `5676bfff7d09fd42ae0c756f273f3618f3d26034d772296cdbe251fa61b4e63d` |
| deb-arm64 | 50935034161 | `fb1c85ddddca30f2616c475dec67e88685cccbc51553a2fa2d09c6068733ceb9` | 50944083215 | `ea905227f651e3b154c323b13bc2b924e3612f779f79c855f30fca861a9c8953` |
| rpm-x86_64 | 50935059406 | `2f0be1b732f54641e24e5f61ad28f22ad931ffa34765d2e5d3dc14121512339e` | 50944109691 | `ab4464b3fba1c512457d8804eae215a6a72b4be76dd681ab7a5d53ec2e31b970` |
| arch-x86_64 | 50935085755 | `5aa804e432b657f82faa1b4369864389fe3607eeb36d36ec393417e090f45187` | 50944136229 | `e4692751a7081d13ef9994106fc51bde1ecd1f5d658ecce267525b0df5966386` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.8.8` are byte copies of the 0.8.7 ones.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
