# Sonante 0.8.6

**Sonante 0.8.6 makes audio-mode changes and first-run setup more reliable, and fixes the ARM64 package so Shared mode works on the Orange Pi.**

These notes describe what was homologated on hardware, what was tested only in automated package checks, and what was not validated.

## Audio reliability

- Switching between Direct, Shared and Shared EQ is one click on the mode cards, and Direct opens a device dialog to choose the output.
- When the audio engine is absent, Sonante recovers it, including Shared EQ, instead of leaving the player in a stale state.
- When a queue is preserved after a restart, Sonante tells you so.
- Pressing Play with an empty queue now says that the queue is empty, in the player bar, in full-screen Now Playing and for the space key. Transient player-bar messages disappear after 6 seconds.
- Each audio-engine start writes one bounded diagnostic row to `engine-start-diagnostics.jsonl` in the profile, to make start problems easier to explain.

## ARM64 and the Orange Pi

- The ARM64 package no longer loads a private libpipewire: the MPD engines use the system library, so the ARM64 `.deb` now depends on `libpipewire-0.3-0t64`. Shared was verified on an Orange Pi with this package installed (the package `Depends` were checked to include `libpipewire-0.3-0t64`).
- The ARM64 runtime descriptor is new and was derived and checked for this release; the CamillaDSP engine keeps its own isolated PipeWire client.
- The x86_64 packages are unchanged in runtime layout and dependencies from 0.8.5.

## First run and Local library

- The setup wizard requires a Local folder before it lets you continue. The folder is stored and indexed in the background, with reselect and retry, and indexing resumes after a restart.
- The Local library shows first-run indexing progress after setup.
- Preferences report save errors in more detail.
- Local catalog items carry a persistent identity, which lays the groundwork for later work on library identity. The catalog database format advanced to version 14.

## Installation

Close Sonante before upgrading. Packages contain their pinned audio runtimes and do not enable a system MPD service. Download the package for your distribution and `SHA256SUMS.txt` from the release page.

| Distribution | Package | Install |
|---|---|---|
| Ubuntu 22.04 or newer, Linux Mint (x86_64) | `sonante_0.8.6-1_amd64.deb` | `sudo apt install ./sonante_0.8.6-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.8.6-1_arm64.deb` | `sudo apt install ./sonante_0.8.6-1_arm64.deb` |
| Fedora 44 (x86_64) | `sonante-0.8.6-1.x86_64.rpm` | `sudo dnf install ./sonante-0.8.6-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.8.6-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.8.6-1-x86_64.pkg.tar.zst` |

Or use the guided installer, which checks compatibility and checksums first:

```
curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh
```

`bash install.sh --dry-run` checks compatibility and package integrity without requesting administrator privileges or changing the system.

To verify the download, run `sha256sum -c SHA256SUMS.txt` in the folder with the files. This detects a file mismatch; it is not an independent cryptographic signature.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.8.6-1_amd64.deb` | 97 080 368 | `bb2849b8ba2f04b8bc1395f550aa5daa7508e7783a09583ead681551836baf17` |
| `sonante_0.8.6-1_arm64.deb` | 44 255 400 | `17bde5b4d5dcc74b8b7f430c00619cd11d86b32d0e51e23e982617fe36cd4086` |
| `sonante-0.8.6-1.x86_64.rpm` | 88 570 657 | `b5fd68f7b0e9cfef32068ac9467c411936d629f10d75e78125d7de6970b5c127` |
| `sonante-0.8.6-1-x86_64.pkg.tar.zst` | 109 712 296 | `de4f571f007afb8fd287dc380afb5d12ce6cd7ed7beb5775617a8ff7636084e4` |

## What was validated, and how

- **Homologated on hardware (maintainer):** an Orange Pi ARM64 was tested with the final ARM64 package installed: Shared, Direct and Remote, with the `Depends` including `libpipewire-0.3-0t64` confirmed. Candidate builds 09 were tested on the maintainer's test PC and main PC (x86_64); the x86_64 final packages were not installed on those PCs.
- **Installed and tested only in automated CI:** the x86_64 `.deb`, the `.rpm` and the Arch package, each installed in an independent image (Ubuntu 22.04, Fedora 44, Arch), plus the ARM64 `.deb` in a Debian 13 arm64 image. Automated tests (Rust, frontend, packaging) passed on the source commit. These checks are not physical homologation.
- **Not homologated:** upgrading from 0.8.5 with the installer script (it can only be tried after publication), and Fedora 43 as a target of its own (the RPM is built and checked for Fedora 44).

## Known limitations

- Windows and macOS builds are not part of this release.
- AutoEQ is not included in this version. Backup and restore (SNB) is not exposed in the interface.
- Signal Path shows engine-reported route and format observations. It is not a bit-perfect certification, and Sonante makes no bit-perfect claim; output fidelity depends on the route, runtime, hardware and configuration.
- An album favorite is not carried along when an album is moved on disk.
- Network sources are not automatically remounted; cleanup stays conservatively blocked when storage identity cannot be proven.
- Prolonged overnight pause and long-duration stability have not been physically homologated.
- Supported package profiles are Ubuntu/Debian DEB amd64, Debian 13 DEB ARM64, Fedora 44 RPM x86_64 and Arch/Manjaro/CachyOS x86_64. This list does not claim that every derivative or device was tested.
