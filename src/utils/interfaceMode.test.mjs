import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { INTERFACE_MODE_KEY, isInterfaceMode, readInterfaceMode, readStoredInterfaceMode, resolveInterfaceMode, saveInterfaceMode } from './interfaceMode.ts';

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
  assert.match(app, /onFinish=\{\(newConfig\) => \{\s*setConfig\(newConfig\);\s*mainSectionPreference\.finishSetup\(newConfig\);/);
  const wizard = readFileSync(new URL('../components/WelcomeWizard.tsx', import.meta.url), 'utf8');
  assert.match(wizard, /first_run: false,\s*interface_mode: selectedInterfaceMode,/, 'the mode travels in the same atomic save that ends first run');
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

test('config.json wins; the old browser value migrates once; nothing at all means Desktop without a write', () => {
  const finished = extra => ({ first_run: false, ...extra });
  assert.deepEqual(resolveInterfaceMode(null, 'appliance'), { mode: 'desktop', migrate: false }, 'no config yet: never guess');
  assert.deepEqual(resolveInterfaceMode(finished({ interface_mode: 'appliance' }), null), { mode: 'appliance', migrate: false });
  assert.deepEqual(resolveInterfaceMode(finished({ interface_mode: 'desktop' }), 'appliance'), { mode: 'desktop', migrate: false }, 'divergence: config.json wins');
  assert.deepEqual(resolveInterfaceMode(finished({ interface_mode: 'appliance' }), 'desktop'), { mode: 'appliance', migrate: false });
  assert.deepEqual(resolveInterfaceMode(finished({}), 'appliance'), { mode: 'appliance', migrate: true }, 'migrate the old value once');
  assert.deepEqual(resolveInterfaceMode(finished({ interface_mode: null }), 'desktop'), { mode: 'desktop', migrate: true });
  assert.deepEqual(resolveInterfaceMode(finished({}), null), { mode: 'desktop', migrate: false }, 'absent in both: Desktop, nothing written');
  assert.deepEqual(resolveInterfaceMode(finished({ interface_mode: 'tablet' }), 'appliance'), { mode: 'appliance', migrate: true }, 'an invalid stored value is treated as absent');
});

test('first run only suggests the browser value and never migrates', () => {
  assert.deepEqual(resolveInterfaceMode({ first_run: true }, 'appliance'), { mode: 'appliance', migrate: false });
  assert.deepEqual(resolveInterfaceMode({ first_run: true }, null), { mode: 'desktop', migrate: false });
});

test('the stored reader reports absence instead of defaulting, and survives a blocked storage', () => {
  assert.equal(readStoredInterfaceMode(storage()), null);
  assert.equal(readStoredInterfaceMode(storage('other')), null);
  assert.equal(readStoredInterfaceMode(storage('appliance')), 'appliance');
  assert.equal(readStoredInterfaceMode({ getItem() { throw new Error('blocked'); }, setItem() {} }), null);
});

test('App derives the mode from config.json, migrates once, mirrors for a downgrade and never rereads the browser value', () => {
  const app = readFileSync(new URL('../App.tsx', import.meta.url), 'utf8');
  assert.match(app, /useState\(\(\) => readStoredInterfaceMode\(\)\)/, 'the old value is read once, at start-up');
  assert.equal((app.match(/readStoredInterfaceMode\(/g) ?? []).length, 1);
  assert.equal((app.match(/readInterfaceMode\(/g) ?? []).length, 0, 'App no longer reads the browser value directly');
  assert.match(app, /resolveInterfaceMode\(config, legacyInterfaceMode\)/);
  assert.match(app, /if \(!resolvedInterface\.migrate\) return;[\s\S]*?invoke\("set_interface_mode", \{ mode \}\)/);
  assert.match(app, /if \(config\?\.interface_mode\) saveInterfaceMode\(config\.interface_mode\)/, 'the mirror is write-only');
  assert.match(app, /if \(!configLoaded\) return;\s*void invoke\("publish_remote_interface"/, 'the Remote hears the mode only after config.json is known');
  assert.match(app, /if \(configLoaded\) setShowQueue\(interfaceMode === "appliance" && readApplianceQueueOpen\(\)\)/);
  assert.match(app, /const changeInterfaceMode = \(mode: InterfaceMode\) => \{\s*if \(mode === interfaceMode\) return;\s*void invoke\("set_interface_mode", \{ mode \}\)/);
  assert.doesNotMatch(app, /setInterfaceMode\(/);
});

test('the wizard suggests config.json first, then the browser value, then Desktop', () => {
  const wizard = readFileSync(new URL('../components/WelcomeWizard.tsx', import.meta.url), 'utf8');
  assert.match(wizard, /initialConfig\.interface_mode \?\? readInterfaceMode\(\)/);
});
