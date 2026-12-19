# Sonante 0.8.6 build and package provenance

The four application candidates were built from source commit `85be6ab1dc4a417510cb39cfed9635680aea7934`. Candidate archives and approved build receipts were admitted to `packaging/distribution-0.8.6/redistribution.json` in ledger commit `8458429` (ledger SHA-256 `7ea6aea1501255f97a65808cd8e3bf17c1c48e8ad53f7c63ab31d550ef367816`).

The official package phase used those admitted candidates without rebuilding them. The gate commit `dabf4875401a4aa09e0f9623429d5c7065a7d2fe` differs from the build source only in the ledger and the workflow. Package CI ran on the private development repository at that commit. Run IDs are recorded so the package results can be reconciled with the preserved CI evidence by the maintainer. Independent target-image installation checks passed for each package.

| Target | Build run | Candidate SHA-256 | Approved receipt SHA-256 | Package commit | Package run | Package SHA-256 |
|---|---:|---|---|---|---:|---|
| deb-amd64 | 50519474340 | `385f8520709a9381c6b4b71670b13d974da4c7b9c54947cd245acfc1a98f5534` | `a93df9c587b123cef8b663d58017e05a37db497c72a67cc3cf5c621198720eb8` | `dabf4875401a4aa09e0f9623429d5c7065a7d2fe` | 50529067757 | `bb2849b8ba2f04b8bc1395f550aa5daa7508e7783a09583ead681551836baf17` |
| deb-arm64 | 50519483815 | `aad79af95ca5947778c95f44cdfb972782bec0948755abfee64af749b513cae9` | `395ae83c0e85c514aa3c7d93f2498f52c13077e77a7760ddcb7c081b0cb49fb3` | `dabf4875401a4aa09e0f9623429d5c7065a7d2fe` | 50528634639 | `17bde5b4d5dcc74b8b7f430c00619cd11d86b32d0e51e23e982617fe36cd4086` |
| rpm-x86_64 | 50519492794 | `056b521040298bad588f38d4ec2bf55a353c373c60e19b88f740da44a3cb692a` | `5c5125bac550abcea798ddf922e76a58a6bc76355a32db5a2763c4a5caf319f3` | `dabf4875401a4aa09e0f9623429d5c7065a7d2fe` | 50529458543 | `b5fd68f7b0e9cfef32068ac9467c411936d629f10d75e78125d7de6970b5c127` |
| arch-x86_64 | 50519501763 | `71bc6db5f937e4996273dc75a43b437559a6768d97434314720bd0ee9d5ace1a` | `92d22474dd9c631e6366b13fbf546d6c68eb5ac868b6e01054db1b0dbe23662b` | `dabf4875401a4aa09e0f9623429d5c7065a7d2fe` | 50529832537 | `de4f571f007afb8fd287dc380afb5d12ce6cd7ed7beb5775617a8ff7636084e4` |

The ARM64 runtime descriptor is new in 0.8.6: the MPD engines load the system libpipewire, and the ARM64 DEB depends on `libpipewire-0.3-0t64`. The three x86_64 runtime descriptors are byte copies of the 0.8.5 ones.

The release assets include all four packages and `SHA256SUMS.txt`; final byte sizes are recorded in that checksum manifest. The install checks validate package integration in their independent images; they do not qualify physical audio, analog output, or bit-perfect behavior.
