# Sonante 0.8.3

- **Remote:** Find Sonante players by name, customize Home shortcuts, and change the Appliance display independently of browsing.
- **Equalizer:** Select presets, edit parametric filters, apply changes during playback, and compare reference and equalized sound from Remote.
- **DSD:** The Equalizer now converts native DSD input to PCM automatically. Direct and Shared retain their own route policies.
- **Appliance:** Read synchronized or plain lyrics in a dedicated layout, with larger text on landscape screens.
- **Startup:** The player waits longer for MPD to become available and reconciles the saved queue without starting playback automatically.
- **Settings:** Desktop and Appliance remain available. The Simple and Full settings have been retired, and network services retain individual controls.

## Linux downloads

| Target | Installer |
|---|---|
| deb-amd64 | `sonante_0.8.3-1_amd64.deb` |
| deb-arm64 | `sonante_0.8.3-1_arm64.deb` |
| arch-x86_64 | `sonante-0.8.3-1-x86_64.pkg.tar.zst` |
| rpm-x86_64 | `sonante-0.8.3-1.x86_64.rpm` |

Close Sonante before upgrading. Use `sudo apt install ./<package>.deb` on Debian
or Ubuntu, `sudo pacman -U ./<package>.pkg.tar.zst` on Arch, or
`sudo dnf install ./<package>.rpm` on Fedora. The Equalizer requires PipeWire
and an available stereo output. Check your download against `SHA256SUMS.txt`.
See `BUILD-PROVENANCE.md` for build and installation evidence.
