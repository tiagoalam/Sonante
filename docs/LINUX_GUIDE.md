# Sonante — Linux user and technical guide

**A library-first music player for Linux — local collections, Plex, Jellyfin and Navidrome, in one place.**

Sonante is a desktop music player built for people who want to **listen to, navigate, and maintain their music collections** without giving up control of playback. It combines local folders, Plex Media Server, Jellyfin and Navidrome with a dedicated [Music Player Daemon (MPD)](https://www.musicpd.org/) instance, a native Rust backend, and a React interface.

**Platform:** Linux x86_64 and ARM64 · **Interface:** English / Português (Brasil) · **Stack:** React, TypeScript, Tauri, Rust, MPD, ALSA

[Releases](https://github.com/tiagoalam/Sonante/releases) · [Report an issue](https://github.com/tiagoalam/Sonante/issues) · [Source code](https://github.com/tiagoalam/Sonante)

## Highlights

| Area | What Sonante offers |
| --- | --- |
| **Local music** | Multiple local folders and mounted shares; album, artist, year, genre, and folder browsing; source selection and incremental library updates. |
| **Plex** | Account authorization, server/library selection, album and artist navigation, years, genres, collections, and remote playback. |
| **Subsonic** | Navidrome and compatible Subsonic/OpenSubsonic servers: album browsing, incremental loading, local favorites and playlists, unified search, recent history and queue restoration. |
| **Jellyfin** | Albums, artists, years, genres, search, local favorites and playlists, recent history and queue restoration. |
| **Headphones** | Named adjustments from published measurements, downloaded with your consent, with loudness-matched comparison and a blind test. |
| **Online radio** | Worldwide station directory with name, country and genre filters; favorites, manual stream addresses and live playback. |
| **Playback** | Queue management, play/pause, next/previous, seek, session restoration without automatic playback, and desktop media-key integration through MPRIS2. |
| **Collection tools** | Source-bound favorites, manual and smart playlists, availability-aware playlist playback, local album diagnostics, and reviewed FLAC tag editing with per-file results. |
| **Scrobbling** | Optional Last.fm and ListenBrainz connections for eligible Local, Plex, Navidrome and Jellyfin listening. |
| **Artwork & browsing** | Three catalog layouts and three cover sizes across every source; virtualized catalogs and artwork caching with bounded work. |
| **Audio controls** | Shared and Direct output choices, device availability checks, ReplayGain settings, an explanatory Signal Path, and a shared Now Playing layout with visualization, an artwork queue, embedded, detached, and fullscreen modes. |

Sonante is designed for substantial, imperfect real-world libraries: multiple storage locations, multi-disc albums, CUE-based albums, varying metadata, and sources that may temporarily become unavailable.

## Desktop and Appliance

Sonante keeps the Desktop and Appliance interfaces and retires the separate Simple and Full usage modes. Remote and UPnP retain their own opt-ins.

The Appliance Home, like the Remote Home, shows recently added albums in one tab per source. Each section loads on its own and opens with what it showed last; the Appliance keeps that between starts, without passwords or tokens. The Appliance player has volume, mute and the sleep timer.

## Installation

The [universal Linux installer](https://tiagoalam.github.io/Sonante/install.sh) is the recommended method. Run it as your normal user; it discovers the latest stable release, selects the matching official package, verifies its SHA-256, and asks before using your distribution's package manager:

```bash
curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh
```

To inspect it first, download `install.sh` separately and review it before running. The installer also supports `bash install.sh --dry-run`. It needs Bash, curl, Python 3, GNU coreutils, awk, sed, and pgrep. It uses the native package tools (including vercmp and bsdtar on Arch) and requires sudo only for installation. If the GitHub API is unavailable, retry later or use the manual release downloads.

Use `bash install.sh --dry-run` to check compatibility and package integrity without requesting administrator privileges or changing the system. SHA-256 detects file mismatch; it is not an independent cryptographic signature.

The installer supports Ubuntu 22.04 or newer and Linux Mint on Ubuntu 22.04 or 24.04 bases on x86_64, Debian 13 on x86_64 and ARM64, Arch Linux/Manjaro/CachyOS on x86_64, and Fedora 43 or 44 on x86_64. It rejects other distributions and architectures. [Fedora 43 reached end of maintenance on December 2, 2026](https://discussion.fedoraproject.org/t/fedora-linux-43-has-reached-end-of-life/210034); upgrade to a maintained Fedora release when possible. For a manual installation, download the matching package and `SHA256SUMS.txt` from the [latest stable release](https://github.com/tiagoalam/Sonante/releases/latest), verify with `sha256sum -c SHA256SUMS.txt`, then install with APT, Pacman, or DNF as appropriate. The release page retains direct downloads and current filenames.

These are compatibility targets, not a promise that every derivative or device has been tested. Automated package installation/runtime checks and physical hardware homologation are separate evidence; the [0.9.1 public build and package provenance](releases/0.9.1/BUILD-PROVENANCE.md) describes the scope of the automated checks.

On Arch-family systems the installer does not refresh the package databases or upgrade the system. `pacman` installs missing dependencies from your repositories and asks you to confirm the list. If it cannot, bring the system up to date through the normal Arch maintenance process and retry.

On Fedora, if `/etc/ssl/certs/ca-certificates.crt` is missing, as in a fresh Fedora 44 that has not been updated, the installer first asks DNF to update `ca-certificates`. The audio engine needs that file to play HTTPS sources such as Plex. For a manual installation, run `sudo dnf upgrade --refresh ca-certificates`.

Sonante Remote advertises itself using an embedded mDNS/DNS-SD implementation when Remote is explicitly enabled. Avahi is not required by the installer, which does not enable Remote, install network services, or change firewall rules. Network multicast filtering may prevent automatic discovery; manual equipment entry remains available.

Sonante offers Direct, Shared and Equalizer. The Equalizer converts native DSD input to PCM for processing. The optional Remote controls the player over a trusted local network while audio stays on the Sonante device. See the [changelog](../CHANGELOG.md).

Close Sonante before upgrading, and install with your distribution's package manager. Packages contain their pinned audio runtimes and do not enable a system MPD service. Corresponding runtime source sidecars accompany the packages; they are not installed into `/usr`. Sonante 0.8.7 upgrades the library database on first start and keeps a full copy next to it; the [0.8.7 release notes](releases/0.8.7/README.md#going-back-to-086) explain how to go back to 0.8.6. Sonante 0.9.1 upgrades it again, also with a full copy: 0.9.0 cannot open the upgraded catalog, and the [0.9.1 release notes](releases/0.9.1/README.md#going-back-to-090) explain how to go back. Before going back from 0.9.0 to 0.8.9, copy your profile folder: going back has not been tested, and earlier versions may refuse playlists with Jellyfin tracks.

The DEB, Arch and Fedora packages use target-specific runtime profiles. Use the complete release assets rather than ordinary Tauri bundles.

### System requirements

- A Linux desktop with **GTK 3 and WebKitGTK 4.1 API, library version 2.40 or newer** support.
- The package includes the pinned private **MPD** engines for playback, decoding, and indexing; format support depends on those builds.
- **ALSA** and `aplay` (usually from `alsa-utils`) for audio devices.
- **OpenSSL 3**, `xdg-open`, and an **XDG Desktop Portal** backend for integration with the desktop and folder selection.
- **WirePlumber / `wpctl` is optional**, used when available for Shared-mode volume control through PipeWire.
- **Shared EQ requires PipeWire** and an available stereo output. Native PulseAudio is not supported for EQ; activation is blocked when it is detected. Normal Shared playback remains available.
- **glibc**, by package:

  | Package | Distributions | glibc needed |
  |---|---|---|
  | `.deb` x86_64 | Ubuntu, Linux Mint, Debian 13 | 2.35 |
  | `.deb` ARM64 | Debian 13 | 2.39 |
  | `.rpm` x86_64 | Fedora 43 and 44 | the one of a supported Fedora is enough |
  | Arch package | Arch, Manjaro, CachyOS | 2.43 |

  2.43 applies only to the Arch package, because it is built on Arch. Update the system before installing it on an older installation.
- Artwork decoding depends on the supported image loaders. Invalid images use the existing placeholder; decoder-specific validation is recorded separately.

Exact native dependencies vary by distribution and are checked as part of packaging. The glibc versions above do not guarantee compatibility with every distribution or device.

The current DEB/RPM packaging requires WebKitGTK **2.40 or newer**: Tauri/Wry uses [`webkit_uri_scheme_request_get_http_body`, introduced in 2.40](https://webkitgtk.org/reference/webkit2gtk/2.42.1/method.URISchemeRequest.get_http_body.html). The **4.1** API/SONAME does not imply that library version. A Fedora 37 installation with WebKitGTK 2.38.2 accepted the older v0.4.9 RPM but failed at startup with this missing symbol. Versioned package requirements prevent that unsupported dependency combination; they do not establish full Fedora compatibility or replace installation/startup validation with suitable dependencies.

The Fedora RPM requires `(webkit2gtk4.1 >= 2.40)` and the Fedora compatibility dependency set. Final packages are assembled from the verified payload; ordinary Tauri bundler output is not a release artifact.

Fedora uses its separate runtime profile, with a private BZip2 compatibility library and sndio ABI, system Nettle >=3.10, and no private obsolete Nettle library. Dependency names and ELF requirements were checked for the final RPM.

## Getting started

1. **Choose an audio output.** Shared mode uses the system's default ALSA route; Direct mode targets a selected ALSA hardware endpoint.
2. **Add your music.** Enable Local, Plex, Jellyfin and/or Subsonic in **Preferences → Sources**, then configure the sources you use.
3. **Browse your collection.** Explore albums, artists, years, genres, and the source-specific views; add tracks to the queue or save them to a playlist.
4. **Adjust playback.** Use the player controls, your desktop media keys, or the Now Playing window.

The first-run wizard guides you through these choices. Plex sign-in uses an external authorization flow rather than asking you to paste a token into the interface.

## Library management

### Local collections

Sonante presents multiple configured roots through a managed virtual library indexed by MPD. Library changes use guarded preparation and verification rather than rewriting the original music files simply to make them discoverable. Mounted volumes and network shares may be used as local sources if they are accessible to the process.

Startup reuses the saved local index. Use **Check for changes** to request a library update; adding a folder indexes the new source, and removing a folder does not reindex surviving sources.

Local browsing includes **Albums, Artists, Years, Genres, and Folders**. Album handling also accounts for multi-disc layouts and supported physical/virtual CUE representations. The interface is designed to remain usable with large catalogs through pagination and virtualized rendering.

**Tag editing:** inspect and edit supported physical FLAC tracks individually or review album-level changes before applying them. Writes are performed independently per file, with results shown for each file; a later failure does not undo earlier writes. Plex tracks, virtual CUE tracks, and unsupported formats are not writable through this editor.

**Library Doctor:** inspect a local album for metadata inconsistencies and review the evidence. Diagnosis does not change files or automatically select corrections.

New folder selections reject overlapping parent/child roots, including canonical aliases. Existing overlapping configurations remain readable; Sonante does not automatically merge or migrate their references.

### Plex libraries

Plex connectivity is associated with a server's stable identity, not just a temporary URL. Sonante can use validated server connections and resolve playback references when needed. It offers **Albums, Artists, Years, Genres, and Collections**, along with favorites and playlists spanning supported local and Plex items.

Artwork requests are handled through the backend; authenticated Plex URLs and access tokens are not exposed as frontend image URLs. A missing or unreachable Plex source is reported as unavailable rather than being treated as a permanently empty collection.

## Explore, search, and Now Playing

**Explore** is a single navigation entry. With multiple sources configured, prominent source tabs select their suggestions. Disabled sources are not queried. Local suggestions can target one local source or all local libraries independently of the Local browser selection. Startup restores the main library section rather than reopening a suggestion view. Favorites use the same source tabs.

**Plex discovery** offers library-aware shelves and finite mixes of up to 100 tracks: Library Mix, Decade Mix (using the album release year), and Style Mix. Open a mix to preview it, play it, generate another selection, or save that exact selection as a named playlist. Sources and availability remain associated with their original libraries.

**Unified search** (Ctrl+K) searches albums, artists, and tracks together, with source/type filters and keyboard navigation. Results open their original source context.

**Now Playing** can fill the main content area or open as a detached window with fullscreen support. Choose Audiophile, Psychedelic, Sleeve or Poster from the layout selector or keys 1–4. Audiophile includes revised VU meters, a circular dial option and spectrum views; Psychedelic offers Aurora, Mandala and Cosmos scenes with an economy mode. Double-click the artwork to toggle fullscreen. The detached fullscreen player can hide controls while playing, and each layout remembers whether its queue panel is open. The queue opens on the right with album artwork and can be hidden. Repeat queue, repeat track, and shuffle controls share the MPD playback state across player presentations. The queue supports filtering, jumping to the current occurrence, and duration estimates when the playback mode permits them. Track context menus and ellipsis buttons can insert a track after the current queue position, append it, or append its identified album without replacing the queue or starting playback on an empty queue. Existing shuffle/repeat settings are retained. Reorder queue occurrences by dragging or with the keyboard, move a queued track next, and remove other occurrences while protecting the currently playing or paused item.

Use Ctrl/Shift or the selection checkboxes to add multiple tracks to the queue or a playlist. Album menus load tracks only when an action needs them. **Recent history** keeps up to 100 tracks from your sources locally and can be cleared or disabled.

**Tell the server what you listened to** (**Preferences → Network & Services**) has one key each for Plex, Subsonic and Jellyfin, all off from the factory. With a key on, when a track of that server counts as listened (longer than 30 seconds: half of it or 4 minutes), Sonante sends that server the track identifier; Subsonic and Jellyfin also get the time of the play, and Subsonic a "now playing".

With the key on, Plex and Jellyfin also show what is playing now in their activity screens: playing, paused and the position, updated on a pause or a seek and every 10 seconds. The activity is removed when the music stops, the track changes, the source or the key is turned off, or Sonante closes; these reports are never kept or retried, and they do not count a play. The count is still the one report above, sent once. To keep it that way, the position told to Plex stops at 89% of the track, and the Jellyfin session is always closed as "failed", which removes the activity without changing play or skip counts.

Plex marks the track as played, which according to its documentation adds no history entry. Up to 500 reports wait on disk (`server-listens.json`) while a server is away; turning a key off discards them. If your server forwards plays to Last.fm and you also scrobble from Sonante, a play may count twice.

The sleep timer offers 15, 30 or 60 minutes from the player bar and Now Playing. It shows the remaining time and can be canceled; expiry stops playback without clearing the queue. Timers are session-only. The main Plex library also shows loading progress and a retry action when loading fails.

## Online radio

**Radio** searches the community [Radio Browser](https://www.radio-browser.info/) directory by station name, country and genre. Results are paginated; **Clear filters** immediately restores the unfiltered list. Save favorites or add a direct HTTP/HTTPS audio stream address. Manually added stations can be edited or deleted in Favorites. A website address is not an audio stream.

Playback uses the selected Sonante output and shows **Live**, with station/track metadata when supplied by the broadcaster. Live radio cannot be seeked; Stop ends the stream. Availability, codec support and compatibility with strict Direct output vary by station; try another station or Shared when necessary. Radio streams do not enter Local/Plex listening history, playlists or automatic session restoration. Directory searches and explicit station playback contact the directory and/or broadcaster; opening unrelated library sections does not query the radio directory.

## Appearance and remote control

Choose from six themes: Dark, Light, Cyber, Summer, Zen, and Nocturne. Compact previews are available in Preferences and the first-run wizard. Catalog counts reuse existing metadata.

The optional [UPnP receiver](UPNP_RECEIVER.md) lets compatible controllers such as BubbleUPnP send music to Sonante. It is disabled by default and uses the selected audio output. This is a renderer, not a media server or a TIDAL/Qobuz Connect implementation.

## Listening tools and Remote

Listening sessions and version comparison are available without a separate experimental setting. Remote still requires explicit activation.

- **Listening sessions:** build a source-specific listening selection around a genre and an approximate 30, 60 or 90 minute target. Complete albums remain intact, so actual duration varies. Preview, play and explicitly save a session; playback alone does not save it.
- **Compare versions:** find album editions within each enabled Local, Plex, Navidrome or Jellyfin source. Analysis checks edition labels and track lists, groups matching file-size copies, caches its results and shows scanning progress. Results are suggestions based on available metadata, not proof of a different mastering.
- **Continuous A/B:** inside Compare versions, prepare 30, 60 or 90 second samples with an optional level balance and timing adjustment. The comparator uses PCM at 48 kHz through the system's shared audio output, with its own volume and without the normal player EQ. Direct output is outside this first phase. Format support can differ from normal playback.
- **Backup:** Preferences → Backup keeps favorites, playlists, collections, history, equalizer presets, headphones and preferences in one file. Music, passwords, accounts and paired devices stay out, and the file is not encrypted. Restoring happens at the next start and can be undone.
- **Open with the system:** Preferences → Interface → Open Sonante when the system starts (off by default).
- **Web remote:** separately enable Sonante Remote in Preferences → Network & Services, then open the displayed IP address and port (default **8787**) on the same trusted local network. Pair with the temporary desktop code or QR. Control playback, the queue, the audio output, the Appliance display and supported Equalizer settings, and read the lyrics of the current track. Audio continues playing on the computer. Pairing survives normal restarts and ends after 30 days without use (in the Appliance interface, only when revoked); revoking access or disabling the listener clears it. This beta uses local HTTP and is not intended for Internet exposure. See the [remote API and pairing guide](remote-control-api.md).

## Navidrome

In **Preferences → Sources**, enable **Subsonic**, enter the server base URL and choose username/password authentication or an advertised OpenSubsonic API key. Navidrome remains supported through its Subsonic-compatible API. Use HTTPS outside a trusted local network; the form warns when the address uses unencrypted HTTP. Existing Navidrome settings remain in the owner-only `navidrome.json` profile file, and authenticated server URLs are not exposed to the renderer or stored in queue metadata.

This first phase provides a shared Local/Plex-style album catalog with three cover sizes, lists with or without artwork, and incremental loading as you scroll, recent/alphabetical sorting (recently added by default, remembered per source), artists, years and genres, the queue menu, track selection and file information, server-side album search, artwork, album tracks and playback through the existing Sonante audio controls. Browsing does not start playback. Empty results, loading and server failures have distinct states and an explicit retry. Album playback supports up to 500 tracks. Streaming uses the original server format through a revocable loopback bridge with HTTP Range support; actual device output depends on the selected audio route.

Navidrome album favorites are saved by Sonante in a separate private file, scoped to the server address and username. They survive reconnecting to the same account and appear in a **Navidrome** tab under **Favorites** whenever a Navidrome connection is configured. They do not change server favorites. Favorites can be browsed without a server request; opening or playing an album still needs the server. The store is bounded to 2,000 albums across accounts.

Navidrome supports manual and smart playlists, recent history, unified album/artist/track search, and Last.fm/ListenBrainz scrobbling. Saved selections remain bound to the server/account; reconnect to that account before playing them. Explore offers bounded server selections of suggested and recently added albums plus Sonante favorites, without loading the whole catalog. Navidrome queue entries are restored on reopening using their durable server/account and song references, with a fresh internal stream connection. The queue and saved position return without starting playback; press Play to resume. Restoration requires the same configured account and an enabled source. An unavailable or changed account does not silently remove saved tracks.

## Jellyfin

Enable **Jellyfin** in **Preferences → Sources** and enter the server address, user name and password. The password is used once; only the session token is kept, in the owner-only `jellyfin.json` profile file. Sonante plays the original file (`/Items/{id}/File`, no transcoding) and writes nothing to the server unless you turn on **Tell Jellyfin** in **Preferences → Network & Services** (off from the factory, see below). Favorites and the Recent history stay local. The API was checked against a 12.4.0 server; 10.11 was checked in the Jellyfin source code only. Personal collections, smart playlists, listening sessions, Compare versions and the Remote's library browsing include Jellyfin; the continuous A/B comparison does not. Sonante 0.9.4 and earlier do not show Jellyfin smart playlists or listening sessions (they are kept apart and left untouched), and cannot restore a backup that contains them. Earlier Sonante versions may refuse playlists with Jellyfin tracks.

## My headphones

The **My headphones** tab of the Equalizer keeps named adjustments for each pair, calculated on your computer from a published measurement, a target curve and your taste. Measurements and target curves are not distributed with Sonante: after you agree, they are downloaded from the [AutoEq project](https://github.com/jaakkopasanen/AutoEq) on GitHub and cached. GitHub receives your IP address and the name of the requested file. Each measurement belongs to whoever measured it. You can also add headphones by name only or from a `ParametricEQ.txt` file. Two adjustments, or one and no EQ, can be compared at the same estimated loudness, also in a six-round blind test. Adjustments act only in Shared EQ.

## Local diagnostics

**About Sonante → Copy diagnostics** prepares a bounded, in-memory report for the current session. The same control is available on a failed-bootstrap screen. It contains sanitized error categories/codes and passive startup measurements, without music metadata, paths, server addresses or credentials. Nothing is transmitted automatically. If clipboard access is unavailable, a selectable report appears instead.

Native timings describe configuration, engine start, readiness and the queue-restoration attempt. Engine details separate source snapshot/admission (including initial capture, change-watch registration and final verification), runtime resolution, configuration, process identity and socket readiness; queue details separate media resolution and MPD restoration. Nested timings overlap and must not be added together. Renderer timings describe module entry, the first shell commit and the first configuration commit. These clocks have different origins; neither a completed attempt nor a timing proves successful playback, catalog coverage or recovery. Secondary page modules load when opened; the application shell, preferences and recovery remain available independently.

## Smart playlists

In **Playlists**, create a smart playlist from a template or your own rules. Choose **Local**, a library on the selected **Plex** server, **Navidrome** or **Jellyfin**; a smart playlist uses one source. All conditions apply to album metadata: genre, album artist, inclusive year range, catalog added date and Sonante favorite albums. Preview the resulting tracks before saving, including an empty selection if you want to follow future additions. Added-date filters exclude albums with unknown dates; this never falls back to folder modification time.

Saving smart rules is separate from manual playlists. **Save this selection** creates an ordinary playlist with exactly the visible tracks and order, without changing the rules. Opening a saved smart playlist or choosing **Refresh selection** evaluates the current catalog without reindexing or changing playback. New rules distribute tracks across matching albums by default; album sequence remains available and existing rules retain it. Album order follows your selected sort, tracks retain disc/track order within each album, and the selection is limited to 1–500 tracks. Play uses the visible selection through Sonante's existing playback controls. Source/read failures remain errors rather than empty successful results. Editing rules requires a new preview before saving.

Local smart playlists offer principal genre families by default, with an explicit original-tag filter for exact matches. Family grouping uses indexed album metadata before track expansion; it does not rewrite tags or reindex files. Existing exact genre rules keep their meaning. Plex continues using server genre tags unchanged.

## Scrobbling

Optional **Last.fm** and **ListenBrainz** connections are available in Preferences → General → Scrobbling. Both are off until you explicitly connect and enable an account. ListenBrainz uses its user token; Last.fm uses an application API key/shared secret and browser authorization, followed by explicit confirmation in Sonante. Account passwords are never requested.

Local, Plex, Navidrome and Jellyfin tracks with identified artist/title and a known duration longer than 30 seconds qualify after listening to half their duration or four minutes, whichever is earlier. Pauses, seek jumps, uncertain playback and unobserved gaps do not add listening credit. Radio and UPnP are excluded from this first version.

Submissions run in a native background worker and reuse existing playback snapshots. A private, bounded queue retains up to 500 pending submissions across restarts and retries temporary failures with backoff. Disabling or disconnecting a service discards its pending submissions. Credentials and queued metadata are stored in the private `scrobbling.json` file, with owner-only permissions. Only artist, track, album, duration and the listening timestamp are transmitted; file paths, artwork and server credentials are excluded. Status is available in the preferences panel. Delivery remains subject to the service's availability and acceptance; ambiguous transport failures are retried with the original timestamp.

## Audio: what Shared and Direct mean

Normal library and radio playback uses Sonante's **own supervised MPD process** as its decoder and playback engine. The optional beta A/B comparator prepares and decodes its samples separately, then plays them through the system's shared audio output.

| | Shared | Direct |
| --- | --- | --- |
| **MPD output** | ALSA `default` | Selected ALSA hardware endpoint (typically `hw:CARD=...,DEV=...`) |
| **System audio** | May coexist with other applications through PipeWire, PulseAudio, or dmix, depending on the host | Requests access to a hardware endpoint; availability and exclusivity depend on the device and host |
| **Volume** | PipeWire sink via `wpctl` when available and verified; otherwise MPD software volume | Volume is controlled on the equipment; Sonante provides explicit software mute |
| **Resampling / mixing** | May occur in the host audio stack | Depends on the effective MPD/ALSA/device configuration |

The interface offers **ReplayGain** controls and can request **DoP** for a compatible Direct output. See [DSD and SACD](#dsd-and-sacd).

The displayed sample rate, bit depth, and channel information are **reported by MPD**, not measured at the DAC. Software volume, ReplayGain, resampling, and external mixing can change the actual signal. The Signal Path view explains the selected route and known status; it is **not an end-to-end audio measurement**.

### DSD and SACD

Sonante plays **DSF** and **DFF** files and the stereo area of **SACD ISO** images.

| Output | What happens to DSD |
| --- | --- |
| **Direct** | With **DSD over PCM (DoP)** on in the audio preferences, which is the default, DoP is tried first and native DSD next. With it off, DSD is sent as **native DSD** (for example, ALSA `DSD_U32_BE`) when the DAC and its Linux driver accept it. If neither is accepted, it is converted to PCM |
| **Shared** | Converted to PCM |
| **Equalizer** | Converted to PCM for processing |

The Signal Path shows which one is in use. DSD64, DSD128 and DSD256 played in our tests; what your DAC accepts depends on the device and its driver. Sonante does not convert PCM to DSD, and the Bit-perfect badge covers FLAC only, not DSD.

A SACD ISO opens as an album in the local library, and its tracks play without being extracted to files. The multichannel area does not play. SACD tracks cannot be edited, added to playlists or added to the queue.

### Bit-perfect badge

In Direct mode Sonante shows **Bit-perfect** only when all of this is true for the playing track: a stereo FLAC file, on this computer or served by Plex, Jellyfin or a Subsonic server (16-bit at 44.1 or 48 kHz; 24-bit at 44.1, 48, 88.2, 96, 176.4 or 192 kHz), a USB DAC on an xHCI controller, output at the file's rate in a format that was captured (S32_LE, or, on x86_64 only, S24_3LE), volume at 100 and not muted, and no ReplayGain, crossfade or MixRamp. For a server track the format is read from what the server actually delivered, and the badge stays off for the rest of the track if the transfer stalls, is cut or arrives in parts. It covers the path up to the USB output, not what the DAC does inside, nor the file on the server's disk. Since 0.9.5 the phone (Sonante Remote) repeats the badge of the computer's screen. The badge shows the output actually in use; S16_LE and S24_LE never show it. The rule was measured on two x86_64 PCs and one Orange Pi 5 ([evidence](audio-digital-validation.md)). For server tracks, only 16/44.1, 24/96 and 24/192 were captured with audio coming over HTTP; the other combinations are inferred from the captures of local files, since they go through the same local bridge and the same engine. That includes every server track sent in S24_3LE: over HTTP only S32_LE was captured. No badge does not mean the sound is altered.

### Which USB port to use for a DAC

Prefer a USB 3 port (xHCI controller) for Direct playback. On the Orange Pi 5 we measured both kinds with the same DAC: the **white** port lost nothing in 40 starts, while the **black** port lost up to half a millisecond at the very start of the stream in 20 of 40, with or without Sonante's engine. The rest of the track was intact. Port colors differ between computers, so check the controller:

```sh
lsusb -t
```

Find the line with `Driver=snd-usb-audio`; the `root_hub` line above it names the controller. `xhci` is the recommended one; if it says `ehci`, `ohci` or `uhci`, try another port. A hub between the DAC and the computer does not change this: what counts is the controller above it.

The **Bit-perfect** badge requires an xHCI controller, so moving the DAC to another port can make it appear or disappear. When the port is the only thing missing, the technical details in Now Playing say so: in Desktop, in the signal path of the Audiophile view; in Appliance, in the Technical information view. Playback is normal without the badge. We measured one PC and one Orange Pi 5; on other computers with xHCI we expect the same result, but have not measured it.

#### Em português: qual porta USB usar para o DAC

Prefira uma porta USB 3 (controlador xHCI) para o modo Direct. No Orange Pi 5 medimos os dois tipos com o mesmo DAC: a porta **branca** não perdeu nada em 40 inícios, e a **preta** perdeu até meio milissegundo bem no começo do stream em 20 de 40, com ou sem o motor do Sonante. O resto da faixa saiu intacto. A cor das portas muda de um computador para outro; confira o controlador:

```sh
lsusb -t
```

Procure a linha com `Driver=snd-usb-audio`; a linha `root_hub` acima dela diz o controlador. `xhci` é o recomendado; se aparecer `ehci`, `ohci` ou `uhci`, tente outra porta. Um hub entre o DAC e o computador não muda isso: vale o controlador acima dele.

O selo **Bit-perfect** exige um controlador xHCI, então trocar o DAC de porta pode fazê-lo aparecer ou sumir. Quando só falta a porta, os detalhes técnicos da reprodução avisam: no Desktop, no caminho do sinal da visualização Audiófilo; no Appliance, na apresentação Informações técnicas. Sem o selo, a reprodução é normal. Medimos um PC e um Orange Pi 5; em outros computadores com xHCI esperamos o mesmo resultado, mas não medimos.

For decoder support of the packaged Direct engine, inspect `/usr/lib/sonante/runtimes/v1/mpd-direct --version`. A system `mpd` may be a different build.

## Privacy and application data

Sonante stores its per-user configuration and library state locally. Typical paths (under the XDG configuration directory) include:

| File / directory | Purpose |
| --- | --- |
| `~/.config/sonante/config.json` | Audio, source, and Plex settings |
| `~/.config/sonante/favorites.json` | Favorite albums |
| `~/.config/sonante/queue_cache.json` | Cached queue metadata |
| `~/.config/sonante/radio-favorites.json` | Favorite and manually added radio stations |
| `~/.config/sonante/listening-history.json` | Bounded Local/Plex listening history |
| `~/.config/sonante/mpd.conf` and `mpd-v2.db` | Private MPD configuration and catalog |
| `~/.config/sonante/library/` | Managed virtual library |
| `$XDG_RUNTIME_DIR/sonante/` | Private MPD runtime socket and process metadata, when the runtime directory is available |

Configuration directories and sensitive files are created with restrictive Linux permissions. Plex credentials require special handling: **do not share configuration files or diagnostic output containing tokens**. Uninstalling the application package does not itself remove your personal library or configuration files.

## Build from source

Development requires **Node.js 22**, npm, a stable Rust toolchain, and the native development dependencies for Tauri 2, GTK 3, WebKitGTK 4.1, ALSA, and OpenSSL. See the [Tauri Linux prerequisites](https://v2.tauri.app/start/prerequisites/) and the [CI workflow](https://github.com/tiagoalam/Sonante/blob/main/.github/workflows/ci.yml) for the Ubuntu build environment.

For an application source build, use the exact public source commit recorded for the package in that release's provenance document. Package commits are target-specific; a development build from the current branch is not a reconstruction of any approved package. This compiles the application only and does not create a complete installer.

```bash
# Check out the target's source commit from the matching public provenance document.
cd sonante
npm ci
npm run tauri -- build --no-bundle -- --locked
```

The native executable is written to `src-tauri/target/release/sonante`.

For development:

```bash
npm run tauri dev
```

For tests and checks:

```bash
npm run test:frontend
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo check --manifest-path src-tauri/Cargo.toml --locked
python3 -m unittest discover -s tests -p '*packaging_test.py'
```

The 0.9.8 package set contains DEB ARM64, DEB amd64, Arch x86_64 and Fedora/RPM x86_64 installers. Each target has an admitted source receipt, package record and independent installation check. These automated checks do not replace physical testing across devices and distributions. See [0.9.7 release provenance](releases/0.9.7/BUILD-PROVENANCE.md) and [complete-package assembly](../packaging/COMPLETE_PACKAGES.md). AppImage is not provided.

## Project status and scope

Sonante prioritizes **reliable playback, conservative MPD lifecycle management, safe library changes, and clear audio reporting** over claiming support for every possible codec or audio feature. Platform and hardware behavior must be tested rather than inferred from a successful build.

Local tag editing is limited to supported physical FLAC files and reports independent per-file results. Availability of codecs, network sources, and DAC capabilities depends on the configured system. The release notes of each version say what was tested on real hardware and what was only checked automatically.

Bug reports and reproducible feedback can be submitted through [GitHub Issues](https://github.com/tiagoalam/Sonante/issues).

## License

**Copyright © 2026 Tiago Alam.**

Sonante's original code is licensed under the **GNU General Public License,
version 3 only** (`GPL-3.0-only`). You may use, modify, and redistribute it under
the terms of [LICENSE](../LICENSE). No later version is automatically permitted.
Sonante is provided without any warranty.

See [AUTHORS](../AUTHORS) for authorship. Third-party libraries and assets retain
their respective licenses; see [THIRD_PARTY_NOTICES](../THIRD_PARTY_NOTICES).
The Lucide elements used in the application icon and UI retain their ISC/MIT
notices. Distribution of compiled packages also requires making the corresponding
source available under the applicable licenses, including the sources of bundled
dependencies.
