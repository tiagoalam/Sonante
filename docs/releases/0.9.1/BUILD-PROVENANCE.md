# Sonante 0.9.1 build and package provenance

The four application candidates were built from source commit `671b9f77676e4d979a880ebd331f6fe03e21c52e`. The approved build receipts were admitted to `packaging/distribution-0.9.1/redistribution.json` in gate commit `16da11f7d40c7ec9fe4b5d0710a7d515678a0580` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 51638115212 | `ff1b131556d8e25d4de96c76a96caea4cf5700234191f5a0d82d3d6d25d4d9d4` | 51652160040 | `3d5d3f92a8a43b0c692ad8776c1657f5033e684cc7c3831ac59017cd2eba08eb` |
| deb-arm64 | 51638126409 | `132632d50e767a4bd0d73e50ed7881a0ddc9e343284827a24efcaeaf010ceb5c` | 51652178085 | `9cbbf977fe2fd7f36e93f1fb85d2ea674baafeff083fde59a182e036f1d4f9a5` |
| rpm-x86_64 | 51638137424 | `7fc7cb21582c276439d6e5b35e3a0340290f53cb508934ef72c37daeb4d816f0` | 51652196228 | `e07a0c7653d49dcc6453dee506fc7dc2961c67c5ca51ff4ea375cadaeac59462` |
| arch-x86_64 | 51638155749 | `2a9215e0d62bf35e71e7aff209a9d13ed678436cb25bbc86d37641224827eb00` | 51652207334 | `9885fe0ee070a949080cd26e68d552ce0e5c75f9af711c61e03a349fddc58b37` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.9.1` are byte copies of the 0.9.0 ones.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
