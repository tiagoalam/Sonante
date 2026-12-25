import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { localTagRefusalReason } from '../src/utils/localTagEditor.ts';

const read = path => readFileSync(new URL(`../src/${path}`, import.meta.url), 'utf8');

test('the pencil works on the local collection and the dialog names why a track cannot be edited', () => {
  const view = read('components/LocalBrowserView.tsx');
  assert.equal(view.split('disabled={!trackTagEditAllowed}').length, 3);
  assert.doesNotMatch(view, /tagEditingUnavailable|disabled=\{sqliteBacked \|\|/);
  assert.match(read('services/localTags.ts'), /sqlite_library_track_tags_update/);
  const reasons = [[{ code: 'cue_virtual', format: 'cue_virtual' }, 'cueUnsupported'], [{ code: 'unsupported_format', format: 'sacd' }, 'sacdUnsupported'],
    [{ code: 'unsupported_format', format: 'cue_sheet' }, 'cueSheetUnsupported'], [{ code: 'unsupported_format', format: 'mp3' }, 'unsupported']];
  for (const language of ['en', 'pt-BR']) {
    const messages = JSON.parse(read(`locales/${language}.json`));
    for (const [error, key] of reasons) {
      assert.equal(localTagRefusalReason(error), key);
      assert.ok(messages.tagEditor[key]);
    }
    assert.doesNotMatch(read(`locales/${language}.json`), /Early Access to|Ative Acesso Antecipado/);
  }
});
