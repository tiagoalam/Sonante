import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { folderActionCommand, folderFailureReason } from '../src/utils/folderProblems.ts';

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');

test('each cause has its own words and each action is confirmed before it is sent', () => {
  const component = read('src/components/LocalFolderProblems.tsx');
  assert.match(read('src/App.tsx'), /<LocalFolderProblems health=/);
  assert.equal(component.split('invoke(folderActionCommand').length, 2, 'only the confirmation sends an action');
  assert.match(component, /onClick=\{\(\) => void run\(\)\}/);
  assert.match(component, /problem\.canUseCurrent && /);
  for (const command of ['local_folder_problems', folderActionCommand('use'), folderActionCommand('remove')]) {
    assert.ok(read('src-tauri/src/lib.rs').includes(`            ${command},\n`), command);
  }
  for (const language of ['en', 'pt-BR']) {
    const text = JSON.parse(read(`src/locales/${language}.json`)).folderProblems;
    assert.deepEqual(Object.keys(text.cause).sort(), ['changed', 'missing', 'not_mounted', 'unreadable']);
    assert.deepEqual(Object.keys(text.refusal).sort(), ['empty', 'no_known_files']);
    assert.deepEqual(Object.keys(text.confirm).sort(), ['remove', 'use']);
  }
  assert.equal(folderFailureReason('FOLDER_ACTION_REFUSED:busy'), 'busy');
  assert.equal(folderFailureReason('FOLDER_ACTION_REFUSED:not_eligible'), 'other');
});
