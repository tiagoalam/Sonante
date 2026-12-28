import test from 'node:test';
import assert from 'node:assert/strict';
import { forgottenAlbums, FORGOTTEN_AFTER } from './forgottenAlbums.ts';

const now = 1_800_000_000_000, day = 86_400_000;
const albums = ['a', 'b', 'c', 'd'].map(id => ({ id, title: id }));
const ids = list => list.map(album => album.id);

test('long ago and never played are told apart, and only with a history old enough', () => {
  const history = { enabled: true, since: now - 400 * day, albums: { a: now - 200 * day, b: now - 100 * day, c: now - 5 * day } };
  const value = forgottenAlbums(albums, history, now, 10);
  assert.equal(value.state, 'ready');
  assert.deepEqual(ids(value.longAgo), ['a', 'b']);
  assert.deepEqual(ids(value.never), ['d']);
  assert.equal(value.since, history.since);
});
test('a short, empty or disabled history claims nothing about what was never played', () => {
  for (const since of [null, now - FORGOTTEN_AFTER + day]) {
    const value = forgottenAlbums(albums, { enabled: true, since, albums: {} }, now, 10);
    assert.equal(value.state, 'short');
    assert.deepEqual(value.never, []);
  }
  const off = forgottenAlbums(albums, { enabled: false, since: null, albums: { a: 1 } }, now, 10);
  assert.deepEqual([off.state, off.longAgo, off.never], ['off', [], []]);
});
