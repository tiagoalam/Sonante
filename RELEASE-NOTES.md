# Sonante 0.8.5

Sonante 0.8.5 brings together the public 0.8.3 release line and improvements developed during the internal 0.8.4 cycle.

## Playback and collection

- More reliable playback and queue handling, including recovery from ambiguous MPD confirmations through read-only queue observations.
- Better performance with long playlists and clearer handling of unavailable tracks. Multi-track actions continue with available entries; selecting a single unavailable track reports the issue.
- More consistent Local library browsing and availability-aware collection actions.
- Improved Explore and Recent experiences, supported by persistent playback events.

## Interfaces and instruments

- Improved VU and spectrum instruments and presentation.
- More independent Appliance presentation and navigation.
- Choose Desktop or Appliance in the first-run wizard.
- Remote improvements for browsing, playlists, queue and playback controls. Sonante Remote for Android remains version 0.1.0 and is distributed separately.

## Linux packages

| Target | Package |
|---|---|
| Ubuntu 22.04+ / Linux Mint · x86_64 | `sonante_0.8.5-1_amd64.deb` |
| Debian 13 · ARM64 | `sonante_0.8.5-1_arm64.deb` |
| Fedora 44 · x86_64 | `sonante-0.8.5-1.x86_64.rpm` |
| Arch / Manjaro / CachyOS · x86_64 | `sonante-0.8.5-1-x86_64.pkg.tar.zst` |

Verify downloads with `sha256sum -c SHA256SUMS.txt`. Close Sonante before upgrading. See the [Linux guide](../../LINUX_GUIDE.md) for installation details and the [public build and package provenance](BUILD-PROVENANCE.md).

Automated package installation checks passed in independent target images. These checks do not represent physical ARM64 audio qualification or a bit-perfect certification. Output behavior depends on the selected route, runtime, hardware and configuration.
