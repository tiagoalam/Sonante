<div align="center">

<img src="app-icon.svg" alt="" width="90" />

# Sonante

### Put your collection on.

Sonante brings your files, Plex, Jellyfin and Navidrome into one player for Linux, with direct output to your DAC.
Use it at your computer, on a screen by the stereo or from your phone.

[**Website**](https://tiagoalam.github.io/Sonante/) · [**Download**](https://github.com/tiagoalam/Sonante/releases/latest) · [**Get started**](docs/GETTING_STARTED.md) · [**Em português**](https://tiagoalam.github.io/Sonante/pt/)

<img src="https://raw.githubusercontent.com/tiagoalam/Sonante/gh-pages/img/app-player.webp" alt="Sonante on a stereo screen, playing an album" width="820" />

</div>

**Sonante 0.9.8 is available.** [What changed](docs/releases/0.9.8/README.md) ([português](docs/releases/0.9.8/README.pt-BR.md)) · Sonante is in beta until version 1.0.

## Install

```bash
curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh
```

Run it as your normal user. It recognizes your system, downloads the official package, checks its SHA-256 and asks before installing. To look first, run `bash install.sh --dry-run`. The checksum catches a damaged or swapped file; it is not a digital signature.

| System | Processor | Package |
| --- | --- | --- |
| Debian 13 | x86_64, ARM64 | `.deb` |
| Ubuntu 22.04 or newer; Linux Mint on Ubuntu 22.04 or 24.04 | x86_64 | `.deb` |
| Fedora 43 or 44 | x86_64 | `.rpm` |
| Arch Linux, Manjaro, CachyOS | x86_64 | `.pkg.tar.zst` |

[Download a package by hand](https://github.com/tiagoalam/Sonante/releases/latest) · [System requirements](docs/LINUX_GUIDE.md#system-requirements)

## What it does

- **One place for your music.** Local and network folders, Plex, Jellyfin, Navidrome and other Subsonic servers, plus internet radio.
- **Three ways to use it.** Desktop for mouse and keyboard, Appliance for a screen by the stereo, and Sonante Remote for the phone.
- **Whole albums first.** Listening sessions, personal collections and a comparison between two editions of the same album.
- **A visible path to your DAC.** Shared, Direct and Equalizer outputs. A Bit-perfect badge appears only under [measured conditions](docs/LINUX_GUIDE.md#bit-perfect-badge).
- **Hi-res, DSD and SACD.** FLAC up to 24-bit/192 kHz, DSF and DFF files as native DSD or DoP on a compatible DAC, and SACD ISO images opened as albums. [How DSD is played](docs/LINUX_GUIDE.md#dsd-and-sacd).
- **Headphone tuning.** Published measurements, your own taste and a blind test.
- **Yours to keep.** No Sonante account, no ads, no usage tracking, and a backup of everything you build.

<div align="center">
<img src="https://raw.githubusercontent.com/tiagoalam/Sonante/gh-pages/img/wall.webp" alt="Album covers in Sonante" width="820" />
</div>

[See every feature](https://tiagoalam.github.io/Sonante/features.html). Listening sessions, Compare versions and Sonante Remote are in beta.

## Good to know

- Direct tries the format of the file. If your device refuses it, the sound is converted, and the signal path shows the output.
- Missing covers, online lyrics and the new-version notice use the internet and are on by default. You can turn them off. [What each one sends](https://tiagoalam.github.io/Sonante/help.html)
- There is no Windows, macOS, Flatpak or AppImage version.

## On your phone

<img align="right" src="https://raw.githubusercontent.com/tiagoalam/Sonante/gh-pages/img/ph-player.webp" alt="Sonante Remote on a phone" width="200" />

Sonante Remote opens in the browser of any device on your network. It controls playback, shows the lyrics and switches the audio output. The [Android app](https://play.google.com/store/apps/details?id=org.sonante.remote) finds Sonante by itself. Turn it on in **Preferences → Network & Services**. The connection is local and not encrypted, so use it on a network you trust.

To build a dedicated player with a Raspberry Pi, an Orange Pi or another ARM64 board, see [Sonante as a device](https://tiagoalam.github.io/Sonante/device.html).

<br clear="right" />

## Take part

Tell us how Sonante works with your system, your library and your DAC. [Report a problem](https://github.com/tiagoalam/Sonante/issues/new/choose) or read [how to contribute](CONTRIBUTING.md). Bugs, suggestions and ideas are also welcome at sonanteplayer@gmail.com.

## For developers

React, TypeScript, Tauri and Rust, with a private MPD engine and ALSA. Development is [AI-assisted](CONTRIBUTING.md#ai-assisted-work), with releases tested on real equipment.

[Linux guide and source builds](docs/LINUX_GUIDE.md) · [Remote API](docs/remote-control-api.md) · [UPnP receiver](docs/UPNP_RECEIVER.md) · [Gapless validation](docs/GAPLESS_VALIDATION.md) · [Changelog](CHANGELOG.md)

[GNU GPL v3.0](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES)
