import test from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('../scripts/test-local.sh', import.meta.url));

function expectedOpenSsl3Dirs() {
  const pkgVersion = spawnSync('pkg-config', ['--modversion', 'openssl'], { encoding: 'utf8' });
  if (pkgVersion.status === 0 && /^3\./u.test(pkgVersion.stdout.trim())) {
    const libDir = spawnSync('pkg-config', ['--variable=libdir', 'openssl'], { encoding: 'utf8' }).stdout.trim();
    const includeDir = spawnSync('pkg-config', ['--variable=includedir', 'openssl'], { encoding: 'utf8' }).stdout.trim();
    if (existsSync(join(libDir, 'libssl.so')) && existsSync(join(libDir, 'libcrypto.so'))
      && existsSync(join(includeDir, 'openssl', 'opensslv.h'))) return { libDir, includeDir };
  }
  if (existsSync('/usr/lib/openssl-3/libssl.so') && existsSync('/usr/lib/openssl-3/libcrypto.so')
    && existsSync('/usr/include/openssl-3/openssl/opensslv.h')) {
    return { libDir: '/usr/lib/openssl-3', includeDir: '/usr/include/openssl-3' };
  }
  return null;
}

function sandbox() {
  const root = mkdtempSync(join(tmpdir(), 'sonante-runner-test-'));
  chmodSync(root, 0o700);
  const bin = join(root, 'bin');
  mkdirSync(bin, { mode: 0o700 });
  const log = join(root, 'commands.log');
  const observedRoot = join(root, 'rust-root.txt');
  writeFileSync(join(bin, 'npm'), `#!/usr/bin/env bash
set -eu
printf 'npm:%s\\n' "$*" >> "$TEST_LOCAL_RUN_LOG"
if [[ \${FAKE_NPM_FAIL:-} == "$*" ]]; then exit \${FAKE_EXIT_CODE:-37}; fi
`);
  writeFileSync(join(bin, 'cargo'), `#!/usr/bin/env bash
set -eu
printf 'cargo|net=%s|%s|%s|' "\${CARGO_NET_OFFLINE:-unset}" "$OPENSSL_LIB_DIR" "$OPENSSL_INCLUDE_DIR" >> "$TEST_LOCAL_RUN_LOG"
printf '%s ' "$@" >> "$TEST_LOCAL_RUN_LOG"
printf '\\n' >> "$TEST_LOCAL_RUN_LOG"
for path in "$FF04_I1A_OWN_FIXTURES" "$FF04_OFFER_OWN_FIXTURES" "$FF06_I1A_OWN_FIXTURES"; do
  [[ -d "$path" && ! -L "$path" && $(stat -c '%a' "$path") == 700 ]]
done
printf '%s\\n' "$(dirname "$FF04_I1A_OWN_FIXTURES")" > "$TEST_LOCAL_OBSERVED_ROOT"
mkdir "$FF04_I1A_OWN_FIXTURES/synthetic-case"
printf 'synthetic evidence\\n' > "$FF04_I1A_OWN_FIXTURES/synthetic-case/evidence.txt"
exit \${FAKE_CARGO_EXIT:-0}
`);
  writeFileSync(join(bin, 'gradle'), `#!/usr/bin/env bash
set -eu
printf 'gradle:%s\\n' "$*" >> "$TEST_LOCAL_RUN_LOG"
`);
  for (const command of ['npm', 'cargo', 'gradle']) chmodSync(join(bin, command), 0o700);
  return { root, bin, log, observedRoot };
}

function run(box, args, extra = {}) {
  return spawnSync('bash', [script, ...args], {
    cwd: fileURLToPath(new URL('..', import.meta.url)),
    encoding: 'utf8',
    env: {
      ...process.env,
      PATH: `${box.bin}:/usr/bin:/bin`,
      TEST_LOCAL_RUN_LOG: box.log,
      TEST_LOCAL_OBSERVED_ROOT: box.observedRoot,
      ...extra,
    },
    timeout: 20_000,
  });
}

function cleanup(box) { rmSync(box.root, { recursive: true, force: true }); }
function log(box) { return existsSync(box.log) ? readFileSync(box.log, 'utf8').trim().split('\n') : []; }

test('Rust mode provisions exclusive mode-0700 fixtures and removes only its own root after success', () => {
  const openssl = expectedOpenSsl3Dirs();
  assert.ok(openssl, 'OpenSSL 3 development files must be available');
  const box = sandbox();
  try {
    const result = run(box, ['rust', '--', 'synthetic_filter', '--', '--exact']);
    assert.equal(result.status, 0, result.stderr);
    const root = readFileSync(box.observedRoot, 'utf8').trim();
    assert.match(root, /^\/tmp\/sonante-rust-fixtures\.[0-9]+\.[A-Za-z0-9]{8}$/u);
    assert.equal(existsSync(root), false);
    assert.ok(log(box)[0].startsWith(`cargo|net=true|${openssl.libDir}|${openssl.includeDir}|test --manifest-path src-tauri/Cargo.toml --locked --offline synthetic_filter -- --exact`));
    assert.match(result.stdout, /Removed this run’s private Rust fixture root/u);
  } finally { cleanup(box); }
});

test('Rust failure propagates its status and retains private fixture evidence', () => {
  const box = sandbox();
  let root;
  try {
    const result = run(box, ['rust'], { FAKE_CARGO_EXIT: '47' });
    assert.equal(result.status, 47, result.stderr);
    root = readFileSync(box.observedRoot, 'utf8').trim();
    assert.equal(existsSync(join(root, 'recovery/synthetic-case/evidence.txt')), true);
    assert.equal(result.stderr.includes(root), true);
  } finally {
    if (root && existsSync(root)) rmSync(root, { recursive: true, force: true });
    cleanup(box);
  }
});

test('--keep-fixtures retains the root on successful Rust validation', () => {
  const box = sandbox();
  let root;
  try {
    const result = run(box, ['--keep-fixtures', 'rust']);
    assert.equal(result.status, 0, result.stderr);
    root = readFileSync(box.observedRoot, 'utf8').trim();
    assert.equal(existsSync(join(root, 'availability')), true);
    assert.match(result.stdout, /evidence retained at/u);
  } finally {
    if (root && existsSync(root)) rmSync(root, { recursive: true, force: true });
    cleanup(box);
  }
});

test('pre-set fixture variables are refused before running Cargo', () => {
  const box = sandbox();
  try {
    const result = run(box, ['rust'], { FF04_I1A_OWN_FIXTURES: '/home/testuser/Music' });
    assert.equal(result.status, 2);
    assert.match(result.stderr, /refusing pre-set FF04_I1A_OWN_FIXTURES/u);
    assert.deepEqual(log(box), []);
    assert.equal(existsSync(box.observedRoot), false);
  } finally { cleanup(box); }
});

test('Cargo online access is an explicit opt-in and remains lockfile constrained', () => {
  const openssl = expectedOpenSsl3Dirs();
  assert.ok(openssl, 'OpenSSL 3 development files must be available');
  const box = sandbox();
  try {
    const result = run(box, ['--allow-cargo-network', 'rust']);
    assert.equal(result.status, 0, result.stderr);
    assert.ok(log(box)[0].startsWith(`cargo|net=false|${openssl.libDir}|${openssl.includeDir}|test --manifest-path src-tauri/Cargo.toml --locked`));
    assert.doesNotMatch(log(box)[0], /--offline/u);
  } finally { cleanup(box); }
});

test('frontend command order matches CI and errors propagate immediately', () => {
  const box = sandbox();
  try {
    const failed = run(box, ['frontend'], { FAKE_NPM_FAIL: 'run build', FAKE_EXIT_CODE: '39' });
    assert.equal(failed.status, 39);
    assert.deepEqual(log(box), ['npm:run build']);
    cleanup(box);
  } finally { if (existsSync(box.root)) cleanup(box); }
  const okBox = sandbox();
  try {
    const result = run(okBox, ['frontend']);
    assert.equal(result.status, 0, result.stderr);
    assert.deepEqual(log(okBox), ['npm:run build', 'npm:run test:frontend']);
  } finally { cleanup(okBox); }
});

test('Remote, Android and complete modes use focused offline commands', () => {
  const box = sandbox();
  try {
    assert.equal(run(box, ['remote']).status, 0);
    assert.deepEqual(log(box), ['npm:run test:remote']);
    const android = run(box, ['android']);
    assert.equal(android.status, 0, android.stderr);
    assert.equal(log(box).at(-1), 'gradle:--offline -p android-remote :app:testDebugUnitTest');
    const complete = run(box, ['complete']);
    assert.equal(complete.status, 0, complete.stderr);
    assert.deepEqual(log(box).slice(-4).map(line => line.split('|')[0]), ['npm:run build', 'npm:run test:frontend', 'cargo', 'gradle:--offline -p android-remote :app:testDebugUnitTest']);
  } finally {
    const root = existsSync(box.observedRoot) ? readFileSync(box.observedRoot, 'utf8').trim() : '';
    if (root && existsSync(root)) rmSync(root, { recursive: true, force: true });
    cleanup(box);
  }
});
