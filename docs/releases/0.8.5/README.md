# Sonante 0.8.5

Sonante 0.8.5 consolidates the public 0.8.3 release line with improvements developed in the internal 0.8.4 cycle.

## What's new

- More reliable playback and queue handling, with recovery from ambiguous MPD confirmations using read-only queue observations.
- Better performance with long playlists and clearer handling of unavailable tracks.
- Improved VU and spectrum instruments, Appliance presentation, Explore and Recent, Remote, and Local library consistency.
- Persistent playback events support recent listening and available recommendations.
- The first-run wizard lets you choose Desktop or Appliance.
- General compatibility, stability and integration corrections.

## Linux packages

| Target | Package |
|---|---|
| Ubuntu 22.04+ / Linux Mint · x86_64 | `sonante_0.8.5-1_amd64.deb` |
| Debian 13 · ARM64 | `sonante_0.8.5-1_arm64.deb` |
| Fedora 43 or 44 · x86_64 | `sonante-0.8.5-1.x86_64.rpm` |
| Arch / Manjaro / CachyOS · x86_64 | `sonante-0.8.5-1-x86_64.pkg.tar.zst` |

The [universal installer](../../../install.sh) selects the package for the supported distribution and architecture. Run it as your normal user:

```bash
curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh
```

To inspect it first, download the script separately and review `install.sh` before running it. `bash install.sh --dry-run` checks compatibility and package integrity without system changes. Verify manual package downloads using `sha256sum -c SHA256SUMS.txt`.

Automated package and installation checks passed in independent target images. The maintainer also confirmed installation of the published RPM on Fedora 43. [Fedora 43 reached end of maintenance on December 2, 2026](https://discussion.fedoraproject.org/t/fedora-linux-43-has-reached-end-of-life/210034); this compatibility does not imply ongoing Fedora security updates. These checks are not physical ARM64 audio qualification and do not establish bit-perfect output. The Android Remote remains version 0.1.0 and follows its existing distribution path.
