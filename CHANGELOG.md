# Changelog

## 0.9.8 — stable release

Tested with fake Plex, Subsonic and Jellyfin servers; a candidate of this version was used on a PC and on an Orange Pi, and the official packages were installed on both. Sonante is beta until version 1.0. See the [release notes](docs/releases/0.9.8/README.md).

- One key per server in Preferences, off from the factory, tells it what was listened to, with the listening rule of Scrobbling. Pending reports survive a restart; turning a key off discards them.
- With the key on, Plex and Jellyfin show the track playing or paused in their activity screens, without counting it twice.
- A personal collection has a "Play" button: every record in the order shown, on the computer, the Appliance and the Remote; what is unavailable is skipped with a notice.
- The sleep timer also stops at the end of the track or of the record, keeping the queue, on the computer, the Appliance and the Remote.
- "Surprise record" in Explore, inside a genre and on the Remote's home shows a cover and a name; nothing plays before "Play".
- Preferences has "Keep playing something similar", off from the factory: when the queue ends by itself, one whole record of the same source is added and played. It was tried in the app, without a sound card, with the local library and a fake Subsonic server; not with Jellyfin or Plex.
- Fixed: adding a whole local record to the queue from the Remote was refused (also in 0.9.7).
- Fixed: a high-resolution track from a fast server could end early, with no message (also in 0.9.7; seen on the Orange Pi, ARM64). The libcurl of the audio engines goes from 8.12.1 to 8.24.0. That version drops NTLM, TLS-SRP and SMB, which Sonante did not use, and refuses an HTTPS certificate that names the server only in its Common Name: this can affect an address the engine opens itself, such as a radio on a home server with a hand-made certificate.
- Fixed: "Audio engine unavailable" showed for a moment at the end of the queue (also in 0.9.7).
- Fixed: adding a record to the queue could end in "could not confirm playback" when the engine took more than half a second to accept it, as with a disk or a network folder that is slow to open the files, or right at the end of the queue (also in 0.9.7 by hand; with "Keep playing something similar" the music stopped there).
- Fixed: adding a local record with a CUE sheet to the queue always failed with "could not confirm playback" (also in 0.9.7); with "Keep playing something similar" the music stopped when it picked one.
- When adding to the queue or continuing fails, the terminal now says which step, how long it took, the kind of failure and what differed, without names or paths.
- The Appliance reaches the personal collections from inside the Library, and "Search" is an item of its top menu.
- Local has a "Folders" view with the SQLite catalog, on the computer and the Appliance: open, play and queue a record.
- A local record whose folder holds PDFs or images besides the cover has a "Booklet" button: images open in the app, a PDF in the system's reader (images only in the Appliance).

Screens were tested in a headless browser with a simulated app, at 1920x1080 and 800x480; audio was tested to files only, with no device.

## 0.9.7 — stable release

Tested with synthetic files and the distributed engines writing to a virtual output; a candidate of this version was used on a PC and on an Orange Pi, and the official package was installed on the PC. Sonante is beta until version 1.0. See the [release notes](docs/releases/0.9.7/README.md).

- SACD: a track is no longer cut after a long pause.
- SACD: a disc without a seek index starts at once, and the index is built in the background for the next sessions.
- SACD: what did not fill the last block of a track now opens the next one, so continuous tracks join without missing audio.
- SACD: images on a network share still open when the share comes back with another device number.
- Subsonic, Jellyfin and Plex FLAC: when the connection to the server drops, the track is resumed from the next byte if the file is the same; it then loses the bit-perfect badge.
- Going back to a saved position now waits, paused, for a slow server track to open.
- While that track opens, the app and the Remote show the saved position and "Preparing playback…", and closing keeps it.
- MP3 files are read with libmad, which plays LAME-encoded files to their last sample.
- Equalizer: resampling uses libsoxr and the engine hands the equalizer floating point, so treble of 44.1 kHz material is no longer attenuated and peaks above full scale are no longer clipped on the way in. With no attenuation in the preset, loud material can now reach full scale at the output.
- A server that is off, silent or refusing the password leaves only its own tracks out of an album or playlist; one notice says which server. The track you clicked is never replaced by another.
- Long server selections and playlists are looked up several at a time, and asking for something else stops the lookups.
- The saved queue comes back whole while Plex is away, with its tracks marked unavailable until the server answers.
- A file whose tags were edited in another program plays without "Refresh", and its tags are read again.
- A notice says when a track could not be played.
- "Add to queue" and "Play next" add what can play when a server is away, and say what was left out.
- CUE sheets in UTF-16 or Windows-1252 are read, and a sheet that names its audio with other capitals or as .wav finds the file beside it.
- Search and the list filters find names with and without accents; track search also looks at the genre.
- One list of formats for the library and playback: `.ape`, `.wma` and `.mpc` (with tags) play; `.aifc` and `.wave` are no longer listed.
- The first reading of a large library keeps its counts on screen with much less work.
- A line break or a missing title in one server tag no longer hides the other albums.
- The Plex and Subsonic catalogs are read again once when the library changes while they are being read.
- The highlighted lyric line follows what is being heard, and the file's `[offset:]` is applied.
- Remote: the menu no longer waits for a Plex server that does not answer; state and pause keep answering while a server is slow; network notices and covers that never arrive no longer make the phone lose the player.
- Appliance on a low screen (800x480): the library and the album page get most of the height.

## 0.9.6 — stable release

Sonante 0.9.6 gives Plex, Jellyfin and Subsonic the bit-perfect badge at the same formats as local files; covers the S24_3LE output on x86_64; points the audio engine at the system's certificate file when the default one is missing (Fedora); replaces the Arch `gcc-libs` dependency with `libgcc`, `libstdc++` and `libgomp`; shows the Subsonic and Jellyfin favorite counts when the screen opens; and keeps the play button on the themed shelves of the Appliance Explore. Sonante is beta until version 1.0. See the [release notes](docs/releases/0.9.6/README.md).

## 0.9.5 — stable release

Sonante 0.9.5 shows the record sleeve of local albums, from their tags, and the other records with the same name; adds forgotten records to Explore; brings smart playlists, listening sessions and Compare versions to Jellyfin; repeats the computer's bit-perfect badge on the phone; lets the Appliance seek from the bottom bar and keeps its two-row header whole; adds the system and the audio setup to Copy diagnostics, with no paths, names, addresses or passwords; gives the play button over a cover the same look in the Desktop; and returns to the record after a name opened from it. Sonante is beta until version 1.0. See the [release notes](docs/releases/0.9.5/README.md).

## 0.9.4 — stable release

Sonante 0.9.4 shows the bit-perfect badge for FLAC from Plex, Jellyfin and Subsonic at 16/44.1, 24/96 and 24/192 (not on the phone); sends Plex FLAC through the local bridge; can keep the screen on while music plays; removes unavailable entries from the catalog, finds a moved or renamed source folder and asks before marking a source that shows no music; lets the phone follow folder and interface changes without reconnecting and choose the Appliance VU and spectrum models; and reorganizes the Interface preferences. Sonante is beta until version 1.0. See the [release notes](docs/releases/0.9.4/README.md).

## 0.9.3 — stable release

Sonante 0.9.3 removes the short silence at the first track change after a seek with the meters or the spectrum on screen; asks again for covers and Home lists after a network failure; starts the audio engine when the music folders come back; reconnects the phone after the Wi-Fi drops with the Signal Path open; moves the meters and the spectrum with the sound, with needles calibrated as VU meters and separate bass bars; replaces the Psycho scenes with four drawn from the cover; opens again after a crash in the Appliance interface; and writes the time of each startup stage to the journal. The bit-perfect badge for Plex and Jellyfin is left for 0.9.4. Sonante is beta until version 1.0. See the [release notes](docs/releases/0.9.3/README.md).

## 0.9.2 — stable release

Sonante 0.9.2 brings a new Home to the Appliance and to the phone, with recently added albums in one tab per source and the last result on screen at once; lets the phone change the audio output and show the lyrics; reconnects the phone by itself (except after the Wi-Fi drops with the Signal Path open: then close the app and open it again); explains a music folder that was recreated; adds track tag editing and file information to the local collection; and adds volume, mute and sleep timer to the Appliance player. See the [release notes](docs/releases/0.9.2/README.md).

## 0.9.1 — stable release

Sonante 0.9.1 brings Jellyfin, collections and queue clearing to the Remote, keeps the phone in control after a failure, adds a personal backup in Preferences, Jellyfin albums in personal collections, and bit depth and composers for local music. It can open with the system and then waits for music folders on the network, and it returns to Shared EQ after the DAC goes away. The library catalog is upgraded to version 16 after a full backup: Sonante 0.9.0 cannot open it without that copy. See the [release notes](docs/releases/0.9.1/README.md).

## 0.9.0 — stable release

Sonante 0.9.0 adds a "My headphones" tab to the Equalizer, Jellyfin as a source, a bit-perfect badge in Direct shown only under measured conditions, the same screens for every source, a local filter by format and sample rate, and M3U playlist import and export. See the [release notes](docs/releases/0.9.0/README.md).

## 0.8.9 — stable release

Sonante 0.8.9 resumes the music after an audio mode, DAC or equalizer change, lets you edit a queue that has unavailable items, keeps local favorites and playlists available after a file is edited, and makes the Remote more reliable with large libraries. See the [release notes](docs/releases/0.8.9/README.md).

## 0.8.8 — stable release

Sonante 0.8.8 no longer freezes at startup when a music folder on a network drive does not answer, keeps unavailable items in the saved queue, starts with the folders that are available, offers the main app's album sort modes in the Remote and names an unreadable `config.json` on the startup screen. See the [release notes](docs/releases/0.8.8/README.md).

## 0.8.7 — stable release

Sonante 0.8.7 makes startup and library upgrades safer: startup refusals are explained in a window, the catalog is upgraded to version 15 after a full backup, a disconnected source is reported as unavailable, and an invalid pending-index file is set aside instead of blocking source changes. See the [0.8.7 release notes](docs/releases/0.8.7/README.md) for user-facing changes, how to go back to 0.8.6 and the known limitations.

## 0.8.6 — stable release

Sonante 0.8.6 improves audio-mode reliability and first-run setup, and fixes the ARM64 package to use the system libpipewire. See the [0.8.6 release notes](docs/releases/0.8.6/README.md) for user-facing details, validation and limitations.

- Audio reliability: one-click mode cards and the Direct device dialog, recovery when the audio engine is absent (including Shared EQ), and a notice when a queue is preserved after a restart.
- Pressing Play with an empty queue now says so, in the player bar, in full-screen Now Playing and for the space key; transient player-bar messages disappear after 6 seconds.
- First run: the wizard requires a Local folder and indexes it in the background, with reselect and retry; Preferences report save errors in more detail.
- Engine start diagnostics are written to `engine-start-diagnostics.jsonl` in the profile.
- ARM64 packaging: the MPD engines load the system libpipewire and the ARM64 DEB depends on `libpipewire-0.3-0t64`; the ARM64 runtime descriptor is new.

## 0.8.5 — stable release

This release consolidates the publicly released 0.8.3 line and improvements developed in the internal 0.8.4 cycle.

- **Playback and queues:** improve playback reliability, queue preparation and recovery. When an MPD confirmation is ambiguous, Sonante reconciles using read-only queue observations rather than resending the uncertain write.
- **Playlists and unavailable tracks:** improve performance with long playlists, continue multi-track actions when individual entries are unavailable, and report a directly selected unavailable track clearly.
- **VU and spectrum:** improve the instruments and their presentation across Desktop and Appliance views.
- **Appliance:** improve its independent presentation, navigation and player experience.
- **Explore and Recent:** improve collection discovery and retain playback events for recent listening and recommendations.
- **Remote:** improve browsing, playback controls, queue and playlist handling, and the Remote experience across supported clients.
- **Local library:** improve catalog consistency, availability-aware browsing and actions for Local music.
- **First run:** choose Desktop or Appliance in the setup wizard.
- **Compatibility:** include general stability, distribution and integration corrections. See the [release notes](docs/releases/0.8.5/README.md) and [Linux guide](docs/LINUX_GUIDE.md).

### Earlier releases

See the [0.8.3 release notes](docs/releases/0.8.3/README.md) and earlier entries below for the public history.

## 0.8.3 — published Linux release

### User changes

- Simplify preferences by retiring Simple and Full usage modes while keeping the Desktop and Appliance interfaces.
- Discover and identify Sonante players in Remote. Browse with the new menu, customize Home shortcuts, and control the Appliance display independently.
- Use Remote to select Equalizer presets, edit parametric filters, apply adjustments during playback, and compare reference and equalized sound.
- Play native DSD input through the Equalizer with automatic conversion to PCM. Direct and Shared retain their own route policies.
- Read synchronized or plain lyrics in the Appliance player, with a dedicated horizontal layout.
- Recover the saved queue automatically when MPD becomes ready slowly, and improve compact Remote layouts and preset editor usability.

### Internal changes

- Separate development checks from official distribution and reuse qualified runtime inputs for the four Linux package profiles. Each 0.8.3 build requires its own reviewed receipt.
- Preserve network service preferences during migration, with admission checks before starting listeners.

## 0.8.2

- Add coordinated Direct, Shared and Shared+EQ transitions, with clearer route feedback and recovery.
- Expand the Appliance interface, Local library maintenance, source-aware navigation, Remote controls and Now Playing presentation.
- Complete automated package qualification for DEB ARM64, DEB amd64, Arch x86_64 and Fedora/RPM x86_64. Hardware-specific validation remains separate.

## 0.8.1 — internal validation candidate (not published)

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
