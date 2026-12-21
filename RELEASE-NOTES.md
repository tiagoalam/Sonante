# Sonante 0.8.7

**Sonante 0.8.7 makes starting Sonante and keeping your library safer: when something goes wrong at startup, you now get a clear message instead of a silent exit, and upgrading never changes your music files.**

These notes say what was tested on real hardware, what was only installed in automated package checks, and what was not validated.

## What changes for you

- **Clear messages when Sonante cannot start.** If the profile folder, the library database or a lock file cannot be used, Sonante now shows a window that says what is wrong and how to fix it (for example, a profile folder owned by another user). Before, it could close without any message.
- **Safer upgrade of the library database.** The first time 0.8.7 opens your library it upgrades the database from version 14 to 15 and first saves a complete copy next to it (`catalog.sqlite3.pre-migration-v14-<number>.bak`). Sonante tells you how many copies exist, their size and the folder. It never deletes them. See "Going back to 0.8.6" below.
- **A disconnected drive is not "moved files".** If a music folder is on a USB drive or network share that is not connected, Sonante now says the source is unavailable instead of saying files were moved or removed, and it changes nothing in your library. A Favorite whose album is no longer in the library is shown as unavailable instead of failing silently.
- **Interface mode is saved with your settings.** Desktop or Appliance is now stored in `config.json` and migrated once from where 0.8.6 kept it.
- **Damaged files no longer stop indexing.** An Opus file that reports zero audio channels is skipped as unreadable instead of making Sonante crash while it indexes the folder.
- **Folders that overlap are explained.** Adding a music folder that overlaps one you already have now names the existing folder. Other library errors are shown as short translated sentences with a technical code, and the activity strip shows a short failure sentence with the full text as a tooltip.
- **A broken "first indexing" file no longer blocks changes.** If the small file that remembers an unfinished first indexing is invalid, Sonante renames it to `sqlite-initial-index.invalid-<seconds>-<n>.json` in the same private folder and carries on; nothing is deleted. That first indexing is not resumed by itself: open the library's sources screen and index the folder again. Your music, library and settings are unchanged.
- **A profile copied to another computer opens.** Copying the profile folder without keeping permissions (for example `cp -r` with a loose umask) used to stop Sonante; 0.8.7 tightens the folder to owner-only and the lock file to `0600` and opens normally.
- **More honest audio details.** Source facts shown in Appliance and in the signal path say where they come from (for example "Declared by Plex", or what ALSA reported), and Direct names its software gain. Sonante does not claim to have inspected the original file or verified bit-perfect output.
- **Remote.** Two Sonantes on one network now have different default names, and failed pairing attempts are counted per device.
- **Installer.** `install.sh` accepts Debian 13 on x86_64 (it uses the amd64 package).

## Going back to 0.8.6

You can go back, but not by just installing 0.8.6: 0.8.6 cannot open a library that 0.8.7 has already upgraded, and it closes without showing a window. To go back:

1. Close Sonante and install the 0.8.6 package.
2. In `~/.local/share/sonante/data/catalog/`, move `catalog.sqlite3`, `catalog.sqlite3-wal` and `catalog.sqlite3-shm` somewhere else (do not delete them yet).
3. Copy the oldest `catalog.sqlite3.pre-migration-v14-<number>.bak` to the name `catalog.sqlite3`.
4. Start 0.8.6.

**What you lose:** everything the library gained after the 0.8.7 upgrade (personal collections stored in the library and the file observations 0.8.7 records). Your music files are never touched. The interface mode returns to what 0.8.6 remembers in the browser storage.

## Known limitations

- **First-run indexing and restarts.** After setup, Sonante indexes your first music folder in the background. If you restart your computer before that first indexing finishes (and, on Linux kernels older than 6.8, also if you close and reopen Sonante), Sonante may ask you to choose the folder again. Nothing is deleted and your music files are never changed; just pick the same folder and the indexing continues.
- **Repeated failed opens keep adding backups.** If the database upgrade fails again and again after the backup is taken, every new start saves another full copy (they can be large). Sonante never deletes them; once the cause is fixed you can delete the extra `.bak` files yourself and keep the oldest.
- **Plex.** Plex playback was tested on an Orange Pi with a pre-release test build; the final package was tested only on Debian 13 x86_64. The "Declared by Plex" label was checked in the code and automated tests but has not yet been seen on screen on real hardware.
- **The library database grows.** The library grows by about 54% to 60% with the new record of observed files (measured on a synthetic library), and the full backup copies this larger database.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes and do not enable a system MPD service. Download the package for your distribution and `SHA256SUMS.txt` from the release page.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.8.7-1_amd64.deb` | `sudo apt install ./sonante_0.8.7-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.8.7-1_arm64.deb` | `sudo apt install ./sonante_0.8.7-1_arm64.deb` |
| Fedora 44 (x86_64) | `sonante-0.8.7-1.x86_64.rpm` | `sudo dnf install ./sonante-0.8.7-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.8.7-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.8.7-1-x86_64.pkg.tar.zst` |

Or use the guided installer, which checks compatibility and checksums first:

```
curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh
```

`bash install.sh --dry-run` checks compatibility and package integrity without requesting administrator privileges or changing the system. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with the files; this detects a file mismatch and is not an independent cryptographic signature.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.8.7-1_amd64.deb` | 97 044 004 | `00d7b45c9a921d99486f5bb6694f516b2c1bfdfbce3b732074c772922b0e27e5` |
| `sonante_0.8.7-1_arm64.deb` | 44 391 908 | `f69ea37ff459738f4a488eee4e850f67b497bccd402754f443fc0e1b969ecd69` |
| `sonante-0.8.7-1.x86_64.rpm` | 88 708 133 | `bde627ca2f2852fa54afb819547586cdc5d93ce152979b577737b57429181ed3` |
| `sonante-0.8.7-1-x86_64.pkg.tar.zst` | 109 855 080 | `006af8e9d6ac0d1baa8267c0b9bac2e53a0c3feee8bc5eacf148f5559e8fea88` |

## What was validated, and how

- **Tested by the maintainer on hardware:** Debian 13 on x86_64, upgrading over 0.8.6 and using Sonante normally. No other hardware was used to test the final packages. Plex playback was tested on an Orange Pi with a pre-release test build; the final package was tested only on Debian 13 x86_64.
- **Installed and tested only in automated package checks:** all four packages were installed in an independent image of the pipeline (Ubuntu 22.04 for the amd64 `.deb`, Fedora 44 for the `.rpm`, Arch for the Arch package, Debian 13 ARM64 for the ARM64 `.deb`). **The `.rpm`, the Arch package and the ARM64 `.deb` were not tested on physical machines by the maintainer for this version.**
- **Not validated:** audio quality and bit-perfect output on any hardware for this version (no claim is made); upgrading from 0.8.6 with `install.sh` (only possible after publication); Windows.
- Automated suites pass for this source (Rust, frontend, catalog and packaging tests); they are not hardware homologation.
