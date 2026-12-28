# Sonante 0.9.5

**The record sleeve, forgotten records in Explore, Jellyfin with what the other sources already had, and the bit-perfect badge repeated on the phone.**

Changes since 0.9.4. The catalog keeps the same format: 0.9.4 still opens it.

**Sonante is beta until version 1.0.** Bugs, suggestions and ideas are welcome by e-mail or on GitHub; the addresses are in About.

## Local library

- **Record sleeve** on the album screen: label, original year, conductor, musicians, producer, lyricist, only when the files carry them. A click on a name shows the other records with the same name written the same way, and back returns to the record.
- **Forgotten**, in Explore: records last played more than 90 days ago, and records with no play recorded since the history started to count. With the history off or short, nothing is claimed about what was never played.

## Jellyfin

- Smart playlists, listening sessions and Compare versions. Nothing is written to the server.

## Phone (Sonante Remote)

- Shows the bit-perfect badge when the computer shows it, with the same explanation. When in doubt, no badge.

## Screens

- In the Appliance, the bottom bar seeks, and the two-row header is no longer squeezed.
- In the Desktop, the play button over a cover is the same in Local, Plex, Subsonic and Jellyfin; in the Appliance it stays on screen, in the centre or in the corner depending on the source. A click on the cover opens the album, in Local Explore too.

## Diagnostics

- **Copy diagnostics** includes the system, the engines, the audio mode and output and the state of the sources, with no paths, user names, addresses or passwords.

## Known limitations

- **Pausing and resuming loses about 1 second** in Direct and Shared, and about 0.14 seconds in Shared with the equalizer. Measured on a virtual output, not on a DAC. It was already so; the 0.9.4 notes said 0.6 seconds.
- The record sleeve exists only in the local library. The first reading, started when an album is opened, is slow on a network folder; the album on screen is read first.
- 0.9.4 opens the profile with the new Jellyfin data, without showing it, but **cannot restore a backup that contains it**.
- The continuous A/B comparison does not include Jellyfin or Subsonic.
- In the Appliance, some Explore shelves do not keep the play button on screen.
- After opening the artist from the album screen, back does not return to the album.
- In the Appliance, outside the player screen the computer does not draw the badge, but the phone keeps showing the same decision.
- The server badge exists only at 16/44.1, 24/96 and 24/192. The Subsonic one was not measured on ARM64.
- On the Orange Pi, opening Sonante from the icon has taken 6 to 15 seconds longer. The cause is not known yet.
- On an ARM64 board, the first opening after a restart may take 5 to 7 seconds longer.
- If only some of the music folders answered when Sonante opened, the others enter only when you open it again.
- In Direct, the moment when the meters move is calculated from the sound card, not measured.
- Meters and spectrum rest for about a second and a half near the end of a track in which you skipped.
- Pausing in the last four seconds of such a track may resume up to one second ahead.

The phone app does not need an update: the computer sends the new page.

## What was validated, and how

- **Official packages installed by the maintainer** on a CachyOS PC (x86_64) and on an Orange Pi (ARM64), and the check script passed: install, open, play a track, open the sleeve of a record and, on the Orange Pi, the top and bottom bars of the Appliance.
- **Not tested with 0.9.5:** Debian, Fedora and Ubuntu virtual machines; the amd64 `.deb` and the `.rpm` by the maintainer.
- **Checked automatically:** the project's test suites and the installation of the four final packages on clean systems.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.9.4), add no new dependency and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.5-1_amd64.deb` | `sudo apt install ./sonante_0.9.5-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.5-1_arm64.deb` | `sudo apt install ./sonante_0.9.5-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.5-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.5-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.5-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.5-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.5-1_amd64.deb` | 98 262 620 | `492c6566c4bf15aae59fde0c094c7ca48222c5f38d735ed504ab4862d9d0a146` |
| `sonante_0.9.5-1_arm64.deb` | 45 333 956 | `d2b00c2a3b0e1fe74d89213a618aa526024761ead24be17373ac5d03e7175638` |
| `sonante-0.9.5-1.x86_64.rpm` | 89 838 817 | `6ccfdac6e05c65d97e5696bafde524b928ae49c5afb2974fb42c5f790fbee00b` |
| `sonante-0.9.5-1-x86_64.pkg.tar.zst` | 111 134 628 | `2fbaac455c1813a329ddc156460808acfb9c53b01b602442a8b95f35815e870e` |
