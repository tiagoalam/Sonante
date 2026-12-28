#!/usr/bin/env bash
set -Eeuo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
source "$ROOT/install.sh"
tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
tests=0
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
ok() { tests=$((tests+1)); printf 'ok flow-%02d - %s\n' "$tests" "$*"; }

printf 'synthetic package bytes\n' > "$tmp/package"
hash="$(sha256sum "$tmp/package" | awk '{print $1}')"
python3 - "$tmp/api.json" "$tmp/package" <<'PY'
import json,os,sys
tag='v99.4.2'; name='sonante_99.4.2-7_amd64.deb'
assets=[
 {'name':name,'state':'uploaded','size':os.path.getsize(sys.argv[2]),'browser_download_url':f'https://github.com/tiagoalam/Sonante/releases/download/{tag}/{name}'},
 {'name':'SHA256SUMS.txt','state':'uploaded','size':512,'browser_download_url':f'https://github.com/tiagoalam/Sonante/releases/download/{tag}/SHA256SUMS.txt'}]
json.dump({'tag_name':tag,'draft':False,'prerelease':False,'assets':assets},open(sys.argv[1],'w'))
PY
printf '%s  sonante_99.4.2-7_amd64.deb\n' "$hash" > "$tmp/sums"

fixture_run() (
  read_os_release() { OS_ID=ubuntu; OS_VERSION=22.04; OS_PRETTY='Ubuntu fixture'; OS_UBUNTU_CODENAME=''; }
  system_arch() { printf x86_64; }
  installed_version() { printf '%s' "${MOCK_INSTALLED:-}"; }
  command() {
    if [[ "${1:-}" == -v ]]; then
      case "${2:-}" in apt-get|dpkg-query|dpkg|curl|python3|sha256sum|stat|uname|mktemp|pgrep|bash|sudo) return 0 ;; esac
    fi
    builtin command "$@"
  }
  dpkg() {
    local order
    order="$(MANAGER= compare_versions "$2" "$4")" || return
    case "$3:$order" in eq:0|gt:1|lt:-1) return 0 ;; *) return 1 ;; esac
  }
  pgrep() { return "${MOCK_RUNNING:-1}"; }
  fetch_file() {
    if [[ "${MOCK_API_FAIL:-0}" == 1 && "$1" == https://api.github.com/* ]]; then return 1; fi
    case "$1" in
      https://api.github.com/repos/tiagoalam/Sonante/releases/latest) cp "$tmp/api.json" "$2" ;;
      */SHA256SUMS.txt) cp "$tmp/sums" "$2" ;;
      */sonante_99.4.2-7_amd64.deb) cp "$tmp/package" "$2" ;;
      *) return 1 ;;
    esac
    [[ "$(stat -c %s "$2")" -le "$3" ]]
  }
  read_confirmation() { IFS= read -r answer; }
  sudo() { printf '%s\n' "$*" >> "$tmp/sudo-called"; return "${MOCK_SUDO_STATUS:-97}"; }
  LC_MESSAGES=en TMPDIR="$MOCK_TMPDIR" main "$@"
)
new_tmp() { local d="$tmp/$1"; mkdir -p "$d"; printf '%s' "$d"; }

state="$(new_tmp dry)"
MOCK_TMPDIR="$state" fixture_run --dry-run >/dev/null
[[ ! -e "$tmp/sudo-called" && -z "$(find "$state" -mindepth 1 -maxdepth 1 -name 'sonante-install.*' -print -quit)" ]] || fail 'dry-run side effects'
ok 'dry-run performs no sudo or persistent filesystem changes'

state="$(new_tmp current)"
MOCK_TMPDIR="$state" MOCK_INSTALLED=99.4.2-7 fixture_run --dry-run >/dev/null
[[ ! -e "$tmp/sudo-called" ]] || fail 'current version was reinstalled'
ok 'same version is not reinstalled'

state="$(new_tmp downgrade)"
if MOCK_TMPDIR="$state" MOCK_INSTALLED=100.0.0-1 fixture_run --dry-run >/dev/null 2>&1; then fail 'downgrade accepted'; fi
[[ ! -e "$tmp/sudo-called" ]] || fail 'downgrade attempted installation'
ok 'newer installed version is not downgraded'

state="$(new_tmp api-failure)"
MOCK_TMPDIR="$state"; MOCK_INSTALLED=''; MOCK_API_FAIL=1; export MOCK_TMPDIR MOCK_INSTALLED MOCK_API_FAIL
if fixture_run --dry-run >/dev/null 2>&1; then fail 'API outage accepted'; fi
unset MOCK_API_FAIL
ok 'API failure stops safely'

cp "$tmp/sums" "$tmp/sums.valid"
printf '%064d  sonante_99.4.2-7_amd64.deb\n' 0 > "$tmp/sums"
state="$(new_tmp hash-mismatch)"
if MOCK_TMPDIR="$state" MOCK_INSTALLED='' fixture_run --dry-run >/dev/null 2>&1; then fail 'checksum mismatch accepted'; fi
[[ ! -e "$tmp/sudo-called" ]] || fail 'hash mismatch attempted installation'
mv "$tmp/sums.valid" "$tmp/sums"
ok 'checksum mismatch blocks installation'

state="$(new_tmp cancel)"
printf 'n\n' | MOCK_TMPDIR="$state" MOCK_INSTALLED='' fixture_run >/dev/null
[[ ! -e "$tmp/sudo-called" ]] || fail 'cancel invoked manager'
ok 'user cancellation leaves system untouched'

state="$(new_tmp running)"
if MOCK_TMPDIR="$state" MOCK_INSTALLED='' MOCK_RUNNING=0 fixture_run >/dev/null 2>&1; then fail 'running app was not blocked'; fi
[[ ! -e "$tmp/sudo-called" ]] || fail 'running process reached installer'
ok 'running Sonante must be closed by the user'

state="$(new_tmp manager-failure)"
MOCK_TMPDIR="$state"; MOCK_INSTALLED=''; MOCK_SUDO_STATUS=42; export MOCK_TMPDIR MOCK_INSTALLED MOCK_SUDO_STATUS
if printf 'y\n' | fixture_run >/dev/null 2>&1; then fail 'manager failure hidden'; fi
grep -q 'apt-get install' "$tmp/sudo-called" || fail 'native APT command not used'
ok 'confirmed installation uses native APT and propagates its failure'

# Run the staging helper as the test user with altered, same-size bytes.
# Treat any attempt to open the terminal as a failure to reject the bytes.
(
  MANAGER=apt
  sudo() {
    [[ "$1" == -- ]] || return 99
    shift
    local script="$4"
    script="${script/exec <\/dev\/tty/exit 97}"
    "$1" "$2" "$3" "$script" "${@:5}"
  }
  payload="$tmp/altered"
  sed 's/synthetic/Synthetic/' "$tmp/package" > "$payload"
  result=0
  install_verified_package "$payload" "$hash" sonante_99.4.2-7_amd64.deb "$(stat -c %s "$payload")" || result=$?
  [[ "$result" == 1 ]] || fail 'privileged staging did not reject changed bytes at the checksum check'
)
ok 'staging rechecks the bytes passed to the package manager'

# Run the staging helper with a recording dnf and a movable certificate path.
fedora_install() (
  MANAGER=dnf
  sudo() {
    shift
    local script="$4"
    script="${script/exec <\/dev\/tty/PATH=$tmp/bin:\$PATH}"
    script="${script//\/etc\/ssl\/certs\/ca-certificates.crt/$tmp/bundle.crt}"
    "$1" "$2" "$3" "$script" "${@:5}"
  }
  export DNF_LOG="$tmp/dnf.log" DNF_BUNDLE="$tmp/bundle.crt"
  : > "$DNF_LOG"
  install_verified_package "$tmp/package" "$hash" sonante-99.4.2-7.x86_64.rpm "$(stat -c %s "$tmp/package")" >/dev/null 2>"$tmp/dnf.err"
)
mkdir -p "$tmp/bin"
cat > "$tmp/bin/dnf" <<'STUB'
#!/bin/bash
printf '%s\n' "$*" >> "$DNF_LOG"
[[ "$1" != upgrade ]] || { [[ "${DNF_UPGRADE_FAILS:-0}" == 0 ]] || exit 1; : > "$DNF_BUNDLE"; }
STUB
chmod +x "$tmp/bin/dnf"

fedora_install || fail 'Fedora installation without the bundle failed'
[[ "$(sed -n 1p "$tmp/dnf.log")" == 'upgrade --refresh ca-certificates' && "$(sed -n 2p "$tmp/dnf.log")" == install\ *sonante-99.4.2-7.x86_64.rpm ]] || fail 'missing bundle was not restored before installation'
[[ ! -s "$tmp/dnf.err" ]] || fail 'unexpected certificate warning'
ok 'Fedora without the certificate bundle updates ca-certificates first'

fedora_install || fail 'Fedora installation with the bundle failed'
[[ "$(wc -l < "$tmp/dnf.log")" == 1 ]] && ! grep -q upgrade "$tmp/dnf.log" || fail 'present bundle triggered an update'
ok 'Fedora with the certificate bundle only installs the package'

rm "$tmp/bundle.crt"
DNF_UPGRADE_FAILS=1 fedora_install || fail 'refused certificate update blocked the installation'
grep -q '^install ' "$tmp/dnf.log" && grep -q 'still missing' "$tmp/dnf.err" || fail 'refused certificate update was not reported'
ok 'a refused certificate update warns and still installs'

printf 'All %d installation-flow tests passed.\n' "$tests"
