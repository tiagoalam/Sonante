import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

const [en, pt] = await Promise.all([
  readFile(new URL('../src/locales/en.json', import.meta.url), 'utf8').then(JSON.parse),
  readFile(new URL('../src/locales/pt-BR.json', import.meta.url), 'utf8').then(JSON.parse),
]);

test('Recent is the feature name while recently added remains distinct in both app locales', () => {
  assert.equal(en.history.title, 'Recent');
  assert.equal(pt.history.title, 'Recentes');
  assert.equal(en.appliance.viewHistory, 'View Recent');
  assert.equal(pt.appliance.viewHistory, 'Ver Recentes');
  assert.equal(en.history.sources, 'Recent source');
  assert.equal(pt.history.sources, 'Origem das faixas recentes');
  assert.equal(en.appliance.recentlyAdded, 'Recently added');
  assert.equal(pt.appliance.recentlyAdded, 'Adicionados recentemente');
  assert.match(en.history.activityHint, /history/);
  assert.match(pt.history.activityHint, /histórico/);
});

test('Remote home keeps descriptive Recently played and Recently added shelf names', async () => {
  const remote = await readFile(new URL('../src-tauri/remote-web-ui/src/App.tsx', import.meta.url), 'utf8');
  assert.match(remote, /recentlyListened:\s*"Recently played"/);
  assert.match(remote, /recentlyAdded:\s*"Recently added"/);
  assert.match(remote, /recentlyListened:\s*"Ouvidos recentemente"/);
  assert.match(remote, /recentlyAdded:\s*"Adicionados recentemente"/);
});
