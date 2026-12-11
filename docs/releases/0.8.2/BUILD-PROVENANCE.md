# Sonante 0.8.2 — public build provenance

Each package below is the exact output of its successful phase B workflow. The
source commits link to public application repositories; source archives and
notices are listed in the release assets and their checksums are recorded in
`BUILD-PROVENANCE.json`.

| Target | Package | Build source commit | Phase A run / artifact | Phase B run / artifact | Receipt SHA-256 | Manifest SHA-256 |
|---|---|---|---|---|---|---|
| DEB ARM64 | `sonante_0.8.2-2_arm64.deb` | [`d6d8e201eea66cf52c863caa8e9b4518060a4378`](https://github.com/tiagoalam/Sonante/commit/d6d8e201eea66cf52c863caa8e9b4518060a4378) | [48654593833](https://github.com/tiagoalam/Sonante/actions/runs/48654593833) / 16461771328 | [48659925969](https://github.com/tiagoalam/Sonante/actions/runs/48659925969) / 16461134168 | `9ecb3cf20c7de1d5044c0d0848f9ba4dfad7769c46aa2d7e88b4de3e0981c92b` | `99956a01a0ca549fbce8360ea452d273eb18204c656c489535930d01cfe6978d` |
| DEB amd64 | `sonante_0.8.2-1_amd64.deb` | [`8014fcbd0d95991dfa5526115f0d038823c3d683`](https://github.com/tiagoalam/Sonante/commit/8014fcbd0d95991dfa5526115f0d038823c3d683) | [48668790749](https://github.com/tiagoalam/Sonante/actions/runs/48668790749) / 16465979796 | [48679790850](https://github.com/tiagoalam/Sonante/actions/runs/48679790850) / 16471217686 | `e0cbc55b6363021c1c24200dd7e71235b06f0fcf2902bd6a3bf000ab72a58b92` | `59c3c4158331cdd13a54a4963b4659249d3c66b6546df710554773346e33d0c6` |
| Arch x86_64 | `sonante-0.8.2-1-x86_64.pkg.tar.zst` | [`bd89b1c45f5ae5c5a291de07bfccd67c6a683473`](https://github.com/tiagoalam/Sonante/commit/bd89b1c45f5ae5c5a291de07bfccd67c6a683473) | [48663983992](https://github.com/tiagoalam/Sonante/actions/runs/48663983992) / 16465059189 | [48673326891](https://github.com/tiagoalam/Sonante/actions/runs/48673326891) / 16468462448 | `c11c65417951f56635f0d84be9555685e4f8d32e51c2b4374b31e065e51f6f49` | `4a1ade72cbb4bb83193d2aaac56b82b85fb5c6c2d3342fea5c439b4363c92918` |
| RPM x86_64 | `sonante-0.8.2-1.x86_64.rpm` | [`c0b1969ec6e29ee64532e44037383229d0a9095f`](https://github.com/tiagoalam/Sonante/commit/c0b1969ec6e29ee64532e44037383229d0a9095f) | [48763720067](https://github.com/tiagoalam/Sonante/actions/runs/48763720067) / 16512747487 | [48807274189](https://github.com/tiagoalam/Sonante/actions/runs/48807274189) / 16534604493 | `ecef62405051a7dcd21c15c263762e67ce09475d533980abb78a37be49c0457e` | `9efc6ab7a92e7250657bb4864e290f9f84cc504bd6ec261eab96ded55556c027` |

## Source equivalence by target

A comparison of the compilation inputs at the four public commits found that
`src/`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, and target
capabilities are identical across the four. The x86_64 DEB, Arch and RPM
commits share the same Rust application sources, Cargo manifest and engine
manifests except for the RPM-only profile changes. The RPM commit differs in
`src-tauri/Cargo.toml` and `src-tauri/src/installed_runtimes.rs` to select the
`rpm-runtime-profile` feature and Fedora manifest; it also changes
`scripts/prepare-distribution-runtimes.py` for that packaging profile. The
ARM64 Rust sources and Cargo inputs match the non-RPM profile. Its manifest
contains architecture-specific ARM64 engine hashes. All application and engine
hashes are listed per target in the JSON matrix.

This comparison records how each approved payload was built. The four
applications were **not** compiled from the later private consolidation
checkpoint. The application source commits are publicly addressable using the
links above; the corresponding runtime source archives and third-party notices
are included as release assets. Fedora additionally includes its compatibility
source archive and BZip2 notice.

## Validation scope

The workflow run IDs above represent automated build, package installation,
loader and runtime validation for their declared target environments.
They do not imply that every derivative, desktop session, audio device, format
or physical audio path was tested. Manjaro installation and normal use were
reported separately by the maintainer. Signal Path is not a DAC measurement and
the release makes no universal bit-perfect claim.
