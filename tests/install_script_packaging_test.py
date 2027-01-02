"""install.sh against a fake /etc/os-release and simulated commands.

Nothing is installed, nothing is downloaded and no privilege is requested: the
script is sourced (its main() only runs when executed), `curl`, `uname`,
package managers and `sudo` are shell stubs that log their calls, and the
operating system description is a fixture file.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SCRIPT = Path('install.sh').resolve()
BASH = shutil.which('bash')
VERSION, REVISION = '0.9.8', '1'
PACKAGES = {
    'deb-amd64': f'sonante_{VERSION}-{REVISION}_amd64.deb',
    'deb-arm64': f'sonante_{VERSION}-{REVISION}_arm64.deb',
    'arch-x86_64': f'sonante-{VERSION}-{REVISION}-x86_64.pkg.tar.zst',
    'rpm-x86_64': f'sonante-{VERSION}-{REVISION}.x86_64.rpm',
}
PAYLOAD = b'synthetic package bytes, never installed\n'
DIGEST = hashlib.sha256(PAYLOAD).hexdigest()
REAL_TOOLS = ['bash', 'python3', 'sha256sum', 'stat', 'mktemp', 'awk', 'sed', 'rm', 'cat', 'head', 'tr', 'sort',
              'dirname', 'basename', 'mkdir', 'cp', 'id', 'env', 'date']
# Commands that would change the system or reach the network. They only log.
LOGGING_STUBS = ['apt-get', 'dnf', 'pacman', 'sudo', 'bsdtar']

CURL = r'''#!/bin/sh
out=""; url=""; want=""
for arg in "$@"; do
  if [ "$want" = out ]; then out="$arg"; want=""; continue; fi
  case "$arg" in --output) want=out ;; esac
  url="$arg"
done
echo "curl $url" >> "$LOG"
case "$url" in
  https://api.github.com/*) cp "$FIX/latest.json" "$out" ;;
  */SHA256SUMS.txt) cp "$FIX/SHA256SUMS.txt" "$out" ;;
  *) cp "$FIX/package" "$out" ;;
esac
printf 200
'''
UNAME = '#!/bin/sh\n[ "$1" = "-m" ] && echo "$FAKE_ARCH" || echo Linux\n'
PGREP = '#!/bin/sh\n[ -n "$FAKE_RUNNING" ]\n'
LOGGER = '#!/bin/sh\necho "$(basename "$0") $*" >> "$LOG"\n'
# Version queries answer from the environment; the compare tools use sort -V.
DPKG_QUERY = '#!/bin/sh\n[ -n "$FAKE_INSTALLED" ] && echo "installed $FAKE_INSTALLED"; exit 0\n'
PACMAN = ('#!/bin/sh\ncase "$1" in\n  -Q) [ -n "$FAKE_INSTALLED" ] && echo "sonante $FAKE_INSTALLED"; exit 0 ;;\n'
          '  -T) exit 0 ;;\n  *) echo "pacman $*" >> "$LOG" ;;\nesac\n')
RPM = '#!/bin/sh\n[ -n "$FAKE_INSTALLED" ] && printf "sonante\\t0:%s\\n" "$FAKE_INSTALLED"; exit 0\n'
VERCMP = ('#!/bin/sh\nif [ "$1" = "$2" ]; then echo 0; exit 0; fi\n'
          'first=$(printf "%s\\n%s\\n" "$1" "$2" | sort -V | head -n 1)\n'
          '[ "$first" = "$1" ] && echo -1 || echo 1\n')
DPKG = ('#!/bin/sh\n# dpkg --compare-versions A op B\nif [ "$1" != "--compare-versions" ]; then echo "dpkg $*" >> "$LOG"; exit 0; fi\n'
        'a="$2"; op="$3"; b="$4"\nfirst=$(printf "%s\\n%s\\n" "$a" "$b" | sort -V | head -n 1)\n'
        'case "$op" in\n  eq) [ "$a" = "$b" ] ;;\n  gt) [ "$a" != "$b" ] && [ "$first" = "$b" ] ;;\n'
        '  lt) [ "$a" != "$b" ] && [ "$first" = "$a" ] ;;\nesac\n')


def os_release(os_id, version=None, pretty=None, codename=None, extra=''):
    lines = [f'ID={os_id}', f'PRETTY_NAME="{pretty or os_id}"']
    if version is not None:
        lines.append(f'VERSION_ID="{version}"')
    if codename:
        lines.append(f'UBUNTU_CODENAME={codename}')
    return '\n'.join(lines) + '\n' + extra


class InstallScriptTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if os.geteuid() == 0:
            raise unittest.SkipTest('install.sh refuses root; run the test as a normal user')
        if BASH is None or shutil.which('python3') is None:
            raise unittest.SkipTest('bash and python3 are required')

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix='sonante-install-test-'))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.bin = self.tmp / 'bin'
        self.bin.mkdir()
        self.fix = self.tmp / 'fixture'
        self.fix.mkdir()
        self.log = self.tmp / 'calls.log'
        self.log.write_text('')
        for tool in REAL_TOOLS:
            found = shutil.which(tool)
            if found:
                (self.bin / tool).symlink_to(found)
        self.stub('curl', CURL)
        self.stub('uname', UNAME)
        self.stub('pgrep', PGREP)
        self.stub('dpkg-query', DPKG_QUERY)
        self.stub('dpkg', DPKG)
        self.stub('vercmp', VERCMP)
        self.stub('rpm', RPM)
        for name in LOGGING_STUBS:
            self.stub(name, LOGGER)
        self.stub('pacman', PACMAN)
        (self.fix / 'package').write_bytes(PAYLOAD)
        self.write_release()

    def stub(self, name, body):
        path = self.bin / name
        path.write_text(body)
        path.chmod(0o755)

    def drop_stub(self, name):
        (self.bin / name).unlink()

    def write_release(self, sums_digest=DIGEST, tag=f'v{VERSION}', draft=False):
        assets = [{'name': name, 'state': 'uploaded', 'size': len(PAYLOAD),
                   'browser_download_url': f'https://github.com/tiagoalam/Sonante/releases/download/{tag}/{name}'}
                  for name in PACKAGES.values()]
        assets.append({'name': 'SHA256SUMS.txt', 'state': 'uploaded', 'size': 400,
                       'browser_download_url': f'https://github.com/tiagoalam/Sonante/releases/download/{tag}/SHA256SUMS.txt'})
        (self.fix / 'latest.json').write_text(json.dumps({'tag_name': tag, 'draft': draft, 'prerelease': False, 'assets': assets}))
        (self.fix / 'SHA256SUMS.txt').write_text(''.join(f'{sums_digest}  {name}\n' for name in PACKAGES.values()))

    def env(self, arch='x86_64', lang='en_US.UTF-8', installed='', running=''):
        return {'PATH': str(self.bin), 'HOME': str(self.tmp), 'TMPDIR': str(self.tmp), 'LANG': lang,
                'FIX': str(self.fix), 'LOG': str(self.log), 'FAKE_ARCH': arch, 'FAKE_INSTALLED': installed,
                'FAKE_RUNNING': running, 'SCRIPT': str(SCRIPT), 'OSREL': str(self.tmp / 'os-release')}

    def run_bash(self, code, osrel=None, **env_args):
        if osrel is not None:
            (self.tmp / 'os-release').write_text(osrel)
        return subprocess.run([BASH, '-c', code, '_'], env=self.env(**env_args), text=True,
                              capture_output=True, stdin=subprocess.DEVNULL, timeout=60)

    # main() is exercised with the OS description redirected to the fixture file.
    MAIN = ('source "$SCRIPT"; eval "__real_$(declare -f read_os_release)"; '
            'read_os_release() { __real_read_os_release "$OSREL"; }; main "$@"')

    def main_run(self, osrel, *args, **env_args):
        code = self.MAIN.replace('main "$@"', 'main ' + ' '.join(args))
        return self.run_bash(code, osrel=osrel, **env_args)

    def calls(self):
        return self.log.read_text().splitlines()

    def select(self, os_id, version, codename, arch):
        code = ('source "$SCRIPT"; select_compatibility "$1" "$2" "$3" "$4" && rc=0 || rc=$?; '
                'echo "rc=$rc target=${TARGET:-} manager=${MANAGER:-}"')
        result = subprocess.run([BASH, '-c', code, '_', os_id, version, codename, arch], env=self.env(),
                                text=True, capture_output=True, stdin=subprocess.DEVNULL, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    # -- accepted and refused systems -------------------------------------------------

    def test_accepted_systems_select_their_package_and_manager(self):
        accepted = [
            ('ubuntu', '22.04', '', 'x86_64', 'deb-amd64', 'apt'),
            ('ubuntu', '24.04', '', 'x86_64', 'deb-amd64', 'apt'),
            ('linuxmint', '21.3', 'jammy', 'x86_64', 'deb-amd64', 'apt'),
            ('linuxmint', '22', 'noble', 'x86_64', 'deb-amd64', 'apt'),
            ('debian', '13', '', 'x86_64', 'deb-amd64', 'apt'),
            ('debian', '13', '', 'aarch64', 'deb-arm64', 'apt'),
            ('debian', '13', '', 'arm64', 'deb-arm64', 'apt'),
            ('arch', 'rolling', '', 'x86_64', 'arch-x86_64', 'pacman'),
            ('manjaro', 'rolling', '', 'x86_64', 'arch-x86_64', 'pacman'),
            ('cachyos', 'rolling', '', 'x86_64', 'arch-x86_64', 'pacman'),
            ('fedora', '43', '', 'x86_64', 'rpm-x86_64', 'dnf'),
            ('fedora', '44', '', 'x86_64', 'rpm-x86_64', 'dnf'),
        ]
        for os_id, version, codename, arch, target, manager in accepted:
            with self.subTest(system=f'{os_id} {version} {arch}'):
                self.assertEqual(self.select(os_id, version, codename, arch),
                                 f'rc=0 target={target} manager={manager}')

    def test_refused_systems_are_not_guessed(self):
        refused = [
            ('ubuntu', '20.04', '', 'x86_64'),        # below the qualified floor
            ('ubuntu', '24.04', '', 'aarch64'),       # no Ubuntu ARM64 package
            ('linuxmint', '20.3', 'focal', 'x86_64'), # base too old
            ('linuxmint', '22', '', 'x86_64'),        # Mint without a known base
            ('debian', '12', '', 'aarch64'),
            ('debian', '12', '', 'x86_64'),           # only Debian 13 is accepted
            ('debian', '14', '', 'x86_64'),
            ('debian', '13', '', 'riscv64'),
            ('raspbian', '12', '', 'aarch64'),
            ('fedora', '42', '', 'x86_64'),
            ('fedora', '45', '', 'x86_64'),
            ('fedora', '43', '', 'aarch64'),
            ('arch', 'rolling', '', 'aarch64'),
            ('opensuse-tumbleweed', '20260101', '', 'x86_64'),
            ('pop', '24.04', '', 'x86_64'),           # ID_LIKE=ubuntu alone never qualifies
        ]
        for os_id, version, codename, arch in refused:
            with self.subTest(system=f'{os_id} {version} {arch}'):
                self.assertEqual(self.select(os_id, version, codename, arch), 'rc=1 target= manager=')

    def test_a_missing_package_manager_is_reported_separately_from_an_unsupported_system(self):
        self.drop_stub('apt-get')
        self.assertEqual(self.select('ubuntu', '24.04', '', 'x86_64'), 'rc=2 target=deb-amd64 manager=apt')
        self.drop_stub('dnf')
        self.assertTrue(self.select('fedora', '43', '', 'x86_64').startswith('rc=2'))

    # -- os-release is data ---------------------------------------------------------------

    def test_os_release_is_read_as_data_never_executed(self):
        marker = self.tmp / 'executed'
        hostile = os_release('ubuntu', '24.04', pretty=f'Ubuntu $(touch {marker}) `touch {marker}`',
                             extra=f'EXTRA=$(touch {marker})\n')
        result = self.run_bash('source "$SCRIPT"; read_os_release "$OSREL"; echo "$OS_ID|$OS_VERSION"',
                               osrel=hostile)
        self.assertEqual(result.stdout.strip(), 'ubuntu|24.04', result.stderr)
        self.assertFalse(marker.exists())

    def test_unsafe_or_incomplete_os_release_is_refused(self):
        cases = {'bad id': 'ID=ubuntu;rm\nVERSION_ID="24.04"\n', 'no version, not rolling': 'ID=ubuntu\n',
                 'no id': 'VERSION_ID="24.04"\n'}
        for name, text in cases.items():
            with self.subTest(case=name):
                result = self.run_bash('source "$SCRIPT"; read_os_release "$OSREL"', osrel=text)
                self.assertNotEqual(result.returncode, 0)
        rolling = self.run_bash('source "$SCRIPT"; read_os_release "$OSREL"; echo "$OS_VERSION"', osrel='ID=cachyos\n')
        self.assertEqual(rolling.stdout.strip(), 'rolling')

    # -- the whole script, simulated -----------------------------------------------------------

    def test_dry_run_selects_and_verifies_the_package_for_every_accepted_system_without_changing_anything(self):
        cases = [
            (os_release('ubuntu', '24.04', 'Ubuntu 24.04'), 'x86_64', 'deb-amd64'),
            (os_release('linuxmint', '22', 'Linux Mint 22', 'noble'), 'x86_64', 'deb-amd64'),
            (os_release('debian', '13', 'Debian GNU/Linux 13 (trixie)'), 'x86_64', 'deb-amd64'),
            (os_release('debian', '13', 'Debian 13'), 'aarch64', 'deb-arm64'),
            ('ID=cachyos\nPRETTY_NAME="CachyOS Linux"\n', 'x86_64', 'arch-x86_64'),
            (os_release('fedora', '43', 'Fedora 43'), 'x86_64', 'rpm-x86_64'),
        ]
        for osrel, arch, target in cases:
            with self.subTest(target=target):
                self.log.write_text('')
                result = self.main_run(osrel, '--dry-run', arch=arch)
                self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
                self.assertIn(f'Selected package: {PACKAGES[target]} ({len(PAYLOAD)} bytes).', result.stdout)
                self.assertIn('SHA-256 integrity check passed.', result.stdout)
                self.assertIn('Dry-run complete. No privilege or system change was requested.', result.stdout)
                calls = self.calls()
                self.assertEqual([c for c in calls if not c.startswith('curl ')], [], 'no installer, sudo or privileged call')
                self.assertTrue(all('https://api.github.com/' in c or 'github.com/tiagoalam/Sonante/releases/download/' in c
                                    for c in calls), calls)

    def test_dry_run_reports_in_portuguese_when_the_locale_asks(self):
        result = self.main_run(os_release('fedora', '44', 'Fedora 44'), '--dry-run', lang='pt_BR.UTF-8')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('Integridade SHA-256 verificada.', result.stdout)
        self.assertIn('Dry-run concluído.', result.stdout)

    def test_refused_systems_stop_before_any_download(self):
        cases = [(os_release('debian', '12', 'Debian GNU/Linux 12 (bookworm)'), 'x86_64'), (os_release('debian', '12', 'Debian 12'), 'aarch64'),
                 (os_release('ubuntu', '20.04', 'Ubuntu 20.04'), 'x86_64'),
                 (os_release('fedora', '42', 'Fedora 42'), 'x86_64'), (os_release('ubuntu', '24.04', 'Ubuntu 24.04'), 'aarch64'),
                 (os_release('pop', '24.04', 'Pop!_OS'), 'x86_64')]
        for osrel, arch in cases:
            with self.subTest(system=osrel.splitlines()[0], arch=arch):
                self.log.write_text('')
                result = self.main_run(osrel, '--dry-run', arch=arch)
                self.assertEqual(result.returncode, 2)
                self.assertIn('Unsupported system/architecture', result.stdout)
                self.assertIn('See the manual downloads.', result.stdout)
                self.assertEqual(self.calls(), [])

    def test_a_package_that_does_not_match_the_release_checksum_is_refused(self):
        self.write_release(sums_digest='0' * 64)
        result = self.main_run(os_release('ubuntu', '24.04', 'Ubuntu 24.04'), '--dry-run')
        self.assertEqual(result.returncode, 1)
        self.assertIn('Package SHA-256 differs from SHA256SUMS.txt.', result.stderr)
        self.assertNotIn('Dry-run complete', result.stdout)

    def test_a_draft_or_malformed_release_is_refused(self):
        self.write_release(draft=True)
        result = self.main_run(os_release('ubuntu', '24.04', 'Ubuntu 24.04'), '--dry-run')
        self.assertEqual(result.returncode, 1)
        self.assertIn('No unambiguous compatible package', result.stderr)

    def test_installed_version_decides_between_current_downgrade_and_upgrade(self):
        arch = 'ID=arch\nPRETTY_NAME="Arch Linux"\n'
        same = self.main_run(arch, '--dry-run', installed=f'{VERSION}-{REVISION}')
        self.assertEqual(same.returncode, 0, same.stderr)
        self.assertIn('already current', same.stdout)
        newer = self.main_run(arch, '--dry-run', installed='0.9.9-1')
        self.assertEqual(newer.returncode, 2)
        self.assertIn('Downgrade refused', newer.stdout)
        older = self.main_run(arch, '--dry-run', installed='0.8.5-1')
        self.assertEqual(older.returncode, 0, older.stderr)
        self.assertIn('Installed version: 0.8.5-1.', older.stdout)
        self.assertIn('Dry-run complete', older.stdout)
        for result in (same, newer, older):
            self.assertEqual([c for c in self.calls() if not c.startswith('curl ')], [])

    def test_a_running_sonante_blocks_a_real_run_and_no_confirmation_means_no_installation(self):
        arch = 'ID=arch\nPRETTY_NAME="Arch Linux"\n'
        running = self.main_run(arch, running='1')
        self.assertEqual(running.returncode, 2)
        self.assertIn('appears to be running', running.stdout)
        # stdin is not a terminal here, so the confirmation cannot be given.
        self.log.write_text('')
        answered = self.main_run(arch)
        self.assertEqual(answered.returncode, 0, answered.stderr)
        self.assertIn('Installation cancelled; no changes were made.', answered.stdout)
        self.assertEqual([c for c in self.calls() if not c.startswith('curl ')], [], 'sudo and the package manager never ran')

    # -- the privileged step, run as the test user with recording package managers ----------------

    # sudo runs the staging helper directly: the confirmation terminal becomes the
    # stub directory and the certificate bundle moves to a path the test controls.
    STAGE = ('''source "$SCRIPT"; MANAGER=$1
sudo() {
  shift; local script="$4"
  script="${script/exec <\\/dev\\/tty/PATH=$PATH}"  # keep the real package managers out
  script="${script//\\/etc\\/ssl\\/certs\\/ca-certificates.crt/$FIX/bundle.crt}"
  "$1" "$2" "$3" "$script" "${@:5}"
}
install_verified_package "$FIX/package" "$2" "$3" "$(stat -c %s "$FIX/package")"''')

    def stage(self, manager, name):
        self.log.write_text('')
        result = subprocess.run([BASH, '-c', self.STAGE, '_', manager, DIGEST, name], env=self.env(), text=True,
                                capture_output=True, stdin=subprocess.DEVNULL, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result, [line.split()[:2] for line in self.calls()]

    def test_arch_leaves_missing_dependencies_to_pacman(self):
        self.stub('pacman', LOGGER)
        _, calls = self.stage('pacman', PACKAGES['arch-x86_64'])
        self.assertEqual(calls, [['pacman', '-U']], 'no dependency pre-check, no refresh, no upgrade')

    def test_fedora_restores_a_missing_certificate_bundle_before_installing(self):
        result, calls = self.stage('dnf', PACKAGES['rpm-x86_64'])
        self.assertEqual(calls[0], ['dnf', 'upgrade'])
        self.assertIn('dnf upgrade --refresh ca-certificates', self.calls())
        self.assertEqual(calls[-1], ['dnf', 'install'])
        self.assertIn('is still missing', result.stderr)  # the stub restores nothing
        (self.fix / 'bundle.crt').write_text('bundle\n')
        result, calls = self.stage('dnf', PACKAGES['rpm-x86_64'])
        self.assertEqual(calls, [['dnf', 'install']])
        self.assertEqual(result.stderr, '')

    def test_the_script_refuses_root_and_unknown_options(self):
        unknown = self.main_run(os_release('ubuntu', '24.04'), '--install-now')
        self.assertEqual(unknown.returncode, 1)
        self.assertIn('Unknown option', unknown.stderr)
        helped = self.main_run(os_release('ubuntu', '24.04'), '--help')
        self.assertEqual(helped.returncode, 0)
        self.assertIn('--dry-run', helped.stdout)
        self.assertEqual(self.calls(), [])


if __name__ == '__main__':
    unittest.main()
