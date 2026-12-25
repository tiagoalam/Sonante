import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { checkLibrarySources, librarySourcesToCheck } from '../src/utils/libraryCheck.ts';

const read = path => readFileSync(new URL(`../src/${path}`, import.meta.url), 'utf8');
const sources = [{ id: 'sqlite-1', label: 'Jazz' }, { id: 'sqlite-2', label: 'Rock' }, { id: 'sqlite-3', label: 'Pop' }];

test('one folder is checked by itself and All checks every folder', () => {
  assert.deepEqual(librarySourcesToCheck(null, sources.slice(0, 1)), sources.slice(0, 1));
  assert.deepEqual(librarySourcesToCheck(null, sources), sources);
  assert.deepEqual(librarySourcesToCheck('sqlite-2', sources), [sources[1]]);
});

test('folders are checked in order, one at a time, and a failure does not stop the rest', async () => {
  const order = [];
  let running = 0;
  const result = await checkLibrarySources(sources, async id => {
    assert.equal(running++, 0);
    await Promise.resolve();
    order.push(id);
    running--;
    if (id === 'sqlite-2') throw 'SOURCE_UNAVAILABLE';
    return id === 'sqlite-3';
  });
  assert.deepEqual(order, ['sqlite-1', 'sqlite-2', 'sqlite-3']);
  assert.equal(result.changed, true);
  assert.deepEqual(result.failed, [{ label: 'Rock', error: 'SOURCE_UNAVAILABLE' }]);
});

test('Update library stays enabled without a selected folder, and both entry points name the failures', () => {
  const view = read('components/LocalBrowserView.tsx');
  assert.doesNotMatch(view, /sqliteBacked && !activeSourceId\)/);
  assert.match(view, /checkLibrarySources\(librarySourcesToCheck\(activeSourceId, sourceOptions\)/);
  assert.match(view, /localBrowser\.checkLibrary\.failedNamed/);
  assert.match(read('App.tsx'), /checkLibrarySources\(sqliteSources\.map/);
  for (const language of ['en', 'pt-BR'])
    assert.match(JSON.parse(read(`locales/${language}.json`)).localBrowser.checkLibrary.failedNamed, /\{\{names\}\}/);
});
