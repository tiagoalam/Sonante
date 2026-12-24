#!/usr/bin/env python3
"""scripts/setup-appliance.sh in a fake tree. Nothing of this computer is changed."""
import os
import pathlib
import re
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[1]
SCRIPT = REPO / 'scripts/setup-appliance.sh'
STATE = 'var/lib/sonante-setup-appliance'
GDM = '# GDM\n[daemon]\n#  AutomaticLogin = user1\nWaylandEnable=false\n\n[security]\nKeep=1\n'
CONFIG = '{\n  "first_run": false,\n  "local_folders": [\n    "/m"\n  ]\n}'


class SetupAppliance(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.temporary.name)
        self.write('etc/os-release', 'ID=debian\n')
        self.write('etc/passwd', 'root:x:0:0::/root:/bin/bash\nana:x:1000:1000::/home/ana:/bin/bash\n')
        self.write('usr/bin/sonante', '').chmod(0o755)
        self.write('home/ana/.config/sonante/config.json', CONFIG).chmod(0o600)

    def tearDown(self):
        self.temporary.cleanup()

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        return path

    def manager(self, name):
        (self.root / 'etc/systemd/system').mkdir(parents=True, exist_ok=True)
        link = self.root / 'etc/systemd/system/display-manager.service'
        link.unlink(missing_ok=True)
        link.symlink_to(f'/usr/lib/systemd/system/{name}.service')
        if name == 'gdm3':
            self.write('etc/gdm3/daemon.conf', GDM).chmod(0o640)

    def run_script(self, *arguments, answer='s\n', arch='aarch64', **extra):
        environment = {'PATH': os.environ['PATH'], 'LANG': 'pt_BR.UTF-8', 'SUDO_USER': 'ana',
                       'SONANTE_SETUP_ROOT': str(self.root), 'SONANTE_SETUP_ARCH': arch, **extra}
        return subprocess.run(['bash', str(SCRIPT), *arguments], input=answer, env=environment,
                              capture_output=True, text=True, timeout=30)

    def tree(self):
        return {str(path.relative_to(self.root)): (path.stat().st_mode, path.read_text())
                for path in self.root.rglob('*') if path.is_file() and not path.is_symlink()}

    def test_each_login_manager_is_set_and_undone_without_a_trace(self):
        expected = {
            'gdm3': ('etc/gdm3/daemon.conf', 'AutomaticLoginEnable=true\nAutomaticLogin=ana\n'),
            'lightdm': ('etc/lightdm/lightdm.conf.d/90-sonante-appliance.conf', '[Seat:*]\nautologin-user=ana\n'),
            'sddm': ('etc/sddm.conf.d/90-sonante-appliance.conf', '[Autologin]\nUser=ana\nSession=plasma.desktop\n'),
        }
        for name, (file, text) in expected.items():
            with self.subTest(name):
                self.manager(name)
                if name == 'sddm':
                    self.write('usr/share/wayland-sessions/plasma.desktop', '')
                before = self.tree()
                result = self.run_script()
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn('sem\nsenha', result.stdout)
                self.assertIn(text, (self.root / file).read_text())
                config = self.root / 'home/ana/.config/sonante/config.json'
                self.assertEqual(config.read_text(), CONFIG.replace('{\n', '{\n  "interface_mode": "appliance",\n', 1))
                self.assertEqual(config.stat().st_mode & 0o777, 0o600)
                self.assertNotEqual(self.run_script().returncode, 0, 'a second setup is refused')
                result = self.run_script('--undo')
                self.assertEqual(result.returncode, 0, result.stderr)
                after = self.tree()
                config_name = 'home/ana/.config/sonante/config.json'
                self.assertIn('"interface_mode": "desktop"', after.pop(config_name)[1])
                before.pop(config_name)
                self.assertEqual(after, before)
                config.write_text(CONFIG)

    def test_the_autostart_file_is_the_one_of_the_application(self):
        self.manager('lightdm')
        self.assertEqual(self.run_script().returncode, 0)
        source = (REPO / 'src-tauri/src/autostart.rs').read_text()
        entry = re.search(r'const ENTRY: &str = "(.*?)";', source, re.S).group(1)
        self.assertEqual((self.root / 'home/ana/.config/autostart/sonante.desktop').read_text(), entry)

    def test_gdm_keeps_every_other_line_and_the_permissions(self):
        self.manager('gdm3')
        self.assertEqual(self.run_script().returncode, 0)
        path = self.root / 'etc/gdm3/daemon.conf'
        self.assertEqual(path.read_text(), GDM.replace('[daemon]\n', '[daemon]\nAutomaticLoginEnable=true\nAutomaticLogin=ana\n'))
        self.assertEqual(path.stat().st_mode & 0o777, 0o640)

    def test_dry_run_and_a_no_change_nothing(self):
        self.manager('gdm3')
        before = self.tree()
        for arguments, answer in ((['--dry-run'], ''), ([], 'n\n'), ([], '')):
            result = self.run_script(*arguments, answer=answer)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn('AutomaticLogin=ana', result.stdout)
            self.assertEqual(self.tree(), before)

    def test_what_is_not_recognized_stops_before_any_change(self):
        def refused(message, **extra):
            before = self.tree()
            result = self.run_script(**extra)
            self.assertEqual((result.returncode, self.tree()), (1, before), message)
            self.assertIn(message, result.stderr)
        refused('gerenciador de login não reconhecido')
        self.manager('greetd')
        refused('gerenciador de login não reconhecido')
        self.manager('lightdm')
        refused('para ARM64', arch='x86_64')
        refused('não é um usuário comum', SUDO_USER='root')
        refused('não existe', SUDO_USER='bia')
        self.write('etc/X11/default-display-manager', '/usr/sbin/gdm3\n')
        refused('dois gerenciadores')
        (self.root / 'etc/X11/default-display-manager').unlink()
        self.write('etc/lightdm/lightdm.conf', '[Seat:*]\nautologin-user=bia\n')
        refused('outro usuário (bia)')
        (self.root / 'etc/lightdm/lightdm.conf').unlink()
        self.write('home/ana/.config/autostart/sonante.desktop', '[Desktop Entry]\nExec=meu\n')
        refused('mudado por você')
        self.write('etc/os-release', 'ID=fedora\n')
        refused('sistema não reconhecido')
        self.manager('sddm')
        self.write('etc/os-release', 'ID=ubuntu\n')
        (self.root / 'home/ana/.config/autostart/sonante.desktop').unlink()
        refused('entre uma vez')

    def test_a_failure_puts_everything_back(self):
        self.manager('gdm3')
        before = self.tree()
        result = self.run_script(SONANTE_SETUP_FAIL='1')
        self.assertEqual(result.returncode, 1)
        after = self.tree()
        name = 'home/ana/.config/sonante/config.json'
        self.assertIn('"interface_mode": "desktop"', after.pop(name)[1])
        before.pop(name)
        self.assertEqual(after, before)

    def test_undo_keeps_what_was_changed_later(self):
        self.manager('gdm3')
        self.assertEqual(self.run_script().returncode, 0)
        path = self.root / 'etc/gdm3/daemon.conf'
        edited = path.read_text() + '# mine\n'
        path.write_text(edited)
        config = self.root / 'home/ana/.config/sonante/config.json'
        config.write_text(config.read_text().replace('"/m"', '"/new"'))
        result = self.run_script('--undo')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(path.read_text(), edited)
        self.assertIn('Cópia original', result.stdout)
        self.assertIn('"/new"', config.read_text(), 'newer preferences are not replaced by an old copy')
        copies = list(self.root.glob(STATE + '.*/login'))
        self.assertEqual([copy.read_text() for copy in copies], [GDM])

    def test_before_the_first_run_the_wizard_chooses_the_interface(self):
        self.manager('lightdm')
        config = self.write('home/ana/.config/sonante/config.json', CONFIG.replace('false', 'true'))
        before = config.read_text()
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('assistente', result.stdout)
        self.assertEqual(config.read_text(), before)


if __name__ == '__main__':
    unittest.main()
