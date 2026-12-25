import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { validFolderProblems } from '../src/remoteDevice.ts';

test('the phone shows each folder problem and confirms before it sends an action', () => {
  const problem = { key: 'a'.repeat(64), name: 'Music', cause: 'changed', refusal: null, can_use_current: true };
  assert.deepEqual(validFolderProblems([problem, { ...problem, key: '/home/x' }, { ...problem, cause: 'new' }]), [problem]);
  assert.equal(validFolderProblems(undefined), undefined);
  assert.equal(validFolderProblems([]), undefined);
  const app = readFileSync(new URL('../src/App.tsx', import.meta.url), 'utf8');
  assert.equal(app.split('action: "music_folder"').length, 2, 'only the confirmation sends an action');
  for (const key of ['folderCause_not_mounted', 'folderCause_missing', 'folderCause_unreadable', 'folderCause_changed',
    'folderRefusal_empty', 'folderRefusal_no_known_files', 'folderConfirmUse', 'folderConfirmRemove']) {
    assert.equal(app.split(`    ${key}: "`).length, 3, `${key} in both languages`);
  }
});
