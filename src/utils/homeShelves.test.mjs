import test from "node:test";
import assert from "node:assert/strict";
import { recentlyHeardAlbums } from "./applianceHome.ts";
import { createHomeSources, favoriteItems } from "./homeShelves.ts";
import { HOME_CACHE_KEY, accountMark, cachedShelf, keepShelf, pruneHomeCache, purgeHomeSource } from "./homeCache.ts";

const memory = () => {
  const map = new Map();
  return { getItem: key => map.get(key) ?? null, setItem: (key, value) => map.set(key, value), removeItem: key => map.delete(key), map };
};
const wait = ms => new Promise(done => setTimeout(done, ms));
const config = { sources: { local: true, plex: true, navidrome: true, jellyfin: true }, plex_server_id: "srv" };
const never = () => new Promise(() => {});

test("the cache keeps only what a card draws: no token, address or connection", () => {
  const store = memory();
  keepShelf("plex", "srv:1", "recent", [{ rank: 0, album: { kind: "plex", identity: "i", album: { rating_key: "1", title: "T", artist: "A", server_id: "srv",
    token: "SECRET-TOKEN", url: "http://h/?X-Plex-Token=SECRET-TOKEN", thumb: { server_id: "srv", path: "/library/thumb?X-Plex-Token=SECRET-TOKEN" } } } }], store);
  keepShelf("navidrome", "account", "recent", [{ rank: 0, album: { kind: "navidrome", identity: "n", connectionId: "SESSION-ID", accountId: "account",
    album: { id: "2", title: "N", artist: "A", cover_id: "c", password: "SECRET-PASSWORD" } } }], store);
  const written = store.map.get(HOME_CACHE_KEY);
  assert.doesNotMatch(written, /SECRET|SESSION-ID|http:|password|token/i);
  assert.equal(cachedShelf("navidrome", "recent", store)[0].album.connectionId, "");
  assert.equal(cachedShelf("plex", "recent", store)[0].album.album.thumb, undefined);
});

test("another account, a disconnection or a disabled source drops what was kept of it, and only of it", () => {
  const store = memory();
  const item = kind => ({ rank: 0, album: { kind, identity: kind, connectionId: "c", accountId: "a", album: { id: "1", title: "T", artist: "A" } } });
  keepShelf("navidrome", "first", "recent", [item("navidrome")], store);
  keepShelf("jellyfin", "first", "recent", [item("jellyfin")], store);
  keepShelf("navidrome", "second", "favorites", [item("navidrome")], store);
  assert.equal(cachedShelf("navidrome", "recent", store), undefined, "another account starts from nothing");
  pruneHomeCache({ navidrome: "second", jellyfin: undefined }, store);
  assert.equal(cachedShelf("navidrome", "favorites", store).length, 1);
  pruneHomeCache({ navidrome: "third" }, store);
  assert.equal(cachedShelf("navidrome", "favorites", store), undefined);
  assert.equal(cachedShelf("jellyfin", "recent", store).length, 1);
  pruneHomeCache({ jellyfin: false }, store);
  assert.equal(cachedShelf("jellyfin", "recent", store), undefined);
  keepShelf("jellyfin", "x", "recent", [item("jellyfin")], store);
  purgeHomeSource("jellyfin", store);
  assert.doesNotMatch(store.map.get(HOME_CACHE_KEY), /"jellyfin":\{/);
});

test("the cache is bounded in items and in size", () => {
  const store = memory();
  const big = index => ({ rank: index, album: { kind: "local", identity: "x".repeat(2000) + index, album: { id: "i".repeat(2000), title: "t".repeat(2000), artist: "a".repeat(2000), folder_path: "f".repeat(2000) } } });
  for (const shelf of ["recent", "heard", "favorites"]) keepShelf("local", "local", shelf, Array.from({ length: 500 }, (_, i) => big(i)), store);
  assert.ok(cachedShelf("local", "recent", store).length <= 12);
  assert.ok(store.map.get(HOME_CACHE_KEY).length <= 128 * 1024);
  assert.equal(accountMark("token").length, 8);
});

const recentOf = (library, stamps) => ({ items: stamps.map(added => ({ added_at: added, album: { rating_key: `${library}-${added}`, title: `${library} ${added}`, artist: "A", server_id: "srv", library_id: library } })) });
const services = overrides => ({ plex: { getLibraries: async () => [{ key: "1" }, { key: "2" }], getDiscoverRecent: async (_server, key) => recentOf(key, key === "1" ? [30, 10] : [40, 20]) },
  remote: { navidrome: { status: never }, jellyfin: { status: never } }, favorites: async () => [], ...overrides });

test("Plex libraries share one tab, newest first across them; one that fails does not hide the other", async () => {
  const all = await createHomeSources(services()).plexRecent("srv", "en", "srv:1", 10);
  assert.deepEqual(all.items.map(item => item.album.album.title), ["2 40", "1 30", "2 20", "1 10"]);
  assert.equal(all.partial, false);
  const broken = await createHomeSources(services({ plex: { getLibraries: async () => [{ key: "1" }, { key: "2" }],
    getDiscoverRecent: async (_server, key) => { if (key === "2") throw new Error("offline"); return recentOf(key, [30]); } } })).plexRecent("srv", "en", "srv:1", 10);
  assert.deepEqual([broken.items.length, broken.partial], [1, true]);
});

test("a slow Plex library does not keep the others off the screen", async () => {
  let release;
  const slow = new Promise(done => { release = done; });
  const early = [];
  const reading = createHomeSources(services({ plex: { getLibraries: async () => [{ key: "1" }, { key: "2" }],
    getDiscoverRecent: async (_server, key) => { if (key === "2") await slow; return recentOf(key, [30]); } } }))
    .plexRecent("srv", "en", "srv:1", 10, items => early.push(items.map(item => item.album.album.title)));
  await new Promise(done => setImmediate(done));
  assert.deepEqual(early, [["1 30"]]);
  release();
  assert.equal((await reading).items.length, 2);
});

test("a source that never answers ends at the deadline", async () => {
  const sources = createHomeSources(services(), 20);
  await assert.rejects(sources.remoteRecent("navidrome", 10), /HOME_DEADLINE/);
  await assert.rejects(sources.remoteFavorites("jellyfin", 10), /HOME_DEADLINE/);
});

test("Local and Plex favorites are read apart and keep the order of the list", () => {
  const favorites = [
    { id: "p1", source: "plex", title: "P", artist: "A", path_or_key: "p1", plex_image: { server_id: "srv", path: "/t" } },
    { id: "l1", source: "local", title: "L", artist: "A", path_or_key: "sqlite-album://local/1" },
    { id: "gone", source: "plex", title: "G", artist: "A", path_or_key: "g", exists: false },
  ];
  const albums = [{ id: "l1", folder_path: "sqlite-album://local/1", title: "L", artist: "A" }];
  assert.deepEqual(favoriteItems(favorites, "plex", config, [], true, 10).map(item => [item.rank, item.album.album.rating_key]), [[0, "p1"]]);
  assert.deepEqual(favoriteItems(favorites, "local", config, albums, true, 10).map(item => [item.rank, item.album.kind]), [[1, "local"]]);
});

test("a navidrome listen is resolved on the current connection, once, and only for the same account", async () => {
  const calls = [];
  const sources = createHomeSources(services({ remote: { jellyfin: {}, navidrome: {
    status: async () => ({ connection_id: "current", account_id: "me" }),
    songNavigation: async locator => { calls.push("navigation"); return { account_id: locator.account_id, album_id: "al" }; },
    album: async (connection, id) => { calls.push(`album ${connection}`); return { album: { id, title: "T", artist: "A" } }; },
  } } }));
  const entry = account => ({ id: account, played_at: 1, track: { title: "Song", media_locator: { kind: "navidrome", connection_id: "", account_id: account, song_id: "s" } } });
  const resolve = sources.heardResolver(config, true);
  assert.equal((await resolve(entry("me"), [])).album.connectionId, "current");
  await resolve(entry("me"), []);
  assert.equal(await resolve(entry("someone-else"), []), null);
  assert.deepEqual(calls, ["navigation", "album current", "navigation"]);
});

const listen = (id, played_at, kind) => ({ id, played_at, track: { title: "Song", media_locator: { kind, id } } });
const found = (kind, id) => ({ album: { kind, identity: `${kind}-${id}`, album: { title: id } } });

test("a source that does not answer holds up nothing but itself, and the order stays by time", async () => {
  // The newest listens belong to the source that never answers.
  const history = { enabled: true, entries: [listen("j1", 100, "jellyfin"), listen("j2", 99, "jellyfin"),
    ...Array.from({ length: 8 }, (_, i) => listen(`p${i}`, 50 - i, "plex"))] };
  let asked = 0, active = 0, most = 0, dead = 0;
  const progress = [];
  const started = performance.now();
  const entries = await recentlyHeardAlbums(history, config, [], async entry => {
    const kind = entry.track.media_locator.kind;
    if (kind === "jellyfin") { dead++; return new Promise(() => {}); }
    asked++; most = Math.max(most, ++active);
    await wait(10); active--;
    return found(kind, entry.id);
  }, 6, 60, { concurrency: 3, deadlineMs: 80, onProgress: value => progress.push({ at: performance.now() - started, value }) });
  assert.ok(progress.some(step => step.at < 70 && step.value.entries.length >= 6), "Plex is on screen before the deadline of the other");
  assert.deepEqual(entries.map(item => item.entry.id), ["p0", "p1", "p2", "p3", "p4", "p5"]);
  assert.deepEqual([...progress.at(-1).value.failed], ["jellyfin"]);
  assert.equal(dead, 2, "after one deadline the source is not asked again");
  assert.equal(most, 3, "a few entries at a time, not one");
  assert.ok(asked <= 8);
});

test("a source that answers with errors is reported as failed, so that what was kept of it stays", async () => {
  const history = { enabled: true, entries: [listen("n1", 2, "navidrome"), listen("p1", 1, "plex")] };
  let last;
  await recentlyHeardAlbums(history, config, [], async entry => {
    if (entry.id === "n1") throw new Error("offline");
    return null;
  }, 6, 60, { onProgress: value => { last = value; } });
  assert.deepEqual([...last.failed], ["navidrome"]);
  assert.deepEqual([...last.settled].sort(), ["navidrome", "plex"]);
});
