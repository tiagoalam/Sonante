# Getting started with Sonante

Welcome to Sonante! This guide covers the basics so you can get from installation to your first album.

## 1. Download Sonante

Sonante 0.8.3 is being prepared for **Linux x86_64 and ARM64**. Use the latest stable release page for published installers.

Visit the [latest release](https://github.com/tiagoalam/Sonante/releases/latest) and download the package for your distribution:

| Linux distribution | What to download |
| --- | --- |
| Ubuntu 22.04 or newer and compatible derivatives · x86_64 | The amd64 `.deb` file |
| Debian 13 · ARM64 | The ARM64 `.deb` file |
| Fedora 44 validation target · x86_64 | The `.rpm` file |
| Arch Linux / Manjaro · x86_64 rolling releases | The `.pkg.tar.zst` file |

Install it with your system's package manager, then open **Sonante** from the application menu.

The 0.8.2 packages passed automated installation and runtime checks for their target distributions. Compatible derivatives may work, but every distribution version and device has not been tested. Check the [system requirements](LINUX_GUIDE.md#system-requirements) before installing. An AppImage isn't available.

## 2. Tell Sonante where your music lives

The welcome wizard helps you choose a source. You can also visit **Preferences → Sources** later.

- **Local:** choose one or more folders containing your music, including mounted network shares.
- **Plex:** connect your Plex account, then choose the server and library you want.
- **Navidrome:** enter your server address and account details to browse that library.

You can use more than one source, and Sonante keeps track of where albums come from.

## 3. Choose your audio output

Sonante offers three audio experiences:

- **Shared:** a convenient starting point that uses your system audio setup and can coexist with other apps.
- **Direct:** lets you choose a hardware audio endpoint when available.
- **Equalizer:** adds DSP processing to Shared output. PipeWire and a stereo output are required; it does not change Direct playback.

Start with **Shared** if you're unsure. You can change the output in Preferences later. Available devices and features depend on your Linux setup.

## 4. Find something to play

Open your music source to browse **albums**, **artists**, **years** and **genres**. Use search to find a specific track or album, or Explore to rediscover music already in your collection.

Add tracks to your queue or create a playlist when you want to save a selection.

## 5. Make it yours

In 0.8.3, choose Desktop for a conventional window or Appliance for a larger player that you can operate at a distance. Appliance also offers a Lyrics view. Enable Sonante Remote explicitly to pair from a trusted local network. The browser controls the player while audio stays on the Sonante device.

## Need help?

- **A package won't install:** check that your distribution and desktop libraries meet the [Linux requirements](LINUX_GUIDE.md#system-requirements).
- **Your music isn't showing:** check the source settings and use **Check for changes** for local libraries.
- **A device won't play:** try **Shared** output first, then check the selected device.
- **Something went wrong:** [report a bug](https://github.com/tiagoalam/Sonante/issues/new/choose). Tell us your distribution, Sonante version, the steps that led to the issue and what happened.

**Privacy tip:** please review logs and screenshots before sharing them. Don't include passwords, access tokens, personal paths or server addresses.

For readers who want implementation details, build instructions or audio-route explanations, see the [Linux technical reference](LINUX_GUIDE.md).
