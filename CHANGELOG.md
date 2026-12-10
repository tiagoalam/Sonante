# Changelog

## 0.8.2 — validation candidate (not yet released)

- Coordinate Direct and Equalizer transitions, with unified audio preferences and confirmed route feedback.
- Add customizable Appliance shortcuts, recent and favorite albums across sources, and Local library maintenance and trash controls.
- Improve analyzer cadence and idle behavior. ARM64 runtime validation and release packaging remain separate steps.

## 0.8.1 — validation candidate (not yet released)

- Consolidate Sonante Remote web and Android clients with Desktop 0.8.1 for local homologation. The Android Remote remains version 0.1.0.
- Keep this checkpoint unpublished; package validation and any public release remain separate steps.

## 0.7.4

- Strengthen Shared, Direct and Shared+EQ transitions with session-identified DSP failure handling, cancellation, FIFO ownership, and coordinated MPD/CamillaDSP cleanup with recoverable shutdown.
- Allow up to ten seconds for ALSA to release the device when switching from Shared+EQ to Direct; the wait still returns as soon as the device is available.
- Resolve full source artwork for SACD playback, improve automatic online lyrics lookup for SACD, and preserve local lyrics access across incremental library updates.
- Improve album-grid thumbnails to up to 512 pixels at JPEG quality 88%, without enlarging smaller originals.
- Improve playback controls, seeking, SQLite-backed album actions and saved favorites; harden Plex credential handling across redirects and external authentication URLs.
- Remove Rust dead-code warnings from helpers used only by tests.
- Prepare the 0.7.4 version metadata and distribution contracts; this version was subsequently published as v0.7.4.

## 0.7.3 — validation candidate (not published)

- Prepare the 0.7.3 version metadata and distribution contracts for qualification. No package, tag, or release is published in this step.

## 0.7.2 — validation candidate (not published)

- Add WavPack and WavPack/CUE catalog support, Subsonic/OpenSubsonic sources, personal collections, and the album carousel.
- Prepare the 0.7.2 package metadata and private candidate gates. No package, tag, or release is published in this step.

## 0.7.0 — homologation candidate (not published)

- Make the Local catalog persistent in SQLite, with explicit source registration, progress reporting, navigation and metadata tools.
- Add a manual import action for Local folders saved by the previous public configuration. Import does not change configuration files or music files; unavailable roots remain pending.
- Preserve old favorites and queue data. Local favorites that cannot be matched by exact identity may need to be added again; the old queue is not automatically rebound to SQLite locators.
- Unify Shared, Direct and EQ audio controls while preserving the existing playback engine and route checks.
- Add content-based automatic sample alignment to the optional A/B comparison, retaining manual timing adjustment when confidence is insufficient.
- Add DSF DSD64 mono/stereo input to A/B comparison through PCM conversion only; this is not native DSD playback and does not establish bit-perfect output.
- Improve library activity, navigation, artwork presentation and playback lifecycle feedback.

## 0.6.3

- Generate more varied smart-playlist previews while preserving filters, limits, and queue state.
- Show compact, real online-artwork enrichment progress in the Albums header.
- Add contextual multi-track selection and improve available-item contrast in navigation.
- Surface current MPD playback errors while suppressing stale errors after successful playback.
- Simplify Signal Path presentation: retain objective route, format, and observed-output details; remove bit-perfect certification.
- Use the ALSA Direct compatibility setting validated on the FiiO K17 and Astro A50. The interface makes no bit-perfect guarantee.
