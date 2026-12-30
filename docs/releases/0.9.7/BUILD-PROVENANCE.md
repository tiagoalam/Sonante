# Sonante 0.9.7 build and package provenance

The four application candidates were built from source commit `24f363cacdfeda5901d119661529af04bcef285c`. The approved build receipts were admitted to `packaging/distribution-0.9.7/redistribution.json` in gate commit `5c3c0b95fd017a374d7d895e8ad558b90db12298` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 52730922766 | `ead191dabcd23652973b124045013d331fd0f9bd660dbe3ae31531f47b35914d` | 52737552943 | `348416aea321e8165c2da06009c6391208d273e92308c3fa74363c92a161f637` |
| deb-arm64 | 52730927061 | `d8c37eaf3bbee4ec2c0920806394a002359978a93b5327643cd8ddbe5fd8de4b` | 52737557145 | `29e022a85f048c0f21b2e3565d24d5673dd080b5dfd2559431a09139a2d49794` |
| rpm-x86_64 | 52730931332 | `fca94cba1dea64fd6c2b41023823ba8aaa7c50da0f61b56ff3fc64cc8fb3a300` | 52737561329 | `c680ad146778680890af5ba753255f91e562c39dde5eb43bb4efd06a657621c7` |
| arch-x86_64 | 52730935471 | `38231dda2e8c8495c72d86b19b07186a2c81035221e0288fe245ddafe8f4183f` | 52737565784 | `64a07cdf93626a3a503c890cb7f8dfb204dfa8d8fe5676e27a8659e5731f726e` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.9.7` are byte copies of the 0.9.6 ones. The engines are the same and no package gains or loses a declared dependency. No Rust package was added to `src-tauri/Cargo.lock`.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
