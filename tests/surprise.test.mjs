import test from 'node:test';
import assert from 'node:assert/strict';
import { pickAlbum, pickPaged } from '../src/utils/surprise.ts';

const id = item => item;

test('a surprise record is never the previous one while there is another', () => {
  for (const random of [0, 0.5, 0.999999]) assert.notEqual(pickAlbum(['a', 'b', 'c'], id, 'b', () => random), 'b');
  assert.equal(pickAlbum(['a'], id, 'a'), 'a');
  assert.equal(pickAlbum([], id, null), null);
});

test('a paged list is drawn from the whole of it, reading two pages at most', async () => {
  const all = Array.from({ length: 100 }, (_, n) => `r${n}`), reads = [];
  const read = total => async offset => { reads.push(offset); return { items: all.slice(offset, offset + 18), total }; };
  assert.equal(await pickPaged(read(100), id, null, null, () => 0.5), 'r50');
  assert.deepEqual(reads, [0, 50]);
  assert.notEqual(await pickPaged(read(100), id, 'r50', null, () => 0.5), 'r50');
  assert.equal(await pickPaged(read(null), id, null, 100, () => 0.99), 'r99');
  // A count that overstates the list still answers.
  assert.ok(await pickPaged(read(null), id, null, 500, () => 0.9));
  assert.equal(await pickPaged(async () => ({ items: [], total: 0 }), id, null), null);
});

test("the genre view of Subsonic and Jellyfin draws inside that genre", async () => {
  const { readFile } = await import("node:fs/promises");
  const source = await readFile(new URL("../src/components/NavidromeView.tsx", import.meta.url), "utf8");
  assert.match(source, /place\.genre !== undefined && connectionId && <SurpriseAlbum/);
  assert.match(source, /remoteSurprise\(navidromeService, connectionId, place\.genre!, last\)/);
});
