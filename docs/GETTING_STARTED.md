# Getting started with Sonante

Welcome to Sonante! This guide covers the basics so you can get from installation to your first album.

## 1. Install Sonante

The recommended method is the [universal Linux installer](https://tiagoalam.github.io/Sonante/install.sh). Run it as your normal user:

```bash
curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh
```

The installer needs Bash, curl, Python 3, GNU coreutils, awk, sed, and pgrep. It uses the native package tools (including vercmp and bsdtar on Arch) and requires sudo only for installation. If the GitHub API is unavailable, retry later or use the manual release downloads.

It detects a supported system, selects the matching package from the latest stable release, checks its SHA-256 against the release checksum file, and asks before using your native package manager. To inspect it before running, download the script separately and review it. Try `bash install.sh --dry-run` first to check the selected package without `sudo` or system changes. The checksum is an integrity check, not an independent cryptographic signature.

### Supported installer profiles

| Linux distribution | Architecture |
| --- | --- |
| Ubuntu 22.04 or newer; Linux Mint on Ubuntu 22.04 or 24.04 bases | x86_64 |
| Debian 13 | x86_64 and ARM64 |
| Arch Linux, Manjaro or CachyOS | x86_64 |
| Fedora 43 or 44 | x86_64 |

Other distribution and architecture combinations are not force-installed. For manual downloads, checksums and package-specific instructions, use the [latest stable release](https://github.com/tiagoalam/Sonante/releases/latest). These are qualified compatibility profiles, not a claim that every device or derivative was tested. Check the [system requirements](LINUX_GUIDE.md#system-requirements) before installing. An AppImage isn't available.

## 2. Tell Sonante where your music lives

The welcome wizard helps you choose a source. You can also visit **Preferences → Sources** later.

- **Local:** choose one or more folders containing your music, including mounted network shares.
- **Plex:** connect your Plex account, then choose the server and library you want.
- **Navidrome or another Subsonic server:** enter your server address and account details to browse that library.
- **Jellyfin:** enter your server address, user name and password. The password is used once and not stored.

You can use more than one source, and Sonante keeps track of where albums come from.

## 3. Choose your audio output

Sonante offers three audio experiences:

- **Shared:** a convenient starting point that uses your system audio setup and can coexist with other apps.
- **Direct:** lets you choose a hardware audio endpoint when available.
- **Equalizer:** adds DSP processing to Shared output. PipeWire and a stereo output are required; it does not change Direct playback. Its **My headphones** tab keeps adjustments for your headphones; their measurements are downloaded from the AutoEq project only after you agree.

Start with **Shared** if you're unsure. You can change the output in Preferences later. Available devices and features depend on your Linux setup.

## 4. Find something to play

Open your music source to browse **albums**, **artists**, **years** and **genres**. Use search to find a specific track or album, or Explore to rediscover music already in your collection.

Add tracks to your queue or create a playlist when you want to save a selection.

## 5. Make it yours

Choose Desktop for a conventional window or Appliance for a larger player that you can operate at a distance. Appliance also offers a Lyrics view. Enable Sonante Remote explicitly to pair from a trusted local network. The browser controls the player while audio stays on the Sonante device.

## Need help?

- **A package won't install:** check that your distribution and desktop libraries meet the [Linux requirements](LINUX_GUIDE.md#system-requirements).
- **Your music isn't showing:** check the source settings and use **Check for changes** for local libraries.
- **A device won't play:** try **Shared** output first, then check the selected device.
- **Something went wrong:** [report a bug](https://github.com/tiagoalam/Sonante/issues/new/choose). Tell us your distribution, Sonante version, the steps that led to the issue and what happened.

**Privacy tip:** please review logs and screenshots before sharing them. Don't include passwords, access tokens, personal paths or server addresses.

For readers who want implementation details, build instructions or audio-route explanations, see the [Linux technical reference](LINUX_GUIDE.md).
