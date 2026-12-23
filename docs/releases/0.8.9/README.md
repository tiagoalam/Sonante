# Sonante 0.8.9

**Changing the audio mode keeps the music going again, the queue can be edited even with unavailable items, and the Remote is more reliable with large libraries.**

Changes since 0.8.8.

## Playback

- **Music continues after a change.** If you change the audio mode, the DAC or the equalizer while a song is playing, it resumes where it was, as in 0.8.7.
- **Volume warning.** Before switching to Direct mode or to another DAC while music is playing, Sonante says that playback will resume and asks you to check the equipment volume.

## Queue, favorites and playlists

- **The queue can be edited** even when some items are unavailable. The position shown in the Remote counts those items.
- **Local favorites and playlists** no longer become unavailable just because the file was edited (for example, after fixing its tags).

## Remote

- "Sort by" is now available in Local, "All libraries" too.
- Subsonic has "Sort by", with "Recently added" and "Album A–Z", as in the app. The default is now "Recently added".
- Fixed opening some artists, which failed and kept retrying without end.
- Albums you have already seen still open after scrolling through a large library.
- Fixed the "The request could not be completed" error that appeared after a lot of scrolling, sometimes with blank covers or an empty list.
- **New limit:** Sonante now accepts up to 1,800 requests per minute from each device (180 before). A request that arrives while Sonante is busy waits its turn instead of being dropped.

## Known limitations

- **Switching to Direct mode failed once**: the mode did not change. The cause was not identified and it did not happen again in testing. If it happens, try closing and reopening Sonante.
- **The amd64 `.deb` and the `.rpm` were not tried on any machine.** They only passed the installation test of the build pipeline.
- Windows is not part of this release.

## What was validated, and how

- **Installed and tested by the maintainer on hardware:** the ARM64 `.deb` on an Orange Pi and the Arch package on a PC (CachyOS).
- **Only the installation test of the build pipeline:** the amd64 `.deb` and the `.rpm`.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.8.7) and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.8.9-1_amd64.deb` | `sudo apt install ./sonante_0.8.9-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.8.9-1_arm64.deb` | `sudo apt install ./sonante_0.8.9-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.8.9-1.x86_64.rpm` | `sudo dnf install ./sonante-0.8.9-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.8.9-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.8.9-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.8.9-1_amd64.deb` | 97 268 000 | `8e37d643d6579d186a7b8703bcacb3be3ad48a9a7675286e30025ee38329d7d1` |
| `sonante_0.8.9-1_arm64.deb` | 44 456 452 | `d524123be7d8816db71df9f134424711d2c40b7122221ce7c8c7cf814a9142b5` |
| `sonante-0.8.9-1.x86_64.rpm` | 88 735 965 | `cf04d2b0ee4433783a68fe6e27f6d07b694e2cb921e1a920a87315df6d859e9e` |
| `sonante-0.8.9-1-x86_64.pkg.tar.zst` | 109 918 915 | `647e1d3e21ac1cae73890f0faa9078a09e641c72c1e83ccc0bc474f5e20e6db1` |
