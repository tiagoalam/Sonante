#!/bin/sh
# The private libcurl of the distributed engines. Run in the build system of each architecture:
#   x86_64: Ubuntu 22.04 with gcc-11, libssl-dev libssh2-1-dev zlib1g-dev libbrotli-dev libnghttp2-dev libpsl-dev
#     EQ copy (lib/homologation-eq):  build-engine-curl.sh SOURCE.tar.xz OUT
#     Direct copy (lib), adding libidn2-dev libzstd-dev:
#                                     build-engine-curl.sh SOURCE.tar.xz OUT -DCURL_CA_PATH=none
#   aarch64: Debian 13 with gcc, the same packages plus libzstd-dev, without libidn2-dev:
#                                     CC=/usr/bin/gcc build-engine-curl.sh SOURCE.tar.xz OUT
# Each -dev package present or absent decides a dependency of the library: compare the
# result with the one it replaces (readelf -d, -V) before pinning it.
set -eu
source=$(realpath "$1"); out=$(realpath -m "$2"); shift 2
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
tar -xJf "$source" -C "$work"
tree=$(echo "$work"/curl-*)
flags="-ffile-prefix-map=$work=/usr/src/sonante-runtimes -fdebug-prefix-map=$work=/usr/src/sonante-runtimes -fmacro-prefix-map=$work=/usr/src/sonante-runtimes"
CC=${CC:-/usr/bin/gcc-11} CFLAGS="$flags" cmake -S "$tree" -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_INSTALL_PREFIX=/usr/lib/sonante/runtimes/v1 -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=ON -DBUILD_STATIC_LIBS=ON \
  -DBUILD_CURL_EXE=ON -DBUILD_TESTING=OFF -DCURL_USE_OPENSSL=ON -DCURL_USE_LIBSSH2=ON -DUSE_NGHTTP2=ON '-DCMAKE_INSTALL_RPATH=$ORIGIN' "$@"
cmake --build "$work/build" -j"$(nproc)"
DESTDIR="$work/out" cmake --install "$work/build"
mkdir -p "$out"
cp -L "$work/out/usr/lib/sonante/runtimes/v1/lib/libcurl.so.4" "$out/libcurl.so.4"
sha256sum "$out/libcurl.so.4"
