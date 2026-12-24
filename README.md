<div align="center">

<img src="app-icon.svg" alt="Sonante" width="90" />

# Sonante

### Your music. Your way.

**Your music collection, all together.**

A modern, open-source music player for enjoying your own albums, Plex, Jellyfin and Navidrome in one place.

[**Explore the website**](https://tiagoalam.github.io/Sonante/) · [**Download Sonante**](https://github.com/tiagoalam/Sonante/releases/latest) · [**Get started**](docs/GETTING_STARTED.md)

**Linux x86_64 and ARM64** · Windows in development

<img src="https://raw.githubusercontent.com/tiagoalam/Sonante/gh-pages/assets/library-grid.webp" alt="Sonante album library" width="820" />

</div>

**Sonante 0.9.1 is available.** The universal Linux installer is the recommended installation method; direct package downloads remain available below.

## More music. Less searching.

Your albums deserve more than a folder list. Sonante brings your collection together, whether it's stored on your computer, a network drive, Plex, Jellyfin or Navidrome.

Browse your favorite artists, rediscover forgotten albums and spend more time listening.

| Discover | Enjoy | Make it yours |
| --- | --- | --- |
| Explore albums, artists, decades and genres. | Build queues and playlists, save favorites and discover new combinations of music you already own. | Choose your themes, cover layouts, and Now Playing views. |

<div align="center">
  <img src="https://raw.githubusercontent.com/tiagoalam/Sonante/gh-pages/assets/explore.webp" alt="Explore music in Sonante" width="820" />
</div>

## What can Sonante do?

- **Bring your libraries together:** a persistent SQLite catalog for local folders and mounted shares, plus Plex, Jellyfin and Navidrome (or another Subsonic server).
- **Rediscover your collection:** Explore, suggestions, albums, artists, genres and decades.
- **Create your own listening experience:** queues, favorites, manual playlists and smart playlists.
- **Customize your player:** Six themes, library layouts and immersive Now Playing screens.
- **Look after your music:** local album diagnostics and reviewed FLAC metadata editing.
- **Choose how to listen:** Shared and Direct audio-output options, EQ, audio-device selection and playback controls.
- **Tune your headphones:** adjustments calculated from published measurements, downloaded only if you agree, with comparison and a blind test. [How it works](docs/LINUX_GUIDE.md#my-headphones)
- **Know what reaches your DAC:** a bit-perfect badge in Direct mode, shown only under [measured conditions](docs/LINUX_GUIDE.md#bit-perfect-badge).
- **Move your playlists:** import and export M3U and M3U8 playlists of local files.
- **Keep a backup:** favorites, playlists, collections, history and preferences in one file, without passwords or music.
- **Choose how to use Sonante:** select Desktop or Appliance during first run and switch interfaces later.
- **Control playback remotely:** opt in to Sonante Remote on a trusted local network. Browse and control playback, playlists, queue, Appliance display and supported Equalizer controls.
- **Go further when you want:** online radio, Last.fm and ListenBrainz, plus listening sessions and version comparison.

Some features are specific to certain music sources or interface modes. [See all the details](docs/LINUX_GUIDE.md).

## Sonante Remote for Android

Install [Sonante Remote on Google Play](https://play.google.com/store/apps/details?id=org.sonante.remote).
It requires Sonante Linux 0.8.5 or newer with Sonante Remote enabled. See the [Android
source and build instructions](android-remote/README.md).

## Install Sonante on Linux

Run the installer as your normal user:

```bash
curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh
```

The installer needs Bash, curl, Python 3, GNU coreutils, awk, sed, and pgrep. It uses the native package tools (including vercmp and bsdtar on Arch) and requires sudo only for installation. If the GitHub API is unavailable, retry later or use the manual release downloads.

The installer detects a supported distribution, fetches the latest stable package from the official GitHub release, verifies its SHA-256 against `SHA256SUMS.txt`, and asks before installing with the native package manager. To inspect it first, download the script separately, review `install.sh`, then run it. The installer also offers `--dry-run`. SHA-256 detects file mismatch; it is not an independent cryptographic signature.

Use `bash install.sh --dry-run` to check compatibility, release selection and package integrity without requesting `sudo` or changing the system.

## Manual package downloads

The 0.9.1 distribution targets are listed below. The download link serves published stable installers.

[**Browse all release assets and checksums**](https://github.com/tiagoalam/Sonante/releases/latest)

| Distribution | Download |
| --- | --- |
| Ubuntu 22.04+ or Linux Mint based on Ubuntu 22.04/24.04 · x86_64 | `.deb` |
| Debian 13 · ARM64 | `.deb` |
| Fedora 43 or 44 · x86_64 | `.rpm` |
| Arch Linux / Manjaro / CachyOS · x86_64 | `.pkg.tar.zst` |

Download the package that matches your distribution and install it using your package manager. Release assets include a checksum file and public build-provenance records. These are compatibility targets, not a claim that every derivative or device was tested. Native library and audio-session requirements still apply.

A Windows installer is not available.

### Updating from an earlier public version

After completing initial setup, open **Local** and use **Import saved folders** under **Previous libraries** to manually import Local folders saved in the previous public configuration. The import runs only when requested; Local folders are not scanned automatically at startup. Unavailable roots remain available for a later retry.

Existing favorites are preserved, but a Local favorite without an exact safe match may need to be added again from the Local screen. The old queue is not automatically migrated or rebound to SQLite locators. Experimental development profiles are not imported.

[New to Sonante? Start here.](docs/GETTING_STARTED.md) · [Installation requirements](docs/LINUX_GUIDE.md#system-requirements) · [Sonante 0.9.1 release notes](docs/releases/0.9.1/README.md)

## Help shape Sonante

Sonante is open source and actively evolving. If you try it, we'd like to know how it works with your distribution, music library and audio setup.

[**Report a problem**](https://github.com/tiagoalam/Sonante/issues/new/choose) · [Changelog](CHANGELOG.md) · [Full Linux documentation](docs/LINUX_GUIDE.md)

Please review logs and screenshots before posting them publicly, and remove any personal information or credentials.

---

<details>
<summary><strong>For developers and technical readers</strong></summary>

Sonante is built with React, TypeScript, Tauri and Rust. Linux playback uses a supervised private MPD engine and ALSA.

- [Detailed Linux guide, requirements and source builds](docs/LINUX_GUIDE.md)
- [Development, profile and Tauri build rules](docs/LOCAL_TESTING.md#execução-interativa-do-aplicativo)
- [UPnP receiver](docs/UPNP_RECEIVER.md)
- [Remote-control API](docs/remote-control-api.md)
- [Gapless validation notes](docs/GAPLESS_VALIDATION.md)
- [Third-party notices](THIRD_PARTY_NOTICES)

</details>

**License:** [GNU GPL v3.0](LICENSE)
