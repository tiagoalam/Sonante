import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { lookupAlbumArtwork, LocalArtworkResolver, artworkReadBlocked, onlineArtworkCacheKey } from "./localArtwork.ts";

const album = {
  id: "root|album", title: "Album", artist: "Artist", year: "2000",
  folder_path: "root/CD1", discs: [
    { folder_path: "root/CD1" },
    { folder_path: "root/CD2" },
    { folder_path: "root/CD3" },
  ],
};

test("online artwork identity follows trimmed album, artist, and year search metadata", () => {
  const key = onlineArtworkCacheKey(album);
  assert.equal(onlineArtworkCacheKey({ id: "root|album", title: "Album", artist: "Artist", year: null }),
    '["root|album","Album","Artist",null]', "serialized profile matches the Rust cache key");
  assert.equal(key, onlineArtworkCacheKey({ ...album, id: " root|album ", title: " Album ", artist: " Artist ", year: " 2000 " }));
  for (const changed of [
    { ...album, title: "Corrected album" },
    { ...album, artist: "Corrected artist" },
    { ...album, year: "2001" },
    { ...album, id: "other-album" },
  ]) assert.notEqual(onlineArtworkCacheKey(changed), key);
  assert.equal(onlineArtworkCacheKey({ ...album, year: "not-a-year" }),
    onlineArtworkCacheKey({ ...album, year: null }), "invalid years are excluded just as they are in the request validator");
});

test("online cover memory and concurrent requests are separated when search metadata changes", async () => {
  const original = { ...album, id: "same-album" }, changed = { ...original, artist: "Corrected artist" };
  const calls = [];
  const resolver = new LocalArtworkResolver(async () => null, async item => { calls.push(item.artist); return `cover:${item.artist}`; }, 10, async () => "miss");
  resolver.setContext(false, [original]);
  assert.equal(await resolver.resolve(original, true, false), `cover:${original.artist}`);
  resolver.setContext(false, [changed]);
  assert.equal(resolver.get(changed.id), null, "same AlbumId cannot reuse the old online image");
  assert.equal(await resolver.resolve(changed, true, false), `cover:${changed.artist}`);
  assert.deepEqual(calls, [original.artist, changed.artist]);

  const gates = [pending(), pending()], concurrentCalls = [];
  const first = lookupAlbumArtwork(original, async () => null, async item => { concurrentCalls.push(item.artist); return gates[0].promise; }, true, false);
  await new Promise(resolve => setImmediate(resolve));
  const second = lookupAlbumArtwork(changed, async () => null, async item => { concurrentCalls.push(item.artist); return gates[1].promise; }, true, false);
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(concurrentCalls, [original.artist, changed.artist], "different searches do not share an in-flight response");
  gates[1].resolve("new cover"); gates[0].resolve("old cover");
  assert.deepEqual(await Promise.all([first, second]), ["old cover", "new cover"]);
});

test("mutating metadata in place cannot join or publish an old resolver request", async () => {
  const item = { ...album, id: "mutable" }, catalog = [item];
  const gates = [pending(), pending()], calls = [];
  const resolver = new LocalArtworkResolver(async () => null, async currentAlbum => {
    const index = calls.push(currentAlbum.artist) - 1;
    return gates[index].promise;
  }, 10, async () => "miss");
  resolver.setContext(false, catalog);
  const old = resolver.resolve(item, true, false);
  for (let attempt = 0; attempt < 20 && calls.length < 1; attempt++) await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls, ["Artist"]);
  item.artist = "Changed artist";
  resolver.setContext(false, catalog);
  const fresh = resolver.resolve(item, true, false);
  for (let attempt = 0; attempt < 20 && calls.length < 2; attempt++) await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls, ["Artist", "Changed artist"]);
  gates[1].resolve("new profile");
  assert.equal(await fresh, "new profile");
  gates[0].resolve("old profile");
  assert.equal(await old, "new profile");
  assert.equal(resolver.get(item.id), "new profile");
});

test("local artwork wins and online is not called", async () => {
  let online = 0;
  const result = await lookupAlbumArtwork(album, async () => "local", async () => { online++; return "online"; }, true, false);
  assert.equal(result, "local");
  assert.equal(online, 0);
});

test("only a successfully resolved online cover invokes the persistence hook", async () => {
  const events = [];
  const onlineAlbum = { ...album, id: "sqlite:3:YWxidW0" };
  const resolver = new LocalArtworkResolver(async () => null, async () => "data:image/jpeg;base64,online",
    10, async () => "miss", (...args) => events.push(args));
  resolver.setContext(false, [onlineAlbum]);
  assert.equal(await resolver.resolve(onlineAlbum, true, false), "data:image/jpeg;base64,online");
  assert.deepEqual(events, [[onlineAlbum, "data:image/jpeg;base64,online", "online"]]);

  events.length = 0;
  const disabledAlbum = { ...onlineAlbum, id: "sqlite:3:Yg" };
  resolver.setContext(false, [onlineAlbum, disabledAlbum]);
  assert.equal(await resolver.resolve(disabledAlbum, false, false), null);
  assert.deepEqual(events, [], "an absent or preference-disabled cover cannot be persisted as online artwork");
});

test("SQLite confirmed misses use the online artwork flow without rereading the NAS and obey its setting/cache", async () => {
  const item = { ...album, id: "sqlite:3:YWxidW0" };
  let localReads = 0, onlineReads = 0, cacheStatus = "miss";
  const resolver = new LocalArtworkResolver(async () => { localReads++; return null; },
    async () => { onlineReads++; return "data:image/jpeg;base64,online"; }, 10,
    async () => cacheStatus);
  resolver.setContext(false, [item]);
  assert.equal(await resolver.resolveOnlineOnly(item, false, false), null);
  assert.equal(await resolver.resolveOnlineOnly(item, true, false), "data:image/jpeg;base64,online");
  assert.deepEqual([localReads, onlineReads], [0, 1], "confirmed SQLite misses do not repeat original-file I/O");
  assert.equal(resolver.getSource(item.id), "online");
  cacheStatus = "negative";
  const negative = { ...item, id: "sqlite:3:YWxidDI" };
  resolver.setContext(false, [item, negative]);
  assert.equal(await resolver.resolveOnlineOnly(negative, true, false), null);
  assert.deepEqual([localReads, onlineReads], [0, 1], "negative online-cache results prevent repeated lookups");
});

test("SQLite album and per-disc artwork aliases issue one source lookup on a miss", async () => {
  const albumId = "sqlite:7:YWxidW0";
  const sqliteAlbum = {
    ...album,
    id: albumId,
    folder_path: `sqlite-album://${albumId}`,
    discs: [1, 2, 3].map(number => ({ folder_path: `sqlite-album://${albumId}/disc/${number}` })),
  };
  const paths = [];
  assert.equal(await lookupAlbumArtwork(sqliteAlbum, async path => { paths.push(path); return null; },
    async () => assert.fail("online is disabled for SQLite"), false, false), null);
  assert.deepEqual(paths, [`sqlite-album://${albumId}`],
    "all virtual disc locators resolve to one backend album ID and must not repeat SQLite/filesystem work");
});

test("a generation-scoped persisted SQLite thumbnail avoids rereading its source", async () => {
  let reads = 0;
  const resolver = new LocalArtworkResolver(async () => { reads++; return "network-cover"; }, async () => assert.fail("online disabled"));
  resolver.setContext(false, [album]);
  resolver.seedPersistedLocal(album.id, "persisted-thumbnail");
  assert.equal(await resolver.resolve(album, false, false), "persisted-thumbnail");
  assert.equal(resolver.getSource(album.id), "local");
  assert.equal(reads, 0);
});

test("playback can upgrade a persisted SQLite presentation thumbnail to full source artwork", async () => {
  let reads = 0;
  const resolver = new LocalArtworkResolver(async () => { reads++; return "original-source-art"; }, async () => assert.fail("online disabled"));
  resolver.setContext(false, [album]);
  resolver.seedPersistedLocal(album.id, "small-persisted-thumbnail");
  assert.equal(await resolver.resolve(album, false, false, undefined, true, false, true), "original-source-art");
  assert.equal(reads, 1);
  assert.equal(resolver.get(album.id), "original-source-art");
  assert.equal(await resolver.resolve(album, false, false), "original-source-art", "later cards reuse the upgraded image");
  assert.equal(reads, 1);
});

test("a browser remount cannot replace upgraded source artwork with its saved thumbnail", async () => {
  const resolver = new LocalArtworkResolver(async () => "original-source-art", async () => null);
  resolver.setContext(false, [album]);
  resolver.seedPersistedLocal(album.id, "small-preview");
  await resolver.resolve(album, false, false, undefined, true, false, true);
  resolver.seedPersistedLocal(album.id, "small-preview");
  assert.equal(resolver.get(album.id), "original-source-art");
});

test("a changed SQLite catalog drops session-local covers before generation-scoped thumbnails are reseeded", () => {
  const resolver = new LocalArtworkResolver(async () => null, async () => null);
  resolver.setContext(false, [album]);
  resolver.seedPersistedLocal(album.id, "old-generation-cover");
  resolver.clearLocalCovers();
  assert.equal(resolver.get(album.id), null);
  assert.equal(resolver.getSource(album.id), null);
});

test("SQLite browser and Explore seed persisted thumbnails before scheduling source reads", () => {
  const browser = readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8");
  const explore = readFileSync(new URL("../components/ExploreView.tsx", import.meta.url), "utf8");
  const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.match(browser, /sqliteBacked \? localAlbumThumbnails\.get\(album\) : null[\s\S]*seedPersistedLocal/);
  assert.match(browser, /sqliteBacked \? localAlbumThumbnails\.get\(selectedAlbum\) : null[\s\S]*seedPersistedLocal[\s\S]*return;/);
  assert.match(explore, /sqliteBacked && entry\.source === "local" \? localAlbumThumbnails\.get\(entry\.album\) : null[\s\S]*seedPersistedLocal/);
  assert.match(app, /<ExploreView context=\{exploreContext\} sqliteBacked=\{sqliteMode\}/);
  assert.match(app, /if \(sqliteMode && sqliteArtworkAlbumsRef\.current !== localCatalog\.albums\)[\s\S]*localArtworkResolver\.clearLocalCovers\(\)/);
});

test("development artwork diagnostics expose bounded renderer and persistent-store counts without album identifiers", () => {
  const session = readFileSync(new URL("./localArtworkSession.ts", import.meta.url), "utf8");
  const service = readFileSync(new URL("../services/sqliteLibrary.ts", import.meta.url), "utf8");
  assert.match(session, /sqliteArtwork:\s*sqliteArtworkThumbnails\.diagnostics\(\)/);
  assert.match(session, /__sonantePersistentArtworkDiagnostics[\s\S]*sqliteLibrary\.artworkDiagnostics\(\)/);
  assert.match(service, /artworkDiagnostics:\s*\(\)\s*=>\s*invoke<\[number, number, number\]>\("sqlite_library_artwork_diagnostics"\)/);
});

test("online waits for all discs and is skipped when disabled or updating", async () => {
  const paths = [];
  let online = 0;
  const local = async (path) => { paths.push(path); return null; };
  const remote = async () => { online++; return "online"; };
  assert.equal(await lookupAlbumArtwork(album, local, remote, false, false), null);
  paths.length = 0;
  assert.equal(await lookupAlbumArtwork(album, local, remote, true, true), null);
  assert.deepEqual(paths, [], "updating must skip local I/O too");
  assert.equal(online, 0);
  paths.length = 0;
  assert.equal(await lookupAlbumArtwork(album, local, remote, true, false), "online");
  assert.deepEqual(paths, ["root/CD1", "root/CD2", "root/CD3"]);
  assert.equal(online, 1);
});

test("simultaneous online lookup for the same album is deduplicated", async () => {
  let calls = 0;
  let release;
  const pending = new Promise((resolve) => { release = resolve; });
  const remote = async () => { calls++; return pending; };
  const first = lookupAlbumArtwork(album, async () => null, remote, true, false);
  const second = lookupAlbumArtwork(album, async () => null, remote, true, false);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls, 1);
  release("cover");
  assert.deepEqual(await Promise.all([first, second]), ["cover", "cover"]);
});

test("an update beginning during local lookup prevents a new online request", async () => {
  let updating = false;
  let online = 0;
  const result = await lookupAlbumArtwork(album, async () => { updating = true; return null; }, async () => { online++; return "online"; }, true, () => updating);
  assert.equal(result, null);
  assert.equal(online, 0);
});

test("online artwork settings have locale parity", () => {
  for (const locale of ["en", "pt-BR"]) {
    const settings = JSON.parse(readFileSync(new URL(`../locales/${locale}.json`, import.meta.url), "utf8")).settings;
    assert.ok(settings.onlineArtwork);
    assert.ok(settings.onlineArtworkDescription);
  }
});

const tick = () => new Promise(resolve => setImmediate(resolve));
const pending = () => {
  let resolve, reject;
  const promise = new Promise((done, fail) => { resolve = done; reject = fail; });
  return { promise, resolve, reject };
};

test("fast scrolling skips abandoned queued cards without increasing the two-request limit", async () => {
  const gates = [pending(), pending()], calls = [];
  const albums = Array.from({ length: 8 }, (_, index) => ({ ...album, id: String(index), folder_path: String(index), discs: [] }));
  const resolver = new LocalArtworkResolver(async path => {
    calls.push(path);
    return Number(path) < 2 ? gates[Number(path)].promise : `cover:${path}`;
  }, async () => assert.fail("online"));
  resolver.setContext(false, albums);
  let mounted = true;
  const first = albums.slice(0, 2).map(item => resolver.resolve(item, false, false));
  const abandoned = albums.slice(2, 7).map(item => resolver.resolve(item, false, false, undefined, () => mounted));
  mounted = false;
  abandoned.forEach(request => request.cancel());
  assert.equal(resolver.getDiagnostics().queued, 0, "unmounted cards release their queued reads immediately");
  const visible = resolver.resolve(albums[7], false, false);
  assert.deepEqual(calls, ["0", "1"]);
  gates.forEach(gate => gate.resolve("cover"));
  await Promise.all([...first, ...abandoned]);
  assert.equal(await visible, "cover:7");
  assert.deepEqual(calls, ["0", "1", "7"]);
});

test("200-album fast-scroll stress keeps only current viewport requests queued", async () => {
  const gates = [pending(), pending()];
  const calls = [];
  const albums = Array.from({ length: 200 }, (_, index) => ({
    ...album, id: `stress-${index}`, folder_path: String(index), discs: [],
  }));
  const resolver = new LocalArtworkResolver(async path => {
    const index = Number(path);
    calls.push(index);
    if (index === 0) return gates[0].promise;
    if (index === 1) return gates[1].promise;
    if (index === 195) throw new Error("simulated artwork read failure");
    return `data:image/jpeg;base64,${"A".repeat((index % 3 + 1) * 4096)}`;
  }, async () => null, 150);
  resolver.setContext(false, albums);

  const consumers = [];
  for (let index = 0; index < albums.length; index += 1) {
    let mounted = true;
    const request = resolver.resolve(albums[index], false, false, undefined, () => mounted);
    consumers.push({ request, unmount: () => { mounted = false; request.cancel(); } });
    if (index >= 12) consumers[index - 12].unmount();
  }

  await tick();
  const duringScroll = resolver.getDiagnostics();
  assert.deepEqual(calls, [0, 1], "only the two admitted reads reach the slow source");
  assert.equal(duringScroll.active, 2);
  assert.equal(duringScroll.queued, 12, "the queue tracks the simulated 12-card mounted window, not all 200 albums");
  assert.ok(duringScroll.inFlight <= 14);

  gates[0].resolve(`cover:${"x".repeat(8192)}`);
  gates[1].reject(new Error("simulated slow-source failure after unmount"));
  const settled = await Promise.allSettled(consumers.map(({ request }) => request));
  assert.equal(settled[195].status, "rejected", "a current card still receives and handles its own read failure");
  assert.ok(settled.slice(0, 188).every(result => result.status === "fulfilled" && result.value === null));
  const afterDrain = resolver.getDiagnostics();
  assert.equal(afterDrain.active, 0);
  assert.equal(afterDrain.queued, 0);
  assert.equal(afterDrain.inFlight, 0);
  assert.equal(calls.length, 14, "obsolete queued items never issue filesystem or Tauri reads");
  assert.ok(afterDrain.cachedCharacters > 8192, "mixed cover sizes remain handled by the existing entry-bounded cache");
});

test("visible artwork reads jump ahead of queued Windows background prefetch without exceeding concurrency", async () => {
  const gates=[pending(),pending()],calls=[];
  const albums=Array.from({length:4},(_,index)=>({...album,id:String(index),folder_path:String(index),discs:[]}));
  const resolver=new LocalArtworkResolver(async path=>{calls.push(path);const index=Number(path);return index<2?gates[index].promise:`cover:${path}`},async()=>assert.fail("prefetch must not query online"));
  const visibleFirst=albums.slice(0,2).map(item=>resolver.resolve(item,false,false));
  const background=resolver.resolve(albums[2],false,false,undefined,true,true);
  const newlyVisible=resolver.resolve(albums[3],false,false);
  assert.deepEqual(calls,["0","1"]);
  gates.forEach(gate=>gate.resolve(null));
  await Promise.all([...visibleFirst,background]);
  assert.equal(await newlyVisible,"cover:3");
  assert.deepEqual(calls,["0","1","3","2"]);
});

test("a background or remounted consumer keeps a shared queued lookup alive", async () => {
  const gates = [pending(), pending()], calls = [];
  const albums = Array.from({ length: 3 }, (_, index) => ({ ...album, id: String(index), folder_path: String(index), discs: [] }));
  const resolver = new LocalArtworkResolver(async path => {
    calls.push(path);
    return Number(path) < 2 ? gates[Number(path)].promise : "shared";
  }, async () => null);
  let mounted = true;
  const first = albums.slice(0, 2).map(item => resolver.resolve(item, false, false));
  const old = resolver.resolve(albums[2], false, false, undefined, () => mounted);
  const background = resolver.resolve(albums[2], false, false);
  mounted = false;
  gates.forEach(gate => gate.resolve(null));
  await Promise.all(first);
  assert.equal(await background, "shared");
  assert.equal(await old, null);
  assert.deepEqual(calls, ["0", "1", "2"]);
});

test("all pending catalog states block artwork reads", () => {
  const ready = { loaded: true, loading: false, saveBlocked: false, mpdBusy: false, error: null };
  assert.equal(artworkReadBlocked(false, ready), false);
  assert.equal(artworkReadBlocked(true, ready), true);
  for (const patch of [{ loaded: false }, { loading: true }, { saveBlocked: true }, { mpdBusy: true }, { error: "failed" }, { manualCheckPlayback: true }]) {
    assert.equal(artworkReadBlocked(false, { ...ready, ...patch }), true);
  }
});

test("a remount during cancellation starts fresh instead of joining an already deferred lookup", async () => {
  const gate = pending();
  let calls = 0, mounted = true, remounted;
  const resolver = new LocalArtworkResolver(async () => ++calls === 1 ? gate.promise : "fresh", async () => null);
  const old = resolver.resolve(album, false, false, phase => {
    if (phase === "deferred" && !remounted) remounted = resolver.resolve(album, false, false);
  }, () => mounted);
  mounted = false;
  gate.resolve("obsolete");
  assert.equal(await old, null);
  assert.equal(await remounted, "fresh");
  assert.equal(resolver.get(album.id), "fresh");
  assert.equal(calls, 2);
});

test("queued cards reuse a cover that arrives before their slot opens", async () => {
  const gates = [pending(), pending()], calls = [];
  const albums = Array.from({ length: 3 }, (_, index) => ({ ...album, id: String(index), folder_path: String(index), discs: [] }));
  const resolver = new LocalArtworkResolver(async path => {
    calls.push(path);
    return Number(path) < 2 ? gates[Number(path)].promise : "available";
  }, async () => null);
  const first = albums.slice(0, 2).map(item => resolver.resolve(item, false, false));
  const queued = resolver.resolve(albums[2], false, false);
  assert.equal(await resolver.resolveLocalOnly(albums[2]), "available");
  gates.forEach(gate => gate.resolve(null));
  await Promise.all(first);
  assert.equal(await queued, "available");
  assert.deepEqual(calls, ["0", "1", "2"], "the queued read must reuse the session cover");
});

test("local cache reuse and LRU eviction retain the existing explicit bound", async () => {
  const calls = [];
  const albums = Array.from({ length: 3 }, (_, index) => ({ ...album, id: String(index), folder_path: String(index), discs: [] }));
  const resolver = new LocalArtworkResolver(async path => { calls.push(path); return `cover:${path}`; }, async () => null, 2);
  await resolver.resolve(albums[0], false, false);
  await resolver.resolve(albums[1], false, false);
  assert.equal(await resolver.resolve(albums[0], false, false), "cover:0");
  assert.deepEqual(calls, ["0", "1"]);
  await resolver.resolve(albums[2], false, false);
  assert.equal(resolver.get(albums[1].id), null);
  assert.equal(resolver.get(albums[0].id), "cover:0");
});

test("session artwork cache obeys both entry and aggregate byte limits while returning uncached full resolution art", async () => {
  const albums = [
    { ...album, id: "memory-a", folder_path: "memory-a", discs: [] },
    { ...album, id: "memory-b", folder_path: "memory-b", discs: [] },
    { ...album, id: "memory-large", folder_path: "memory-large", discs: [] },
  ];
  const resolver = new LocalArtworkResolver(async path => path === "memory-a"
    ? "A".repeat(20) : path === "memory-b" ? "B".repeat(25) : "FULL".repeat(30),
  async () => null, 10, undefined, undefined, 80);
  resolver.setContext(false, albums);
  assert.equal(await resolver.resolve(albums[0], false, false), "A".repeat(20));
  assert.equal(await resolver.resolve(albums[1], false, false), "B".repeat(25));
  assert.equal(resolver.get(albums[0].id), null, "least recently used data is evicted to stay under the aggregate byte cap");
  const fullResolution = await resolver.resolve(albums[2], false, false);
  assert.equal(fullResolution, "FULL".repeat(30), "an image larger than the cache remains available to its requesting screen");
  assert.equal(resolver.get(albums[2].id), null, "an image larger than the cache budget is not retained");
  const diagnostics = resolver.getDiagnostics();
  assert.ok(diagnostics.estimatedBytes <= diagnostics.byteBudget);
  assert.equal(diagnostics.byteBudget, 80);
});

test("artwork diagnostics expose only bounded aggregate cache and work counts", async () => {
  const albums = [{ ...album, id: "fixture-a" }, { ...album, id: "fixture-b" }];
  const resolver = new LocalArtworkResolver(async path => `image:${path}`, async () => null, 2);
  resolver.setContext(false, albums);
  await resolver.resolve(albums[0], false, false);
  const diagnostics = resolver.getDiagnostics();
  assert.deepEqual(diagnostics, {
    active: 0, queued: 0, inFlight: 0, blocked: false,
    cachedEntries: 1, cachedCharacters: "image:root/CD1".length,
    catalogAlbums: 2, maxCachedEntries: 2,
    estimatedBytes: "image:root/CD1".length * 2, byteBudget: 32 * 1024 * 1024,
  });
  assert.equal(Object.keys(diagnostics).some(key => /path|token|credential|albumId/i.test(key)), false);
});

test("cached covers survive blocking; deferred lookups neither do I/O nor cache a missing result", async () => {
  let local = 0, online = 0;
  const resolver = new LocalArtworkResolver(async () => { local++; return "cover"; }, async () => { online++; return "remote"; });
  const other = { ...album, id: "other" };
  resolver.setContext(false, [album, other]);
  await resolver.resolve(album, true, false);
  resolver.setContext(true, [album, other]);
  const phases = [];
  assert.equal(await resolver.resolve(album, true, true), "cover");
  assert.equal(await resolver.resolve(other, true, false, phase => phases.push(phase)), null);
  assert.deepEqual(phases, ["deferred"]);
  assert.equal(local, 1); assert.equal(online, 0); assert.equal(resolver.get(other.id), null);
  resolver.setContext(false, [album, other]);
  assert.deepEqual(await Promise.all([resolver.resolve(other, true, false), resolver.resolve(other, true, false)]), ["cover", "cover"]);
  assert.equal(local, 2, "resume deduplicates a card and background lookup");
});

test("update removing a source discards old responses and queued work; new album resumes", async () => {
  const gate = pending(), calls = [], published = [];
  const removed = { ...album, id: "removed" }, kept = { ...album, id: "kept" };
  const resolver = new LocalArtworkResolver(async path => { calls.push(path); return gate.promise; }, async () => null);
  resolver.setContext(false, [removed]);
  resolver.subscribe(removed.id, cover => published.push(cover));
  const old = resolver.resolve(removed, false, false);
  resolver.setContext(true, [removed]);
  gate.resolve("obsolete");
  assert.equal(await old, null); assert.deepEqual(published, []);
  assert.equal(resolver.get(removed.id), null);
  resolver.setContext(false, [kept]);
  const count = calls.length;
  assert.equal(await resolver.resolve(removed, false, false), null);
  assert.equal(calls.length, count);
  assert.equal(await resolver.resolve(kept, false, false), "obsolete");
  assert.equal(resolver.get(kept.id), "obsolete");
});

test("bounded resume avoids bursts and queued stale albums never start I/O", async () => {
  const gates = [pending(), pending(), pending()], calls = [];
  const albums = gates.map((_, index) => ({ ...album, id: String(index), folder_path: String(index), discs: [] }));
  const resolver = new LocalArtworkResolver(async path => { calls.push(path); return gates[Number(path)].promise; }, async () => null);
  resolver.setContext(false, albums);
  const reads = albums.map(item => resolver.resolve(item, false, false));
  await tick(); assert.deepEqual(calls, ["0", "1"]);
  resolver.setContext(true, albums);
  gates[0].resolve("old"); gates[1].resolve("old");
  assert.deepEqual(await Promise.all(reads), [null, null, null]);
  assert.deepEqual(calls, ["0", "1"]);
});

test("updating mid-disc lookup stops subsequent local and online queries", async () => {
  let blocked = false, calls = 0;
  const phases = [];
  assert.equal(await lookupAlbumArtwork(album, async () => { calls++; blocked = true; return "stale"; }, async () => assert.fail("online"), true, () => blocked, undefined, phase => phases.push(phase)), null);
  assert.equal(calls, 1); assert.deepEqual(phases, ["deferred"]);
});

test("resolveLocalOnly stays independent of the browsing suspension", async () => {
  let local = 0;
  const resolver = new LocalArtworkResolver(async () => { local++; return "local"; }, async () => assert.fail("online"));
  resolver.setContext(true, []);
  assert.equal(await resolver.resolveLocalOnly(album), "local");
  assert.equal(local, 1);
});

test("a shared in-flight lookup propagates deferral to every observer", async () => {
  let blocked = false;
  const gate = pending(), phases = [];
  const resolver = new LocalArtworkResolver(async () => gate.promise, async () => null);
  const card = resolver.resolve(album, false, () => blocked);
  const background = resolver.resolve(album, false, false, phase => phases.push(phase));
  blocked = true; gate.resolve(null);
  assert.deepEqual(await Promise.all([card, background]), [null, null]);
  assert.deepEqual(phases, ["deferred"]);
});

test("cards and selected album retain covers, invalidate obsolete reads and resume on the existing gate", () => {
  const view = readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8");
  assert.match(view, /isLibraryUpdating=\{artworkBlocked\}/);
  assert.match(view, /catalog\.albums !== version \|\| !catalog\.albums\.includes\(album\)/);
  assert.match(view, /if \(!selectedAlbum \|\| artworkBlocked\) return/);
  assert.match(view, /const persistedThumbnail = sqliteBacked \? localAlbumThumbnails\.get\(selectedAlbum\) : null[\s\S]*if \(persistedThumbnail\)[\s\S]*return;/);
  assert.match(view, /if \(active && cover\) setAlbumCover\(cover\)/);
  assert.equal((view.match(/getLocalAlbumCover\(/g) ?? []).length, 4, "cards, focused carousel and selected album share the bounded resolver");
  assert.match(view, /sqliteBacked \? false : onlineEnabledRef\.current/);
  assert.match(view, /return \(\) => \{ active = false; request\.cancel\(\); \};\s*\}, \[selectedAlbum, artworkBlocked, sqliteBacked\]/);
  const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.match(app, /localArtworkResolver\.setContext\(blocked, localCatalog\.albums\)/);
  assert.match(app, /localArtworkEnrichment\.setUpdating\(sqliteMode \|\| blocked \|\| localCatalog\.manualCheckPlayback === true\)/);
  assert.match(app, /useLayoutEffect\(\(\) => \{\s*\/\/ Publish the artwork gate/);
});

// Existing confirmed cards must keep resolving local pictures during an explicit Check.
test("manual verification resolves confirmed album covers without unblocking other saves", async () => {
  const catalog = { loaded: true, loading: false, saveBlocked: false, mpdBusy: false, error: null,
    manualCheckPlayback: true, manualCheckArtwork: true };
  const resolver = new LocalArtworkResolver(async () => "confirmed-local-cover", async () => assert.fail("no online search"));
  resolver.setContext(artworkReadBlocked(true, catalog), [album]);
  assert.equal(await resolver.resolve(album, false, artworkReadBlocked(true, catalog)), "confirmed-local-cover");
  assert.equal(artworkReadBlocked(true, { ...catalog, manualCheckArtwork: false }), true);
  assert.equal(artworkReadBlocked(true, { ...catalog, saveBlocked: true }), true);
  assert.equal(artworkReadBlocked(true, { ...catalog, error: "uncertain" }), true);
  assert.equal(artworkReadBlocked(true, { ...catalog, manualCheckPlayback: false, manualCheckArtwork: false }), true);
});
