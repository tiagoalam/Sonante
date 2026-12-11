# Getting started with Sonante

Welcome to Sonante! This guide covers the basics so you can get from installation to your first album.

## 1. Download Sonante

Sonante 0.8.2 is prepared for **Linux x86_64 and ARM64**. It is not published yet; the latest public stable version remains v0.7.4. Windows is in development.

Visit the [latest release](https://github.com/tiagoalam/Sonante/releases/latest) and download the package for your distribution:

| Linux distribution | What to download |
| --- | --- |
| Ubuntu 22.04 or newer and compatible derivatives · x86_64 | The amd64 `.deb` file |
| Debian 13 · ARM64 | The ARM64 `.deb` file |
| Fedora 44 validation target · x86_64 | The `.rpm` file |
| Arch Linux / Manjaro · x86_64 rolling releases | The `.pkg.tar.zst` file |

Install it with your system's package manager, then open **Sonante** from the application menu.

The prepared packages passed automated installation and runtime checks for their target distributions. Compatible derivatives may work, but every distribution version and device has not been tested. Check the [system requirements](LINUX_GUIDE.md#system-requirements) before installing. An AppImage isn't available.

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

Choose between two interface modes:

- **Simple:** the everyday listening essentials.
- **Full:** more ways to explore, organize and customize your experience.

You can switch between the Desktop and Appliance interfaces, separately from Simple and Full usage modes. You can also change themes, album layouts and the Now Playing display. The optional Sonante Remote controls the desktop player over a trusted local network; it does not stream audio.

## Need help?

- **A package won't install:** check that your distribution and desktop libraries meet the [Linux requirements](LINUX_GUIDE.md#system-requirements).
- **Your music isn't showing:** check the source settings and use **Check for changes** for local libraries.
- **A device won't play:** try **Shared** output first, then check the selected device.
- **Something went wrong:** [report a bug](https://github.com/tiagoalam/Sonante/issues/new/choose). Tell us your distribution, Sonante version, the steps that led to the issue and what happened.

**Privacy tip:** please review logs and screenshots before sharing them. Don't include passwords, access tokens, personal paths or server addresses.

For readers who want implementation details, build instructions or audio-route explanations, see the [Linux technical reference](LINUX_GUIDE.md).
