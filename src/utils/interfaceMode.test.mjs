import test from 'node:test';
import assert from 'node:assert/strict';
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
