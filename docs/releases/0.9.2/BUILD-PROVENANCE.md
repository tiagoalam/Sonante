# Sonante 0.9.2 build and package provenance

The four application candidates were built from source commit `c59b49f3a53ae9a0910ba4a3b1d5e8974c242d7f`. The approved build receipts were admitted to `packaging/distribution-0.9.2/redistribution.json` in gate commit `cf659bdf95ef57916e3e85e8912aeddd9847e097` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 51832196537 | `160a4078bc18eb96dd7d0fd7d2c88cd3a95650549a761345aecf19df7ad076bb` | 51839730730 | `86f878128f7e50bd823761356c1916816f4eb84cd0c13e5e70f71fdb149046f6` |
| deb-arm64 | 51832199629 | `0323f59d5c6a1e366019d2d895dd12140468dd71651b5eb1b4ddb4774bd476d2` | 51839734994 | `44e3783b6eb2127edcb4c60b4f51b62f4deec44fa697cfff278842449cee736e` |
| rpm-x86_64 | 51832202933 | `9384c55b83ba542763fdd77c77d6ec38fcd4071d2bcf9034bc6c5f3a83a4e1d9` | 51839737651 | `414a5b7514e8796af959b2b50c8291215cab7da0aa24186e3c7e72176962ed57` |
| arch-x86_64 | 51832206611 | `92577a5804100b7c6bfece4606b66eabf264333d7808ceb8618aa13b84b951a5` | 51839740546 | `34a512599e296c2647e1be246d7d9e7b1d7dd22250f7d1f272434793848851d6` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.9.2` are byte copies of the 0.9.1 ones.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
