# Sonante 0.8.9 build and package provenance

The four application candidates were built from source commit `f8cfba73b845541f2442f284c6bce3ee9490e87f`. The approved build receipts were admitted to `packaging/distribution-0.8.9/redistribution.json` in gate commit `84050ca86794a2017c67e391549b7fad33a9b210` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 51133853154 | `cd69e161ef9b5cdc539959237458750721c961523f0b00d572e881ef41e49bbf` | 51196797406 | `8e37d643d6579d186a7b8703bcacb3be3ad48a9a7675286e30025ee38329d7d1` |
| deb-arm64 | 51133887774 | `11110bcb41611f72b4dc29571031dc62af730d9f530c68da72c2f3f8b827ac06` | 51196829483 | `d524123be7d8816db71df9f134424711d2c40b7122221ce7c8c7cf814a9142b5` |
| rpm-x86_64 | 51133924712 | `da3ad5dae1954f283ba8f08140bca2f435895972dcb03e272a38ff182e7cee32` | 51196863196 | `cf04d2b0ee4433783a68fe6e27f6d07b694e2cb921e1a920a87315df6d859e9e` |
| arch-x86_64 | 51133960627 | `63162add0cc0e9ef11f6bde3222b865e303144657650ba130f1abbe7aebb5289` | 51196894965 | `647e1d3e21ac1cae73890f0faa9078a09e641c72c1e83ccc0bc474f5e20e6db1` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.8.9` are byte copies of the 0.8.8 ones.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
