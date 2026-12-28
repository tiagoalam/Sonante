# Sonante 0.9.6

**The bit-perfect badge in more cases, and fixes to HTTPS servers on Fedora, favorite album counts and the Appliance.**

Changes since 0.9.5.

**Sonante is beta until version 1.0.** Bugs, suggestions and ideas are welcome by e-mail or on GitHub; the addresses are in About.

## Bit-perfect badge

- Plex, Jellyfin and Subsonic now get the badge at the same formats as local files: 16-bit at 44.1 and 48 kHz, 24-bit from 44.1 to 192 kHz.
- On x86_64 the badge now also covers DACs that receive S24_3LE. It was captured on a Fosi Audio SK02. It does not apply to ARM64.

## Fixes

- **Fedora:** the audio engine could refuse HTTPS servers because it did not find the certificate file. It now uses the system's own file. Certificate and host name are still verified.
- **Arch:** the package asks for `libgcc`, `libstdc++` and `libgomp` instead of `gcc-libs`.
- **Favorites:** the number of Subsonic and Jellyfin albums appears as soon as the screen opens, without opening each tab.
- **Appliance:** the themed shelves of Explore keep the play button on screen.

## Known limitations

- For server tracks, only 16/44.1, 24/96 and 24/192 in S32_LE were captured with audio coming over HTTP. The other cases are inferred from local files, S24_3LE included.
- Pausing and resuming loses about 1 second in Direct and Shared (measured on a virtual output).

## What was validated, and how

- **S24_3LE:** eight USB captures on an x86_64 PC with the distributed engine and a local file, all exact.
- **Certificates:** the two distributed engines against a local HTTPS server, with a virtual output. Not tested on a real Fedora.
- **Screens:** automated checks in a headless browser at 1024x600, 800x480 and 1920x1080, with made-up data.
- **Arch:** the package metadata rule has automated tests.
- **On real machines:** the maintainer used a candidate of this version on a CachyOS PC and on a work PC with Manjaro and the SK02, and installed the official package on the CachyOS PC.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.9.5) and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.6-1_amd64.deb` | `sudo apt install ./sonante_0.9.6-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.6-1_arm64.deb` | `sudo apt install ./sonante_0.9.6-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.6-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.6-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.6-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.6-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.6-1_amd64.deb` | 98 294 002 | `db164799f8f1c6a89aaa73efac392f9f2ccd5d944a7d1d989344fb7a5d0029da` |
| `sonante_0.9.6-1_arm64.deb` | 45 334 336 | `8bec97794337513ac0e8086db8a2d2a66f988977c8158e6e1d5e94314ae3d278` |
| `sonante-0.9.6-1.x86_64.rpm` | 89 850 813 | `471796589c354104cca642924cb777eac02cf8b13e15e1b614f09c691aff9c28` |
| `sonante-0.9.6-1-x86_64.pkg.tar.zst` | 111 132 409 | `a80f9e0c3128786c29bb98615d915a87ab0f6a76f86838b739b84f3ee6aa0f11` |
