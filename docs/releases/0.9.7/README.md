# Sonante 0.9.7

**Continuous discs without gaps, lyrics in time with the music, search without accents and a phone that answers while a server is slow.**

Changes since 0.9.6.

**Sonante is beta until version 1.0.** Bugs, suggestions and ideas are welcome by e-mail or on GitHub; the addresses are in About.

## Listening

- **SACD:** continuous tracks join without missing audio, a long pause no longer cuts a track, and a disc without an index starts at once.
- **MP3:** files encoded with LAME play to their last sample.
- **Equalizer:** treble of 44.1 kHz music is no longer attenuated. With a preset that has no attenuation, loud material can reach full scale at the output: check the volume the first time.
- **Lyrics:** the highlighted line follows what is being heard, and the file's `[offset:]` is applied.
- **Dropped connection:** a FLAC track from a server resumes where it stopped when the file is the same.

## Servers that are off or slow

- A playlist, an album or "Add to queue" go on with what can play, and a notice says which server did not answer.
- The saved queue comes back whole while Plex is off, and the saved position waits for the track to open.
- A notice says when a track could not be played.

## On the phone

- The menu opens at once even while Plex does not answer.
- State and pause keep answering while a server takes long.
- The phone no longer loses the computer when the network only reports changes that do not matter.

## Library

- Search finds names with and without accents.
- CUE sheets in other text encodings are read, and find their file even when its name is written differently.
- `.ape`, `.wma` and `.mpc` play.
- A file whose tags were edited in another program plays without "Refresh".
- The first reading of a large library got lighter.
- On a low screen the Appliance gives most of the height to the albums.

## Known limitation

- Lyrics timing was measured without a sound card: a Bluetooth device adds its own delay, and the line may come slightly before the sound.

## What was validated, and how

- **Sound:** synthetic files and the distributed engines writing to a virtual output.
- **Servers:** fake servers that are off, silent, slow, failing and refusing the password.
- **Screens:** automated checks in a headless browser.
- **On real machines:** the maintainer used a candidate of this version on a PC and on an Orange Pi, and installed the official package on the PC.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.9.6) and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.7-1_amd64.deb` | `sudo apt install ./sonante_0.9.7-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.7-1_arm64.deb` | `sudo apt install ./sonante_0.9.7-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.7-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.7-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.7-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.7-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.7-1_amd64.deb` | 98 616 374 | `348416aea321e8165c2da06009c6391208d273e92308c3fa74363c92a161f637` |
| `sonante_0.9.7-1_arm64.deb` | 45 433 556 | `29e022a85f048c0f21b2e3565d24d5673dd080b5dfd2559431a09139a2d49794` |
| `sonante-0.9.7-1.x86_64.rpm` | 90 028 161 | `c680ad146778680890af5ba753255f91e562c39dde5eb43bb4efd06a657621c7` |
| `sonante-0.9.7-1-x86_64.pkg.tar.zst` | 111 315 856 | `64a07cdf93626a3a503c890cb7f8dfb204dfa8d8fe5676e27a8659e5731f726e` |
