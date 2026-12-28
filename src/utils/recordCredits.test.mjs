import test from 'node:test';
import assert from 'node:assert/strict';
import { albumsWithCredit, creditNames } from './recordCredits.ts';

const albums = ['a', 'b', 'c'].map(id => ({ id }));
const credits = {
  a: { performers: [['Ana', 'piano'], ['Ana', 'voz'], ['Bia', null]], producers: ['Ana'] },
  b: { performers: [['ana', null]], labels: ['Elenco'] },
  c: { performers: [['Ana Maria', null]], labels: ['Elenco'] },
};

test('a name is listed once with its roles', () => {
  assert.deepEqual(creditNames(credits.a, 'performers'), [{ name: 'Ana', roles: ['piano', 'voz'] }, { name: 'Bia', roles: [] }]);
});
test('only the same field and exactly the same name join records', () => {
  const ids = (field, name) => albumsWithCredit(albums, credits, field, name).map(album => album.id);
  assert.deepEqual(ids('performers', 'Ana'), ['a']);
  assert.deepEqual(ids('labels', 'Elenco'), ['b', 'c']);
  assert.deepEqual(ids('producers', 'Bia'), []);
});
