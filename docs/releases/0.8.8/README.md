# Sonante 0.8.8

**Sonante 0.8.8 is about music that lives on network drives: Sonante no longer freezes at startup when a folder does not answer, and your saved queue is treated more carefully.**

These notes say what was tested on real hardware, what was tested in virtual machines, and what was not validated.

## Music folders on network drives

- **Saved queue on NFS.** Sonante no longer refuses a file on an NFS share only because the system gave the share a different device number after a new mount. The file must still be the same one (same size, dates and file number).
- **Items that are unavailable stay in the queue.** When the queue is restored, items that cannot be opened right now are kept instead of being thrown away, and the available ones are put back. Playback stays paused.
- **No more freeze at startup.** A folder that does not answer no longer stops the window from opening.
- **Start with what is available.** With a library managed by Sonante, if some folders answer and others do not, Sonante starts with the ones that answer. The others are left out until you close and reopen Sonante.
- **Waiting for a source.** In the cases where the audio engine cannot start because a folder did not answer, the player shows "Waiting for source" and Sonante tries again, at least every 30 seconds, for up to 30 minutes. If the folder comes back, the engine starts. Resuming UPnP and scrobbling after that has not yet been validated with the real services. It does not start playing by itself.
- A folder that is not available is no longer watched for changes.

## Playback and settings

- Changing the audio route no longer starts playback by itself.
- The audio settings keep a stable layout when something fails.
- If `config.json` cannot be read or is not valid, the startup screen now says so, and says the file was kept unchanged.

## Remote

- Local and Plex albums can be sorted with the same options as the main app.
- Plex artists show their album count instead of 0.
- Local artists whose names differ only by accents or capital letters appear as one artist, as in the main app. Credits that join several artists with "/" are still listed separately.

## Known limitations

- **A folder left out of a session only comes back after you reopen Sonante.**
- **The amd64 `.deb` and the `.rpm` were tested in virtual machines, not on physical machines.** Fedora 44 was not tested by the maintainer.
- **First-run indexing and restarts.** If you restart the computer before the first indexing of your first folder finishes (and, on Linux kernels older than 6.8, also if you close and reopen Sonante), Sonante may ask you to choose the folder again. Nothing is deleted; pick the same folder and it continues.
- The Plex album count was not checked against a real Plex server.
- The audio engines are the same as in 0.8.7.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes and do not enable a system MPD service.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint, Debian 13 (x86_64) | `sonante_0.8.8-1_amd64.deb` | `sudo apt install ./sonante_0.8.8-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.8.8-1_arm64.deb` | `sudo apt install ./sonante_0.8.8-1_arm64.deb` |
| Fedora 43 or 44 (x86_64) | `sonante-0.8.8-1.x86_64.rpm` | `sudo dnf install ./sonante-0.8.8-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.8.8-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.8.8-1-x86_64.pkg.tar.zst` |

Or use the guided installer: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. To verify a download, run `sha256sum -c SHA256SUMS.txt` in the folder with all the release files.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.8.8-1_amd64.deb` | 97 211 954 | `5676bfff7d09fd42ae0c756f273f3618f3d26034d772296cdbe251fa61b4e63d` |
| `sonante_0.8.8-1_arm64.deb` | 44 450 948 | `ea905227f651e3b154c323b13bc2b924e3612f779f79c855f30fca861a9c8953` |
| `sonante-0.8.8-1.x86_64.rpm` | 88 744 233 | `ab4464b3fba1c512457d8804eae215a6a72b4be76dd681ab7a5d53ec2e31b970` |
| `sonante-0.8.8-1-x86_64.pkg.tar.zst` | 109 924 342 | `e4692751a7081d13ef9994106fc51bde1ecd1f5d658ecce267525b0df5966386` |

## What was validated, and how

- **Tested by the maintainer on hardware:** the ARM64 `.deb` on an Orange Pi and the Arch package on CachyOS.
- **Tested by the maintainer in virtual machines:** the amd64 `.deb` on Debian 13 and Ubuntu 22.04, and the `.rpm` on Fedora 43.
- **Not tested by the maintainer:** Fedora 44.
- **Not validated:** audio quality or bit-perfect output (no claim is made); Windows.
