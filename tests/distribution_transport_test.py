import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / 'scripts/fetch-distribution-inputs.sh'
DIGEST = hashlib.sha256(b'archive').hexdigest()

# The mock checks the URL and header without using a real credential or network.
CURL = r'''#!/usr/bin/env bash
set -eu
[[ ! ${GH_TOKEN+x} ]]
url=${!#}
args=("$@")
output=''
for ((i=0;i<$#;i++)); do
    if [[ ${args[i]} == --output ]]; then output=${args[i+1]}; fi
done
printf '%s\n' "$url" >> "$CALLS"
case $url in
    https://api.github.com/repos/example/sonante/releases/assets/42)
        [[ " $* " != *" --location "* && $(cat) == "Authorization: Bearer $EXPECTED_TOKEN" ]]
        printf '302\n%s' "$REDIRECT"
        ;;
    https://release-assets.githubusercontent.com/signed|https://example.org/input.tar)
        [[ " $* " != *" --header "* ]]
        printf archive > "$output"
        [[ $url == https://example.org/* ]] || printf 200
        ;;
    *) exit 90 ;;
esac
'''


class DistributionTransportTest(unittest.TestCase):
    def fetch(self, **overrides):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            mock = root / 'curl'
            mock.write_text(CURL)
            mock.chmod(0o755)
            calls = root / 'calls'
            calls.touch()
            env = dict(os.environ, PATH=f'{root}:{os.environ["PATH"]}',
                       CALLS=str(calls), GITHUB_REPOSITORY='example/sonante',
                       GH_TOKEN='synthetic_token', EXPECTED_TOKEN='synthetic_token', INPUT_ASSET_ID='42',
                       INPUT_URL='', INPUT_SHA=DIGEST,
                       REDIRECT='https://release-assets.githubusercontent.com/signed')
            env.update(overrides)
            run = subprocess.run(['bash', SCRIPT, root / 'input.tar'], env=env,
                                 capture_output=True, text=True)
            self.assertNotIn('synthetic_token', run.stdout + run.stderr)
            return run, calls.read_text().splitlines()

    def test_authenticated_asset_redirect_uses_an_unauthenticated_second_request(self):
        run, calls = self.fetch()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(calls, [
            'https://api.github.com/repos/example/sonante/releases/assets/42',
            'https://release-assets.githubusercontent.com/signed',
        ])

    def test_opaque_token_formats_are_accepted(self):
        for token in ('ghs_synthetic_token', 'ghs_synthetic.payload.signature'):
            with self.subTest(token_format='jwt' if '.' in token else 'legacy'):
                run, calls = self.fetch(GH_TOKEN=token, EXPECTED_TOKEN=token)
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(len(calls), 2)
                self.assertNotIn(token, run.stdout + run.stderr)

    def test_public_https_download_still_works(self):
        run, calls = self.fetch(INPUT_ASSET_ID='', INPUT_URL='https://example.org/input.tar')
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(calls, ['https://example.org/input.tar'])

    def test_wrong_digest_fails(self):
        run, calls = self.fetch(INPUT_SHA='0' * 64)
        self.assertNotEqual(run.returncode, 0)
        self.assertEqual(len(calls), 2)

    def test_destination_and_input_validation(self):
        for redirect in ('https://example.org/asset',
                         'https://release-assets.githubusercontent.com.example.org/signed',
                         'http://release-assets.githubusercontent.com/signed',
                         'https://release-assets.githubusercontent.com@elsewhere.example/signed'):
            with self.subTest(redirect=redirect):
                run, calls = self.fetch(REDIRECT=redirect)
                self.assertNotEqual(run.returncode, 0)
                self.assertEqual(len(calls), 1)
        for overrides in ({'INPUT_ASSET_ID': '42/../../elsewhere'},
                          {'GITHUB_REPOSITORY': 'example/..'},
                          {'INPUT_URL': 'https://example.org/input.tar'},
                          {'GH_TOKEN': ''},
                          {'GH_TOKEN': 'token with spaces'},
                          {'GH_TOKEN': 'token\r\nInjected: yes'}):
            with self.subTest(overrides=overrides):
                run, calls = self.fetch(**overrides)
                self.assertNotEqual(run.returncode, 0)
                self.assertEqual(calls, [])
