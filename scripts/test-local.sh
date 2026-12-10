#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

usage() {
  cat <<'USAGE'
Usage: scripts/test-local.sh [--keep-fixtures] [--allow-cargo-network] <frontend|rust|remote|android|complete> [-- <cargo test args...>]

Modes:
  frontend  npm run build && npm run test:frontend
  rust      Isolated cargo test with the CI fixture variables and OpenSSL 3
  remote    npm run test:remote
  android   Installed Gradle, offline: :app:testDebugUnitTest
  complete  frontend, Rust tests and Android unit tests

Rust fixture roots are removed after success unless --keep-fixtures is used.
On any failure, the private fixture root is retained for diagnosis.
Cargo is offline by default; --allow-cargo-network opts in to fetching locked deps.
USAGE
}

die() { printf 'test-local: %s\n' "$*" >&2; exit 2; }

keep_fixtures=0
allow_cargo_network=0
while [[ ${1-} == --keep-fixtures || ${1-} == --allow-cargo-network ]]; do
  case $1 in
    --keep-fixtures) keep_fixtures=1 ;;
    --allow-cargo-network) allow_cargo_network=1 ;;
  esac
  shift
done
[[ $# -gt 0 ]] || { usage >&2; exit 2; }
mode=$1
shift

if [[ ${1-} == -- ]]; then shift; fi
if [[ $mode != rust && $mode != complete && $# -gt 0 ]]; then
  usage >&2
  exit 2
fi
if (( keep_fixtures )) && [[ $mode != rust && $mode != complete ]]; then
  die '--keep-fixtures is valid only for rust or complete mode'
fi
if (( allow_cargo_network )) && [[ $mode != rust && $mode != complete ]]; then
  die '--allow-cargo-network is valid only for rust or complete mode'
fi
case $mode in
  frontend|rust|remote|android|complete) ;;
  *) usage >&2; exit 2 ;;
esac

fixture_root=''
fixture_inode=''
fixture_marker=''
fixture_marker_value=''

preserve_notice() {
  if [[ -n $fixture_root && -d $fixture_root && ! -L $fixture_root ]]; then
    printf 'Rust fixture evidence preserved at: %s\n' "$fixture_root" >&2
  else
    local candidate
    for candidate in /tmp/sonante-rust-fixtures."$$".????????; do
      if [[ -d $candidate && ! -L $candidate ]]; then
        printf 'Rust fixture evidence preserved at: %s\n' "$candidate" >&2
      fi
    done
  fi
}
trap 'rc=$?; if ((rc != 0)); then preserve_notice; fi' EXIT

prepare_rust_fixtures() {
  local name path canonical mode owner
  for name in FF04_I1A_OWN_FIXTURES FF04_OFFER_OWN_FIXTURES FF06_I1A_OWN_FIXTURES; do
    if [[ -v $name ]]; then
      die "refusing pre-set $name; this runner creates its own fixture roots"
    fi
  done

  fixture_root=$(mktemp -d "/tmp/sonante-rust-fixtures.$$.XXXXXXXX") || die 'cannot create a private directory under /tmp'
  case $fixture_root in
    "/tmp/sonante-rust-fixtures.$$".????????) ;;
    *) die 'mktemp returned a path outside the expected private root' ;;
  esac
  canonical=$(realpath -e -- "$fixture_root") || die 'cannot resolve the fixture root'
  mode=$(stat -c '%a' -- "$fixture_root") || die 'cannot inspect the fixture root'
  owner=$(stat -c '%u' -- "$fixture_root") || die 'cannot inspect fixture ownership'
  [[ $canonical == "$fixture_root" && $mode == 700 && $owner == "$(id -u)" && ! -L $fixture_root ]] \
    || die 'fixture root failed path, owner, or permissions checks'
  fixture_inode=$(stat -c '%d:%i' -- "$fixture_root") || die 'cannot identify the fixture root'
  fixture_marker="$fixture_root/.sonante-local-test-owner"
  fixture_marker_value="$$:$fixture_inode:$fixture_root"
  printf '%s\n' "$fixture_marker_value" > "$fixture_marker"

  for name in recovery offers availability; do
    path="$fixture_root/$name"
    mkdir -m 700 -- "$path" || die "cannot create private fixture directory $name"
    canonical=$(realpath -e -- "$path") || die "cannot resolve fixture directory $name"
    mode=$(stat -c '%a' -- "$path") || die "cannot inspect fixture directory $name"
    owner=$(stat -c '%u' -- "$path") || die "cannot inspect fixture ownership $name"
    [[ $canonical == "$path" && $mode == 700 && $owner == "$(id -u)" && ! -L $path ]] \
      || die "fixture directory $name failed path, owner, or permissions checks"
  done

  export FF04_I1A_OWN_FIXTURES="$fixture_root/recovery"
  export FF04_OFFER_OWN_FIXTURES="$fixture_root/offers"
  export FF06_I1A_OWN_FIXTURES="$fixture_root/availability"
  printf 'Private Rust fixture root: %s\n' "$fixture_root"
}

remove_own_fixture_root() {
  local canonical mode owner inode marker
  [[ -n $fixture_root && -d $fixture_root && ! -L $fixture_root ]] || die 'refusing cleanup: fixture root is absent or is a symlink'
  canonical=$(realpath -e -- "$fixture_root") || die 'refusing cleanup: cannot resolve fixture root'
  mode=$(stat -c '%a' -- "$fixture_root") || die 'refusing cleanup: cannot inspect permissions'
  owner=$(stat -c '%u' -- "$fixture_root") || die 'refusing cleanup: cannot inspect owner'
  inode=$(stat -c '%d:%i' -- "$fixture_root") || die 'refusing cleanup: cannot inspect identity'
  [[ -f $fixture_marker && ! -L $fixture_marker ]] || die 'refusing cleanup: ownership marker is missing or is a symlink'
  marker=$(cat -- "$fixture_marker") || die 'refusing cleanup: ownership marker is missing'
  [[ $canonical == "$fixture_root" && $mode == 700 && $owner == "$(id -u)" \
    && $inode == "$fixture_inode" && $marker == "$fixture_marker_value" ]] \
    || die 'refusing cleanup: fixture root identity changed'
  rm -rf -- "$fixture_root"
  printf 'Removed this run’s private Rust fixture root: %s\n' "$fixture_root"
  fixture_root=''
}

run_frontend() {
  npm run build
  npm run test:frontend
}

run_rust() {
  local openssl_lib_dir='' openssl_include_dir='' openssl_version=''
  if command -v pkg-config >/dev/null 2>&1; then
    openssl_version=$(pkg-config --modversion openssl 2>/dev/null || true)
  fi
  if [[ $openssl_version == 3.* ]]; then
    openssl_lib_dir=$(pkg-config --variable=libdir openssl 2>/dev/null || true)
    openssl_include_dir=$(pkg-config --variable=includedir openssl 2>/dev/null || true)
  fi
  if [[ ! -d $openssl_lib_dir || ! -f $openssl_lib_dir/libssl.so || ! -f $openssl_lib_dir/libcrypto.so \
    || ! -d $openssl_include_dir || ! -f $openssl_include_dir/openssl/opensslv.h ]]; then
    if [[ -d /usr/lib/openssl-3 && -d /usr/include/openssl-3 \
      && -f /usr/lib/openssl-3/libssl.so && -f /usr/lib/openssl-3/libcrypto.so \
      && -f /usr/include/openssl-3/openssl/opensslv.h ]]; then
      openssl_lib_dir=/usr/lib/openssl-3
      openssl_include_dir=/usr/include/openssl-3
    else
      die 'OpenSSL 3 development files not found via pkg-config or the CachyOS paths'
    fi
  fi
  prepare_rust_fixtures
  if (( allow_cargo_network )); then
    if CARGO_NET_OFFLINE=false OPENSSL_LIB_DIR="$openssl_lib_dir" OPENSSL_INCLUDE_DIR="$openssl_include_dir" \
      cargo test --manifest-path src-tauri/Cargo.toml --locked "$@"; then
      return 0
    else
      return $?
    fi
  fi
  if CARGO_NET_OFFLINE=true OPENSSL_LIB_DIR="$openssl_lib_dir" OPENSSL_INCLUDE_DIR="$openssl_include_dir" \
    cargo test --manifest-path src-tauri/Cargo.toml --locked --offline "$@"; then
    return 0
  else
    return $?
  fi
}

run_remote() { npm run test:remote; }

run_android() {
  command -v gradle >/dev/null 2>&1 || die 'installed gradle command not found; wrapper downloads are intentionally avoided'
  gradle --offline -p android-remote :app:testDebugUnitTest
}

case $mode in
  frontend) run_frontend ;;
  rust) run_rust "$@" ;;
  remote) run_remote ;;
  android) run_android ;;
  complete)
    run_frontend
    run_rust "$@"
    run_android
    ;;
esac

if [[ -n $fixture_root ]]; then
  if (( keep_fixtures )); then
    printf 'Private Rust fixture evidence retained at: %s\n' "$fixture_root"
  else
    remove_own_fixture_root
  fi
fi
