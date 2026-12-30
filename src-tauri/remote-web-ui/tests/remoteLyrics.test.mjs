import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import ts from 'typescript';
import * as jsx from 'react/jsx-runtime';
import { activeLrcEventIndex } from '../../../src/utils/lrcPlayback.ts';
import { lyricsView } from '../src/remoteLyrics.ts';
import { lyricsPosition } from '../../../src/utils/lrcPlayback.ts';
import { RemoteApiClient } from '../src/remoteApi.ts';

const record = (id, extra = {}) => ({ id, trackName: 'Song', artistName: 'Artist', albumName: 'Album', duration: 180,
  instrumental: false, hasWordSync: false, plainLyrics: 'plain line', syncedLyrics: null, ...extra });
const query = { title: 'Song', artist: 'Artist', album: 'Album', duration: 180 };

test('the phone shows the same lyrics as the PC and each state has its own answer', () => {
  const local = lyricsView({ kind: 'local', content: '[00:01.00]one\n[00:02.00]two' });
  assert.equal(local.kind, 'text');
  assert.equal(local.parsed.kind, 'synchronized');
  assert.equal(local.online, false);
  assert.equal(lyricsView({ kind: 'local', content: 'just words' }).parsed.kind, 'plain');
  const ranked = lyricsView({ kind: 'online', query, records: [record(2), record(1, { syncedLyrics: '[00:01.00]synced' })] });
  assert.equal(ranked.parsed.kind, 'synchronized', 'the ranking of the PC picks the synchronized one');
  assert.equal(lyricsView({ kind: 'online', query, records: [record(3, { trackName: 'Another' })] }).message, 'not_found');
  assert.equal(lyricsView({ kind: 'chosen', record: record(4, { instrumental: true }) }).kind, 'instrumental');
  for (const kind of ['none', 'unsupported', 'not_found', 'offline', 'service', 'read_error', 'changed']) {
    assert.deepEqual(lyricsView({ kind }), { kind: 'message', message: kind });
  }
  assert.equal(lyricsView({ kind: 'path', value: '/home' }), null);
  assert.equal(lyricsPosition(10, 1000, 1500, true), 10_500);
  assert.equal(lyricsPosition(10, 1000, 9000, false), 10_000);
});

test('the request carries the pairing token and nothing about the track', async () => {
  const seen = [];
  const client = new RemoteApiClient(async (url, init) => {
    seen.push([url, init.method, init.body]);
    return new Response(JSON.stringify({ kind: 'none' }), { headers: { 'content-type': 'application/json' } });
  });
  assert.deepEqual(await client.getLyrics(), { kind: 'none' });
  assert.deepEqual(seen, [['/api/v1/lyrics', 'GET', undefined]]);
  const app = readFileSync(new URL('../src/App.tsx', import.meta.url), 'utf8');
  for (const key of ['lyrics_none', 'lyrics_unsupported', 'lyrics_not_found', 'lyrics_offline', 'lyrics_service',
    'lyrics_read_error', 'lyrics_changed', 'lyricsLoading', 'lyricsInstrumental', 'lyricsOnline', 'lyricsLocal', 'lyricsFollow', 'lyricsRetry']) {
    assert.equal(app.split(`    ${key}: "`).length, 3, `${key} in both languages`);
  }
});

/** The component over hand-made hooks: state and refs kept between renders, effects run after each. */
function renderer() {
  let cursor = 0;
  const slots = [], effects = [];
  const hooks = {
    useState(initial) { const i = cursor++; if (!(i in slots)) slots[i] = typeof initial === 'function' ? initial() : initial;
      return [slots[i], value => { slots[i] = typeof value === 'function' ? value(slots[i]) : value; }]; },
    useRef(initial) { const i = cursor++; return slots[i] ??= { current: initial }; },
    useEffect(run, deps) { const i = cursor++, last = slots[i];
      if (!last || deps.some((value, n) => !Object.is(value, last.deps[n]))) effects.push(() => { last?.cleanup?.(); slots[i] = { deps, cleanup: run() }; }); },
  };
  const source = readFileSync(new URL('../src/RemoteLyrics.tsx', import.meta.url), 'utf8');
  const js = ts.transpileModule(source, { fileName: 'RemoteLyrics.tsx',
    compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
  const exports = {};
  new Function('require', 'exports', js)(name => ({ react: hooks, 'react/jsx-runtime': jsx,
    '../../../src/utils/lrcPlayback.ts': { activeLrcEventIndex, lyricsPosition }, './remoteLyrics.ts': { lyricsView } })[name], exports);
  return props => { cursor = 0; const tree = exports.RemoteLyrics(props); effects.splice(0).forEach(run => run()); return tree; };
}

test('after a pause, the first reading with the same elapsed does not count the time paused', async () => {
  const realNow = Date.now, previousWindow = globalThis.window;
  let clock = 1_000_000, tick = () => {};
  Date.now = () => clock;
  globalThis.window = { setInterval: run => { tick = run; return 1; }, clearInterval() { tick = () => {}; }, setTimeout: () => 1, clearTimeout() {} };
  try {
    const render = renderer();
    const load = async () => ({ kind: 'local', content: '[00:09.00]before\n[00:10.00]paused here\n[00:15.00]later' });
    const show = playing => render({ load, track: 'a', elapsed: 10.5, playing, t: {} });
    const current = tree => {
      if (!tree || typeof tree !== 'object') return '';
      if (Array.isArray(tree)) return tree.map(current).join('');
      return tree.props?.['aria-current'] ? String(tree.props.children) : current(tree.props?.children);
    };
    show(true);
    for (let i = 0; i < 10; i++) await Promise.resolve();
    show(true); show(false);
    assert.equal(current(show(false)), 'paused here');
    clock += 10_000;
    show(true); tick();
    assert.equal(current(show(true)), 'paused here');
    clock += 4_600; tick();
    assert.equal(current(show(true)), 'later', 'the clock still carries on between readings');
  } finally { Date.now = realNow; globalThis.window = previousWindow; }
});
