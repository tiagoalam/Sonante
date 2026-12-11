#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 2 ]]; then
  echo 'Usage: download-arch-archive.sh HTTPS_URL DESTINATION' >&2
  exit 2
fi

url="$1"
destination="$2"
case "$url" in
  https://archive.archlinux.org/*) ;;
  *) echo 'Refusing URL outside the HTTPS Arch Linux Archive host.' >&2; exit 2 ;;
esac

if [[ -e "$destination" || -L "$destination" ]]; then
  echo 'Refusing to overwrite an existing Arch Archive download.' >&2
  exit 2
fi
parent="$(dirname -- "$destination")"
if [[ ! -d "$parent" ]]; then
  echo 'Download destination directory does not exist.' >&2
  exit 2
fi

partial="$(mktemp "$parent/.sonante-arch-download.XXXXXXXX")"
cleanup() { rm -f -- "$partial"; }
trap cleanup EXIT

if ! curl --fail --show-error --location --proto '=https' --proto-redir '=https' \
  --retry 4 --retry-connrefused --retry-delay 5 --retry-max-time 600 \
  --connect-timeout 45 --max-time 300 \
  --output "$partial" "$url"; then
  echo 'Arch Linux Archive download failed after bounded retries.' >&2
  exit 1
fi
if [[ ! -s "$partial" ]]; then
  echo 'Arch Linux Archive returned an empty download.' >&2
  exit 1
fi
mv -- "$partial" "$destination"
trap - EXIT
