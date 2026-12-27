import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");
const service = read("../src/services/sqliteLibrary.ts");
const browser = read("../src/components/LocalBrowserView.tsx");
const settings = read("../src/components/SqliteSourcesSettings.tsx");
const app = read("../src/App.tsx");
const home = read("../src/components/appliance/ApplianceHome.tsx");
const bootstrap = read("../src/utils/appBootstrap.ts");

test("Local refresh reuses verify and keeps the existing per-operation progress path", () => {
  assert.match(service, /invoke<IndexResult>\("sqlite_library_verify_source", \{ sourceId, operationId, confirmEmpty \}\)/);
  assert.match(app, /sqlite-library-index-progress/);
  assert.match(app, /sqliteLibrary\.verify\(Number\(match\[1\]\), operationId, confirmEmpty\)/);
  assert.match(browser, /async sourceId => await onSqliteVerifySource\?\.\(sourceId\)/);
  assert.match(browser, /t\("sqliteLibrary\.refreshLibrary"\)/);
  assert.match(app, /onSqliteVerifySource=\{verifySqliteSource\}/);
});

test("trash query and purge use backend eligibility, confirmation, source scope and returned counts", () => {
  assert.match(service, /invoke<TrashResult>\("sqlite_library_trash"/);
  assert.match(service, /invoke<PurgeTrashResult>\("sqlite_library_purge_trash", \{ sourceId, keys \}\)/);
  assert.match(service, /invoke<RemovalEffects>\("sqlite_library_removal_effects", \{ sourceId, keys \}\)/);
  assert.doesNotMatch(browser, /sqliteLibrary\.trash|trashPanel|purgeTrash/);
  assert.match(settings, /sqliteLibrary\.trash\(\)/);
  assert.match(settings, /file\.eligible/);
  assert.match(settings, /t\("sqliteLibrary\.purgeConfirm"[\s\S]*window\.confirm\(question\)[\s\S]*sqliteLibrary\.purgeTrash\(source\.sourceId, keys\)/);
  assert.match(settings, /purgeResult", result/);
  assert.match(settings, /trashNoPhysicalDelete/);
  assert.match(settings, /sqliteLibrary\.unknownStorage/);
  assert.match(settings, /sqliteLibrary\.removalBlocked\./);
  assert.match(settings, /onCatalogChanged/);
  assert.match(settings, /libraryMaintenance/);
  assert.match(settings, /incrementalUpdateAction/);
  assert.match(settings, /fullReindexAction/);
  assert.match(settings, /refreshTrashList/);
  assert.doesNotMatch(settings, /trashRefresh/);
});

test("library refresh is an optional Appliance shortcut and does not replace defaults", () => {
  assert.match(bootstrap, /DEFAULT_APPLIANCE_SHORTCUTS: readonly ApplianceShortcutId\[\] = \["direct", "equalizer", "favorites", "playlists", "radio", "history"\]/);
  assert.match(app, /sourceEnabled\(config, "local"\) \? \["library-refresh"\]/);
  assert.match(app, /checkLibrarySources\(sqliteSources\.map\(.*\), verifySqliteSource\)/);
  assert.match(home, /id: "library-refresh"/);
  assert.doesNotMatch(home, /trashTitle|trashCount|purgeTrash/);
});
