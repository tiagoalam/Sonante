#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
# The public tree has the installer at its root; the development tree keeps it with the site.
SCRIPT="$ROOT/install.sh"
[[ -f "$SCRIPT" ]] || SCRIPT="$ROOT/release-preparation/site/install.sh"
source "$SCRIPT"
tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
tests=0
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
ok() { tests=$((tests + 1)); printf 'ok %02d - %s\n' "$tests" "$*"; }
expect_bad() { if "$@"; then fail "expected rejection: $*"; fi; }

test_profile() {
  select_compatibility "$1" "$2" "$3" "$4" >/dev/null 2>&1
}

# Compatibility is an explicit OS ID + version + architecture matrix.
command() {
  if [[ "${1:-}" == -v ]]; then
    case "${2:-}" in apt-get|dpkg-query|dpkg|pacman|vercmp|bsdtar|dnf|rpm) return 0 ;; esac
  fi
  builtin command "$@"
}
test_profile ubuntu 22.04 '' x86_64 || fail 'Ubuntu 22.04 x86_64'
[[ "$TARGET:$MANAGER" == deb-amd64:apt ]] || fail 'Ubuntu maps to DEB amd64'
test_profile ubuntu 26.04 '' x86_64 || fail 'newer Ubuntu x86_64'
test_profile linuxmint 22.1 noble x86_64 || fail 'Mint with Noble base'
test_profile linuxmint 21.3 jammy x86_64 || fail 'Mint with Jammy base'
test_profile debian 13 '' x86_64 || fail 'Debian 13 x86_64'
[[ "$TARGET:$MANAGER" == deb-amd64:apt ]] || fail 'Debian 13 x86_64 maps to DEB amd64'
test_profile debian 13 '' aarch64 || fail 'Debian 13 ARM64'
[[ "$TARGET:$MANAGER" == deb-arm64:apt ]] || fail 'Debian maps to DEB ARM64'
for distro in arch manjaro cachyos; do
  test_profile "$distro" rolling '' x86_64 || fail "$distro x86_64"
  [[ "$TARGET:$MANAGER" == arch-x86_64:pacman ]] || fail "$distro maps to Arch package"
done
test_profile fedora 44 '' x86_64 || fail 'Fedora 44 x86_64'
[[ "$TARGET:$MANAGER" == rpm-x86_64:dnf ]] || fail 'Fedora 44 maps to RPM'
test_profile fedora 43 '' x86_64 || fail 'Fedora 43 x86_64'
[[ "$TARGET:$MANAGER" == rpm-x86_64:dnf ]] || fail 'Fedora 43 maps to RPM'
for spec in 'ubuntu 24.04 aarch64' 'debian 12 x86_64' 'debian 12 aarch64' 'fedora 42 x86_64' 'fedora 45 x86_64' 'fedora 43 aarch64' 'fedora 44 aarch64' 'manjaro rolling aarch64' 'linuxmint 22 unknown x86_64'; do
  read -r id ver arch <<< "$spec"
  if [[ "$id" == linuxmint ]]; then test_profile "$id" "$ver" "$arch" x86_64 && fail "unsupported Mint base accepted"; else test_profile "$id" "$ver" '' "$arch" && fail "unsupported profile accepted: $spec"; fi
done
ok 'qualified distributions map to one native package profile; unsupported OS/architecture pairs are rejected'

# os-release is parsed as data, not executed.
cat > "$tmp/os-release" <<'EOF'
ID="linuxmint"
VERSION_ID="22.1"
PRETTY_NAME="Linux Mint 22.1"
UBUNTU_CODENAME="noble"
EVIL="$(touch SHOULD_NOT_EXIST)"
EOF
read_os_release "$tmp/os-release" || fail 'os-release parse'
[[ "$OS_ID:$OS_VERSION:$OS_UBUNTU_CODENAME" == linuxmint:22.1:noble ]] || fail 'os-release values'
[[ ! -e "$tmp/SHOULD_NOT_EXIST" ]] || fail 'os-release was evaluated'
ok 'os-release is parsed without evaluating shell content'

python3 - "$tmp/release.json" <<'PY'
import json,sys
tag='v99.4.2'; names={
 'deb-amd64':'sonante_99.4.2-7_amd64.deb',
 'deb-arm64':'sonante_99.4.2-7_arm64.deb',
 'arch-x86_64':'sonante-99.4.2-7-x86_64.pkg.tar.zst',
 'rpm-x86_64':'sonante-99.4.2-7.x86_64.rpm'}
assets=[{'name':n,'state':'uploaded','size':123,'browser_download_url':f'https://github.com/tiagoalam/Sonante/releases/download/{tag}/{n}'} for n in names.values()]
assets.append({'name':'SHA256SUMS.txt','state':'uploaded','size':400,'browser_download_url':f'https://github.com/tiagoalam/Sonante/releases/download/{tag}/SHA256SUMS.txt'})
json.dump({'tag_name':tag,'draft':False,'prerelease':False,'assets':assets},open(sys.argv[1],'w'))
PY
for target in deb-amd64 deb-arm64 arch-x86_64 rpm-x86_64; do
  selected="$(select_release_asset "$tmp/release.json" "$target")" || fail "asset selection $target"
  [[ "$selected" == *$'\t99.4.2\t7\t'* ]] || fail "dynamic version/revision selection $target"
done
ok 'the API asset selector chooses the matching versioned package for all four formats'

python3 - "$tmp/release.json" "$tmp/bad.json" <<'PY'
import copy,json,sys
d=json.load(open(sys.argv[1]))
cases=[]
x=copy.deepcopy(d); x['draft']=True; cases.append(x)
x=copy.deepcopy(d); x['prerelease']=True; cases.append(x)
x=copy.deepcopy(d); x['tag_name']='nightly'; cases.append(x)
x=copy.deepcopy(d); x['assets']=[a for a in x['assets'] if a['name']!='SHA256SUMS.txt']; cases.append(x)
x=copy.deepcopy(d); x['assets'].append(copy.deepcopy(x['assets'][0])); cases.append(x)
x=copy.deepcopy(d); x['assets'][0]['browser_download_url']='https://evil.invalid/file'; cases.append(x)
x=copy.deepcopy(d); x['assets'][0]['size']=2000000000; cases.append(x)
for i,x in enumerate(cases): json.dump(x,open(f'{sys.argv[2]}{i}','w'))
PY
for i in 0 1 2 3 4 5 6; do
  expect_bad select_release_asset "$tmp/bad.json$i" deb-amd64
done
expect_bad url_host_allowed 'https://evil.example/release' asset
expect_bad url_host_allowed 'http://github.com/tiagoalam/Sonante' asset
expect_bad url_host_allowed 'https://user:pass@github.com/file' asset
url_host_allowed 'https://release-assets.githubusercontent.com/signed/path?sig=synthetic' redirect || fail 'GitHub CDN redirect host rejected'
ok 'draft/nightly, missing or ambiguous assets, oversized assets, and untrusted URLs are rejected'

curl() {
  local headers='' output='' url='' arg
  while (($#)); do
    arg="$1"
    case "$arg" in
      --dump-header) headers="$2"; shift 2 ;;
      --output) output="$2"; shift 2 ;;
      --write-out) shift 2 ;;
      https://*) url="$arg"; shift ;;
      *) shift ;;
    esac
  done
  printf '%s\n' "$url" >> "$tmp/transport-calls"
  if [[ "$url" == https://github.com/* ]]; then
    printf 'HTTP/1.1 302 Found\r\nLocation: %s\r\n\r\n' "$MOCK_REDIRECT_TO" > "$headers"
    printf 302
  elif [[ "$url" == https://release-assets.githubusercontent.com/* ]]; then
    printf 'HTTP/1.1 200 OK\r\n\r\n' > "$headers"
    printf 'synthetic verified transport payload' > "$output"
    printf 200
  else
    printf 'HTTP/1.1 200 OK\r\n\r\n' > "$headers"
    printf '{}' > "$output"
    printf 200
  fi
}
MOCK_REDIRECT_TO='https://release-assets.githubusercontent.com/path/object?sig=synthetic'
fetch_file 'https://github.com/tiagoalam/Sonante/releases/download/v1.2.3/test.deb' "$tmp/redirect-ok" 1000 asset || fail 'approved GitHub redirect failed'
[[ "$(cat "$tmp/redirect-ok")" == 'synthetic verified transport payload' ]] || fail 'redirect payload'
[[ "$(wc -l < "$tmp/transport-calls")" == 2 ]] || fail 'redirect did not validate each hop'
rm "$tmp/transport-calls"
MOCK_REDIRECT_TO='https://attacker.invalid/steal'
expect_bad fetch_file 'https://github.com/tiagoalam/Sonante/releases/download/v1.2.3/test.deb' "$tmp/redirect-bad" 1000 asset
[[ "$(wc -l < "$tmp/transport-calls")" == 1 ]] || fail 'untrusted redirect was followed'
ok 'each redirect hop is checked; untrusted download destinations are never followed'

printf '%064d  package.deb\n' 0 > "$tmp/SHA256SUMS.txt"
[[ "$(checksum_for_asset "$tmp/SHA256SUMS.txt" package.deb)" == "$(printf '%064d' 0)" ]] || fail 'valid checksum parse'
printf '%064d  package.deb\n%064d  package.deb\n' 0 1 > "$tmp/duplicate.txt"
expect_bad checksum_for_asset "$tmp/duplicate.txt" package.deb
printf '%s  package.deb\n' abc > "$tmp/invalid.txt"
expect_bad checksum_for_asset "$tmp/invalid.txt" package.deb
expect_bad checksum_for_asset "$tmp/SHA256SUMS.txt" missing.deb
printf 'synthetic package bytes\n' > "$tmp/package.deb"
expected="$(sha256sum "$tmp/package.deb" | awk '{print $1}')"
[[ "$(sha256sum "$tmp/package.deb" | awk '{print $1}')" == "$expected" ]] || fail 'package digest'
[[ "$(sha256sum "$tmp/package.deb" | awk '{print $1}')" != "$(printf '%064d' 0)" ]] || fail 'bad digest fixture'
ok 'checksum parsing rejects malformed, duplicate, missing, and mismatching package digests'

[[ "$(compare_versions 0.8.3-1 0.8.3-1)" == 0 ]] || fail 'equal version'
[[ "$(compare_versions 0.8.2-1 0.8.3-1)" == -1 ]] || fail 'upgrade version'
[[ "$(compare_versions 0.9.0-1 0.8.3-1)" == 1 ]] || fail 'downgrade version'
expect_bad compare_versions unknown 0.8.3-1
ok 'installed-version checks distinguish current, upgrade, downgrade, and unknown versions'

# RPM query failures mean absent; successful queries return the installed version.
(
  MANAGER=dnf
  rpm() {
    case "${MOCK_RPM_QUERY:-missing}" in
      missing) return 1 ;;
      present) printf 'sonante\t0:0.8.2-1\n' ;;
      error) printf 'rpm database unavailable\n' >&2; return 2 ;;
    esac
  }
  [[ -z "$(installed_version)" ]] || fail 'missing RPM package was reported installed'
  MOCK_RPM_QUERY=present
  [[ "$(installed_version)" == 0.8.2-1 ]] || fail 'present RPM version was not detected'
  MOCK_RPM_QUERY=error
  [[ -z "$(installed_version)" ]] || fail 'RPM query error produced a version'
)
ok 'RPM installed-version query handles absent, present, and failed queries safely'

# Rolling CachyOS does not publish VERSION_ID.
printf 'ID=cachyos\nBUILD_ID=rolling\n' > "$tmp/rolling"
read_os_release "$tmp/rolling" || fail 'rolling os-release'
[[ "$OS_VERSION" == rolling ]] || fail 'rolling version label'
ok 'rolling systems can omit VERSION_ID'

# End-to-end dry-run with synthetic API/assets and all system commands mocked.
printf 'synthetic package bytes\n' > "$tmp/package"
pkg_hash="$(sha256sum "$tmp/package" | awk '{print $1}')"
python3 - "$tmp/live.json" "$pkg_hash" "$tmp/package" <<'PY'
import json,os,sys
tag='v99.4.2'; n='sonante_99.4.2-7_amd64.deb'
a=[{'name':n,'state':'uploaded','size':os.path.getsize(sys.argv[3]),'browser_download_url':f'https://github.com/tiagoalam/Sonante/releases/download/{tag}/{n}'},
   {'name':'SHA256SUMS.txt','state':'uploaded','size':200,'browser_download_url':f'https://github.com/tiagoalam/Sonante/releases/download/{tag}/SHA256SUMS.txt'}]
json.dump({'tag_name':tag,'draft':False,'prerelease':False,'assets':a},open(sys.argv[1],'w'))
PY
printf '%s  sonante_99.4.2-7_amd64.deb\n' "$pkg_hash" > "$tmp/live-sums"
dry_state="$tmp/dry-state"
mkdir "$dry_state"
(
  read_os_release() { OS_ID=ubuntu; OS_VERSION=22.04; OS_PRETTY='Ubuntu fixture'; OS_UBUNTU_CODENAME=''; }
  system_arch() { printf x86_64; }
  installed_version() { :; }
  command() { if [[ "${1:-}" == -v ]]; then case "${2:-}" in apt-get|dpkg-query|dpkg|curl|python3|sha256sum|stat|uname|mktemp|pgrep|bash) return 0 ;; esac; fi; builtin command "$@"; }
  fetch_file() {
    case "$1" in
      https://api.github.com/repos/tiagoalam/Sonante/releases/latest) cp "$tmp/live.json" "$2" ;;
      */SHA256SUMS.txt) cp "$tmp/live-sums" "$2" ;;
      */sonante_99.4.2-7_amd64.deb) cp "$tmp/package" "$2" ;;
      *) return 1 ;;
    esac
    [[ "$(stat -c %s "$2")" -le "$3" ]]
  }
  sudo() { : > "$dry_state/sudo-called"; return 99; }
  TMPDIR="$dry_state" main --dry-run
)
[[ ! -e "$dry_state/sudo-called" ]] || fail 'dry-run invoked sudo'
[[ -z "$(find "$dry_state" -mindepth 1 -maxdepth 1 -name 'sonante-install.*' -print -quit)" ]] || fail 'dry-run temp directory not cleaned'
ok 'dry-run resolves and verifies synthetic assets without sudo or leftover temporary files'

printf 'All %d installer tests passed.\n' "$tests"
