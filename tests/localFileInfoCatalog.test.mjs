import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const view = readFileSync(new URL('../src/components/LocalBrowserView.tsx', import.meta.url), 'utf8');

test('the file information button does not depend on the legacy catalog', () => {
  const rule = /const fileInfoAllowed = ([^;]+);/.exec(view);
  assert.ok(rule);
  assert.doesNotMatch(rule[1], /sqliteBacked/);
  assert.equal(view.split('disabled={!fileInfoAllowed} onClick={(event) => { event.stopPropagation(); setFileInfoTrack').length, 3);
  assert.match(view, /available=\{fileInfoAllowed && localAlbumCatalog\.getSnapshot\(\) === fileInfoTrack\.catalog\}/);
});
