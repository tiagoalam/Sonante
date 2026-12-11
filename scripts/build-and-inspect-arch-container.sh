#!/usr/bin/env bash
# Runs inside the disposable Arch container with /build as its working directory.
set -euo pipefail

command -v curl >/dev/null 2>&1 || {
  echo 'The base-devel image must provide curl for the pinned snapshot bootstrap.' >&2
  exit 1
}

bash /source/scripts/prepare-arch-abi-build.sh
git config --global --add safe.directory /source
useradd -m builder
chown -R builder:builder /build
runuser -u builder -- makepkg --noconfirm --cleanbuild

shopt -s nullglob
packages=(./*.pkg.tar.zst)
if ((${#packages[@]} != 1)); then
  printf 'Expected exactly one Arch package in /build; found %s.\n' "${#packages[@]}" >&2
  exit 1
fi
package="${packages[0]}"
python3 /source/scripts/verify-arch-candidate-manifest.py src/sonante
pacman -Qip "$package"
pacman -Qlp "$package"
bsdtar -xOf "$package" .PKGINFO | tee package-info.txt

version="$(sed -n 's/^pkgver=//p' /source/sonante-arch/PKGBUILD)"
revision="$(sed -n 's/^pkgrel=//p' /source/sonante-arch/PKGBUILD)"
grep -Fx "pkgver = $version-$revision" package-info.txt
for dep in alsa-utils xdg-utils webkit2gtk-4.1 'libcrypto.so=3-64' 'libssl.so=3-64'; do
  grep -Fx "depend = $dep" package-info.txt
done
if grep -E '^depend = openssl(=|>=|$)|^depend = lib(crypto|ssl)\.so=[4-9]-64$' package-info.txt; then
  exit 1
fi

bsdtar -tf "$package" | grep -Fx usr/bin/sonante
desktop-file-validate src/sonante.desktop
bash /source/scripts/inspect-elf.sh src/sonante/src-tauri/target/release/sonante 2.43 openssl3 \
  | tee native-abi-arch.txt
git -C /source rev-parse HEAD > source-commit.txt
sha256sum -- *.pkg.tar.zst source-commit.txt > SHA256SUMS-arch.txt
sha256sum -c SHA256SUMS-arch.txt

: "${SONANTE_HOST_UID:?host UID is required for the isolated upload handoff}"
: "${SONANTE_HOST_GID:?host GID is required for the isolated upload handoff}"
bash /source/scripts/export-arch-ci-outputs.sh \
  /build /output "$SONANTE_HOST_UID" "$SONANTE_HOST_GID"
