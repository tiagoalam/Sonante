# Sonante 0.9.4

**The bit-perfect badge now also covers FLAC from Plex, Jellyfin and Subsonic, the screen can stay on with the music, and the local library has new tools for files that went missing.**

Changes since 0.9.3. The profile and the library keep the same format: 0.9.3 still opens them.

**Sonante is beta until version 1.0.** Bugs, suggestions and ideas are welcome by e-mail or on GitHub; the addresses are in About.

## Bit-perfect badge

- **FLAC from Plex, Jellyfin and Subsonic** gets the badge under the same conditions as a local file, only in stereo 16/44.1, 24/96 and 24/192. The format is read from what the server actually delivered.
- If the transfer stalls, is cut or arrives in parts, the badge stays off until the end of the track.
- **Plex FLAC now goes through Sonante's local bridge**, like Jellyfin and Subsonic, in Shared mode too. The audio engine no longer receives the server address.

## Local library

- **Remove unavailable files from the catalog.**
- **Locate the folder** of a source that was renamed or moved, keeping favorites and playlists.
- Sonante **asks before** marking as unavailable a source that suddenly shows no music.

## Screen

- **Keep the screen on while music plays**: a new option, on in the Appliance and off in the Desktop.

## Phone (Sonante Remote)

- Notices folders added or removed, and the switch between Desktop and Appliance, without reopening.
- Chooses the VU meter and spectrum models of the Appliance.

## Preferences

- In Interface, the choice between Desktop and Appliance comes first, and Appearance is now a sub-item.

## Known limitations

- The server badge exists only at 16/44.1, 24/96 and 24/192, and is not shown on the phone.
- The server badge with Subsonic was not measured on ARM64.
- Pausing and resuming loses about 0.6 seconds of audio, also with a file on the computer. It was already so. It was measured on a virtual output, not on a DAC.
- On the Orange Pi, opening Sonante from the icon has taken 6 to 15 seconds longer. The cause is not known yet.
- On an ARM64 board, the first opening after a restart may take 5 to 7 seconds longer.
- If only some of the music folders answered when Sonante opened, the others enter only when you open it again.
- In Direct, the moment when the meters move is calculated from the sound card, not measured.
- Meters and spectrum rest for about a second and a half near the end of a track in which you skipped.
- Pausing in the last four seconds of such a track may resume up to one second ahead.

No phone app update is needed: the computer serves the new page.

## What was validated, and how

- **Before publication, the code was tested by the maintainer in test packages** (Arch and ARM64) on a PC, on an Orange Pi and, through Sonante Remote, on a phone: the local library changes, the screen staying on, the phone, the Preferences and the server badge, including a network cut during a long track. The test packages carry the same application code, with an earlier version number, and the same audio engines, but they are not the files of this release.
- **USB output captured** at the three rates: Plex and Jellyfin on the PC and the Orange Pi, Subsonic on the PC. The Plex captures were made before its FLAC went through the local bridge.
- **Final packages:** not installed on any machine when the release was published.
- **amd64 `.deb` and `.rpm`:** not tested by the maintainer.
- **Checked automatically:** the project's test suites and the installation of the four final packages on clean systems.
- **Not tested:** going back to 0.9.3.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.9.3), now depend on libXss and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.4-1_amd64.deb` | `sudo apt install ./sonante_0.9.4-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.4-1_arm64.deb` | `sudo apt install ./sonante_0.9.4-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.4-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.4-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.4-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.4-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.4-1_amd64.deb` | 98 150 114 | `d08a369456c5082e56bd0df2a92d4857b59d19b8a0a3895d3efec1a738f3e558` |
| `sonante_0.9.4-1_arm64.deb` | 45 223 952 | `396a2e948c80c5ed6984c305c52a232e2c6c33b6def1dcd737bb82842c5a9ecc` |
| `sonante-0.9.4-1.x86_64.rpm` | 89 736 709 | `2ce4b8645edda8d42d7cf8ea90f5e7cf6ec61ce274f293826f8d0a03744cc0b2` |
| `sonante-0.9.4-1-x86_64.pkg.tar.zst` | 110 986 380 | `ab22055c5db20355cc8d2c11269d73249d8df2d2b8984c4b29f46eb8a83af315` |
