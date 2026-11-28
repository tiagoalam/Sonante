import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";

const source = readFileSync(new URL("./queueAlbumLoader.ts", import.meta.url), "utf8");
const compiled = ts.transpileModule(source, {
  fileName: "queueAlbumLoader.ts",
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText;

function fixture({ albums, groups, albumId = albums[0]?.id } = {}) {
  const calls = [];
  const dependencies = {
    "../services/audio": { audioService: {
      getLocalAlbums: async () => { calls.push(["albums"]); return albums; },
      getLocalAlbumTracks: async id => { calls.push(["tracks", id]); return groups; },
    } },
    "../services/plex": { plexService: {} },
    "../services/sqliteLibrary": { sqliteLibrary: {
      albumForTrack: async locator => { calls.push(["resolve", locator]); return albumId; },
    } },
    "./localAlbumCatalogSession": { localAlbumCatalog: { getSnapshot: () => ({ loaded: false, albums: [] }) } },
    "./playerNavigation": { localAlbumForMedia: () => { calls.push(["legacy-path-match"]); return null; } },
    "./localAlbumDiscs": { flattenAlbumDiscs: value => ({ tracks: value.flatMap(group => group.tracks) }) },
    "./queueActions": { localQueueTrack: (item, album) => ({
      title: item.title || item.name, artist: item.artist || album?.artist || "", album: item.album || album?.title || "",
      media_locator: { kind: "local", uri: item.path }, duration: item.duration,
    }), plexQueueTrack: item => item },
  };
  const exports = {};
  new Function("require", "exports", compiled)(id => {
    assert.ok(id in dependencies, id);
    return dependencies[id];
  }, exports);
  return { ...exports, calls };
}

test("SQLite track and CUE album queue actions use exact catalog identity and preserve disc order", async () => {
  const trackUri = "sqlite-track://17/QWxidW0vMDEud2F2";
  const cueUri = "sqlite-cue://17/QWxidW0vaW1hZ2UuY3Vl/2";
  const selected = { id: "sqlite:17:album-key", title: "Album from catalog", artist: "Catalog Artist" };
  const albums = [
    { id: "sqlite:18:homonym", title: selected.title, artist: "Other source" },
    selected,
  ];
  for (const locator of [trackUri, cueUri]) {
    const groups = [
      { disc: { number: 1 }, tracks: [{ path: "sqlite-track://17/QWxidW0vMDEud2F2", name: "one.wav" }] },
      { disc: { number: 2 }, tracks: [{ path: cueUri, name: "Track 02", title: "Second" }] },
    ];
    const f = fixture({ albums, groups, albumId: selected.id });
    const tracks = await f.loadQueuedAlbum({ title: "Track", media_locator: { kind: "local", uri: locator } });
    assert.deepEqual(f.calls, [["resolve", locator], ["albums"], ["tracks", selected.id]]);
    assert.equal(tracks.length, 2);
    assert.deepEqual(tracks.map(item => item.media_locator.uri), groups.flatMap(group => group.tracks.map(item => item.path)));
    assert.equal(tracks[0].artist, selected.artist, "catalog artist supplies missing per-track metadata");
    assert.equal(tracks[1].album, selected.title);
    assert.ok(!f.calls.some(call => call[0] === "legacy-path-match"), "opaque locators never enter path matching");
  }
});

test("SQLite album queue rejects stale membership and unresolved identities", async () => {
  const uri = "sqlite-track://17/QWxidW0vMDEud2F2";
  const album = { id: "sqlite:17:album-key", title: "Album", artist: "Artist" };
  const track = { title: "Track", media_locator: { kind: "local", uri } };
  const stale = fixture({ albums: [album], groups: [{ disc: { number: 1 }, tracks: [{ path: "sqlite-track://17/QWxidW0vMDIud2F2", name: "other.wav" }] }] });
  await assert.rejects(stale.loadQueuedAlbum(track), error => error === "QUEUE_INSERT_ALBUM_UNAVAILABLE");
  assert.deepEqual(stale.calls, [["resolve", uri], ["albums"], ["tracks", album.id]]);

  const missing = fixture({ albums: [album], groups: [], albumId: null });
  await assert.rejects(missing.loadQueuedAlbum(track), error => error === "QUEUE_INSERT_ALBUM_UNAVAILABLE");
  assert.deepEqual(missing.calls, [["resolve", uri]]);
});
