import test from 'node:test';
import assert from 'node:assert/strict';
import { activityWindow, dailyActivityCounts, summarizeActivity, localExploreCollections } from './musicInsights.ts';

const now = Date.UTC(2026, 6, 15, 12);
const album = (id, folder, extra = {}) => ({ id, title: 'Same title', artist: 'Same artist', folder_path: folder,
  source_id: '1', track_count: 1, discs: [], genres: ['Jazz'], ...extra });
const entry = (uri, played_at, kind = 'local') => ({ id: `${kind}:${uri}`, played_at,
  track: { title: 'Track', artist: 'Same artist', album: 'Same title', media_locator: kind === 'local' ? { kind: 'local', uri } : { kind, server_id: 'remote', part_key: uri } } });
const favorite = (id, folder) => ({ id, source: 'local', title: 'Same title', artist: 'Same artist', path_or_key: folder });

test('activity uses the latest stored row per distinct track and exact time windows', () => {
  const values = [entry('a', now - 2 * 86_400_000), entry('b', now - 8 * 86_400_000), entry('p', now - 1, 'plex')];
  assert.deepEqual(summarizeActivity(values, 'sevenDays', now).sourceCounts, { local: 1, plex: 1 });
  assert.equal(summarizeActivity(values, 'sevenDays', now).trackRecords, 2);
  assert.equal(summarizeActivity(values, 'thirtyDays', now).trackRecords, 3);
  assert.equal(activityWindow('year', now).start, Date.UTC(2026, 0, 1));
  assert.equal(summarizeActivity([], 'all', now).activeDays, 0);
});

test('event-based day buckets use complete SQL aggregates and repeated plays refresh Explore recency', () => {
  const days=dailyActivityCounts({[new Date(now-2*86_400_000).toISOString().slice(0,10)]:4},now,7);
  assert.equal(days.length,7);assert.equal(days.at(-3).count,4);assert.equal(days.at(-1).count,0);
  const albums=[album('a','A'),album('b','B')];
  const events=[entry('A/01.flac',now-50*86_400_000),entry('B/01.flac',now-45*86_400_000),entry('A/01.flac',now)];
  const result=localExploreCollections(albums,events,true,[],false,now);
  assert.deepEqual(result.redisc.map(item=>item.id),['b'],'the latest repeated event moves an album out of rediscovery');
  assert.equal(result.matchedRecords,3);
});

test('Local history maps by source-bound track path, never title or artist labels', () => {
  const albums = [album('a', 'A'), album('b', 'B'), album('collision', 'C', { source_id: '2' })];
  const result = localExploreCollections(albums, [entry('A/01.flac', now - 40 * 86_400_000), entry('C/01.flac', now)], true, [], false, now, new Set(['collision']));
  assert.deepEqual(result.redisc.map(item => item.id), ['a']);
  assert.deepEqual(result.unrecorded.map(item => item.id), ['b']);
  assert.equal(result.matchedRecords, 2);
});

test('SQLite track and CUE locators resolve exact catalog folders and preserve distinct album IDs', () => {
  const albums = [album('sqlite:1:first', 'Album', { source_id: '1', discs: [{ folder_path: 'Album', number: 1 }] }),
    album('sqlite:2:other', 'Album', { source_id: '2', discs: [{ folder_path: 'Album', number: 1 }] })];
  const track = `sqlite-track://1/${Buffer.from('Album/01.flac').toString('base64url')}`;
  const cue = `sqlite-cue://1/${Buffer.from('Album/disc.cue').toString('base64url')}/2`;
  const result = localExploreCollections(albums, [entry(track, now - 40 * 86_400_000), entry(cue, now - 45 * 86_400_000)], true, [], true, now);
  assert.deepEqual(result.redisc.map(item => item.id), ['sqlite:1:first']);
  assert.deepEqual(result.unrecorded.map(item => item.id), ['sqlite:2:other']);
  assert.equal(result.matchedRecords, 2);
  const malformed = localExploreCollections(albums, [entry('sqlite-track://1/../escape', now)], true, [], true, now);
  assert.deepEqual(malformed.unrecorded.map(item => item.id).sort(), ['sqlite:1:first', 'sqlite:2:other']);
});

test('favorites and history produce bounded, disjoint read-only shelves in stable order', () => {
  const albums = Array.from({ length: 120 }, (_, i) => album(`id-${i}`, `Album-${i}`, { artist: `Artist ${i}`, genres: [i % 2 ? 'Jazz' : 'Folk'] }));
  const histories = [entry('Album-0/01.flac', now - 50 * 86_400_000), entry('Album-1/01.flac', now - 2 * 86_400_000)];
  const favorites = [favorite('id-2', 'Album-2')];
  const first = localExploreCollections(albums, histories, true, favorites, false, now, new Set(['id-4']), 8);
  const second = localExploreCollections(albums, histories, true, favorites, false, now, new Set(['id-4']), 8);
  assert.deepEqual(first, second);
  for (const shelf of [first.redisc, first.unrecorded, first.personal, first.outsideRoutine]) assert.ok(shelf.length <= 8);
  const all = [...first.redisc, ...first.unrecorded, ...first.personal, ...first.outsideRoutine];
  assert.equal(new Set(all.map(item => item.id)).size, all.length);
  assert.ok(first.personal.some(item => item.id === 'id-2'));
  assert.ok(!all.some(item => item.id === 'id-4'));
});

test('general dynamic shelves spread albums across artists before repeating a familiar name', () => {
  const albums = Array.from({ length: 18 }, (_, i) => album(`repeat-${i}`, `Repeat-${i}`, { artist: i < 12 ? 'One Artist' : `Other ${i}` }));
  const result = localExploreCollections(albums, [], true, [], false, now, new Set(), 6);
  const artists = result.unrecorded.map(item => item.artist);
  assert.equal(new Set(artists).size, artists.length);
});

test('disabled history contributes no personalized shelves; general library selection remains available', () => {
  const albums = [album('a', 'A')];
  const result = localExploreCollections(albums, [entry('A/01.flac', now - 60 * 86_400_000)], false, [favorite('a', 'A')], false, now);
  assert.equal(result.historyUsable, false);
  assert.equal(result.redisc.length + result.unrecorded.length + result.outsideRoutine.length, 0);
  assert.equal(result.personal.length, 1, 'an explicit Local favorite remains a usable preference signal');
});

test('large synthetic catalog scans once into limited, stable shelves', () => {
  const albums = Array.from({ length: 20_000 }, (_, i) => album(`large-${i}`, `folder-${i}`, { artist: `Artist ${i % 500}` }));
  const history = Array.from({ length: 100 }, (_, i) => entry(`folder-${i}/01.flac`, now - i * 86_400_000));
  const started = performance.now();
  const result = localExploreCollections(albums, history, true, [], false, now, new Set(), 10);
  assert.ok(performance.now() - started < 2_000);
  assert.equal(result.matchedRecords, 100);
  assert.ok(result.outsideRoutine.length <= 10);
});

test('Desktop and Remote select the same bounded Local Rediscovery albums', async () => {
  const { readFile } = await import('node:fs/promises');
  const fixture = JSON.parse(await readFile(new URL('../../tests/fixtures/remoteRediscovery.json', import.meta.url), 'utf8'));
  const albums = fixture.albums.map(({ id, folder, source }) => album(id, folder, { source_id: String(source) }));
  const events = fixture.events.map(({ uri, daysAgo, kind }) => entry(uri, fixture.now - daysAgo * 86_400_000, kind));
  assert.deepEqual(localExploreCollections(albums, events, true, [], true, fixture.now).redisc.map(({ id }) => id), fixture.expected);
  const boundaryEvents = events.filter(({ played_at }) => played_at >= fixture.now - 30 * 86_400_000);
  assert.deepEqual(localExploreCollections(albums, boundaryEvents, true, [], true, fixture.now).redisc.map(({ id }) => id), ['album-11']);
  assert.deepEqual(localExploreCollections(albums, events, false, [], true, fixture.now).redisc, []);
});
