#!/usr/bin/env bash
set -Eeuo pipefail
readonly API_URL='https://api.github.com/repos/tiagoalam/Sonante/releases/latest'
readonly MAX_API=2097152 MAX_SUMS=1048576
die() { printf 'Error: %s\n' "$*" >&2; exit 1; }

help_text() {
  cat <<'EOF'
Sonante Universal Linux Installer
Usage: bash install.sh [--dry-run] [--help]
  --dry-run  Resolve the stable release and verify one package without sudo,
             installation, or system configuration changes.
  --help     Show this help.
Run as your normal user. SHA-256 is checked against the official release's
SHA256SUMS.txt. Sonante is not started after installation.
EOF
}
msg() {
  local key="$1"; shift; local lang="${LC_MESSAGES:-${LANG:-en}}"
  if [[ "$lang" == pt* ]]; then
    case "$key" in
      unsupported) printf 'Sistema/arquitetura não suportados: %s (%s). Consulte os downloads manuais.\n' "$1" "$2" ;;
      detected) printf 'Sistema identificado: %s (%s), arquitetura %s.\n' "$1" "$2" "$3" ;;
      installed) printf 'Versão instalada: %s.\n' "$1" ;;
      absent) printf 'Sonante não está instalado.\n' ;;
      available) printf 'Versão disponível: %s.\n' "$1" ;;
      selected) printf 'Pacote selecionado: %s (%s bytes).\n' "$1" "$2" ;;
      verified) printf 'Integridade SHA-256 verificada.\n' ;;
      current) printf 'A versão instalada já está atualizada. Nenhuma ação necessária.\n' ;;
      downgrade) printf 'A versão instalada (%s) é mais recente que a disponível (%s). Downgrade recusado.\n' "$1" "$2" ;;
      dryrun) printf 'Dry-run concluído. Nenhum privilégio ou alteração foi solicitado.\n' ;;
      cancel) printf 'Instalação cancelada; nenhuma alteração foi feita.\n' ;;
      confirm) printf 'Instalar Sonante %s usando %s? [s/N] ' "$1" "$2" ;;
      running) printf 'O Sonante parece estar em execução. Feche-o normalmente e execute novamente.\n' ;;
      mdns) printf 'Descoberta local: o Sonante anuncia DNS-SD pela biblioteca incorporada quando o Remote é habilitado. Avahi não é obrigatório; a rede não foi alterada.\n' ;;
      done) printf 'Instalação concluída. Abra o Sonante pelo menu quando desejar.\n' ;;
    esac
  else
    case "$key" in
      unsupported) printf 'Unsupported system/architecture: %s (%s). See the manual downloads.\n' "$1" "$2" ;;
      detected) printf 'Detected system: %s (%s), architecture %s.\n' "$1" "$2" "$3" ;;
      installed) printf 'Installed version: %s.\n' "$1" ;;
      absent) printf 'Sonante is not installed.\n' ;;
      available) printf 'Available version: %s.\n' "$1" ;;
      selected) printf 'Selected package: %s (%s bytes).\n' "$1" "$2" ;;
      verified) printf 'SHA-256 integrity check passed.\n' ;;
      current) printf 'The installed version is already current. No action is needed.\n' ;;
      downgrade) printf 'Installed version (%s) is newer than available (%s). Downgrade refused.\n' "$1" "$2" ;;
      dryrun) printf 'Dry-run complete. No privilege or system change was requested.\n' ;;
      cancel) printf 'Installation cancelled; no changes were made.\n' ;;
      confirm) printf 'Install Sonante %s using %s? [y/N] ' "$1" "$2" ;;
      running) printf 'Sonante appears to be running. Close it normally and run the installer again.\n' ;;
      mdns) printf 'Local discovery: Sonante advertises DNS-SD through its bundled library when Remote is enabled. Avahi is not required; no network settings were changed.\n' ;;
      done) printf 'Installation complete. Open Sonante from your application menu when ready.\n' ;;
    esac
  fi
}

# Treat os-release as data; never source or eval it.
read_os_release() {
  local file="${1:-/etc/os-release}" key value
  [[ -r "$file" ]] || return 1
  OS_ID='' OS_VERSION='' OS_PRETTY='' OS_UBUNTU_CODENAME=''
  while IFS='=' read -r key value || [[ -n "$key" ]]; do
    case "$key" in ID|VERSION_ID|PRETTY_NAME|UBUNTU_CODENAME)
      value="${value%$'\r'}"
      if [[ "${value:0:1}" == '"' && "${value: -1}" == '"' ]]; then value="${value:1:${#value}-2}"; fi
      if [[ "${value:0:1}" == "'" && "${value: -1}" == "'" ]]; then value="${value:1:${#value}-2}"; fi
      case "$key" in
        ID) OS_ID="$value" ;; VERSION_ID) OS_VERSION="$value" ;;
        PRETTY_NAME) OS_PRETTY="$value" ;; UBUNTU_CODENAME) OS_UBUNTU_CODENAME="$value" ;;
      esac ;;
    esac
  done < "$file"
  [[ "$OS_ID" =~ ^[a-z0-9_-]+$ ]] || return 1
  if [[ -z "$OS_VERSION" ]]; then
    case "$OS_ID" in arch|manjaro|cachyos) OS_VERSION=rolling ;; *) return 1 ;; esac
  fi
}

version_ge() {
  python3 - "$1" "$2" <<'PY'
import re,sys
def v(s):
 m=re.fullmatch(r'(\d+)\.(\d+)(?:\.(\d+))?',s)
 return tuple(map(int,(m.group(1),m.group(2),m.group(3) or 0))) if m else None
a,b=v(sys.argv[1]),v(sys.argv[2])
if a is None or b is None: sys.exit(2)
sys.exit(0 if a>=b else 1)
PY
}
# Exact qualified IDs/profiles; ID_LIKE alone never grants compatibility.
select_compatibility() {
  local id="$1" version="$2" base_codename="$3" arch="$4" base=''
  TARGET='' MANAGER=''
  case "$id:$arch" in
    ubuntu:x86_64) version_ge "$version" 22.04 || return 1; TARGET=deb-amd64; MANAGER=apt ;;
    linuxmint:x86_64)
      case "$base_codename" in jammy) base=22.04 ;; noble) base=24.04 ;; *) return 1 ;; esac
      version_ge "$base" 22.04 || return 1; TARGET=deb-amd64; MANAGER=apt ;;
    debian:aarch64|debian:arm64) [[ "${version%%.*}" == 13 ]] || return 1; TARGET=deb-arm64; MANAGER=apt ;;
    arch:x86_64|manjaro:x86_64|cachyos:x86_64) TARGET=arch-x86_64; MANAGER=pacman ;;
    fedora:x86_64) [[ "${version%%.*}" == 44 ]] || return 1; TARGET=rpm-x86_64; MANAGER=dnf ;;
    *) return 1 ;;
  esac
  case "$MANAGER" in
    apt) command -v apt-get >/dev/null && command -v dpkg-query >/dev/null && command -v dpkg >/dev/null || return 2 ;;
    pacman) command -v pacman >/dev/null && command -v vercmp >/dev/null && command -v bsdtar >/dev/null || return 2 ;;
    dnf) command -v dnf >/dev/null && command -v rpm >/dev/null || return 2 ;;
  esac
}
system_arch() {
  case "$(uname -m)" in x86_64|amd64) printf x86_64 ;; aarch64|arm64) printf aarch64 ;; *) uname -m ;; esac
}
url_host_allowed() {
  python3 - "$1" "$2" <<'PY'
import sys
from urllib.parse import urlsplit
try:
 if any(ord(c) <= 32 or ord(c) == 127 or c == chr(92) for c in sys.argv[1]): raise ValueError()
 u=urlsplit(sys.argv[1])
 if u.scheme!='https' or u.username or u.password or u.port not in (None,443) or u.fragment: raise ValueError()
 host=(u.hostname or '').lower()
 allow={'api':{'api.github.com'},'asset':{'github.com'},'redirect':{
  'github.com','api.github.com','release-assets.githubusercontent.com',
  'objects.githubusercontent.com','github-releases.githubusercontent.com'}}
 if host not in allow[sys.argv[2]]: raise ValueError()
except Exception: sys.exit(1)
PY
}
fetch_file() {
  local url="$1" output="$2" max="$3" origin="$4" current="$1" status location next hop headers="$2.headers"
  for hop in 0 1 2 3 4 5; do
    if (( hop == 0 )); then url_host_allowed "$current" "$origin" || return 1
    else url_host_allowed "$current" redirect || return 1; fi
    status="$(curl -q --globoff --fail --silent --show-error --connect-timeout 15 --max-time 1800 \
      --proto '=https' --max-filesize "$max" --dump-header "$headers" \
      --output "$output" --write-out '%{http_code}' "$current" 2>/dev/null)" || return 1
    case "$status" in
      200) rm -f -- "$headers"; [[ -s "$output" && "$(stat -c %s -- "$output")" -le "$max" ]]; return ;;
      301|302|303|307|308)
        (( hop < 5 )) || return 1
        location="$(awk 'tolower($1)=="location:" {sub(/^[^:]*:[[:space:]]*/, ""); sub(/\r$/, ""); value=$0} END{print value}' "$headers")"
        rm -f -- "$headers"
        [[ -n "$location" ]] || return 1
        next="$(python3 - "$current" "$location" <<'PYURL'
import sys
from urllib.parse import urljoin
print(urljoin(sys.argv[1],sys.argv[2]))
PYURL
)"
        url_host_allowed "$next" redirect || return 1
        current="$next" ;;
      *) rm -f -- "$headers"; return 1 ;;
    esac
  done
  rm -f -- "$headers"; return 1
}

# Fields: tag, version, revision, package name/size/URL, sums URL/size.
select_release_asset() {
  python3 - "$1" "$2" <<'PY'
import json,pathlib,re,sys
def unique_object(pairs):
 result={}
 for key,value in pairs:
  if key in result: raise ValueError('duplicate JSON field')
  result[key]=value
 return result
try:
 d=json.loads(pathlib.Path(sys.argv[1]).read_text(encoding='utf-8'), object_pairs_hook=unique_object); target=sys.argv[2]; tag=d['tag_name']
 if d.get('draft') is not False or d.get('prerelease') is not False: raise ValueError('release is not stable and published')
 if not isinstance(tag,str) or not re.fullmatch(r'v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)',tag): raise ValueError('invalid stable tag')
 version=tag[1:]
 patterns={
  'deb-amd64':r'^sonante_(\d+\.\d+\.\d+)-(\d+)_amd64\.deb$',
  'deb-arm64':r'^sonante_(\d+\.\d+\.\d+)-(\d+)_arm64\.deb$',
  'arch-x86_64':r'^sonante-(\d+\.\d+\.\d+)-(\d+)-x86_64\.pkg\.tar\.zst$',
  'rpm-x86_64':r'^sonante-(\d+\.\d+\.\d+)-(\d+)\.x86_64\.rpm$'}
 if target not in patterns or not isinstance(d.get('assets'),list): raise ValueError('invalid target/assets')
 pat=re.compile(patterns[target]); packages=[]; sums=[]
 for a in d['assets']:
  if not isinstance(a,dict) or a.get('state')!='uploaded': continue
  if a.get('name')=='SHA256SUMS.txt': sums.append(a)
  if isinstance(a.get('name'),str) and pat.fullmatch(a['name']): packages.append(a)
 if len(packages)!=1 or len(sums)!=1: raise ValueError('missing or ambiguous package/checksum asset')
 p,s=packages[0],sums[0]; m=pat.fullmatch(p['name'])
 if m.group(1)!=version: raise ValueError('package version differs from release tag')
 for a in (p,s):
  if type(a.get('size')) is not int or a['size']<1 or a['size']>1073741824: raise ValueError('invalid asset size')
  expected='https://github.com/tiagoalam/Sonante/releases/download/'+tag+'/'+a['name']
  if a.get('browser_download_url')!=expected: raise ValueError('asset URL is not official')
 print('\t'.join((tag,version,m.group(2),p['name'],str(p['size']),p['browser_download_url'],s['browser_download_url'],str(s['size']))))
except Exception as e:
 print('Invalid GitHub release metadata: '+str(e),file=sys.stderr); sys.exit(1)
PY
}
checksum_for_asset() {
  python3 - "$1" "$2" <<'PY'
import pathlib,re,sys
try:
 raw=pathlib.Path(sys.argv[1]).read_bytes()
 if not raw or len(raw)>1048576: raise ValueError('empty/oversized')
 entries={}
 for line in raw.decode('ascii').splitlines():
  m=re.fullmatch(r'([0-9a-fA-F]{64}) [ *]([A-Za-z0-9._+~-]+)',line)
  if not m: raise ValueError('malformed line')
  if m.group(2) in entries: raise ValueError('duplicate filename')
  entries[m.group(2)]=m.group(1).lower()
 if sys.argv[2] not in entries: raise ValueError('selected checksum missing')
 print(entries[sys.argv[2]])
except Exception as e:
 print('Invalid SHA256SUMS.txt: '+str(e),file=sys.stderr); sys.exit(1)
PY
}

verify_file_sha256() {
  local expected="$1" file="$2" actual
  [[ "$expected" =~ ^[a-f0-9]{64}$ && -f "$file" ]] || return 1
  actual="$(sha256sum -- "$file" | awk '{print $1}')" || return 1
  [[ "$actual" == "$expected" ]]
}
compare_versions() {
  case "${MANAGER:-}" in
    pacman) vercmp "$1" "$2"; return ;;
    dnf)
      local current="$1" available="$2" epoch=0 result
      [[ "$current" =~ ^([0-9]+:)?[a-zA-Z0-9.+_~^]+-[a-zA-Z0-9.+_~^]+$ &&
         "$available" =~ ^[0-9]+\.[0-9]+\.[0-9]+-[0-9]+$ ]] || return 2
      if [[ "$current" == *:* ]]; then
        epoch="${current%%:*}"
        current="${current#*:}"
      fi
      if [[ "$epoch" =~ [1-9] ]]; then printf '1\n'; return; fi
      result="$(rpm --eval "%{lua:local v=rpm.vercmp('${current%-*}', '${available%-*}'); if v==0 then v=rpm.vercmp('${current##*-}', '${available##*-}') end; print(v)}")" || return 2
      [[ "$result" =~ ^(-1|0|1)$ ]] || return 2
      printf '%s\n' "$result"
      return ;;
    apt)
      if dpkg --compare-versions "$1" eq "$2"; then printf '0\n'
      elif dpkg --compare-versions "$1" gt "$2"; then printf '1\n'
      elif dpkg --compare-versions "$1" lt "$2"; then printf '%s\n' -1
      else return 2; fi
      return ;;
  esac
  python3 - "$1" "$2" <<'PY'
import re,sys
def k(s):
 m=re.fullmatch(r'(?:(\d+):)?(\d+)\.(\d+)\.(\d+)(?:[-.]([0-9]+))?',s)
 return tuple(int(x or 0) for x in m.groups()) if m else None
a,b=k(sys.argv[1]),k(sys.argv[2])
if a is None or b is None: sys.exit(2)
print(0 if a==b else 1 if a>b else -1)
PY
}
installed_version() {
  case "$MANAGER" in
    apt) dpkg-query -W -f='${db:Status-Status} ${Version}\n' sonante 2>/dev/null | awk '$1 == "installed" {print $2}' || true ;;
    pacman) pacman -Q sonante 2>/dev/null | awk 'NR==1 {print $2}' || true ;;
    dnf)
      local packages
      packages="$(rpm -qa --qf '%{NAME}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\n')" || return "$?"
      awk -F '\t' '$1 == "sonante" {sub(/^0:/, "", $2); print $2}' <<< "$packages" ;;
  esac
}
read_confirmation() {
  [[ -t 0 ]] && IFS= read -r answer
}

install_verified_package() {
  local package="$1" digest="$2" name="$3" size="$4"
  # Stage a bounded copy under root ownership, then verify the exact bytes
  # handed to the package manager. Reopen the terminal for the package manager.
  sudo -- /bin/bash -p -c '
    set -euo pipefail
    export PATH=/usr/sbin:/usr/bin:/sbin:/bin
    manager=$1 digest=$2 name=$3 size=$4
    [[ $name =~ ^sonante[-_][a-zA-Z0-9_.-]+$ && $digest =~ ^[a-f0-9]{64}$ ]]
    [[ $size =~ ^[1-9][0-9]{0,9}$ ]] && (( size <= 1073741824 ))
    umask 077
    stage=$(mktemp -d /tmp/sonante-root.XXXXXXXX)
    trap "rm -rf -- \"\$stage\"" EXIT
    trap "exit 129" HUP
    trap "exit 130" INT
    trap "exit 143" TERM
    package="$stage/$name"
    head -c "$((size + 1))" > "$package"
    [[ $(stat -c %s -- "$package") == "$size" ]]
    printf "%s  %s\n" "$digest" "$package" | sha256sum --check --status
    exec </dev/tty
    case "$manager" in
      apt)
        chmod 755 "$stage"
        chmod 644 "$package"
        apt-get install "$package"
        ;;
      pacman)
        metadata=$(bsdtar -xOf "$package" .PKGINFO)
        dependencies=()
        while IFS= read -r line; do
          case "$line" in "depend = "*) dependencies+=("${line#depend = }") ;; esac
        done <<< "$metadata"
        if (( ${#dependencies[@]} )); then
          pacman -T -- "${dependencies[@]}" || {
            printf "%s\n" "Missing Arch dependencies. Update your system normally before retrying." >&2
            exit 1
          }
        fi
        pacman -U "$package"
        ;;
      dnf) dnf install "$package" ;;
      *) exit 2 ;;
    esac
  ' sonante-install "$MANAGER" "$digest" "$name" "$size" < "$package"
}

main() {
  local dry=0 arg rc arch json sums pkg selection tag version revision name size url sums_url sums_size expected current cmp answer label
  for arg in "$@"; do case "$arg" in --help|-h) help_text; return 0 ;; --dry-run) dry=1 ;; *) die "Unknown option: $arg (use --help)." ;; esac; done
  [[ "$EUID" -ne 0 ]] || die 'Run as your normal user, not as root.'
  for arg in bash curl python3 sha256sum stat uname mktemp pgrep awk sed rm; do command -v "$arg" >/dev/null || die "Required command missing: $arg"; done
  read_os_release || die 'Could not safely read /etc/os-release.'
  arch="$(system_arch)"
  if select_compatibility "$OS_ID" "$OS_VERSION" "$OS_UBUNTU_CODENAME" "$arch"; then :; else
    rc=$?; [[ "$rc" != 2 ]] || die 'The native package manager for this profile is unavailable.'
    msg unsupported "${OS_PRETTY:-$OS_ID}" "$arch"; return 2
  fi
  msg detected "$OS_PRETTY" "$OS_VERSION" "$arch"
  current="$(installed_version)" || die 'Could not query the installed Sonante version; no changes were made.'
  if [[ -n "$current" ]]; then msg installed "$current"; else msg absent; fi
  umask 077
  temp="$(mktemp -d "${TMPDIR:-/tmp}/sonante-install.XXXXXXXX")" || die 'Could not create a private temporary directory.'
  trap 'rm -rf -- "$temp"' EXIT
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  json="$temp/latest.json"
  fetch_file "$API_URL" "$json" "$MAX_API" api || die 'The official GitHub API could not be reached securely.'
  selection="$(select_release_asset "$json" "$TARGET")" || die 'No unambiguous compatible package/checksum pair exists in the stable release.'
  IFS=$'\t' read -r tag version revision name size url sums_url sums_size <<< "$selection"
  msg available "$version"; msg selected "$name" "$size"
  sums="$temp/SHA256SUMS.txt"
  fetch_file "$sums_url" "$sums" "$MAX_SUMS" asset || die 'Could not securely download SHA256SUMS.txt.'
  expected="$(checksum_for_asset "$sums" "$name")" || die 'The release checksum file is invalid.'
  pkg="$temp/$name"
  fetch_file "$url" "$pkg" "$size" asset || die 'Package download failed or exceeded its declared size.'
  [[ "$(stat -c %s -- "$pkg")" == "$size" ]] || die 'Downloaded size differs from GitHub release metadata.'
  verify_file_sha256 "$expected" "$pkg" || die 'Package SHA-256 differs from SHA256SUMS.txt.'
  msg verified
  if [[ -n "$current" ]]; then
    cmp="$(compare_versions "$current" "$version-$revision")" || die 'Cannot safely compare installed version; no changes were made.'
    if (( cmp == 0 )); then msg current; return 0; fi
    if (( cmp > 0 )); then msg downgrade "$current" "$version-$revision"; return 2; fi
  fi
  msg mdns
  if (( dry )); then msg dryrun; return 0; fi
  if pgrep -x sonante >/dev/null 2>&1; then msg running; return 2; fi
  case "$TARGET" in deb-amd64) label='DEB · amd64' ;; deb-arm64) label='DEB · arm64' ;; arch-x86_64) label='Arch · x86_64' ;; rpm-x86_64) label='RPM · x86_64' ;; esac
  msg confirm "$version-$revision" "$label"
  if ! read_confirmation; then msg cancel; return 0; fi
  case "${LC_MESSAGES:-${LANG:-en}}:$answer" in pt*:s|pt*:S|pt*:sim|pt*:SIM|pt*:Sim|*:y|*:Y|*:yes|*:YES|*:Yes) ;; *) msg cancel; return 0 ;; esac
  command -v sudo >/dev/null || die 'sudo is required to install this package.'
  install_verified_package "$pkg" "$expected" "$name" "$size" ||
    die 'Installation failed. Review the package manager output. On Arch, update the system normally if dependencies are out of date.'
  msg done
}
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
