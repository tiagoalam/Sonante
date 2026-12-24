#!/usr/bin/env bash
# Turns a Debian or Ubuntu ARM64 board into a dedicated Sonante device: signs one
# user in without a password, opens Sonante with the session and chooses the
# Appliance interface. Every changed file is copied first; --undo puts it back.
set -Eeuo pipefail
umask 022

# Tests only: a fake tree instead of /. Nothing outside it is read or changed.
ROOT=${SONANTE_SETUP_ROOT:-}
readonly ROOT
STATE=$ROOT/var/lib/sonante-setup-appliance
readonly STATE
case ${LC_ALL:-${LC_MESSAGES:-${LANG:-en}}} in pt*) PT=1 ;; *) PT=0 ;; esac

say() { if ((PT)); then printf '%s\n' "$1"; else printf '%s\n' "$2"; fi; }
die() { { printf 'setup-appliance: '; say "$1" "$2"; } >&2; exit 1; }

usage() {
  say 'Uso: sudo bash setup-appliance.sh [--dry-run | --undo] [--user NOME]

  --dry-run    mostra o que seria feito e não muda nada
  --undo       desfaz o que este script fez
  --user NOME  usuário que vai entrar sozinho (padrão: quem chamou o sudo)' \
    'Usage: sudo bash setup-appliance.sh [--dry-run | --undo] [--user NAME]

  --dry-run    shows what would be done and changes nothing
  --undo       undoes what this script did
  --user NAME  the user who will be signed in (default: who called sudo)'
}

mode=apply
target=${SUDO_USER:-}
while (($#)); do
  case $1 in
    --dry-run) [[ $mode == apply ]] || { usage >&2; exit 2; }; mode=dry-run ;;
    --undo) [[ $mode == apply ]] || { usage >&2; exit 2; }; mode=undo ;;
    --user) [[ $# -ge 2 ]] || { usage >&2; exit 2; }; target=$2; shift ;;
    --help|-h) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
  shift
done

if [[ -n $ROOT ]]; then
  [[ $ROOT == /* && $ROOT != / && -d $ROOT ]] || die 'árvore de teste inválida.' 'invalid test tree.'
elif [[ $mode != dry-run && $EUID -ne 0 ]]; then
  die 'execute com sudo.' 'run it with sudo.'
fi

passwd_line() {
  if [[ -n $ROOT ]]; then awk -F: -v user="$1" '$1 == user' "$ROOT/etc/passwd"; else getent passwd "$1" || true; fi
}
# Files of the user are changed as the user, never as root.
as_user() { if [[ -n $ROOT || $EUID -ne 0 ]]; then "$@"; else runuser -u "$target" -- "$@"; fi; }
digest() { sha256sum -- "$1" | cut -d' ' -f1; }
confirm() {
  local answer=''
  if ((PT)); then printf '%s [s/N] ' "$1"; else printf '%s [y/N] ' "$2"; fi
  read -r answer || true
  case $answer in s|S|sim|y|Y|yes) ;; *) say 'Cancelado. Nada foi mudado.' 'Cancelled. Nothing was changed.'; exit 0 ;; esac
}
sonante_running() { [[ -z $ROOT ]] && pgrep -x -u "$target" sonante >/dev/null 2>&1; }

set_mode() { # config file, new mode: changes one line and keeps the rest
  as_user bash -c '
    set -e; umask 077
    new=$(mktemp "$1.XXXXXX"); trap '\''rm -f -- "$new"'\'' EXIT
    if grep -Eq "^  \"interface_mode\": \"(desktop|appliance)\",?$" "$1"; then
      sed -E "s/^(  \"interface_mode\": )\"(desktop|appliance)\"/\1\"$2\"/" "$1" >"$new"
    else
      sed "1s/^{\$/{\n  \"interface_mode\": \"$2\",/" "$1" >"$new"
    fi
    grep -Fq "\"interface_mode\": \"$2\"" "$new"
    sync "$new"; mv -f -- "$new" "$1"; trap - EXIT
  ' _ "$1" "$2"
}

undo_changes() {
  local kind path name after kept=0
  while IFS=$'\t' read -r kind path name after; do
    case $kind in
      created|edited)
        if [[ ! -e $ROOT$path && ! -L $ROOT$path ]]; then
          [[ $kind == created ]] || { say "Mantido: $path não existe mais. Cópia em $STATE/$name." "Kept: $path no longer exists. Copy in $STATE/$name."; kept=1; }
        elif [[ -L $ROOT$path || $(digest "$ROOT$path") != "$after" ]]; then
          kept=1
          say "Mantido: $path foi mudado depois por outra pessoa ou programa.$([[ $kind == edited ]] && printf ' Cópia original em %s.' "$STATE/$name")" \
            "Kept: $path was changed later by someone or something else.$([[ $kind == edited ]] && printf ' Original copy in %s.' "$STATE/$name")"
        elif [[ $kind == created ]]; then
          if [[ $name == user ]]; then as_user rm -f -- "$ROOT$path"; else rm -f -- "$ROOT$path"; fi
          say "Removido: $path" "Removed: $path"
        else
          cp -p --remove-destination -- "$STATE/$name" "$ROOT$path"
          say "Restaurado: $path" "Restored: $path"
        fi ;;
      mode)
        # Only the interface mode goes back; the rest of the preferences may be newer.
        if [[ -f $ROOT$path && ! -L $ROOT$path ]] && grep -Fq '"interface_mode": "appliance"' "$ROOT$path"; then
          set_mode "$ROOT$path" desktop && say 'Interface: Desktop de novo.' 'Interface: Desktop again.'
        fi ;;
    esac
  done < <(tac "$STATE/changes")
  if ((kept)); then mv -- "$STATE" "$STATE.$(date +%Y%m%d%H%M%S)"; else rm -rf -- "$STATE"; fi
}

if [[ $mode == undo ]]; then
  [[ -f $STATE/changes ]] || die 'não há nada deste script para desfazer.' 'there is nothing from this script to undo.'
  target=$(cat "$STATE/user")
  sonante_running && die 'feche o Sonante e tente de novo.' 'close Sonante and try again.'
  confirm "Desfazer a configuração de aparelho dedicado de $target?" "Undo the dedicated device setup of $target?"
  undo_changes
  say 'Pronto. Vale a partir do próximo início.' 'Done. It takes effect at the next start.'
  exit 0
fi

# --- Everything is checked before anything is changed. ---
os_id=$(. "$ROOT/etc/os-release" 2>/dev/null && printf '%s' "${ID:-}") || os_id=''
arch=$([[ -n $ROOT ]] && printf '%s' "${SONANTE_SETUP_ARCH:-}" || uname -m)
[[ $os_id == debian || $os_id == ubuntu ]] || die "sistema não reconhecido (${os_id:-?}). Só Debian e Ubuntu. Nada foi mudado." "unknown system (${os_id:-?}). Only Debian and Ubuntu. Nothing was changed."
[[ $arch == aarch64 || $arch == arm64 ]] || die "este script é para ARM64, e este computador é ${arch:-?}. Nada foi mudado." "this script is for ARM64, and this computer is ${arch:-?}. Nothing was changed."
[[ ! -e $STATE ]] || die 'este aparelho já foi configurado. Use --undo antes de configurar de novo.' 'this device is already set up. Use --undo before setting it up again.'
[[ -x $ROOT/usr/bin/sonante ]] || die 'instale o Sonante pelo pacote antes.' 'install the Sonante package first.'
[[ $target =~ ^[a-z_][a-z0-9_-]*$ ]] || die 'escolha o usuário com --user NOME.' 'choose the user with --user NAME.'
IFS=: read -r _ _ uid gid _ home _ < <(passwd_line "$target") || die "o usuário $target não existe." "the user $target does not exist."
((uid >= 1000 && uid < 60000)) || die "$target não é um usuário comum." "$target is not a regular user."
[[ $home == /* && -d $ROOT$home ]] || die "a pasta pessoal de $target não existe." "the home folder of $target does not exist."
sonante_running && die 'feche o Sonante e tente de novo.' 'close Sonante and try again.'

unit=$(readlink "$ROOT/etc/systemd/system/display-manager.service" 2>/dev/null || true)
unit=$(basename -- "${unit:-none}" .service)
fallback=$(basename -- "$(cat "$ROOT/etc/X11/default-display-manager" 2>/dev/null || echo none)")
[[ $unit != none ]] || unit=$fallback
[[ $fallback == none || ${fallback%3} == "${unit%3}" ]] || die "há dois gerenciadores de login ($unit e $fallback). Nada foi mudado." "there are two login managers ($unit and $fallback). Nothing was changed."

# The active value of a key in a section of an ini file, last one wins.
ini_value() { awk -v section="$2" -v key="$3" '
  /^[[:space:]]*\[/ { inside = ($0 ~ "^[[:space:]]*\\[" section "\\]") ; next }
  inside && $0 ~ "^[[:space:]]*" key "[[:space:]]*=" { sub(/^[^=]*=[[:space:]]*/, ""); sub(/[[:space:]]*$/, ""); value = $0 }
  END { print value }' "$1" 2>/dev/null || true; }
other_login() { [[ -z $1 || $1 == "$target" ]] || die "o login automático já é de outro usuário ($1), em $2. Nada foi mudado." "automatic login already belongs to another user ($1), in $2. Nothing was changed."; }

login_text=''
case $unit in
  gdm|gdm3)
    login_name=GDM; login_kind=edited; login_file=''
    for candidate in /etc/gdm3/custom.conf /etc/gdm3/daemon.conf; do
      [[ ! -f $ROOT$candidate ]] || { [[ -z $login_file ]] || die 'há dois arquivos do GDM. Nada foi mudado.' 'there are two GDM files. Nothing was changed.'; login_file=$candidate; }
    done
    [[ -n $login_file && ! -L $ROOT$login_file ]] || die 'o arquivo do GDM não foi reconhecido. Nada foi mudado.' 'the GDM file was not recognized. Nothing was changed.'
    other_login "$(ini_value "$ROOT$login_file" daemon AutomaticLogin)" "$login_file"
    login_text=$(awk -v user="$target" '
      BEGIN { added = 0 }
      /^[[:space:]]*\[/ { inside = ($0 ~ /^[[:space:]]*\[daemon\]/); print
        if (inside && !added) { print "AutomaticLoginEnable=true"; print "AutomaticLogin=" user; added = 1 }; next }
      inside && /^[[:space:]]*AutomaticLogin(Enable)?[[:space:]]*=/ { next }
      { print }
      END { if (!added) { print "[daemon]"; print "AutomaticLoginEnable=true"; print "AutomaticLogin=" user } }' "$ROOT$login_file") ;;
  lightdm)
    login_name=LightDM; login_kind=created; login_file=/etc/lightdm/lightdm.conf.d/90-sonante-appliance.conf
    for candidate in "$ROOT"/etc/lightdm/lightdm.conf "$ROOT"/etc/lightdm/lightdm.conf.d/*.conf; do
      [[ ! -f $candidate ]] || for section in 'Seat:\\*' SeatDefaults; do other_login "$(ini_value "$candidate" "$section" autologin-user)" "${candidate#"$ROOT"}"; done
    done
    login_text="[Seat:*]
autologin-user=$target
autologin-user-timeout=0" ;;
  sddm)
    login_name=SDDM; login_kind=created; login_file=/etc/sddm.conf.d/90-sonante-appliance.conf
    for candidate in "$ROOT"/etc/sddm.conf "$ROOT"/etc/sddm.conf.d/*.conf; do
      [[ ! -f $candidate ]] || other_login "$(ini_value "$candidate" Autologin User)" "${candidate#"$ROOT"}"
    done
    shopt -s nullglob
    sessions=("$ROOT"/usr/share/wayland-sessions/*.desktop "$ROOT"/usr/share/xsessions/*.desktop)
    shopt -u nullglob
    session=$(ini_value "$ROOT/var/lib/sddm/state.conf" Last Session)
    session=$(basename -- "${session:-none}")
    if [[ $session == none ]]; then
      ((${#sessions[@]} == 1)) || die 'entre uma vez pela tela de login, para o SDDM saber qual sessão abrir, e tente de novo. Nada foi mudado.' 'sign in once at the login screen, so SDDM knows which session to open, and try again. Nothing was changed.'
      session=$(basename -- "${sessions[0]}")
    fi
    [[ $session =~ ^[A-Za-z0-9._+-]+$ ]] || die 'sessão do SDDM não reconhecida. Nada foi mudado.' 'unknown SDDM session. Nothing was changed.'
    login_text="[Autologin]
User=$target
Session=$session" ;;
  *) die "gerenciador de login não reconhecido ($unit). Só GDM, LightDM e SDDM. Nada foi mudado." "unknown login manager ($unit). Only GDM, LightDM and SDDM. Nothing was changed." ;;
esac
[[ $login_kind == edited || ( ! -e $ROOT$login_file && ! -L $ROOT$login_file ) ]] || die "$login_file já existe. Nada foi mudado." "$login_file already exists. Nothing was changed."

# The same file that the option in Preferences writes, so either can turn it off.
autostart=$home/.config/autostart/sonante.desktop
autostart_text='[Desktop Entry]
Type=Application
Name=Sonante
Comment=Opens Sonante when the session starts
Exec=/usr/bin/sonante --autostart
Icon=sonante
Terminal=false
X-GNOME-Autostart-enabled=true
X-Sonante-Autostart=1'
autostart_plan=create
if [[ -e $ROOT$autostart || -L $ROOT$autostart ]]; then
  [[ ! -L $ROOT$autostart && $(cat "$ROOT$autostart") == "$autostart_text" ]] || die "$autostart foi feito ou mudado por você, e este script não mexe nele. Nada foi mudado." "$autostart was made or changed by you, and this script leaves it alone. Nothing was changed."
  autostart_plan=keep
fi

config=$home/.config/sonante/config.json
mode_plan=wizard
if [[ -f $ROOT$config && ! -L $ROOT$config && $(head -n1 "$ROOT$config") == '{' ]] && grep -Eq '^  "first_run": false,?$' "$ROOT$config"; then
  if grep -Fq '"interface_mode": "appliance"' "$ROOT$config"; then mode_plan=keep; else mode_plan=change; fi
fi

say "O que será feito neste aparelho ($os_id, $login_name):

1. Login automático de $target em $login_file" "What will be done on this device ($os_id, $login_name):

1. Automatic login of $target in $login_file"
printf '%s\n' "$login_text" | sed 's/^/     /'
if [[ $autostart_plan == keep ]]; then say '2. Abrir o Sonante com a sessão: já está ativado' '2. Open Sonante with the session: already on'
else say "2. Abrir o Sonante com a sessão, em $autostart" "2. Open Sonante with the session, in $autostart"; fi
case $mode_plan in
  change) say "3. Interface Appliance, em $config" "3. Appliance interface, in $config" ;;
  keep) say '3. Interface Appliance: já escolhida' '3. Appliance interface: already chosen' ;;
  wizard) say '3. Interface Appliance: escolha no assistente, na primeira vez que o Sonante abrir' '3. Appliance interface: choose it in the welcome wizard, the first time Sonante opens' ;;
esac
say "
ATENÇÃO: com o login automático, quem ligar este aparelho entra como $target sem
senha e vê os arquivos dessa conta. Use só num aparelho dedicado. O chaveiro do
sistema ainda pode pedir a senha.
Cópia dos arquivos mudados: $STATE. Para voltar: --undo.
" "
WARNING: with automatic login, whoever turns this device on is signed in as $target
without a password and sees the files of that account. Use it only on a dedicated
device. The system keyring may still ask for the password.
Copies of the changed files: $STATE. To go back: --undo.
"
if [[ $mode == dry-run ]]; then say 'Simulação: nada foi mudado.' 'Dry run: nothing was changed.'; exit 0; fi
confirm 'Continuar?' 'Continue?'

mkdir -p -- "$ROOT/var/lib"
mkdir -m 0700 -- "$STATE"
: >"$STATE/changes"
printf '%s\n' "$target" >"$STATE/user"
failed() {
  trap - ERR INT TERM
  { say 'Algo falhou. Voltando ao que era.' 'Something failed. Putting everything back.'; } >&2
  undo_changes >&2
  exit 1
}
trap failed ERR INT TERM
# The change is recorded before it is made, with the digest that it will have.
record() { printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" >>"$STATE/changes"; sync "$STATE/changes"; }
text_digest() { printf '%s\n' "$1" | sha256sum | cut -d' ' -f1; }

if [[ $login_kind == edited ]]; then
  cp -p -- "$ROOT$login_file" "$STATE/login"
  new=$(mktemp "$ROOT$login_file.XXXXXX")
  cp -p -- "$ROOT$login_file" "$new"
  printf '%s\n' "$login_text" >"$new"
  record edited "$login_file" login "$(text_digest "$login_text")"
  sync "$new"; mv -f -- "$new" "$ROOT$login_file"
else
  mkdir -p -- "$(dirname -- "$ROOT$login_file")"
  record created "$login_file" system "$(text_digest "$login_text")"
  printf '%s\n' "$login_text" >"$ROOT$login_file"
fi
if [[ $autostart_plan == create ]]; then
  record created "$autostart" user "$(text_digest "$autostart_text")"
  as_user bash -c 'umask 022; mkdir -p -- "$(dirname -- "$1")"; set -C; printf "%s\n" "$2" >"$1"' _ "$ROOT$autostart" "$autostart_text"
fi
if [[ $mode_plan == change ]]; then
  record mode "$config" - -
  set_mode "$ROOT$config" appliance
fi
# Tests only: a failure after every change must put everything back.
[[ -z $ROOT || -z ${SONANTE_SETUP_FAIL:-} ]] || false
trap - ERR INT TERM
say 'Pronto. Reinicie o aparelho para conferir. Para voltar: --undo.' 'Done. Restart the device to check. To go back: --undo.'
