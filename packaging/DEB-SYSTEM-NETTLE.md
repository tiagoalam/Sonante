# Ubuntu and Arch runtime compatibility overlays

The publicly pinned 0.5.5 package remains the assembly baseline. The Ubuntu
target descriptor removes the private `libnettle.so.8` copies, as before, and
both Ubuntu and Arch target descriptors add four regular ELF resources to each
private MPD runtime: `libshout.so.3`, `libssh2.so.1`, `libsndio.so.7`, and the
transitive `libtheora.so.0`. Their archive package identity, source package,
version, URL, byte count, archive SHA256, extracted ELF SHA256/SONAME, and
copyright-file SHA256 are pinned in `packaging/complete-packages.json` and the
runtime descriptors. The historical qualified profile is unchanged.

The new files are copied from exact Ubuntu 22.04 binary package members. The
assembler rejects links and special members, validates the package metadata,
ELF class, architecture, SONAME, GLIBC ceiling and OpenSSL symbol versions,
then installs the matching copyright files. No ABI symlinks are created. The
Arch descriptor retains private Nettle; the Fedora descriptor and payload are
unchanged.

`libshout.so.3` and `libssh2.so.1` use `libssl.so.3`/`libcrypto.so.3`, preserving
the existing OpenSSL 3 contract. Neither those files nor the application may
require OpenSSL 4. Arch package metadata keeps the `libcrypto.so=3-64` and
`libssl.so=3-64` SONAME requirements, and explicitly supplies the system
libraries needed by the compatibility files. Ubuntu declares the matching
system package dependencies, including `libbsd0` for sndio.

The MPD binaries retain their existing feature set and hashes; sndio is still
listed by `mpd --version`, while Sonante's managed outputs use ALSA and FIFO.
The private package provides the actual ABI 7 library instead of aliasing
Arch's incompatible ABI 9. This avoids rebuilding MPD and does not alter its
ALSA/FIFO output support. Fedora already has its own qualified private
`libsndio.so.7` resource and is not changed here.

The stage tools accept the new Arch target descriptor in addition to the
unchanged historical profiles. To prepare an Arch runtime stage, select the
target descriptor explicitly:

```sh
python3 scripts/stage-private-runtimes.py \
  --manifest packaging/arch-private-runtimes.json \
  --build-inputs <validated-arch-build-inputs.json> \
  --source-sidecar <matching-source-sidecar> \
  --output <new-stage-directory>
```

The stage verifier accepts only exact tracked descriptors and validates all
runtime hashes. The final package assembler additionally checks that only the
reviewed Ubuntu Nettle removal and four-library Ubuntu/Arch compatibility
overlay differ from the pinned baseline. No system library is installed on or
removed from the build host.
