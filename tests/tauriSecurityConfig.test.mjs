import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

const readJson = async path => JSON.parse(await readFile(new URL(path, import.meta.url), 'utf8'));
const releaseConfig = await readJson('../src-tauri/tauri.conf.json');
const mainCapability = await readJson('../src-tauri/capabilities/default.json');
const nowPlayingCapability = await readJson('../src-tauri/capabilities/now-playing.json');
const html = await readFile(new URL('../index.html', import.meta.url), 'utf8');

function inlineScriptHash(source) {
  const scripts = [...source.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)]
    .filter(([, attributes]) => !/\bsrc\s*=/.test(attributes));
  assert.equal(scripts.length, 1, 'index.html should have one inline theme bootstrap');
  return `'sha256-${createHash('sha256').update(scripts[0][2], 'utf8').digest('base64')}'`;
}

function securityPolicy(config, key) {
  const policy = config.app?.security?.[key];
  assert.ok(policy && typeof policy === 'object' && !Array.isArray(policy), `${key} must be a CSP directive map`);
  return Object.fromEntries(Object.entries(policy).map(([name, value]) => [
    name,
    (Array.isArray(value) ? value : [value]).join(' '),
  ]));
}

function assertPolicy(policy, { dev }) {
  assert.equal(policy['default-src'], "'self'");
  assert.equal(policy['script-src'], `'self' ${inlineScriptHash(html)}`);
  assert.doesNotMatch(policy['script-src'], /unsafe-inline|unsafe-eval|\*/);
  assert.equal(policy['style-src'], "'self' 'unsafe-inline'");
  assert.equal(policy['connect-src'], [
    "'self'", 'ipc:', 'http://ipc.localhost', ...(dev ? ['ws://localhost:1420'] : []),
  ].join(' '));
  assert.equal(policy['worker-src'], "'self'");
  assert.equal(policy['font-src'], "'self'");
  assert.equal(policy['object-src'], "'none'");
  assert.equal(policy['base-uri'], "'self'");
  assert.equal(policy['form-action'], "'self'");
  assert.equal(policy['frame-src'], "'none'");
  assert.equal(policy['img-src'], "'self' blob: data: http: https:");
}

test('release CSP hashes its inline bootstrap and limits renderer connect-src to Tauri IPC', () => {
  assertPolicy(securityPolicy(releaseConfig, 'csp'), { dev: false });
});

test('DEV CSP adds only the local Vite HMR websocket to the release policy', () => {
  assertPolicy(securityPolicy(releaseConfig, 'devCsp'), { dev: true });
});

test('window capabilities scope child webview and external-link permissions to main', () => {
  assert.deepEqual(mainCapability.windows, ['main']);
  assert.ok(mainCapability.permissions.includes('core:webview:allow-create-webview-window'));
  assert.ok(mainCapability.permissions.includes('opener:allow-open-url'));
  assert.ok(mainCapability.permissions.includes('opener:allow-default-urls'));
  assert.ok(!mainCapability.permissions.includes('opener:default'));
  assert.ok(!mainCapability.permissions.includes('opener:allow-reveal-item-in-dir'));

  assert.deepEqual(nowPlayingCapability.windows, ['now-playing']);
  assert.ok(!nowPlayingCapability.permissions.some(permission => permission.startsWith('opener:')));
  assert.ok(!nowPlayingCapability.permissions.includes('core:webview:allow-create-webview-window'));
  assert.ok(nowPlayingCapability.permissions.includes('core:window:allow-set-fullscreen'));
  assert.ok(nowPlayingCapability.permissions.includes('core:window:allow-close'));
});
