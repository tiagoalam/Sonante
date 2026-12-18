# Sonante 0.8.5 build and package provenance

The four application candidates were built from source commit `cafed90470c14224085f95d0686ec9b514e7cfc3`. Candidate archives and approved build receipts were admitted to `packaging/distribution-0.8.5/redistribution.json` in ledger commit `35f32359fc98556a785c38a837260a587c2fe43b` (ledger SHA-256 `93c0ad8b15fd8a6e9cb065c0384faacba52f5e8fe596c09be4893fb501ce296a`).

The official package phase used those admitted candidates without rebuilding them. Package CI ran on the private development repository at the commits below. Run IDs are recorded so the package results can be reconciled with the preserved CI evidence by the maintainer. Independent target-image installation checks passed for each package.

| Target | Build run | Candidate SHA-256 | Approved receipt SHA-256 | Package commit | Package run | Package SHA-256 |
|---|---:|---|---|---|---:|---|
| deb-amd64 | 50195223266 | `928e9227cd4bf15ecb1d6f7a71052a85dc42ede8dcc5a55da1efa680dc39fe51` | `3544c4056ca45a9128a43864a212fe9508a6a0b21d5ea9834e6e9a8396645493` | `d02e2f607340b7a0cc95e479cba92259d708aa1a` | 50258963634 | `e8928b3a1d842bd3140d4dd05ffd08fa1765a89ae3da2b3f1169ee949850c309` |
| deb-arm64 | 50195262011 | `0cbba36c9c718289425515f488c21e4ef79c02a49e88f55530312bb0f75fb599` | `f30947aa0e690f32abdd1eb58e0319f88236c2ee2579bb1014005ba5b630be76` | `d02e2f607340b7a0cc95e479cba92259d708aa1a` | 50258968098 | `da4872fe05e4d0df3f4033421c9dd745160d9b19cd906b583b6778454b8d6d15` |
| rpm-x86_64 | 50195288077 | `2d1b1d812da586ab305e03ad7ea0ca33a90f621affcf6691a68f2c3dd6f43a0f` | `bd668fcbac8fc2f391d8acbb7ed6ad51c9c817df72b0c937d4937d4ed023f057` | `a282fadd0b627b76ce37d07c485e2fc2780f2788` | 50258423698 | `23c5e8eb74c5dc7625cf200ed561bf516dcfe57bad9f737856e78f14e1794224` |
| arch-x86_64 | 50195313080 | `8e4494859e10b8facc88514499df7cbea07d10abec35368304ad6393e7f4cd8c` | `6061179029fad2662e8c32c2b1d3e947affd527aefd01fd9489c74f14b0b1b7f` | `a282fadd0b627b76ce37d07c485e2fc2780f2788` | 50258429428 | `ee0c7fb59d5d3ea0086a10a021335cd598061e0536ac3ea99d81227660b20ca7` |

The release assets include all four packages and `SHA256SUMS.txt`; final byte sizes are recorded in that checksum manifest. The install checks validate package integration in their independent images; they do not qualify physical ARM64 audio, analog output, or bit-perfect behavior.
