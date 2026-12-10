#!/usr/bin/env bash
# Export only validated Arch upload inputs to a runner-owned handoff directory.
set -euo pipefail
umask 077

if (($# != 4)); then
  echo 'Usage: export-arch-ci-outputs.sh BUILD_DIR OUTPUT_DIR HOST_UID HOST_GID' >&2
  exit 2
fi

build_dir="$1"
output_dir="$2"
host_uid="$3"
host_gid="$4"
if [[ ! "$host_uid" =~ ^[0-9]+$ || ! "$host_gid" =~ ^[0-9]+$ ]]; then
  echo 'Host UID and GID must be numeric.' >&2
  exit 2
fi
if [[ ! -d "$build_dir" || -L "$build_dir" ]]; then
  echo 'Arch build directory is missing or unsafe.' >&2
  exit 1
fi
if [[ ! -d "$output_dir" || -L "$output_dir" ]]; then
  echo 'Arch upload directory must be a pre-created, isolated directory.' >&2
  exit 1
fi
if [[ -n "$(find "$output_dir" -mindepth 1 -maxdepth 1 -print -quit)" ]]; then
  echo 'Arch upload directory is not empty; refusing to mix outputs.' >&2
  exit 1
fi

shopt -s nullglob
packages=("$build_dir"/*.pkg.tar.zst)
if ((${#packages[@]} != 1)); then
  printf 'Expected exactly one Arch package in build output; found %s.\n' "${#packages[@]}" >&2
  exit 1
fi

files=(
  "${packages[0]}"
  "$build_dir/SHA256SUMS-arch.txt"
  "$build_dir/package-info.txt"
  "$build_dir/native-abi-arch.txt"
  "$build_dir/source-commit.txt"
)
for file in "${files[@]}"; do
  if [[ ! -f "$file" || -L "$file" ]]; then
    printf 'Required Arch upload input is missing or unsafe: %s\n' "$(basename "$file")" >&2
    exit 1
  fi
done

for file in "${files[@]}"; do
  install -m 600 -- "$file" "$output_dir/$(basename "$file")"
done
chown "$host_uid:$host_gid" "$output_dir" "$output_dir"/*
chmod 700 "$output_dir"
chmod 600 "$output_dir"/*
(cd "$output_dir" && sha256sum -c SHA256SUMS-arch.txt)
