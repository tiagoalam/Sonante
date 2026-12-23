# Sonante 0.9.0

**Tune your headphones, play your Jellyfin collection and see when Direct mode delivers the sound unchanged up to the USB output.**

Changes since 0.8.9.

## My headphones (new tab in the Equalizer)

- Add your headphones and keep named adjustments calculated from a published measurement, a target curve and your taste (bass, treble, tilt and strength).
- **Measurements do not come with Sonante.** It downloads them from the AutoEq project on GitHub only after you agree, and keeps them for offline use.
- You can also add headphones by name only, or from a `ParametricEQ.txt` file.
- **Compare** two adjustments, or one against no EQ, at the same loudness, with your own music. A **blind test** in six rounds. **Find my taste** builds an adjustment from your answers.
- Headphone adjustments act only in Shared EQ.

## Equalizer

- Both tabs share one header that says what is playing.
- In Shared EQ, choosing a manual preset applies it.
- Sonante asks before losing an unsaved edit, when you change preset or leave the Equalizer.

## Jellyfin (new source)

- Turn it on in Preferences → Sources. Albums, artists, years, genres, search, Explore, favorites, recently played, queue and playlists.
- Sonante plays the original file from the server and writes nothing to it: favorites and history stay on your computer. The password is used once and not stored.
- The API was checked against a 12.4.0 server. 10.11 was checked in the Jellyfin source code only.

## Bit-perfect badge in Direct mode

The badge appears only when all of this is true for the playing track: Direct mode, a **stereo FLAC file on your computer** (16-bit at 44.1 or 48 kHz; 24-bit from 44.1 to 192 kHz), a USB DAC on an **xHCI controller**, output at the same rate, volume at 100 and not muted, and no ReplayGain, crossfade or MixRamp.

- It covers the path **up to the USB output**. It says nothing about what the DAC does inside.
- The rule was measured on **two machines** (an x86_64 PC and an Orange Pi 5). For other computers with xHCI it is an inference.
- No badge does not mean altered sound: it means Sonante cannot state it. On an older USB 2.0 port (EHCI) we measured the first packets being lost on some starts; another port may fix it.

## Sources and library

- Local, Plex, Subsonic and Jellyfin use the same tabs, toolbar, search and cards.
- **New default:** sources open in "Recently added" and remember the order you choose.
- Subsonic gained Artists, Years and Genres, the queue menu, track selection and "File information". Plex and Subsonic artist pages have the four Local views.
- The sidebar shows all four sources; a disabled one is dimmed and leads to Preferences.
- Local collection: filter by format and sample rate.
- Playlists of local files can be imported and exported as M3U and M3U8.

## Known limitations

- The Remote does not browse the Jellyfin library (it shows the playing track), and has neither the badge nor My headphones.
- The portable backup (`.snb`) still has **no screen**. It is planned to return in 0.9.1.
- Personal collections, smart playlists, listening sessions and Compare versions do not include Jellyfin.
- **Before going back to 0.8.9:** copy your profile. Earlier versions may refuse playlists with Jellyfin tracks. Going back has not been tested.
- For headphone adjustments, Sonante lowers the level by a small margin only, so as not to lose volume. Some songs may clip; in that case it lowers the level a little more on its own. This automatic adjustment is paused during comparison and the blind test. Start with the volume low.
- The amd64 `.deb` and the `.rpm` were tried only in virtual machines, not on physical hardware.
- Windows is not part of this release.

## What was validated, and how

- **Final packages, installed and tested by the maintainer on hardware:**
  - the Arch package on a PC (CachyOS): installed, everything fine;
  - the ARM64 `.deb` on an Orange Pi: installed, Bit-perfect badge, playing well, headphone screen layout fixed.
- **Final packages installed and tested by the maintainer in virtual machines:** the amd64 `.deb` and the `.rpm`.
- **Tested by the maintainer on real hardware with test builds, before the final packages:**
  - the Bit-perfect badge and the standardized sources, on a PC (CachyOS) and an Orange Pi;
  - My headphones, comparison, blind test, Find my taste and equalizer presets, on the PC and the Orange Pi;
  - M3U import and export;
  - the format and sample rate filter, on the PC, in Desktop and Appliance;
  - Jellyfin, on the PC and the Orange Pi.
- **Badge measurements:** USB signal captures on the two machines above.
- **No recorded test on real hardware:** CUE albums in this version and the reuse of the database backup.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.8.9) and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.0-1_amd64.deb` | `sudo apt install ./sonante_0.9.0-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.0-1_arm64.deb` | `sudo apt install ./sonante_0.9.0-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.0-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.0-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.0-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.0-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.0-1_amd64.deb` | 97 561 026 | `d2b495afaa90874f79df03c4ea7eb692dab3c2ed013f0b51ffacc9acccf1b0f7` |
| `sonante_0.9.0-1_arm64.deb` | 44 794 536 | `71026c165c2a64f74d2f36ae4af9bc1a3772db955c87bc41b838d46a3f7ddc96` |
| `sonante-0.9.0-1.x86_64.rpm` | 89 142 829 | `7305e020373597051f587540645fa9ed4f4b09e5119757dd0101c47e40838772` |
| `sonante-0.9.0-1-x86_64.pkg.tar.zst` | 110 324 812 | `1816913513ebbc4d2d502de363faac17a6113421ca9e28d62baf1dab462182d9` |
