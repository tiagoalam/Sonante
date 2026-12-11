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
  assert.match(service, /invoke<IndexResult>\("sqlite_library_verify_source", \{ sourceId, operationId \}\)/);
  assert.match(app, /sqlite-library-index-progress/);
  assert.match(app, /sqliteLibrary\.verify\(Number\(match\[1\]\), operationId\)/);
  assert.match(browser, /sqliteBacked\s*\?\s*await onSqliteVerifySource\?\.\(source \?\? ""\)/);
  assert.match(browser, /t\("sqliteLibrary\.refreshLibrary"\)/);
  assert.match(app, /onSqliteVerifySource=\{verifySqliteSource\}/);
});

test("trash query and purge use backend eligibility, confirmation, source scope and returned counts", () => {
  assert.match(service, /invoke<TrashResult>\("sqlite_library_trash"/);
  assert.match(service, /invoke<PurgeTrashResult>\("sqlite_library_purge_trash", \{ sourceId \}\)/);
  assert.doesNotMatch(browser, /sqliteLibrary\.trash|trashPanel|purgeTrash/);
  assert.match(settings, /sqliteLibrary\.trash\(\)/);
  assert.match(settings, /file\.eligible/);
  assert.match(settings, /window\.confirm\(t\("sqliteLibrary\.purgeConfirm"/);
  assert.match(settings, /sqliteLibrary\.purgeTrash\(source\.sourceId\)/);
  assert.match(settings, /purgeResult", result/);
  assert.match(settings, /trashNoPhysicalDelete/);
  assert.match(settings, /network_origin_unverified/);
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
  assert.match(app, /for \(const source of sqliteSources\) await verifySqliteSource/);
  assert.match(home, /id: "library-refresh"/);
  assert.doesNotMatch(home, /trashTitle|trashCount|purgeTrash/);
});
