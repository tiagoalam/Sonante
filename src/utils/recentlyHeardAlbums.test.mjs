import test from "node:test";
import assert from "node:assert/strict";
import { recentlyHeardAlbums } from "./applianceHome.ts";

const album = (id, folder_path, source_id = "local-source") => ({ id, source_id, title: "Blue", artist: "Group", folder_path,
  track_count: 2, discs: [{ number: 1, label: "Disc 1", folder_path, track_count: 2 }] });
const entry = (id, played_at, uri, metadata = {}) => ({ id, played_at,
  track: { title: metadata.title ?? "Song", artist: metadata.artist ?? "Group", album: metadata.album ?? "Blue", media_locator: { kind: "local", uri } } });
const config = { sources: { local: true, plex: true, navidrome: true } };

test("recent listens group by the resolved catalog album identity and keep the newest play first", async () => {
  const firstVersion = album("album-a", "Music/Blue Deluxe");
  const secondVersion = album("album-b", "Music/Blue Remaster");
  const otherSource = album("album-c", "NAS/Blue Deluxe", "nas-source");
  const history = { enabled: true, entries: [
    entry("old-a", 10, "Music/Blue Deluxe/01.flac"),
    entry("new-b", 30, "Music/Blue Remaster/01.flac"),
    entry("new-a", 40, "Music/Blue Deluxe/02.flac"),
    entry("unknown", 50, "Music/Unavailable/01.flac"),
    entry("same-name-other-source", 60, "NAS/Blue Deluxe/01.flac"),
  ] };
  const results = await recentlyHeardAlbums(history, config, [firstVersion, secondVersion, otherSource], async current => {
    const found = current.id === "same-name-other-source" ? otherSource : current.id === "new-a" || current.id === "old-a" ? firstVersion
      : current.id === "new-b" ? secondVersion : null;
    return found ? { album: { kind: "local", album: found, identity: JSON.stringify(["local", found.source_id, found.id]) } } : null;
  });
  assert.deepEqual(results.map(item => [item.entry.id, item.album.album.id]), [["same-name-other-source", "album-c"], ["new-a", "album-a"], ["new-b", "album-b"]]);
  assert.equal(results[0].album.album.source_id, "nas-source", "same title/artist from another source remains independently identified");
  assert.notEqual(results[1].album.album.id, results[2].album.album.id, "same title/artist in distinct album versions remains separate");
});

test("unresolved history entries are omitted rather than matched by title or artist", async () => {
  const available = album("known", "Music/Blue");
  const history = { enabled: true, entries: [entry("unmatched", 10, "Music/Missing/01.flac", { album: "Blue", artist: "Group" })] };
  assert.deepEqual(await recentlyHeardAlbums(history, config, [available]), []);
});

test("SQLite history relies on the supplied catalog resolver and uses its exact album id", async () => {
  const catalog = [album("release-one", "SQLite/one"), album("release-two", "SQLite/two")];
  const history = { enabled: true, entries: [entry("sqlite", 20, "sqlite-track://7/opaque", { album: "Blue", artist: "Group" })] };
  const results = await recentlyHeardAlbums(history, config, catalog, async current => current.id === "sqlite"
    ? { album: { kind: "local", album: catalog[1], identity: JSON.stringify(["local", catalog[1].source_id, catalog[1].id]) } } : null);
  assert.deepEqual(results.map(item => item.album.album.id), ["release-two"]);
  assert.deepEqual(await recentlyHeardAlbums(history, { sources: { local: false } }, catalog, async () => ({ album: { kind: "local", album: catalog[0], identity: "x" } })), []);
});

test("remote source and album identities stay distinct and resolution is bounded to recent history", async () => {
  const events = Array.from({ length: 20 }, (_, index) => ({ id: `n${index}`, played_at: 100 - index,
    track: { title: "Song", artist: "Same", album: "Same", media_locator: { kind: "plex", server_id: "s", part_key: `/p/${index}` } } }));
  let queries = 0;
  const results = await recentlyHeardAlbums({ enabled: true, entries: events }, config, [], async current => {
    queries++;
    const library = current.id === "n0" ? "lib-a" : "lib-b";
    const rating_key = current.id === "n0" ? "edition-a" : "edition-b";
    return { album: { kind: "plex", album: { title: "Same", artist: "Same", server_id: "s", library_id: library, rating_key }, identity: JSON.stringify(["plex", "s", library, rating_key]) } };
  }, 5, 12);
  assert.equal(queries, 12, "the resolver stops at the configured scan limit instead of reading the whole history");
  assert.deepEqual(results.map(item => item.album.identity), [JSON.stringify(["plex", "s", "lib-a", "edition-a"]), JSON.stringify(["plex", "s", "lib-b", "edition-b"]) ]);
});

test("remote source failures are skipped without rejecting the Home result", async () => {
  const history = { enabled: true, entries: [
    { id: "offline", played_at: 20, track: { title: "Song", album: "Blue", artist: "Group", media_locator: { kind: "navidrome", connection_id: "gone", song_id: "x" } } },
    entry("local", 10, "Music/Blue/01.flac"),
  ] };
  const local = album("local-blue", "Music/Blue");
  const results = await recentlyHeardAlbums(history, config, [local], async current => {
    if (current.id === "offline") throw new Error("source unavailable");
    return { album: { kind: "local", album: local, identity: "local-blue" } };
  });
  assert.deepEqual(results.map(item => item.album.album.id), ["local-blue"]);
});
