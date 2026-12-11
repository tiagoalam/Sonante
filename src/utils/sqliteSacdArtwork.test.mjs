import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";

function loadSqliteLibrary(response = "data:image/jpeg;base64,fixture") {
  const source = readFileSync(new URL("../services/sqliteLibrary.ts", import.meta.url), "utf8");
  const code = ts.transpileModule(source, {
    fileName: "sqliteLibrary.ts",
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  const calls = [];
  const exports = {};
  new Function("require", "exports", code)((name) => {
    assert.equal(name, "@tauri-apps/api/core");
    return { invoke: async (command, args) => { calls.push([command, args]); return response; } };
  }, exports);
  return { sqliteLibrary: exports.sqliteLibrary, calls };
}

test("SACD album artwork reaches the existing source-validated Rust resolver", async () => {
  const { sqliteLibrary, calls } = loadSqliteLibrary();
  const sacdPath = "sqlite-sacd-album://sqlite-sacd-album:7:stereo:0123456789abcdef:YWxidW0vZGlzYy5pc28";

  assert.equal(await sqliteLibrary.albumCover(sacdPath), "data:image/jpeg;base64,fixture");
  assert.deepEqual(calls, [["sqlite_library_album_cover", {
    albumId: "sqlite-sacd-album:7:stereo:0123456789abcdef:YWxidW0vZGlzYy5pc28",
  }]]);
});

test("SACD playback artwork submits only a bounded opaque locator for exact backend resolution", async () => {
  const albumId = "sqlite-sacd-album:7:stereo:0123456789abcdef:QWxidW0uaXNv";
  const { sqliteLibrary, calls } = loadSqliteLibrary(albumId);
  const locator = "sqlite-sacd://7/stereo/1/0123456789abcdef/416c62756d2e69736f";

  assert.equal(await sqliteLibrary.albumForTrack(locator), albumId);
  assert.deepEqual(calls, [["sqlite_library_album_for_track", { trackLocator: locator }]]);
});

test("SACD playback artwork rejects unrelated schemes and overlong locators before IPC", async () => {
  const { sqliteLibrary, calls } = loadSqliteLibrary();
  assert.equal(await sqliteLibrary.albumForTrack("/tmp/album.iso"), null);
  assert.equal(await sqliteLibrary.albumForTrack(`sqlite-sacd://${"7".repeat(16_385)}`), null);
  assert.equal(await sqliteLibrary.albumForTrack("sqlite-sacd-album://sqlite-sacd-album:7:stereo:0123456789abcdef:QWxidW0uaXNv"), null);
  assert.equal(calls.length, 0);
});

test("Web Remote resolves SACD originals through exact locators without weakening media or queue guards", () => {
  const bridge = readFileSync(new URL("../../src-tauri/src/remote_bridge.rs", import.meta.url), "utf8");
  const currentArtwork = bridge.slice(bridge.indexOf("fn artwork("), bridge.indexOf("fn queue_artwork("));
  const artworkLocator = bridge.slice(bridge.indexOf("fn sqlite_artwork_locator("), bridge.indexOf("fn project_queue_page("));
  const queueArtwork = bridge.slice(bridge.indexOf("fn queue_artwork("), bridge.indexOf("\n    }", bridge.indexOf("fn queue_artwork(")));

  assert.match(currentArtwork, /sqlite_artwork_locator\(&media\.current\)/);
  assert.match(artworkLocator, /SqliteLibraryState::is_sqlite_track_locator\(uri\)/);
  assert.match(artworkLocator, /SqliteLibraryState::is_sqlite_sacd_locator\(uri\)/);
  assert.match(currentArtwork, /album_cover_for_track_locator/);
  assert.match(currentArtwork, /sqlite_locator\.is_none\(\)/, "catalog-bound images bypass media-key-only cache entries");
  assert.match(currentArtwork, /if !current\(\)/, "the remote current-media revision is still checked before publishing");
  assert.match(queueArtwork, /queue_track_identity\(track\) != entry\.identity/);
  assert.match(queueArtwork, /queue_artwork_key\(&queue_wire_revision\(&fresh\.revision\), entry\.index, track\) != wanted/);
  assert.match(queueArtwork, /album_cover_for_track_locator/);
  assert.match(queueArtwork, /if !current\(\)/);
});

test("SACD artwork rejects malformed IDs and leaves existing SQLite album contracts intact", async () => {
  const { sqliteLibrary, calls } = loadSqliteLibrary();
  for (const path of [
    "sqlite-sacd-album://sqlite-sacd-album:0:stereo:0123456789abcdef:YWxidW0",
    "sqlite-sacd-album://sqlite-sacd-album:7:stereo:bad:YWxidW0",
    "sqlite-sacd-album://sqlite-sacd-album:7:stereo:0123456789abcdef:../escape",
    "sqlite-sacd-album://sqlite-sacd-album:7:stereo:0123456789abcdef:YWxidW0/extra",
    "sqlite-sacd-album://sqlite-sacd-album:7:stereo:0123456789abcdef:YWxidW0?path=/tmp",
  ]) assert.equal(await sqliteLibrary.albumCover(path), null);
  assert.equal(calls.length, 0);

  assert.equal(await sqliteLibrary.albumCover("sqlite-album://sqlite:7:YWxidW0/disc/1"), "data:image/jpeg;base64,fixture");
  assert.equal(await sqliteLibrary.albumCover("sqlite-album://sqlite-cue-album:7:c2V0"), "data:image/jpeg;base64,fixture");
  assert.deepEqual(calls.map(([command, args]) => [command, args.albumId]), [
    ["sqlite_library_album_cover", "sqlite:7:YWxidW0"],
    ["sqlite_library_album_cover", "sqlite-cue-album:7:c2V0"],
  ]);
});

test("SACD grid cards and album details share the validated local cover resolver", () => {
  const artworkSession = readFileSync(new URL("./localArtworkSession.ts", import.meta.url), "utf8");
  const browser = readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8");
  assert.match(artworkSession, /path\.startsWith\("sqlite-sacd-album:\/\/"\)\) return sqliteLibrary\.albumCover\(path\)/);
  assert.match(browser, /getLocalAlbumCover\(album,[\s\S]*?sqliteBacked\)/);
  assert.match(browser, /getLocalAlbumCover\(selectedAlbum,[\s\S]*?sqliteBacked\)/);
});
