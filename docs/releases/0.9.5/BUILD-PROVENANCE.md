# Sonante 0.9.5 build and package provenance

The four application candidates were built from source commit `e9da04a19f4a77f6d3a16b3fe5fa68ecc017e637`. The approved build receipts were admitted to `packaging/distribution-0.9.5/redistribution.json` in gate commit `7bc2425a6dbf74311a4a0bda87743c077ff9f2fd` (receipt values below are the SHA-256 of each `materials/receipt.json`). The official package phase used the admitted candidates without rebuilding them. The gate commit differs from the build source only in the ledger, the workflow and `tests/packaging_test.py`, none of which is part of a package. Package CI ran on the private development repository.

| Target | Build run | Approved receipt SHA-256 | Package run | Package SHA-256 |
|---|---:|---|---:|---|
| deb-amd64 | 52182785734 | `ef05ce50da8e1a76b8b095598e6af9e48af2bc047225954ed959dc915d782d01` | 52188318053 | `492c6566c4bf15aae59fde0c094c7ca48222c5f38d735ed504ab4862d9d0a146` |
| deb-arm64 | 52182804094 | `3959019a11cfeaa26298a54c2f7e27e8a75cfe7a4adf719ab3ca73a9d6215ec2` | 52188334537 | `d2b00c2a3b0e1fe74d89213a618aa526024761ead24be17373ac5d03e7175638` |
| rpm-x86_64 | 52182822280 | `325236c7983fb2dea660077b5c78927b2f917030d7ac0c0cbeb29d5e068d6691` | 52188353686 | `6ccfdac6e05c65d97e5696bafde524b928ae49c5afb2974fb42c5f790fbee00b` |
| arch-x86_64 | 52182840773 | `10675fb6dcaf2938f63c2b20619d36c07ba61cab0dc08a0ef2c7dfa6315a8050` | 52188376612 | `2fbaac455c1813a329ddc156460808acfb9c53b01b602442a8b95f35815e870e` |

All four runtime descriptors and the ARM64 `Depends` line in `packaging/distribution-0.9.5` are byte copies of the 0.9.4 ones. No package gains a dependency.

The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect playback.
