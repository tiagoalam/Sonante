import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import tarfile
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('rpm_deps', 'scripts/rpm-elf-deps.py')
rpm_deps = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rpm_deps)

validator_spec = importlib.util.spec_from_file_location('rpm_inspect', 'scripts/inspect-rpm-requires.py')
rpm_inspect = importlib.util.module_from_spec(validator_spec)
validator_spec.loader.exec_module(rpm_inspect)


class PackagingTests(unittest.TestCase):
    def test_private_mpd_runtime_does_not_install_the_system_daemon(self):
        cfg = json.loads(Path('src-tauri/tauri.conf.json').read_text())
        for fmt, indicator in [('deb', 'libayatana-appindicator3-1'), ('rpm', 'libappindicator-gtk3')]:
            with self.subTest(format=fmt):
                package = cfg['bundle']['linux'][fmt]
                self.assertEqual(package['recommends'].count(indicator), 1)
                self.assertNotIn(indicator, package['depends'])
                self.assertNotIn('mpd', package['depends'])
        metadata = subprocess.check_output([
            'bash', '-c', 'source sonante-arch/PKGBUILD\n'
            'printf "required:%s\\n" "${depends[@]}" "${makedepends[@]}"\n'
            'printf "optional:%s\\n" "${optdepends[@]}"',
        ], text=True)
        entries = [line.partition(':') for line in metadata.splitlines()]
        required = [value for kind, _, value in entries if kind == 'required']
        optional = [value.split(':', 1)[0] for kind, _, value in entries if kind == 'optional']
        self.assertNotIn('mpd', required)
        self.assertIn('libcrypto.so=3-64', required)
        self.assertIn('libssl.so=3-64', required)
        self.assertNotIn('openssl', required)
        self.assertNotIn('openssl-3', required)
        self.assertNotIn('libappindicator', required)
        self.assertEqual(optional.count('libappindicator'), 1)

    def source_gate_chain(self):
        official = Path('.github/workflows/distribution-candidates.yml').read_text()
        start = official.index('          if [[ "$TARGET" == rpm-x86_64 && "$BUILD_RUN" == 48763720067')
        end = official.index('\n          fi\n', start) + len('\n          fi\n')
        return official[start:end]

    def run_gate(self, chain, source, run):
        # Replace each branch body (the git diff) by a marker so only branch selection runs.
        counter = iter(range(1, 17))
        script = re.sub(r'^ *git diff --exit-code .*$',
                        lambda match: f'echo BRANCH{next(counter)}', chain, flags=re.M)
        done = subprocess.run(['bash', '-c', script], text=True, capture_output=True,
                              env={'PATH': os.environ['PATH'], 'TARGET': 'deb-amd64',
                                   'source': source, 'BUILD_RUN': run})
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout.strip()

    def test_source_gate_086_branch_is_closed_until_exact_inputs_are_filled(self):
        # The 0.8.6 branch is filled with the approved source and the four phase-A runs; it is
        # no longer the last elif (the 0.8.7 branch follows it, see the next test).
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        index = next(i for i, line in enumerate(lines) if line.lstrip().startswith('elif ')
                     and 'distribution-0.8.6' in lines[i + 1])
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then',
                             lines[index])
        self.assertIsNotNone(match, '0.8.6 branch must follow the 0.8.5 branch')
        self.assertEqual(lines[index - 1].lstrip()[:1], '#', 'the 0.8.6 branch is documented')
        source, runs, body = match.group(1), match.group(2).split('|'), lines[index + 1]
        self.assertEqual(len(runs), 4)
        self.assertEqual(len(set(runs)), 4)
        self.assertIn("':(exclude)packaging/distribution-0.8.6/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertEqual(body.count('(exclude)'), 2)
        official = Path('.github/workflows/distribution-candidates.yml').read_text()
        self.assertIn('[[ "$BUILD_RUN" =~ ^[0-9]+$', official)
        self.assertIn('select(test("^[a-f0-9]{40}$"))', official)
        self.assertIsNotNone(re.fullmatch(r'[a-f0-9]{40}', source), 'the 0.8.6 branch is filled')
        self.assertTrue(all(re.fullmatch(r'[0-9]+', run) for run in runs))
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH3')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_098_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        subprocess.run(['bash', '-n', '-c', chain], check=True)
        lines = chain.splitlines()
        source = '65cca5c4fe1400f28fa77a24cdf91ba1ed4b9075'
        runs = ['53233791731', '53236383536', '53236391565', '53236399958']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith('elif '))
        self.assertIn('else', lines[last + 2], '0.9.8 branch must be the last elif before the default')
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.8 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.8/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', chain)
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH15')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_097_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        subprocess.run(['bash', '-n', '-c', chain], check=True)
        lines = chain.splitlines()
        source = '24f363cacdfeda5901d119661529af04bcef285c'
        runs = ['52730922766', '52730927061', '52730931332', '52730935471']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.7 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.7/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH14')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_096_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        subprocess.run(['bash', '-n', '-c', chain], check=True)
        lines = chain.splitlines()
        source = 'e183d5fcc94c790e7b0f11e1e48b8faf3d8c4a8f'
        runs = ['52380489992', '52380494947', '52380500070', '52380505141']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.6 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.6/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH13')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_095_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        subprocess.run(['bash', '-n', '-c', chain], check=True)
        lines = chain.splitlines()
        source = 'e9da04a19f4a77f6d3a16b3fe5fa68ecc017e637'
        runs = ['52182785734', '52182804094', '52182822280', '52182840773']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.5 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.5/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH12')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_094_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        source = '307e7f794c7c9ee62867761b88c5bc39d369cd63'
        runs = ['52099492780', '52099509196', '52099525572', '52099542901']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.4 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.4/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH11')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_093_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        source = 'f8adba66cba18c1a734f801d5ea224d3d60fab2f'
        runs = ['51944766437', '51944769948', '51944773014', '51944775768']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.3 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.3/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH10')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_092_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        source = 'c59b49f3a53ae9a0910ba4a3b1d5e8974c242d7f'
        runs = ['51832196537', '51832199629', '51832202933', '51832206611']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.2 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.2/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH9')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_091_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        source = '671b9f77676e4d979a880ebd331f6fe03e21c52e'
        runs = ['51638115212', '51638126409', '51638137424', '51638155749']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.1 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.1/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH8')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_090_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        source = 'd23c98002d31363a23c709d363c7e30079dca19c'
        runs = ['51440892266', '51440898352', '51440904133', '51440909879']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.9.0 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.9.0/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH7')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_089_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        source = 'f8cfba73b845541f2442f284c6bce3ee9490e87f'
        runs = ['51133853154', '51133887774', '51133924712', '51133960627']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.8.9 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.8.9/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH6')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')

    def test_source_gate_088_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        source = '0d175e973bd01e8697608a98b26b74d41c3374d2'
        runs = ['50935008602', '50935034161', '50935059406', '50935085755']
        last = max(index for index, line in enumerate(lines) if line.lstrip().startswith(f'elif [[ "$source" == {source}'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.8.8 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then', lines[last])
        self.assertIsNotNone(match)
        self.assertEqual((match.group(1), match.group(2).split('|')), (source, runs))
        body = lines[last + 1]
        self.assertIn("':(exclude)packaging/distribution-0.8.8/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', lines[last])
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH5')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')
        # The 0.8.7 branch still selects only its own source and runs.
        self.assertEqual(self.run_gate(chain, '104eb015a8744a25024c3f9f425a8c0b79e5890b', '50699489349'), 'BRANCH4')
        self.assertEqual(self.run_gate(chain, '104eb015a8744a25024c3f9f425a8c0b79e5890b', runs[0]), 'BRANCH16')

    def test_source_gate_087_branch_is_bound_to_the_approved_source_and_runs(self):
        chain = self.source_gate_chain()
        self.assertEqual(subprocess.run(['bash', '-n', '-c', chain]).returncode, 0)
        lines = chain.splitlines()
        last = max(index for index, line in enumerate(lines)
                   if line.lstrip().startswith('elif [[ "$source" == 104eb015a8744a25024c3f9f425a8c0b79e5890b'))
        self.assertEqual(lines[last - 1].lstrip()[:1], '#', 'the 0.8.7 branch is documented')
        match = re.fullmatch(r'\s*elif \[\[ "\$source" == (\S+) && "\$BUILD_RUN" =~ \^\(([^)]*)\)\$ \]\]; then',
                             lines[last])
        self.assertIsNotNone(match, '0.8.7 branch must follow the 0.8.6 branch')
        source, runs, body = match.group(1), match.group(2).split('|'), lines[last + 1]
        self.assertEqual(source, '104eb015a8744a25024c3f9f425a8c0b79e5890b')
        self.assertEqual(runs, ['50699489349', '50699500126', '50699510276', '50699520432'])
        self.assertIn("':(exclude)packaging/distribution-0.8.7/redistribution.json'", body)
        self.assertIn("':(exclude).github/workflows/distribution-candidates.yml'", body)
        # The gate test itself had to change after phase A (placeholders -> exact inputs).
        self.assertIn("':(exclude)tests/packaging_test.py'", body)
        self.assertEqual(body.count('(exclude)'), 3)
        self.assertNotIn('PLACEHOLDER', chain)
        official = Path('.github/workflows/distribution-candidates.yml').read_text()
        self.assertIn('[[ "$BUILD_RUN" =~ ^[0-9]+$', official)
        self.assertIn('select(test("^[a-f0-9]{40}$"))', official)
        for number in runs:
            self.assertEqual(self.run_gate(chain, source, number), 'BRANCH4')
        self.assertEqual(self.run_gate(chain, source, '60000000009'), 'BRANCH16')
        self.assertEqual(self.run_gate(chain, 'b' * 40, runs[0]), 'BRANCH16')
        # The 0.8.6 branch still selects only its own source and runs.
        self.assertEqual(self.run_gate(chain, '85be6ab1dc4a417510cb39cfed9635680aea7934', '50519474340'), 'BRANCH3')
        self.assertEqual(self.run_gate(chain, '85be6ab1dc4a417510cb39cfed9635680aea7934', runs[0]), 'BRANCH16')

    def test_source_gate_keeps_the_published_085_branch(self):
        chain = self.source_gate_chain()
        sha = 'cafed90470c14224085f95d0686ec9b514e7cfc3'
        self.assertEqual(self.run_gate(chain, sha, '50195223266'), 'BRANCH2')
        self.assertEqual(self.run_gate(chain, sha, '50195223267'), 'BRANCH16')
        self.assertIn("':(exclude)packaging/distribution-0.8.5/redistribution.json' "
                      "':(exclude)packaging/distribution-0.8.5/deb-runtime-preinst'", chain)

    def test_development_ci_and_distribution_have_separate_triggers(self):
        ci = Path('.github/workflows/ci.yml').read_text()
        official = Path('.github/workflows/distribution-candidates.yml').read_text()
        self.assertFalse(Path('.github/workflows/release.yml').exists())
        self.assertIn("push:\n    branches-ignore:\n      - 'test/**'", ci)
        self.assertIn('  pull_request:', ci)
        self.assertIn('  workflow_dispatch:', ci)
        self.assertIn("if: github.event_name == 'workflow_dispatch' || github.repository == 'tiagoalam/Sonante'", ci)
        self.assertNotIn('workflow_call:', ci)
        self.assertIn('on:\n  workflow_dispatch:', official)
        self.assertNotRegex(official, r'(?m)^  (push|pull_request|workflow_call):')
        self.assertIn('persist-credentials: false', ci)

    def test_distribution_container_trust_is_scoped_before_candidate_verification(self):
        script = Path('scripts/ci-distribution.sh').read_text()
        package = script.split('    package)\n', 1)[1].split('    install-check)', 1)[0]
        trust = 'git config --global --add safe.directory /repo'
        verify = 'python3 scripts/ci-distribution.py verify'
        self.assertLess(package.index(trust), package.index(verify))
        self.assertLess(package.index(verify), package.index('scripts/complete-packages.py'))
        self.assertNotRegex(script, r'safe\.directory\s+["\']?\*')

    def test_arch_pkgbuild_is_marked_as_an_intermediate_input(self):
        recipe = Path('sonante-arch/PKGBUILD').read_text()
        docs = Path('packaging/COMPLETE_PACKAGES.md').read_text()
        self.assertIn('Intermediate build recipe for the complete-package assembly pipeline.', recipe)
        self.assertIn('standalone user installer', recipe)
        self.assertIn('scripts/complete-packages.py assembles the final package', recipe)
        self.assertIn('Running `makepkg` directly produces the compiled application package input', docs)
        self.assertIn('Distribute only the assembled package.', docs)

    def test_arch_bootstrap_safely_transitions_a_preinstalled_openssl3_package(self):
        helper = Path('scripts/prepare-arch-abi-build.sh').read_text()
        package_check = helper.index('if pacman -Q openssl-3')
        owner_check = helper.index('owner="$(pacman -Qqo "$library" 2>/dev/null)"')
        remove_package = helper.index('pacman -Rdd --noconfirm openssl-3')
        pacman_probe = helper.index('pacman --version >/dev/null', remove_package)
        curl_probe = helper.index('curl --version >/dev/null', remove_package)
        snapshot_install = helper.index('pacman --config "$config" -Syyuu')

        self.assertLess(package_check, owner_check)
        self.assertLess(owner_check, remove_package)
        self.assertLess(remove_package, pacman_probe)
        self.assertLess(remove_package, curl_probe)
        self.assertLess(curl_probe, snapshot_install)
        self.assertIn('for library in /usr/lib/libssl.so.3 /usr/lib/libcrypto.so.3', helper)
        self.assertIn('[[ "$owner" != \'openssl-3\' ]]', helper)
        self.assertIn('[[ -e "$library" || -L "$library" ]]', helper)
        self.assertNotIn('--overwrite', helper)
        self.assertIn("snapshot='2026/07/24'", helper)
        self.assertIn('[[ "$libc" == \'glibc 2.43\' ]]', helper)
        self.assertIn(r'OpenSSL\ 3\.6\.', helper)

    def test_arch_snapshot_bootstrap_uses_signed_abi_snapshot(self):
        helper = Path('scripts/prepare-arch-abi-build.sh').read_text()
        package_check = helper.index('if pacman -Q openssl-3')
        owner_check = helper.index('owner="$(pacman -Qqo "$library" 2>/dev/null)"')
        remove_package = helper.index('pacman -Rdd --noconfirm openssl-3')
        snapshot_install = helper.index('pacman --config "$config" -Syyuu')

        self.assertLess(package_check, owner_check)
        self.assertLess(owner_check, remove_package)
        self.assertLess(remove_package, snapshot_install)
        self.assertNotIn('pacman -Sy --noconfirm', helper)
        self.assertIn('for library in /usr/lib/libssl.so.3 /usr/lib/libcrypto.so.3', helper)
        self.assertIn("[[ \"$owner\" != 'openssl-3' ]]", helper)
        self.assertIn('[[ -e "$library" || -L "$library" ]]', helper)
        self.assertNotIn('--overwrite', helper)
        self.assertIn("snapshot='2026/07/24'", helper)
        self.assertIn("[[ \"$libc\" == 'glibc 2.43' ]]", helper)
        self.assertIn(r'OpenSSL\ 3\.6\.', helper)

    def test_distribution_selects_the_arch_runtime_profile(self):
        script = Path('scripts/ci-distribution.sh').read_text()
        self.assertIn('if [[ $target == arch-x86_64 ]]; then features+=,arch-runtime-profile; fi', script)
        workflow = Path('.github/workflows/distribution-candidates.yml').read_text()
        self.assertIn('[[ "$TEST_IMAGE" =~ $image_pin && "$TEST_IMAGE" != "$BUILD_IMAGE" ]]', workflow)
        self.assertIn('install-check "$TARGET"', workflow)

    def test_candidate_artifacts_follow_the_distribution_phase(self):
        workflow = Path('.github/workflows/distribution-candidates.yml').read_text()
        build, diagnostics, package = workflow.split('uses: actions/upload-artifact@v4')[1:]
        for block, phase, payload in [
            (build, 'build', '/candidate.tar'),
            (package, 'package', '/delivery/'),
        ]:
            self.assertIn(f"if: inputs.phase == '{phase}'", block)
            self.assertIn(payload, block)
            self.assertIn('retention-days: 14', block)
            self.assertIn('if-no-files-found: error', block)
        self.assertIn('retention-days: 3', diagnostics)
        self.assertIn('sha256sum -- * > SHA256SUMS', workflow)

    def test_complete_artifact_uses_pinned_external_source_manifest(self):
        assembler = Path('scripts/complete-packages.py').read_text()
        docs = Path('packaging/COMPLETE_PACKAGES.md').read_text()
        self.assertIn('write_source_materials_manifest(output, list(selected_sources.values()), directory)', assembler)
        self.assertIn("'sources_by_variant'", assembler)
        self.assertIn("'source_materials':", assembler)
        self.assertIn('SOURCE-MATERIALS.json', docs)
        self.assertIn('byte lengths and SHA-256 values', docs)

    def test_candidate_source_gate_accepts_only_exact_safe_directory_in_container(self):
        script = Path('scripts/verify-candidate-source.py').resolve()
        with tempfile.TemporaryDirectory(prefix='sn-candidate-owner-') as directory:
            temporary_root = Path(directory)
            root = temporary_root / 'checkout'
            root.mkdir()
            subprocess.run(['git', 'init', '-q', str(root)], check=True)
            subprocess.run(['git', '-C', str(root), 'config', 'user.name', 'Sonante test'], check=True)
            subprocess.run(['git', '-C', str(root), 'config', 'user.email', 'test@example.invalid'], check=True)
            (root / 'package.json').write_text('{"version":"0.7.3"}\n')
            (root / 'payload.txt').write_text('candidate\n')
            subprocess.run(['git', '-C', str(root), 'add', '.'], check=True)
            subprocess.run(['git', '-C', str(root), 'commit', '-qm', 'candidate'], check=True)
            candidate = subprocess.check_output(['git', '-C', str(root), 'rev-parse', 'HEAD'], text=True).strip()
            config = temporary_root / 'gitconfig'
            config.write_text('')
            # git words "dubious ownership" per locale; the assertions read the English text.
            env = {**os.environ, 'LC_ALL': 'C', 'LANGUAGE': '', 'GIT_TEST_ASSUME_DIFFERENT_OWNER': '1',
                   'GIT_CONFIG_GLOBAL': str(config), 'GIT_CONFIG_SYSTEM': os.devnull}
            env.pop('GIT_CONFIG_COUNT', None)
            env.pop('GIT_CONFIG_PARAMETERS', None)
            args = ['python3', str(script), '--repo', str(root),
                    '--candidate-sha', candidate, '--event-sha', candidate]
            rejected = subprocess.run(args, env=env, capture_output=True, text=True)
            self.assertNotEqual(rejected.returncode, 0)
            self.assertIn('dubious ownership', rejected.stderr)

            subprocess.run(['git', 'config', '--global', '--add', 'safe.directory', str(root.resolve())],
                           env=env, check=True)
            safe_directories = subprocess.check_output(
                ['git', 'config', '--global', '--get-all', 'safe.directory'], env=env, text=True).splitlines()
            self.assertEqual(safe_directories, [str(root.resolve())])
            accepted = subprocess.run(args, env=env, capture_output=True, text=True)
            self.assertEqual(accepted.returncode, 0, accepted.stderr)

    def test_candidate_source_gate_builds_exact_checked_out_full_sha(self):
        script = Path('scripts/verify-candidate-source.py').resolve()
        with tempfile.TemporaryDirectory(prefix='sn-candidate-source-') as directory:
            root = Path(directory)
            subprocess.run(['git', 'init', '-q', str(root)], check=True)
            subprocess.run(['git', '-C', str(root), 'config', 'user.name', 'Sonante test'], check=True)
            subprocess.run(['git', '-C', str(root), 'config', 'user.email', 'test@example.invalid'], check=True)
            (root / 'package.json').write_text('{"version":"0.7.3"}\n')
            (root / 'payload.txt').write_text('first\n')
            subprocess.run(['git', '-C', str(root), 'add', '.'], check=True)
            subprocess.run(['git', '-C', str(root), 'commit', '-qm', 'first'], check=True)
            first = subprocess.check_output(['git', '-C', str(root), 'rev-parse', 'HEAD'], text=True).strip()
            (root / 'payload.txt').write_text('second\n')
            subprocess.run(['git', '-C', str(root), 'commit', '-qam', 'second'], check=True)
            second = subprocess.check_output(['git', '-C', str(root), 'rev-parse', 'HEAD'], text=True).strip()
            subprocess.run(['git', '-C', str(root), 'checkout', '-q', '-b', 'divergent', first], check=True)
            (root / 'divergent.txt').write_text('divergent\n')
            subprocess.run(['git', '-C', str(root), 'add', '.'], check=True)
            subprocess.run(['git', '-C', str(root), 'commit', '-qm', 'divergent'], check=True)
            divergent = subprocess.check_output(['git', '-C', str(root), 'rev-parse', 'HEAD'], text=True).strip()
            def verify(candidate, event):
                return subprocess.run(['python3', str(script), '--repo', str(root),
                                       '--candidate-sha', candidate, '--event-sha', event], capture_output=True)

            # The ancestor commit exists, but a different checked-out tree
            # must never be accepted as the candidate build input.
            self.assertNotEqual(verify(first, second).returncode, 0)
            self.assertNotEqual(verify(first[:12], second).returncode, 0)
            self.assertNotEqual(verify('0' * 40, second).returncode, 0)
            self.assertNotEqual(verify(divergent, second).returncode, 0)

            # Match the workflow: explicitly check out the selected candidate
            # and retain history for the event-branch ancestry check.
            subprocess.run(['git', '-C', str(root), 'checkout', '-q', '--detach', first], check=True)
            self.assertEqual(verify(first, second).returncode, 0)
            self.assertNotEqual(verify(first, '0' * 40).returncode, 0)
            subprocess.run(['git', '-C', str(root), 'checkout', '-q', '--detach', second], check=True)
            self.assertNotEqual(verify(second, divergent).returncode, 0)

            # A requested SHA absent from the repository is rejected.
            self.assertNotEqual(verify('1' * 40, second).returncode, 0)
            subprocess.run(['git', '-C', str(root), 'checkout', '-q', '--detach', second], check=True)
            (root / 'untracked.txt').write_text('dirty\n')
            self.assertNotEqual(verify(second, second).returncode, 0)
            (root / 'untracked.txt').unlink()

            subprocess.run(['git', '-C', str(root), 'checkout', '-q', '--detach', second], check=True)
            (root / 'package.json').write_text('{"version":"0.7.3-dev"}\n')
            subprocess.run(['git', '-C', str(root), 'add', 'package.json'], check=True)
            subprocess.run(['git', '-C', str(root), 'commit', '-qm', 'stale candidate version'], check=True)
            stale = subprocess.check_output(['git', '-C', str(root), 'rev-parse', 'HEAD'], text=True).strip()
            rejected_version = verify(stale, stale)
            self.assertNotEqual(rejected_version.returncode, 0)
            self.assertIn(b'unsupported stable product version: 0.7.3-dev', rejected_version.stderr)

    def test_versions_and_runtime_contract(self):
        subprocess.run(['node', 'scripts/verify-packaging.mjs'], check=True)
        cfg = json.loads(Path('src-tauri/tauri.conf.json').read_text())
        for fmt in ['deb', 'rpm']:
            self.assertIn('xdg-desktop-portal', cfg['bundle']['linux'][fmt]['depends'])
            self.assertIn('xdg-desktop-portal-gtk', cfg['bundle']['linux'][fmt]['recommends'])
        self.assertIn('libwebkit2gtk-4.1-0 (>= 2.40)', cfg['bundle']['linux']['deb']['depends'])
        self.assertIn('(webkit2gtk4.1 >= 2.40)', cfg['bundle']['linux']['rpm']['depends'])

    def test_distribution_install_check_verifies_runtime_and_application_loader(self):
        script = Path('scripts/ci-distribution.sh').read_text().split('    install-check)\n', 1)[1]
        self.assertIn('grep -F SONANTE_RUNTIME_UNTRUSTED', script)
        self.assertIn('scripts/ci-distribution.py installed "/$runtime"', script)
        self.assertIn('ldd /usr/bin/sonante', script)
        self.assertIn("! grep -F 'not found'", script)

    def test_about_and_update_checker_use_the_installed_version_contract(self):
        about = Path('src/components/AboutModal.tsx').read_text()
        update_checker = Path('src-tauri/src/update_checker.rs').read_text()
        self.assertIn('updateCheckerService.getAppVersion()', about)
        self.assertIn('{t("about.version", { version: installedVersion })}', about)
        self.assertNotRegex(about, r'\b(?:v)?\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?\b')
        self.assertIn('app.package_info().version.to_string()', update_checker)
        self.assertIn('!cfg!(debug_assertions)', update_checker)
        self.assertIn('updateCheckerService.check(true)', about)

    def test_rpm_webkit_header_structure(self):
        rpm_inspect.validate('(webkit2gtk4.1 >= 2.40)\t0\t\nmpd\t0\t\n')
        for row in [
            'webkit2gtk4.1 >= 2.40\t0\t',  # actual broken Tauri artifact
            'webkit2gtk4.1\t0\t',
            '(webkit2gtk4.1 >= 2.38)\t0\t',
            '(webkit2gtk4.1 >= 2.40)\t12\t2.40',
            '(webkit2gtk4.1 >= 2.40)\t0\t2.40',
            '(webkit2gtk4.1 >= 2.40 or other)\t0\t',
            '',
        ]:
            with self.subTest(row=row), self.assertRaises(ValueError):
                rpm_inspect.validate(row)

    def test_gpl_license_and_third_party_notices(self):
        license_bytes = Path('LICENSE').read_bytes()
        # Verbatim GNU GPLv3 text from https://www.gnu.org/licenses/gpl-3.0.txt.
        self.assertEqual(hashlib.sha256(license_bytes).hexdigest(),
                         '3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986')
        authors = Path('AUTHORS').read_text()
        for value in ['Tiago Alam', 'original author', 'Copyright 2026 Tiago Alam',
                      'https://github.com/tiagoalam/Sonante']:
            self.assertIn(value, authors)
        notices = Path('THIRD_PARTY_NOTICES').read_text()
        for value in ['ISC License', 'Lucide Icons and Contributors', 'Cole Bemis',
                      'MPL-2.0', 'MIT License', 'scarletbook-pcm 0.5.7',
                      'MIT OR Apache-2.0', 'The scarletbook-rs authors']:
            self.assertIn(value, notices)
        self.assertIn('GPL-3.0-only', Path('packaging/debian-copyright').read_text())

    def test_native_packages_include_license_payload(self):
        cfg = json.loads(Path('src-tauri/tauri.conf.json').read_text())
        self.assertEqual(cfg['bundle']['license'], 'GPL-3.0-only')
        self.assertEqual(cfg['bundle']['licenseFile'], '../LICENSE')
        for fmt, folder in [('deb', 'doc'), ('rpm', 'licenses')]:
            files = cfg['bundle']['linux'][fmt]['files']
            self.assertEqual(files[f'/usr/share/{folder}/sonante/LICENSE'], '../LICENSE')
            for name in ['AUTHORS', 'THIRD_PARTY_NOTICES']:
                self.assertEqual(files[f'/usr/share/doc/sonante/{name}'], f'../{name}')
            for source in files.values():
                self.assertTrue((Path('src-tauri') / source).is_file(), source)
        self.assertEqual(cfg['bundle']['linux']['deb']['files']['/usr/share/doc/sonante/copyright'],
                         '../packaging/debian-copyright')

    def test_arch_package_installs_license_and_notices(self):
        # Execute only package(), using a synthetic built tree; never run build().
        recipe = Path('sonante-arch/PKGBUILD').resolve()
        with tempfile.TemporaryDirectory(prefix='sn-license-') as directory:
            root = Path(directory)
            source = root / 'src' / 'sonante'
            for name in ['src-tauri/target/release/sonante', 'src-tauri/icons/32x32.png',
                         'src-tauri/icons/128x128.png', 'src-tauri/icons/128x128@2x.png',
                         'src-tauri/icons/icon.png', 'README.md']:
                path = source / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b'fixture')
            for name in ['LICENSE', 'AUTHORS', 'THIRD_PARTY_NOTICES']:
                (source / name).write_bytes(Path(name).read_bytes())
            (root / 'src' / 'sonante.desktop').write_bytes(Path('sonante-arch/sonante.desktop').read_bytes())
            result = subprocess.check_output([
                'bash', '-c', 'source "$1"\nprintf "%s\\n" "${license[@]}"\npackage',
                'license-test', str(recipe),
            ], env={**os.environ, 'srcdir': str(root / 'src'), 'pkgdir': str(root / 'pkg')}, text=True)
            self.assertEqual(result.strip(), 'GPL-3.0-only')
            for name, folder in [('LICENSE', 'licenses'), ('AUTHORS', 'doc'), ('THIRD_PARTY_NOTICES', 'doc')]:
                installed = root / 'pkg' / 'usr' / 'share' / folder / 'sonante' / name
                self.assertEqual(installed.read_bytes(), Path(name).read_bytes())
                self.assertEqual(installed.stat().st_mode & 0o777, 0o644)

    def test_package_inspection_checks_verbatim_deb_license(self):
        inspect = Path('scripts/inspect-packages.sh').resolve()
        with tempfile.TemporaryDirectory(prefix='sn-license-inspect-') as directory:
            root = Path(directory)
            for fmt, extension in [('deb', 'deb'), ('rpm', 'rpm')]:
                path = root / 'src-tauri' / 'target' / 'release' / 'bundle' / fmt / f'fixture.{extension}'
                path.parent.mkdir(parents=True)
                path.touch()
            (root / 'LICENSE').write_bytes(Path('LICENSE').read_bytes())
            (root / 'packaging').mkdir()
            copyright_text = Path('packaging/debian-copyright').read_bytes()
            (root / 'packaging' / 'debian-copyright').write_bytes(copyright_text)
            archive = root / 'data.tar'
            def write_archive(payload):
                with tarfile.open(archive, 'w') as stream:
                    for name, content in [('usr/share/doc/sonante/LICENSE', payload),
                                          ('usr/share/doc/sonante/copyright', copyright_text)]:
                        entry = tarfile.TarInfo(name)  # Tauri uses paths without a ./ prefix.
                        entry.size = len(content)
                        stream.addfile(entry, io.BytesIO(content))
                    for name in ['usr/bin/sonante', 'usr/share/applications/sonante.desktop',
                                 'usr/share/icons/hicolor/icon.png', 'usr/share/doc/sonante/AUTHORS',
                                 'usr/share/doc/sonante/THIRD_PARTY_NOTICES']:
                        stream.addfile(tarfile.TarInfo(name), io.BytesIO())
            fake = root / 'tools'
            fake.mkdir()
            contents = 'usr/bin/sonante\nusr/share/applications/sonante.desktop\nusr/share/icons/hicolor/icon.png\nusr/share/licenses/sonante/LICENSE\nusr/share/doc/sonante/AUTHORS\nusr/share/doc/sonante/THIRD_PARTY_NOTICES'
            deb_dependencies = 'alsa-utils, xdg-utils, xdg-desktop-portal, libasound2, libssl3, libxss1'
            rpm_dependencies = 'alsa-utils\nxdg-utils\nxdg-desktop-portal\nalsa-lib\nopenssl-libs\nlibssl.so.3()(64bit)\nlibXss.so.1()(64bit)'
            tool = f'''#!/usr/bin/env python3
import os, pathlib, sys
args = sys.argv[1:]
mode = os.environ.get('WEBKIT_FIXTURE', 'valid')
deb_webkit = {{'valid': 'libwebkit2gtk-4.1-0 (>= 2.40)', 'bare': 'libwebkit2gtk-4.1-0', 'old': 'libwebkit2gtk-4.1-0 (>= 2.38)', 'missing': ''}}
rpm_webkit = {{'valid': '(webkit2gtk4.1 >= 2.40)', 'literal': 'webkit2gtk4.1 >= 2.40', 'bare': 'webkit2gtk4.1', 'old': 'webkit2gtk4.1 >= 2.38', 'missing': ''}}
if args[0] == '--fsys-tarfile': sys.stdout.buffer.write(pathlib.Path({str(archive)!r}).read_bytes())
elif args[0] in ('-I', '-c', '-K', '-qip'): pass
elif args[0] == '-qlp': print({contents!r})
elif 'Depends' in args: print({deb_dependencies!r} + ', ' + deb_webkit[mode.removeprefix('deb-') if mode.startswith('deb-') else 'valid'])
elif any('REQUIRENAME' in arg for arg in args):
    key = mode.removeprefix('rpm-') if mode.startswith('rpm-') else 'valid'
    if key != 'missing': print(rpm_webkit[key] + '\\t0\\t')
elif '--requires' in args: print({rpm_dependencies!r} + '\\n' + rpm_webkit[mode.removeprefix('rpm-') if mode.startswith('rpm-') else 'valid'])
elif 'Version' in args or '%{{VERSION}}' in args: print('0.4.9')
elif 'Architecture' in args: print('amd64')
elif '%{{ARCH}}' in args: print('x86_64')
elif '%{{LICENSE}}' in args: print('GPL-3.0-only')
else: raise SystemExit(2)
'''
            for name in ['dpkg-deb', 'rpm']:
                path = fake / name
                path.write_text(tool)
                path.chmod(0o700)
            env = {**os.environ, 'PATH': f'{fake}:{os.environ["PATH"]}'}
            write_archive(Path('LICENSE').read_bytes())
            accepted = subprocess.run(['bash', str(inspect), '0.4.9'], cwd=root,
                                      env=env, capture_output=True)
            self.assertEqual(accepted.returncode, 0, accepted.stderr.decode())
            for fmt in ['deb', 'rpm']:
                for mode in (['bare', 'old', 'missing', 'literal'] if fmt == 'rpm' else ['bare', 'old', 'missing']):
                    with self.subTest(format=fmt, requirement=mode):
                        rejected = subprocess.run(['bash', str(inspect), '0.4.9'], cwd=root,
                                                  env={**env, 'WEBKIT_FIXTURE': f'{fmt}-{mode}'},
                                                  capture_output=True)
                        self.assertNotEqual(rejected.returncode, 0)
            write_archive(b'incomplete license')
            rejected = subprocess.run(['bash', str(inspect), '0.4.9'], cwd=root,
                                      env=env, capture_output=True)
            self.assertNotEqual(rejected.returncode, 0)

    def test_webp_loader_is_optional_in_all_packages(self):
        loader = 'webp-pixbuf-loader'
        cfg = json.loads(Path('src-tauri/tauri.conf.json').read_text())
        for fmt in ['deb', 'rpm']:
            with self.subTest(format=fmt):
                package = cfg['bundle']['linux'][fmt]
                self.assertEqual(package['recommends'].count(loader), 1)
                self.assertNotIn(loader, package['depends'])

        metadata = subprocess.check_output([
            'bash', '-c',
            'source sonante-arch/PKGBUILD\n'
            'printf "required:%s\\n" "${depends[@]}" "${makedepends[@]}"\n'
            'printf "optional:%s\\n" "${optdepends[@]}"',
        ], text=True)
        entries = [line.partition(':') for line in metadata.splitlines()]
        required = [value for kind, _, value in entries if kind == 'required']
        optional = [value.split(':', 1)[0] for kind, _, value in entries if kind == 'optional']
        self.assertTrue(required)
        self.assertNotIn(loader, required)
        self.assertEqual(optional.count(loader), 1)

    def test_release_tag_mismatch_is_refused(self):
        result = subprocess.run(['node', 'scripts/verify-packaging.mjs'], env={**os.environ, 'RELEASE_TAG': 'v9.9.9'}, capture_output=True)
        self.assertNotEqual(result.returncode, 0)

    def test_rpm_uses_sonames_and_versioned_symbols(self):
        dynamic = ' (NEEDED) Shared library: [libssl.so.3]\n (NEEDED) Shared library: [libc.so.6]'
        versions = ' File: libc.so.6 Cnt: 2\n Name: GLIBC_2.35 Flags: none\n File: libssl.so.3 Cnt: 1\n Name: OPENSSL_3.0.0 Flags: none'
        self.assertEqual(rpm_deps.requirements(dynamic, versions), ['libc.so.6()(64bit)', 'libc.so.6(GLIBC_2.35)(64bit)', 'libssl.so.3()(64bit)', 'libssl.so.3(OPENSSL_3.0.0)(64bit)'])
        with self.assertRaises(ValueError):
            rpm_deps.requirements('', '')

    def test_scripts_parse_and_desktop_is_valid(self):
        for script in ['scripts/inspect-elf.sh', 'scripts/inspect-packages.sh', 'scripts/prepare-arch-ci.sh', 'sonante-arch/PKGBUILD']:
            subprocess.run(['bash', '-n', script], check=True)
        subprocess.run(['desktop-file-validate', 'sonante-arch/sonante.desktop'], check=True)

    def test_arch_refuses_mislabeled_committed_source(self):
        with tempfile.TemporaryDirectory(prefix='sn-pkg-') as directory:
            root = Path(directory)
            archive = root / 'old-source.tar'
            payload = b'{"version":"0.0.0"}'
            with tarfile.open(archive, 'w') as stream:
                entry = tarfile.TarInfo('sonante/package.json')
                entry.size = len(payload)
                stream.addfile(entry, io.BytesIO(payload))
            fake_git = root / 'git'
            fake_git.write_text(f'#!/bin/sh\ncase \" $* \" in *\" status \"*) exit 0;; esac\nexec cat {shlex.quote(str(archive))}\n')
            fake_git.chmod(0o700)
            result = subprocess.run(['bash', 'scripts/prepare-arch-ci.sh', str(root / 'stage')],
                                    env={**os.environ, 'PATH': f'{root}:{os.environ["PATH"]}'}, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('refusing mislabeled Arch package', result.stderr)
            self.assertFalse((root / 'stage' / 'PKGBUILD').exists())

    def arch_checkout(self, root):
        checkout = root / 'checkout'
        checkout.mkdir()
        for name, content in {
            'package.json': '{"version":"0.5.4"}',
            'src/source.rs': 'original source\n',
            '.gitignore': '/dist/\n/target/\n',
            'sonante-arch/PKGBUILD': Path('sonante-arch/PKGBUILD').read_text(),
            'sonante-arch/sonante.desktop': Path('sonante-arch/sonante.desktop').read_text(),
        }.items():
            path = checkout / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
        env = {**os.environ, 'GIT_CONFIG_SYSTEM': os.devnull,
               'GIT_CONFIG_GLOBAL': os.devnull, 'GIT_CONFIG_COUNT': '0',
               'GIT_AUTHOR_NAME': 'Fixture', 'GIT_AUTHOR_EMAIL': 'fixture@example.invalid',
               'GIT_COMMITTER_NAME': 'Fixture', 'GIT_COMMITTER_EMAIL': 'fixture@example.invalid'}
        env.pop('GIT_CONFIG_PARAMETERS', None)
        for args in [['init', '-q'], ['add', '.'],
                     ['-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgSign=false',
                      'commit', '-qm', 'Synthetic packaging fixture']]:
            subprocess.run(['git', *args], cwd=checkout, env=env, check=True, capture_output=True)
        return checkout, env

    def test_arch_refuses_tracked_changes_without_version_bump(self):
        script = Path('scripts/prepare-arch-ci.sh').resolve()
        for change in ['unstaged', 'staged', 'deleted']:
            with self.subTest(change=change), tempfile.TemporaryDirectory(prefix='sn-arch-dirty-') as directory:
                root = Path(directory)
                checkout, env = self.arch_checkout(root)
                source = checkout / 'src/source.rs'
                if change == 'deleted':
                    source.unlink()
                else:
                    source.write_text('updated source\n')
                if change == 'staged':
                    subprocess.run(['git', 'add', 'src/source.rs'], cwd=checkout, env=env, check=True)
                stage = root / 'stage'
                result = subprocess.run(['bash', str(script), str(stage)], cwd=checkout,
                                        env=env, capture_output=True, text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('refusing incomplete Arch package source', result.stderr)
                self.assertFalse(stage.exists())
                self.assertEqual(json.loads((checkout / 'package.json').read_text())['version'], '0.5.4')

    def test_arch_refuses_untracked_source_before_creating_inputs(self):
        script = Path('scripts/prepare-arch-ci.sh').resolve()
        with tempfile.TemporaryDirectory(prefix='sn-arch-new-') as directory:
            root = Path(directory)
            checkout, env = self.arch_checkout(root)
            new_source = checkout / 'src/new-module/source.rs'
            new_source.parent.mkdir()
            new_source.write_text('new accepted source\n')
            stage = root / 'stage'
            result = subprocess.run(['bash', str(script), str(stage)], cwd=checkout,
                                    env=env, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('refusing incomplete Arch package source', result.stderr)
            self.assertFalse(stage.exists())
            self.assertEqual(new_source.read_text(), 'new accepted source\n')

    def test_arch_accepts_clean_source_with_ignored_build_output(self):
        script = Path('scripts/prepare-arch-ci.sh').resolve()
        with tempfile.TemporaryDirectory(prefix='sn-arch-clean-') as directory:
            root = Path(directory)
            checkout, env = self.arch_checkout(root)
            ignored = checkout / 'dist/index.html'
            ignored.parent.mkdir()
            ignored.write_text('generated assets are rebuilt by makepkg\n')
            stage = root / 'stage'
            subprocess.run(['bash', str(script), str(stage)], cwd=checkout, env=env,
                           check=True, capture_output=True)
            with tarfile.open(stage / 'sonante-source.tar') as archive:
                self.assertEqual(archive.extractfile('sonante/src/source.rs').read(), b'original source\n')
                self.assertNotIn('sonante/dist/index.html', archive.getnames())
            self.assertEqual(ignored.read_text(), 'generated assets are rebuilt by makepkg\n')

    def test_arch_git_status_failure_is_fatal_before_creating_inputs(self):
        script = Path('scripts/prepare-arch-ci.sh').resolve()
        with tempfile.TemporaryDirectory(prefix='sn-arch-status-') as directory:
            root = Path(directory)
            checkout, env = self.arch_checkout(root)
            fake = root / 'fake-bin'
            fake.mkdir()
            git = fake / 'git'
            git.write_text('#!/bin/sh\necho "Synthetic status failure" >&2\nexit 77\n')
            git.chmod(0o700)
            stage = root / 'stage'
            result = subprocess.run(['bash', str(script), str(stage)], cwd=checkout,
                                    env={**env, 'PATH': f'{fake}:{env["PATH"]}'}, capture_output=True)
            self.assertEqual(result.returncode, 77)
            self.assertFalse(stage.exists())

    def test_arch_archive_trust_is_scoped_to_exact_checkout(self):
        with tempfile.TemporaryDirectory(prefix='sn-arch-owner-') as directory:
            root = Path(directory)
            checkout, fixture_env = self.arch_checkout(root)
            script = Path('scripts/prepare-arch-ci.sh').resolve()
            config = root / 'gitconfig'
            config.write_text('')
            # git words "dubious ownership" per locale; the assertions read the English text.
            env = {**fixture_env, 'LC_ALL': 'C', 'LANGUAGE': '', 'GIT_TEST_ASSUME_DIFFERENT_OWNER': '1',
                   'GIT_CONFIG_GLOBAL': str(config), 'GIT_CONFIG_SYSTEM': os.devnull,
                   'GIT_CONFIG_COUNT': '0'}
            env.pop('GIT_CONFIG_PARAMETERS', None)
            archive_command = ['archive', '--format=tar', '--prefix=sonante/', 'HEAD']
            refused = subprocess.run(['git', *archive_command], cwd=checkout, env=env, capture_output=True)
            self.assertNotEqual(refused.returncode, 0)
            self.assertIn(b'dubious ownership', refused.stderr)

            stage = root / 'stage'
            subprocess.run(['bash', str(script), str(stage)],
                           cwd=checkout, env=env, check=True, capture_output=True)
            expected = subprocess.check_output(
                ['git', '-c', f'safe.directory={checkout.resolve()}', *archive_command], cwd=checkout, env=env)
            source = stage / 'sonante-source.tar'
            self.assertEqual(source.read_bytes(), expected)
            self.assertEqual(stage.stat().st_mode & 0o777, 0o700)
            desktop = stage / 'sonante.desktop'
            self.assertEqual(desktop.read_bytes(), Path('sonante-arch/sonante.desktop').read_bytes())
            recipe = (stage / 'PKGBUILD').read_text()
            self.assertTrue(recipe.startswith(Path('sonante-arch/PKGBUILD').read_text()))
            self.assertIn("source=('sonante-source.tar' 'sonante.desktop')", recipe)
            hashes = [hashlib.sha256(path.read_bytes()).hexdigest() for path in [source, desktop]]
            self.assertTrue(recipe.endswith(f'sha256sums=("{hashes[0]}" "{hashes[1]}")\n'))

            still_refused = subprocess.run(['git', *archive_command], cwd=checkout, env=env, capture_output=True)
            self.assertNotEqual(still_refused.returncode, 0)
            self.assertIn(b'dubious ownership', still_refused.stderr)
            self.assertEqual(config.read_text(), '')

    def test_glibc_ceiling_rejects_newer_or_unclassified_symbols(self):
        with tempfile.TemporaryDirectory(prefix='sn-abi-') as directory:
            root = Path(directory)
            binary = root / 'unexecuted-binary'
            binary.touch()
            fake_readelf = root / 'readelf'
            for symbol, success in [('GLIBC_2.35', True), ('GLIBC_2.36', False), ('GLIBC_ABI_DT_RELR', False)]:
                fake_readelf.write_text(f'#!/bin/sh\nprintf "%s\\n" {symbol}\n')
                fake_readelf.chmod(0o700)
                result = subprocess.run(['bash', 'scripts/inspect-elf.sh', str(binary), '2.35'],
                                        env={**os.environ, 'PATH': f'{root}:{os.environ["PATH"]}'}, capture_output=True)
                self.assertEqual(result.returncode == 0, success, symbol)

    def test_inspect_elf_requires_openssl3_only_when_the_profile_requests_it(self):
        with tempfile.TemporaryDirectory(prefix='sn-openssl-elf-') as directory:
            root = Path(directory)
            binary = root / 'unexecuted-binary'
            binary.touch()
            fake_readelf = root / 'readelf'
            fake_readelf.write_text(
                '#!/bin/sh\n'
                'if [ "$1" = "-d" ]; then printf "%s\\n" "$FAKE_NEEDED"; '
                'else printf "%s\\n" "$FAKE_VERSIONS"; fi\n')
            fake_readelf.chmod(0o700)
            environment = {**os.environ, 'PATH': f'{root}:{os.environ["PATH"]}',
                           'FAKE_VERSIONS': 'GLIBC_2.35 OPENSSL_3.0.0',
                           'FAKE_NEEDED': '(NEEDED) [libssl.so.3] (NEEDED) [libcrypto.so.3]'}
            accepted = subprocess.run(['bash', 'scripts/inspect-elf.sh', str(binary), '2.35', 'openssl3'],
                                      env=environment, capture_output=True, text=True)
            self.assertEqual(accepted.returncode, 0, accepted.stderr)

            environment['FAKE_NEEDED'] = '(NEEDED) [libssl.so.4] (NEEDED) [libcrypto.so.4]'
            rejected = subprocess.run(['bash', 'scripts/inspect-elf.sh', str(binary), '2.35', 'openssl3'],
                                      env=environment, capture_output=True, text=True)
            self.assertNotEqual(rejected.returncode, 0)
            self.assertIn('Expected OpenSSL 3 SONAME pair', rejected.stderr)

    def test_public_development_ci_keeps_validation_separate_from_distribution(self):
        ci = Path('.github/workflows/ci.yml').read_text()
        for check in ['npm run test:frontend', 'cargo test', 'cargo check', '--locked',
                      'verify-packaging.mjs', '*packaging_test.py', '-k manifest_contract']:
            self.assertIn(check, ci)
        self.assertNotIn('actions/upload-artifact', ci)
        workflow = Path('.github/workflows/distribution-candidates.yml').read_text()
        self.assertIn('workflow_dispatch:', workflow)
        self.assertNotRegex(workflow, r'contents:\s*write|gh release|actions/create-release')


if __name__ == '__main__':
    unittest.main()
