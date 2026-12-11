# Sonante 0.8.2 — release notes

Sonante 0.8.2 brings the Desktop player and its Appliance interface forward with coordinated audio-mode changes, expanded Local library care, richer navigation, and the optional Sonante Remote. It also completes package qualification for Linux x86_64 and ARM64.

## Highlights

- **Desktop and Appliance interfaces:** use the conventional Desktop layout or the larger, keyboard and remote friendly Appliance layout. Simple and Full remain separate usage modes: Simple keeps the everyday player, while Full exposes Explore, EQ controls and advanced tools.
- **Three audio experiences:** choose Direct output, Shared output, or Shared with the Equalizer. Direct targets a selected ALSA hardware endpoint; Shared uses the system route; the Equalizer processes Shared audio through CamillaDSP and requires PipeWire with a stereo output. Direct and EQ transitions now coordinate playback engines and recovery.
- **Sonante Remote:** optionally control playback, seek, supported volume and the queue from a browser or the experimental Android companion on a trusted local network. Audio continues on the computer. The remote uses local HTTP and is not intended for Internet exposure.
- **Local library care:** manage indexed folders and refresh the catalog, review local album information, edit supported physical FLAC tags, and move unavailable entries through the catalog trash workflow without deleting music files.
- **A more useful library:** source-aware favorites and recent albums, expanded Local/Plex/Navidrome browsing and search, saved queues and playlists, Appliance shortcuts, updated Now Playing layouts, and improvements to the VU meter and spectrum.
- **More connected sources:** use Local folders and mounted shares, Plex, or Navidrome and compatible Subsonic/OpenSubsonic servers. Radio, Last.fm and ListenBrainz remain optional integrations.

These changes continue the 0.7.4 desktop line and the internally consolidated 0.8.1 Remote work; 0.8.1 was not a public release. The 0.8.2 package build also incorporates the approved Direct, EQ and CamillaDSP runtime profile for each target.

## Linux packages

The release provides four complete installers:

| System | Package | Installation command |
| --- | --- | --- |
| Ubuntu 22.04 or newer · x86_64 | `sonante_0.8.2-1_amd64.deb` | `sudo apt install ./sonante_0.8.2-1_amd64.deb` |
| Debian 13 · ARM64 | `sonante_0.8.2-2_arm64.deb` | `sudo apt install ./sonante_0.8.2-2_arm64.deb` |
| Fedora 44 validation target · x86_64 | `sonante-0.8.2-1.x86_64.rpm` | `sudo dnf install ./sonante-0.8.2-1.x86_64.rpm` |
| Arch Linux / Manjaro · x86_64 rolling releases | `sonante-0.8.2-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.8.2-1-x86_64.pkg.tar.zst` |

Verify the downloaded files with `sha256sum -c SHA256SUMS.txt` in the directory containing the release assets. Install the package with the command for your distribution. Close Sonante before upgrading.

The packages require a Linux desktop with GTK 3, WebKitGTK 4.1 API at version 2.40 or newer, ALSA, OpenSSL 3, `xdg-utils`, and an XDG Desktop Portal. The package manager resolves the target distribution’s native library dependencies. Shared EQ additionally requires PipeWire and an available stereo output. See the [Linux installation guide](../docs/LINUX_GUIDE.md#system-requirements) for system details.

## Upgrade notes

When upgrading from the previous public configuration, Local folders saved there require a **manual import** from **Local → Previous libraries** after initial setup. Sonante does not scan these folders automatically at startup. Existing favorites are retained, although a Local favorite without an exact safe match may need to be added again. The old queue is not automatically migrated or rebound to SQLite media locators. Experimental development profiles are not imported.

## Known limitations

- Some systems may fail to open Sonante on the first launch after an update and open normally on a second attempt. This issue remains under investigation.
- Package installation and automated runtime checks passed for all four targets. Those checks do not amount to physical testing on every CPU, desktop session, audio device or distribution derivative. The Manjaro installation was separately reported as successful by the maintainer; the [public provenance record](BUILD-PROVENANCE.md) describes the automated validation scope.
- Signal Path displays the route and format reported by the playback engine; it does not measure the signal at the DAC. Sonante makes no universal bit-perfect guarantee. Direct output, DoP and device behavior depend on the host, hardware and configuration.
- Shared EQ is limited to Shared playback, PipeWire and stereo output. Experimental listening analysis and the Remote are opt-in and may have limitations documented in the Linux guide.
