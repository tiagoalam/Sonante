# Sonante 0.9.8

**Music can go on when the queue ends, and fixes to the queue and to high-resolution tracks.**

Changes since 0.9.7.

**Sonante is beta until version 1.0.** Bugs, suggestions and ideas are welcome by e-mail or on GitHub; the addresses are in About.

## New

- **Keep playing something similar:** off from the factory; when the queue ends by itself, one whole record of the same source is added.
- **Surprise record:** shows a cover and a name; nothing plays before "Play".
- **Sleep timer:** also stops at the end of the track or of the record.
- **Collections:** a "Play" button for the whole collection, in the order shown.
- **Folders and booklet:** Local gets a "Folders" view, and records with PDFs or images in their folder get a "Booklet" button.
- **Servers:** Plex, Jellyfin or Subsonic can be told what was listened to (off from the factory).

## Fixes

All of these were already in 0.9.7.

- A high-resolution track from a fast server could end early, with no notice (seen on ARM64).
- Adding a local record with a CUE sheet to the queue always failed.
- Adding a record could end in "could not confirm" when the disk or network folder was slow to open the files.
- Adding a whole local record from the phone was refused.
- "Audio engine unavailable" showed for a moment at the end of the queue.

## Note on certificates

An HTTPS address opened by the audio engine (a radio on a home server, for example) is now refused if its certificate names the server only in the Common Name, without a SAN. Issue the certificate again with a SAN.

## Known limitations

- Telling the server what was listened to, and "now playing" there, were tested with fake servers only.
- "Keep playing something similar" has not been tested with Jellyfin or Plex.

## What was validated, and how

- **Sound:** synthetic files and the distributed engines writing to a virtual output.
- **Servers:** fake Plex, Subsonic and Jellyfin servers.
- **Screens:** automated checks in a headless browser.
- **On real machines:** the maintainer used a candidate of this version on a PC and on an Orange Pi, and installed the official packages on both.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (those of 0.9.7 with a newer libcurl) and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.8-1_amd64.deb` | `sudo apt install ./sonante_0.9.8-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.8-1_arm64.deb` | `sudo apt install ./sonante_0.9.8-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.8-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.8-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.8-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.8-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.8-1_amd64.deb` | 98 890 666 | `be1d97efd1b7f076016a39a9a27369a242f4fe9b64e5b64652c55d7a82b18e1c` |
| `sonante_0.9.8-1_arm64.deb` | 45 629 692 | `f6924d5a77bf26ac023d7783b5ae3cc967575794e2408113f3344ce1c05b2eaa` |
| `sonante-0.9.8-1.x86_64.rpm` | 90 330 721 | `473b424a32f08b2cb5ce4e6ce112bc0ec8b01d00532538f920af8324e1b34c47` |
| `sonante-0.9.8-1-x86_64.pkg.tar.zst` | 111 641 414 | `393ea28aa5c12d9a2b8ce0ec827376eb9ebec7220dc65ede4c104484e49e24e3` |
