import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { lyricsPosition, lyricsView } from '../src/remoteLyrics.ts';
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
