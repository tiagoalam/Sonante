import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import ts from 'typescript';
import React from 'react';
import * as jsx from 'react/jsx-runtime';
import * as musicSources from '../src/utils/musicSources.ts';
import * as directVolumeChoice from '../src/utils/directVolumeChoice.ts';
import { setPlaybackResumeProbe } from '../src/utils/routeResumeWarning.ts';
import * as deviceAvailability from '../src/utils/deviceAvailability.ts';
import { interpretLegacyAudioRoute } from '../src/utils/audioRoute.ts';

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
const code = ts.transpileModule(read('src/components/SettingsModal.tsx'), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
const audioMode = {};
new Function('require', 'exports', ts.transpileModule(read('src/utils/audioExperience.ts'), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText)(() => ({}), audioMode);

const deferred = () => { let resolve; const promise = new Promise(done => { resolve = done; }); return { resolve, promise }; };
const nodes = node => React.isValidElement(node) ? [node, ...Object.values(node.props).flatMap(nodes)] : Array.isArray(node) ? node.flatMap(nodes) : [];

const consent = { version: 1, endpoint: 'hw:Dac,0', dop_enabled: false };
const direct = { first_run: false, audio_output_type: 'alsa', alsa_device: 'hw:Dac,0', dop_enabled: false, direct_volume_choice: consent, local_folders: ['/synthetic'], plex_token: '', plex_url: '' };
const shared = { ...direct, audio_output_type: 'pipewire', direct_volume_choice: null };

function modal({ deferSave = false, config = direct, initialDraft, foldersOnly = false } = {}) {
  let cursor = 0, dirty = true, tree;
  const slots = [], effects = [], saves = [], asked = [], alerts = [], pendingSaves = [];
  const backend = { config };
  const hooks = {
    useId: () => 'qa',
    useState(value) { const i = cursor++; if (!(i in slots)) slots[i] = typeof value === 'function' ? value() : value; return [slots[i], next => { slots[i] = typeof next === 'function' ? next(slots[i]) : next; dirty = true; }]; },
    useRef(value) { const i = cursor++; if (!(i in slots)) slots[i] = { current: value }; return slots[i]; },
    useEffect(fn, deps) { const i = cursor++, old = slots[i]; if (!old || !deps || deps.some((dep, j) => !Object.is(dep, old.deps[j]))) { slots[i] = { deps }; effects.push(() => { old?.cleanup?.(); slots[i].cleanup = fn(); }); } },
  };
  const configService = {
    getConfig: async () => ({ ...backend.config, local_folders: [...backend.config.local_folders] }),
    getAudioDevices: async () => [], getNullOutputTestMode: async () => false, checkDirectDeviceAvailability: async () => [],
    saveConfig: async config => { saves.push(config); if (deferSave) { const save = deferred(); pendingSaves.push(save); await save.promise; } return { status: 'saved' }; },
  };
  const prompt = async () => { asked.push(true); return false; };
  const deps = {
    '../utils/musicSources': musicSources, '../utils/audioRoute': { interpretLegacyAudioRoute }, '../utils/audioRoute.ts': { interpretLegacyAudioRoute },
    'react': { ...hooks, default: hooks }, 'react/jsx-runtime': jsx,
    'react-i18next': { useTranslation: () => ({ t: key => key, i18n: { language: 'en', changeLanguage() {} } }) },
    '../utils/frontendDiagnostics': { logError: () => {} }, '../services/config': { configService },
    '../services/plex': { plexService: {} }, '../services/audio': { audioService: {} },
    '../utils/deviceAvailability': deviceAvailability, '../utils/directVolumeChoice': directVolumeChoice,
    '../utils/directVolumeChoicePrompt': { requestDirectVolumeChoice: prompt },
    '../utils/audioConfigChange': { audioRestartExpected: () => false, localFoldersOnlyChanged: () => foldersOnly },
    '../utils/audioExperience': audioMode,
  };
  const dummy = new Proxy({}, { get: () => () => null }), exports = {};
  new Function('require', 'exports', code)(id => deps[id] ?? dummy, exports);
  globalThis.document = { activeElement: null }; globalThis.HTMLElement = class {}; globalThis.alert = text => alerts.push(text);
  const props = { initialDraft, initialPage: 'general', remoteOutputRevision: 0, onClose() {}, onSaved() {}, onSaveStarted: () => true, onSaveFinished() {}, onSaveAccepted() {}, onStartLocalFoldersSave: draft => { saves.push(draft); return true; }, onLibraryRescanned() {}, isLibraryUpdating: false };
  const draw = () => { cursor = 0; dirty = false; tree = exports.SettingsModal(props); while (effects.length) effects.shift()(); };
  const flush = async () => { for (let i = 0; i < 30; i++) { await Promise.resolve(); if (dirty) draw(); } };
  const save = () => nodes(tree).find(n => n.type === 'button' && nodes(n).some(x => x.props.children === 'settings.save')).props.onClick();
  const rename = name => nodes(tree).find(n => n.type === 'input' && n.props.placeholder === 'Sonante').props.onChange({ target: { value: name } });
  /** The phone changed the output, and App told the open preferences. */
  const phone = config => { backend.config = config; props.remoteOutputRevision++; draw(); };
  draw();
  return { flush, save, rename, phone, saves, asked, alerts, pendingSaves };
}

// Paused: nothing would resume, so only a missing consent can raise the warning.
setPlaybackResumeProbe(async () => ({ playing: false, confirmed: shared }));
test.after(() => setPlaybackResumeProbe(null));

test('a draft opened in Direct does not bring Direct back after the phone moved to Shared', async () => {
  const h = modal(); await h.flush();
  h.rename('Sala'); await h.flush();
  h.phone(shared); await h.flush();
  await h.save(); await h.flush();
  assert.equal(h.saves.length, 1);
  assert.equal(h.saves[0].audio_output_type, 'pipewire');
  assert.equal(h.saves[0].direct_volume_choice, null);
  assert.equal(h.saves[0].equipment_name, 'Sala', 'the unrelated edit is kept');
});

test('a draft with no output change from the phone is saved as it is', async () => {
  const h = modal(); await h.flush();
  h.rename('Sala'); await h.flush();
  await h.save(); await h.flush();
  assert.deepEqual({ ...h.saves[0] }, { ...direct, equipment_name: 'Sala' });
  assert.equal(h.asked.length, 0);
});

test('a change that arrives before the Save is sent holds it, and the next Save carries the real output', async () => {
  const h = modal(); await h.flush();
  h.rename('Sala'); await h.flush();
  const first = h.save();
  h.phone(shared);
  await first; await h.flush();
  assert.equal(h.saves.length, 0, 'the old output is never sent');
  assert.deepEqual(h.alerts, ['settings.outputChangedRemotely']);
  await h.save(); await h.flush();
  assert.equal(h.saves[0].audio_output_type, 'pipewire');
  assert.equal(h.saves[0].equipment_name, 'Sala');
});

test('a change that arrives during a Save is adopted after it, without touching what was sent', async () => {
  const h = modal({ deferSave: true }); await h.flush();
  h.rename('Sala'); await h.flush();
  const first = h.save(); await h.flush();
  assert.equal(h.saves.length, 1);
  h.phone(shared); await h.flush();
  h.pendingSaves[0].resolve(); await first; await h.flush();
  assert.equal(h.saves[0].audio_output_type, 'alsa');
  void h.save(); await h.flush();
  assert.equal(h.saves[1].audio_output_type, 'pipewire');
  assert.equal(h.saves[1].direct_volume_choice, null);
});

test('a draft kept from a folder change is reopened with the output of today', async () => {
  const h = modal({ config: shared, initialDraft: { ...direct, equipment_name: 'Sala' } }); await h.flush();
  await h.save(); await h.flush();
  assert.equal(h.saves[0].audio_output_type, 'pipewire');
  assert.equal(h.saves[0].equipment_name, 'Sala');
});

test('a folder-only Save is also held while the draft still has the old output', async () => {
  const h = modal({ foldersOnly: true }); await h.flush();
  h.phone(shared);
  await h.save(); await h.flush();
  assert.equal(h.saves.length, 0);
  await h.save(); await h.flush();
  assert.equal(h.saves[0].audio_output_type, 'pipewire');
});

test('App tells the open preferences each time the phone changes the output', () => {
  const app = read('src/App.tsx');
  const listener = app.slice(app.indexOf('listen("output-changed-remotely"'));
  assert.match(listener.slice(0, 500), /setRemoteOutputRevision\(revision => revision \+ 1\)/);
  assert.match(app, /<SettingsModal[\s\S]{0,200}remoteOutputRevision=\{remoteOutputRevision\}/);
});
