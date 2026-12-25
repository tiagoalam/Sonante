import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { outputChoices, outputCommand, outputReasons, parseOutput } from '../src/remoteOutput.ts';

const key = (c) => c.repeat(64);
const raw = { revision: key('1'), mode: 'shared', device: null, devices: [{ key: key('a'), name: 'DAC' }, { key: 'hw:1,0', name: 'x' }],
  playing: false, confirmPending: false, bypassDb: null, refusal: null, phase: 'idle', reason: null };

test('Direct is always offered with the warning of the PC and the request carries what was seen', () => {
  const state = parseOutput(raw);
  assert.deepEqual(state.devices.map((item) => item.name), ['DAC'], 'only opaque keys are taken');
  const [equalizer, direct] = outputChoices(state);
  assert.deepEqual([equalizer.target, equalizer.warning], ['equalizer', null]);
  assert.equal(direct.warning, 'direct');
  assert.deepEqual(outputCommand(direct), { action: 'output', target: 'direct', device: key('a'), revision: key('1') });
  assert.equal(outputChoices(parseOutput({ ...raw, playing: true }))[1].warning, 'direct_resume');
  assert.equal(outputChoices(parseOutput({ ...raw, mode: 'equalizer', bypassDb: 3 }))[0].warning, 'bypass');
  const current = parseOutput({ ...raw, mode: 'direct', device: { key: key('a'), name: 'DAC' }, confirmPending: true });
  assert.deepEqual(outputChoices(current).map((item) => item.target), ['confirm_direct', 'shared', 'equalizer']);
  assert.deepEqual(outputChoices(parseOutput({ ...raw, refusal: 'setup' })), []);
  assert.deepEqual(outputChoices(parseOutput({ ...raw, phase: 'switching' })), []);
  assert.deepEqual(outputChoices(parseOutput({ ...raw, mode: null })), []);
  assert.equal(parseOutput({ ...raw, phase: 'failed', reason: '/home/x' }).reason, 'failed');
  assert.equal(parseOutput({ revision: 'x' }), null);
});

test('the warnings on the phone are word for word the ones of the PC', () => {
  const app = readFileSync(new URL('../src/App.tsx', import.meta.url), 'utf8');
  const locale = (name) => JSON.parse(readFileSync(new URL(`../../../src/locales/${name}.json`, import.meta.url), 'utf8'));
  const find = (tree, wanted) => Object.entries(tree).reduce((found, [k, v]) => found
    ?? (k === wanted ? v : v && typeof v === 'object' ? find(v, wanted) : undefined), undefined);
  for (const name of ['en', 'pt-BR']) {
    for (const wanted of ['directVolumeChoiceTitle', 'directVolumeChoiceDescription', 'directVolumeChoiceResumeDescription',
      'directVolumeChoiceSafety', 'directVolumeChoiceCancel', 'directVolumeChoiceContinue', 'bypassConfirmTitle', 'bypassConfirmHelp', 'confirmBypass']) {
      assert.ok(app.includes(`    ${wanted}: ${JSON.stringify(find(locale(name), wanted))},\n`), `${name} ${wanted}`);
    }
  }
  for (const reason of outputReasons) assert.equal(app.split(`    outputReason_${reason}: "`).length, 3, reason);
  assert.equal(app.split('outputCommand(').length, 2, 'only the confirmation sends a change');
});
