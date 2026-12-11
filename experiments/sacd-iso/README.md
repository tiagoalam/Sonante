# Sonante SACD ISO experiment

This crate is an isolated proof of concept for the Sonante 0.7.3 SACD investigation. It is
not linked to the Tauri application, SQLite catalog, MPD supervisor, or installed MPD
runtimes. It pins `scarletbook` to commit
`6ae5e0aacdd6da423c9cf8c7c4019d89c7dca4a6`.
The pinned package is licensed `MIT OR Apache-2.0` upstream.

## Contents

- `src/sacd_virtual.rs` exposes typed area/track summaries, incremental persistent index
  steps, and read-only virtual DSF access through `Layout::read_at`.
- `src/http_media.rs` exposes a loopback-only, token-gated HTTP server with bounded
  range streaming for a fixed in-memory route table.
- `tests/fixtures/dst-features-2ch-6ch.iso` is a small synthetic fixture from the
  `aclater/sacd-spec` CC0 1.0 conformance corpus. It contains generated test signals,
  not audio from a commercial disc. Its license and provenance are in the fixture
  directory.

Run the fixture checks from this directory with:

```sh
cargo test --locked --offline
cargo check --locked --offline
```

## Index cache safety

The sidecar binds an index to the canonical path, file size, modification time, device,
inode, change time, a small TOC fingerprint, and the selected area geometry. The serialized
index is separately fingerprinted and `AreaIndex::from_bytes` rechecks its own structural
and TOC data. Cache writes use temporary files and rename.

These checks are deliberately fail-closed when observed identity differs, but they are not
a cryptographic digest of all audio sectors. A caller that needs protection against
metadata restoration, hostile concurrent writes, or same-identity content replacement
must use an immutable source or a stronger content identity before trusting a persistent
cache. A complete index costs an initial area scan; restored indexes avoid that scan for
later opens.

## Boundaries

Virtual DSF reads do not create DSF files. The HTTP server only resolves IDs supplied in its
route map; it has no general filesystem endpoint. Its capability URL is secret and must
never be logged. The code does not claim bit-perfect playback, hardware output, or production
lifecycle safety. The MPD experiments and measurements are recorded in the separate
`/tmp/sonante-sacd-073-lab/REPORT-OVERNIGHT.md` report.
