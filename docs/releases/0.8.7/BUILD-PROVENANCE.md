# Sonante 0.8.7 build and package provenance

The four application candidates were built from source commit `104eb015a8744a25024c3f9f425a8c0b79e5890b`. Candidate archives and approved build receipts were admitted to `packaging/distribution-0.8.7/redistribution.json` in gate commit `5449b2b6fd8c4d1a9f64d61570fb5134f791e361` (ledger SHA-256 values below are the SHA-256 of each `materials/receipt.json`).

The official package phase used those admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py` (the gate test, which is not part of any package); the 0.8.6 gate excluded only the ledger and the workflow. Package CI ran on the private development repository's `work/sonante-0.8.7-dist` branch; the public repository runs only development validation.

| Target | Build run | Candidate SHA-256 | Approved receipt SHA-256 | Package commit | Package run | Package SHA-256 |
|---|---:|---|---|---|---:|---|
| deb-amd64 | 50699489349 | `622034f46c9c456f8f1d667b13abfba5409ba53467c6d1d2815a5eba4442b630` | `cfdd8dbe6fe3d31ea7435bd805c03fb6804b3101e88a244a279bdfe1912d58d4` | `5449b2b6fd8c4d1a9f64d61570fb5134f791e361` | 50711302347 | `00d7b45c9a921d99486f5bb6694f516b2c1bfdfbce3b732074c772922b0e27e5` |
| deb-arm64 | 50699500126 | `aea4f6e0d38cd4c97d54f25cdfb5d7a78576975a7bd54c0db0f18a211b1b52d0` | `b22008bc4cfd78a166ff6e18fdd691e35a0edf09542a25b06aa859d5a1d52392` | `5449b2b6fd8c4d1a9f64d61570fb5134f791e361` | 50711314549 | `f69ea37ff459738f4a488eee4e850f67b497bccd402754f443fc0e1b969ecd69` |
| rpm-x86_64 | 50699510276 | `2f8a1dffc240e8de0f4d70b3b6fe705531dfae6ca15555a144aa9941969212c4` | `09b9812ef36340e40ca411bb69a7233b8d32ed10e457072674c4c51597370ce4` | `5449b2b6fd8c4d1a9f64d61570fb5134f791e361` | 50711325128 | `bde627ca2f2852fa54afb819547586cdc5d93ce152979b577737b57429181ed3` |
| arch-x86_64 | 50699520432 | `ee5ba18e423ff0a76df94119c4f9d0ae5863dd300f57b1a00ab8e845deeca6c8` | `d3c9929375ac9db3e1b23f457a685c15599f3c28f9a03899d56bbd7321859395` | `5449b2b6fd8c4d1a9f64d61570fb5134f791e361` | 50711335882 | `006af8e9d6ac0d1baa8267c0b9bac2e53a0c3feee8bc5eacf148f5559e8fea88` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.8.7` are byte copies of the 0.8.6 ones; the runtime source and notice assets have the same SHA-256 values as in 0.8.6.

The release assets include all four packages, the runtime source and notice files, and `SHA256SUMS.txt`. The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
