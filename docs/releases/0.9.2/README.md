# Sonante 0.9.2

**A new Home on the Appliance and on the phone, the phone changes the audio output and shows the lyrics, and a music folder that was recreated no longer leaves Sonante waiting.**

Changes since 0.9.1. The profile and the library stay as they are: 0.9.1 still opens them.

## Home, on the Appliance and on the phone

- **Recently added has one tab per source** (Local, Plex, Subsonic, Jellyfin), and the chosen tab is remembered. Each section loads on its own: a slow server does not hold the others.
- **It opens with what it showed last** and updates behind it. The Appliance also keeps this after Sonante is closed; the phone keeps it while its screen is open.
- On the phone, the Home rows scroll sideways. The computer keeps the last Plex additions in memory, so the phone does not wait for a slow library every time.
- **Favorites on the phone's Home:** local and Plex together, in the order of your favorites list, then Subsonic and Jellyfin.

## Phone (Sonante Remote)

- **Reconnecting:** after the Wi-Fi drops and returns, the Remote asks again by itself (see the exception under Known limitations). After ten seconds it says "Reconnecting". With Sonante closed it stays on the same screen, with what it last showed and a notice.

- **Audio output:** switch between Shared, Shared with equalizer and Exclusive (Direct), and choose the DAC. Before Direct, the phone shows the same warning as the computer. Under "Signal Path".
- **Lyrics** of the current track, following the song when they are synchronized. The version chosen on the computer is the one shown.
- A music folder that cannot be used can be adopted or removed from the phone, after a confirmation.

## Computer

- A music folder deleted and created again is now explained on screen, with "Use the current folder" and "Remove the folder". Sonante still never accepts it on its own, and never deletes music.
- **Edit track** in the local collection: title, artist, track and disc numbers, for FLAC. The audio is not touched. CUE and SACD tracks, and files in a folder with a CUE sheet, cannot be edited.
- File information works in the local collection.
- "N tracks added" floats above the player and no longer moves the covers.
- "Update library" works with one folder and with "All".
- No more false error after saving album tags.
- Media keys and scrobbling work right after the first-run assistant.
- New installations suggest port 8787 for the Remote.

## Appliance

- Volume, mute and sleep timer on the player.

## Known limitations

- In Sonante Remote, after the Wi-Fi drops with the Signal Path open, you need to close the app and open it again.

No app update is needed: Sonante Remote 0.2.0 and 0.1.0 show the new screens, which the computer serves.

## What was validated, and how

- **Final Arch package, tested by the maintainer** on a PC.
- **Final ARM64 package, tested by the maintainer** on an Orange Pi.
- **Final amd64 `.deb` and `.rpm`, tested by the maintainer in virtual machines:** the `.deb` on Debian and Ubuntu 22.04, the `.rpm` on Fedora. Installation and automatic opening worked normally. They were not tested on physical hardware.
- **Checked automatically:** the project's test suites and the installation of the four packages on clean systems.
- **Not tested:** going back to 0.9.1.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.9.1) and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.2-1_amd64.deb` | `sudo apt install ./sonante_0.9.2-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.2-1_arm64.deb` | `sudo apt install ./sonante_0.9.2-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.2-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.2-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.2-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.2-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.2-1_amd64.deb` | 98 133 002 | `86f878128f7e50bd823761356c1916816f4eb84cd0c13e5e70f71fdb149046f6` |
| `sonante_0.9.2-1_arm64.deb` | 45 141 104 | `44e3783b6eb2127edcb4c60b4f51b62f4deec44fa697cfff278842449cee736e` |
| `sonante-0.9.2-1.x86_64.rpm` | 89 642 201 | `414a5b7514e8796af959b2b50c8291215cab7da0aa24186e3c7e72176962ed57` |
| `sonante-0.9.2-1-x86_64.pkg.tar.zst` | 110 864 193 | `34a512599e296c2647e1be246d7d9e7b1d7dd22250f7d1f272434793848851d6` |
