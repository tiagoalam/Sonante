<div align="center">

<img src="app-icon.svg" alt="Sonante" width="90" />

# Sonante

### Your music. Your way.

**Your music collection, all together.**

A modern, open-source music player for enjoying your own albums, Plex and Navidrome in one place.

[**Explore the website**](https://tiagoalam.github.io/Sonante/) · [**Download Sonante**](https://github.com/tiagoalam/Sonante/releases/latest) · [**Get started**](docs/GETTING_STARTED.md)

**Available for Linux** · Windows in development

<img src="https://raw.githubusercontent.com/tiagoalam/Sonante/gh-pages/assets/library-grid.webp" alt="Sonante album library" width="820" />

</div>

**0.8.2 internal validation candidate — not published.** Package qualification is pending. The latest public release remains [v0.7.4](https://github.com/tiagoalam/Sonante/releases/tag/v0.7.4).

## More music. Less searching.

Your albums deserve more than a folder list. Sonante brings your collection together, whether it's stored on your computer, a network drive, Plex or Navidrome.

Browse your favorite artists, rediscover forgotten albums and spend more time listening.

| Discover | Enjoy | Make it yours |
| --- | --- | --- |
| Explore albums, artists, decades and genres. | Build queues and playlists, save favorites and discover new combinations of music you already own. | Choose your themes, cover layouts, Now Playing views, and Simple or Full mode. |

<div align="center">
  <img src="https://raw.githubusercontent.com/tiagoalam/Sonante/gh-pages/assets/explore.webp" alt="Explore music in Sonante" width="48%" />
  <img src="https://raw.githubusercontent.com/tiagoalam/Sonante/gh-pages/assets/now-playing.webp" alt="Sonante Now Playing" width="48%" />
</div>

## What can Sonante do?

- **Bring your libraries together:** a persistent SQLite catalog for local folders and mounted shares, plus Plex and Navidrome.
- **Rediscover your collection:** Explore, suggestions, albums, artists, genres and decades.
- **Create your own listening experience:** queues, favorites, manual playlists and smart playlists.
- **Customize your player:** Simple and Full modes, six themes, library layouts and immersive Now Playing screens.
- **Look after your music:** local album diagnostics and reviewed FLAC metadata editing.
- **Choose how to listen:** Shared and Direct audio-output options, EQ, audio-device selection and playback controls.
- **Go further when you want:** online radio, Last.fm and ListenBrainz, and optional advanced features.

Some features are specific to certain music sources or interface modes. [See all the details](docs/LINUX_GUIDE.md).

## Download Sonante

**The latest Linux release is v0.7.4.**

[**Get the latest release for Linux**](https://github.com/tiagoalam/Sonante/releases/latest)

| Distribution | Download |
| --- | --- |
| Ubuntu 22.04 or newer, and compatible derivatives (e.g. Linux Mint) | `.deb` |
| Fedora 43 or newer, and compatible derivatives | `.rpm` |
| Arch Linux / Manjaro (updated rolling releases) | `.pkg.tar.zst` |

Download the package that matches your distribution and install it using your package manager. The latest release also provides a checksum file for download verification. Versions and derivatives listed here describe expected package compatibility, not a guarantee of testing on every distribution: native library requirements still apply.

**Windows is being developed** and isn't part of the current public release. Other platforms are not available yet.

### Updating from an earlier public version

After completing initial setup, open **Local** and use **Import saved folders** under **Previous libraries** to manually import Local folders saved in the previous public configuration. The import runs only when requested; Local folders are not scanned automatically at startup. Unavailable roots remain available for a later retry.

Existing favorites are preserved, but a Local favorite without an exact safe match may need to be added again from the Local screen. The old queue is not automatically migrated or rebound to SQLite locators. Experimental development profiles are not imported.

[New to Sonante? Start here.](docs/GETTING_STARTED.md) · [Installation requirements](docs/LINUX_GUIDE.md#system-requirements)

## A player that fits the way you listen

**Simple mode** puts everyday listening first.

**Full mode** opens more ways to explore your collection, build smart playlists and customize your experience. Advanced experimental features remain optional.

Switch between modes without losing your music collection, playback state or saved preferences.

## Help shape Sonante

Sonante is open source and actively evolving. If you try it, we'd like to know how it works with your distribution, music library and audio setup.

[**Report a problem**](https://github.com/tiagoalam/Sonante/issues/new/choose) · [Release notes](RELEASE-NOTES.md) · [Full Linux documentation](docs/LINUX_GUIDE.md)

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
