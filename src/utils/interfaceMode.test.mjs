import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { INTERFACE_MODE_KEY, isInterfaceMode, readInterfaceMode, saveInterfaceMode } from './interfaceMode.ts';

function storage(initial = null) {
  const values = new Map(initial ? [[INTERFACE_MODE_KEY, initial]] : []);
  return {
    getItem: key => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    value: () => values.get(INTERFACE_MODE_KEY) ?? null,
  };
}

test('existing users default to Desktop and valid preference persists in the same storage', () => {
  const store = storage();
  assert.equal(readInterfaceMode(store), 'desktop');
  saveInterfaceMode('appliance', store);
  assert.equal(store.value(), 'appliance');
  assert.equal(readInterfaceMode(store), 'appliance');
  saveInterfaceMode('desktop', store);
  assert.equal(readInterfaceMode(store), 'desktop');
});

test('onboarding applies and persists the selected interface through the existing preference after setup succeeds', () => {
  const app = readFileSync(new URL('../App.tsx', import.meta.url), 'utf8');
  assert.match(app, /onFinish=\{\(newConfig, selectedMode\) => \{\s*saveInterfaceMode\(selectedMode\);\s*setInterfaceMode\(selectedMode\);\s*setConfig\(newConfig\);\s*mainSectionPreference\.finishSetup\(newConfig\);/);
  assert.match(app, /if \(config && config\.first_run\)[\s\S]*?<WelcomeWizard/);
  const store = storage();
  saveInterfaceMode('appliance', store);
  assert.equal(readInterfaceMode(store), 'appliance', 'the saved choice is available after a fresh app state is created');
});

test('invalid stored values fail closed to Desktop and invalid writes are ignored', () => {
  const store = storage('other');
  assert.equal(isInterfaceMode('appliance'), true);
  assert.equal(isInterfaceMode('other'), false);
  assert.equal(readInterfaceMode(store), 'desktop');
  saveInterfaceMode('invalid', store);
  assert.equal(store.value(), 'other');
});

test('storage failures preserve the Desktop default and do not block a live mode change', () => {
  const broken = { getItem() { throw new Error('storage denied'); }, setItem() { throw new Error('storage denied'); } };
  assert.equal(readInterfaceMode(broken), 'desktop');
  assert.doesNotThrow(() => saveInterfaceMode('appliance', broken));
});
