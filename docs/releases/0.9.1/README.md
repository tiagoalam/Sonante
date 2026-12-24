# Sonante 0.9.1

**The phone now controls all of Sonante, Jellyfin included, and your data gets a backup.**

Changes since 0.9.0.

## Before you update

The first time it opens, 0.9.1 upgrades the library catalog, after keeping a full copy next to it. **After that, 0.9.0 can no longer open that catalog.** To go back you have to put the `.bak` copy in its place: see [Going back to 0.9.0](#going-back-to-090).

## Phone (Sonante Remote)

- **Jellyfin on the phone:** albums, artists, genres, search, Explore, favorites, recents, playlists and covers.
- **Clear queue**, with confirmation.
- Collections: open, play, add, move and remove albums.
- Sleep timer. Turn off or restart the device, if you allow it in Preferences.
- Shows the headphones in use and asks before a preset takes their place.
- **Reconnects by itself** and says the cause when it cannot. Back returns to the same place in the list.
- After the server, the audio output or the engine goes away, the controls keep working. If audio does not start, a button tries again. Nothing plays by itself.
- Pairing only expires after 30 days **without use**. In the Appliance interface it only ends when you revoke it.

## Your data

- **Backup in Preferences:** keeps favorites, playlists, collections, history, presets, headphones, radios and preferences; restores at the next start and can be undone. It does not keep music, passwords or accounts. The file is not encrypted.

## Library

- Personal collections accept Jellyfin albums, and their albums can be reordered.
- Bit depth and composers of local music, with a filter by bits and search by composer. They are read in the background after the update; for a library of 56 thousand tracks the estimate is a little over an hour, once, with a pause button.
- Credits joined by "/" are listed as separate artists when the library proves one of the parts. Nothing is written to the files.

## Audio

- If the DAC goes away during Shared EQ, you can go back to Shared EQ once it returns, without closing Sonante.
- Next and Previous also play when the queue is stopped.
- Every mode change that fails is recorded in the log, with the step and the cause, without the device name.

## Dedicated device

- Option to open Sonante with the system (off by default). Opened that way, it waits up to 2 minutes for music folders on the network before it starts the audio; the window is already there meanwhile. An unplugged USB disk or a deleted folder does not hold the opening.
- After Sonante opens with the system, **the audio and the queue take a few seconds to become available**, longer if it is waiting for the network. The queue comes back stopped.
- If the network folder does not come in that time, the PC and the phone say so and tell you what to do.
- If the Remote is on before there is a network, it tries again until the network comes, with the same address and permissions you configured.
- A script, `scripts/setup-appliance.sh`, sets up an ARM64 board with Debian or Ubuntu just for Sonante. It was used on an Orange Pi 5 with Debian 13 that already signed in by itself: it turned on the opening of Sonante and then undid it. Turning on automatic login from scratch was not tested on a real board.

## Known limitations

- **Music folders on a network:** the wait of up to 2 minutes only applies when Sonante opens with the system. Opened from the icon, or after that time, audio does not try again by itself when the folder comes back. If no folder answers, audio does not start; if only some answer, the tracks of the others stay marked in the queue. When the folder is back, close and open Sonante. This applies if you set up your folders in the first-run wizard or in Preferences; older profiles without that setup wait for the folder and carry on by themselves. Network folders mounted by hand, outside `fstab` and systemd, are not waited for.
- APE files do not show their bit depth.
- Backup: SACD tracks and items without proof are not recognized on another computer.
- Smart playlists, listening sessions and Compare versions do not include Jellyfin.
- The Remote has neither the bit-perfect badge nor the headphone setup, and does not search by composer.
- Windows is not part of this release.

## Going back to 0.9.0

What you changed in collections or indexed after the update does not come back. With Sonante closed:

```bash
cd ~/.local/share/sonante/data/catalog
mkdir catalog-schema-16 && mv catalog.sqlite3 catalog-schema-16/
for f in catalog.sqlite3-wal catalog.sqlite3-shm; do [ -e "$f" ] && mv "$f" catalog-schema-16/; done
cp -p "$(ls -t catalog.sqlite3.pre-migration-v15-*.bak | head -1)" catalog.sqlite3
```

Then install 0.9.0. The `-wal` and `-shm` files have to go too. Going back was tested on the catalog only, not on the whole program: first make a copy of your profile (`~/.config/sonante`).

## What was validated, and how

- **Final ARM64 package, tested by the maintainer on an Orange Pi 5 (Debian 13):** two boots in a row with automatic opening and music in a network folder. Both times Sonante opened before the network, waited for the folder and carried on by itself.
- **Final Arch package:** installed on a PC (CachyOS).
- **Final amd64 `.deb` and `.rpm`, tested by the maintainer in virtual machines:** the `.deb` on Debian and Ubuntu, the `.rpm` on Fedora. They were not tested on physical hardware.
- **Tested by the maintainer with a test build, before the final packages:** on a PC (CachyOS), with the DAC, and on an Android phone.
- **Checked automatically:** the project's test suites, the audio engine on a null output, the update from a copy of a 0.9.0 profile, and the wait for the network folder in a virtual machine.
- **Not tested:** going back to 0.9.0 with the whole program.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes (the same as in 0.9.0) and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.1-1_amd64.deb` | `sudo apt install ./sonante_0.9.1-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.1-1_arm64.deb` | `sudo apt install ./sonante_0.9.1-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.9.1-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.1-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.1-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.1-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.1-1_amd64.deb` | 97 974 710 | `3d5d3f92a8a43b0c692ad8776c1657f5033e684cc7c3831ac59017cd2eba08eb` |
| `sonante_0.9.1-1_arm64.deb` | 45 064 568 | `9cbbf977fe2fd7f36e93f1fb85d2ea674baafeff083fde59a182e036f1d4f9a5` |
| `sonante-0.9.1-1.x86_64.rpm` | 89 473 361 | `e07a0c7653d49dcc6453dee506fc7dc2961c67c5ca51ff4ea375cadaeac59462` |
| `sonante-0.9.1-1-x86_64.pkg.tar.zst` | 110 720 569 | `9885fe0ee070a949080cd26e68d552ce0e5c75f9af711c61e03a349fddc58b37` |
