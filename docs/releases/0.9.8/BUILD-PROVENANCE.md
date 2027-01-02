# Sonante 0.9.8 build and package provenance

The four application candidates were built from source commit `65cca5c4fe1400f28fa77a24cdf91ba1ed4b9075`. The approved build receipts were admitted to `packaging/distribution-0.9.8/redistribution.json` in gate commit `a87aa80` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 53233791731 | `aea4e4c6ed2e2cfd852b777c5597ca0b70217085c21145fad4e559b7d97d91b0` | 53240570320 | `be1d97efd1b7f076016a39a9a27369a242f4fe9b64e5b64652c55d7a82b18e1c` |
| deb-arm64 | 53236383536 | `c7983e5119c8c0ade17be45bab72bd9a1acd49f1dfc96a9898f1cc750c21f605` | 53240992960 | `f6924d5a77bf26ac023d7783b5ae3cc967575794e2408113f3344ce1c05b2eaa` |
| rpm-x86_64 | 53236391565 | `89139e550a76d4e7b1d7f3e6e05204b639394ca60bf03de99fb377dd7b4ecf68` | 53241000786 | `473b424a32f08b2cb5ce4e6ce112bc0ec8b01d00532538f920af8324e1b34c47` |
| arch-x86_64 | 53236399958 | `25515c2a5a3dadf673f3a20f201df09d9d9ddea325d62dd5c4b2c16a734e0ac1` | 53241008838 | `393ea28aa5c12d9a2b8ce0ec827376eb9ebec7220dc65ede4c104484e49e24e3` |

The runtime descriptors in `packaging/distribution-0.9.8` differ from the 0.9.7 ones in the private libcurl of the engines (8.12.1 to 8.24.0, built with `packaging/build-engine-curl.sh`). The other engine files are the same. No package gains or loses a declared dependency, and the glibc each one requires is unchanged. The corresponding source is `sonante-0.9.8-runtime-sources.tar.zst`.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
