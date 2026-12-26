# Sonante 0.9.3

**Covers and folders come back by themselves after a network failure, the meters move with the sound, and there is a new Psycho visualizer.**

Changes since 0.9.2. The profile and the library stay as they are: 0.9.2 still opens them.

**Sonante is beta until version 1.0.** Bugs, suggestions and ideas are welcome by e-mail or on GitHub; the addresses are in About.

## Sound

- **No more silence at a track change** with the meters or the spectrum on screen. In Shared and in Direct, the first change after a seek, a "next" or a pause had a gap of 0.13 to 0.2 seconds, which hurt live albums.

## Network

- **Covers and Home lists ask again by themselves** after a network failure, on the computer, the Appliance and the phone. This includes the covers of the player, the queue, sessions and collections.
- If Sonante opened without any of its music folders, the audio engine now starts when one of them comes back. The queue returns stopped and nothing plays by itself.
- **Phone (Sonante Remote):** the connection now returns after the Wi-Fi drops with the Signal Path open. No app update is needed; the computer serves the new page.

## Now Playing

- **Meters and spectrum move with the sound.** They used to run about one second ahead when turned on with music playing.
- **Needles** behave like a classic VU meter: 0 VU is −14 dBFS and they take about 300 ms to settle. A light on each channel replaces the peak mark.
- **Spectrum:** each bass bar responds to its own frequency.
- **New Psycho (computer):** Kaleidoscope, Tunnel, Oil and Mandala, drawn with the colors of the cover, with an intensity control and frame, background and full-screen positions. They replace Aurora, Mandala and Cosmos.

## Appliance

- **Sonante opens again after a crash** when the interface is Appliance and it was installed from a package. It tries three times.

## Known limitations

- The bit-perfect badge appears only for local FLAC files. Plex and Jellyfin are planned for 0.9.4.
- If only some of the music folders answered when Sonante opened, the others enter only when you open it again.
- In Direct, the moment when the meters move is calculated from the sound card, not measured.
- Meters and spectrum rest for about a second and a half near the end of a track in which you skipped.
- Pausing in the last four seconds of such a track may resume up to one second ahead.
- On an ARM64 board, the first opening after a restart may take 5 to 7 seconds longer. The cause is not known yet; this version records how long each step takes.

No app update is needed: Sonante Remote 0.2.0 and 0.1.0 keep working; the computer serves the new page.

## What was validated, and how

- **Before publication, the code was tested by the maintainer in test packages** (Arch and ARM64) on a PC, on an Orange Pi and, through Sonante Remote, on a phone: the silence at a track change, the meters, the spectrum, Psycho, the Wi-Fi returning with the Signal Path open, the automatic opening on the Orange Pi, the covers after a network failure and the reopening after a crash. The test packages carry the same application code and audio engines, but they are not the files of this release.
- **After publication, the maintainer installed the published release with `install.sh`, and everything worked:**
  - Arch package on a PC with CachyOS.
  - ARM64 package on an Orange Pi.
  - amd64 `.deb` in Debian 13 and Ubuntu 22.04 virtual machines, and the `.rpm` in a Fedora virtual machine. The amd64 `.deb` and the `.rpm` were not tested on physical hardware.
- **Checked automatically:** the project's test suites and the installation of the four final packages on clean systems.
- **Not tested:** going back to 0.9.2.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.9.2) and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.3-1_amd64.deb` | `sudo apt install ./sonante_0.9.3-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.3-1_arm64.deb` | `sudo apt install ./sonante_0.9.3-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.3-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.3-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.3-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.3-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.3-1_amd64.deb` | 98 144 608 | `5c6e904f22ca3bfc9af56ae37bf388c52c4554188c5dccb222a1214c32818414` |
| `sonante_0.9.3-1_arm64.deb` | 45 169 700 | `e1f2ad08fb17f9dce6e3024839bbd44df7656fb02b89903d5aefa55afdd374b8` |
| `sonante-0.9.3-1.x86_64.rpm` | 89 667 665 | `08ecec173cc7a42a0d6a98b912ccedfe7c5d60463a88cad43bd81245fcda68d7` |
| `sonante-0.9.3-1-x86_64.pkg.tar.zst` | 110 901 530 | `d138c64bc8f6a2a7f51fd49c42232d82b197a448f54125fbffce7bff7c0e16ed` |
