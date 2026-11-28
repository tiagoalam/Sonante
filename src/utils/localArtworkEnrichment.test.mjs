import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { LocalArtworkResolver, onlineArtworkCacheKey } from "./localArtwork.ts";
import { LocalArtworkEnrichment } from "./localArtworkEnrichment.ts";

const album = (id) => ({ id, title: `Album ${id}`, artist: "Artist", folder_path: id, discs: [{ folder_path: id }] });
const immediate = () => Promise.resolve();
const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
};
async function until(predicate) {
  for (let attempt = 0; attempt < 50; attempt++) {
    if (predicate()) return;
    await new Promise((resolve) => setImmediate(resolve));
  }
  assert.fail("enrichment did not reach the expected state");
}

test("deferred artwork is never processed or persisted as missing", async () => {
  const writes = [];
  const queue = new LocalArtworkEnrichment({
    get: () => null,
    resolve: async (_album, _online, _updating, onPhase) => { onPhase("deferred"); return null; },
  }, immediate, assert.fail, {
    load: async () => ({}),
    save: async changes => writes.push(...changes),
  });
  queue.setCatalog([album("A")]);
  await until(() => queue.getSnapshot().total === 1 && !queue.getSnapshot().active);
  assert.equal(queue.getSnapshot().processed, 0);
  assert.deepEqual(writes, []);
});

test("three albums run in order with at most one active operation", async () => {
  const gates = [deferred(), deferred(), deferred()];
  const calls = [];
  let active = 0;
  let maxActive = 0;
  const resolver = {
    get: () => null,
    resolve: (item) => {
      calls.push(item.id);
      active++;
      maxActive = Math.max(maxActive, active);
      return gates[calls.length - 1].promise.finally(() => { active--; });
    },
  };
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setCatalog([album("A"), album("B"), album("C")]);
  await until(() => calls.length === 1);
  assert.deepEqual(calls, ["A"]);
  gates[0].resolve(null);
  await until(() => calls.length === 2);
  assert.deepEqual(calls, ["A", "B"]);
  gates[1].resolve(null);
  await until(() => calls.length === 3);
  gates[2].resolve(null);
  await until(() => queue.getSnapshot().processed === 3 && !queue.getSnapshot().active);
  assert.equal(maxActive, 1);
  assert.deepEqual(queue.getSnapshot(), { active: false, outcome: "completed", total: 3, processed: 3,
    found: 0, onlineFound: 0, failed: 0, latestFoundTitle: undefined });
});

test("known session cover is skipped; a newly found cover is published and counted once", async () => {
  const calls = [];
  const resolver = new LocalArtworkResolver(async (path) => { calls.push(path); return `cover:${path}`; }, async () => null);
  await resolver.resolve(album("A"), false, false);
  const discovered = [];
  resolver.subscribe("B", (cover) => discovered.push(cover));
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setCatalog([album("A"), album("B")]);
  await until(() => queue.getSnapshot().processed === 2 && !queue.getSnapshot().active);
  assert.deepEqual(calls, ["A", "B"]);
  assert.deepEqual(discovered, ["cover:B"]);
  assert.equal(resolver.get("B"), "cover:B");
  assert.equal(queue.getSnapshot().processed, 2);
  assert.equal(queue.getSnapshot().found, 1);
  assert.equal(queue.getSnapshot().latestFoundTitle, "Album B");
  queue.setCatalog([album("A"), album("B")]);
  await until(() => queue.getSnapshot().processed === 2 && !queue.getSnapshot().active);
  assert.deepEqual(calls, ["A", "B"]);
  assert.equal(queue.getSnapshot().found, 1);
});

test("an item error is logged and the next album still runs", async () => {
  const calls = [];
  const errors = [];
  const resolver = {
    get: () => null,
    resolve: async (item) => {
      calls.push(item.id);
      if (item.id === "A") throw new Error("test failure");
      return null;
    },
  };
  const queue = new LocalArtworkEnrichment(resolver, immediate, (error) => errors.push(error));
  queue.setCatalog([album("A"), album("B")]);
  await until(() => queue.getSnapshot().processed === 2 && !queue.getSnapshot().active);
  assert.deepEqual(calls, ["A", "B"]);
  assert.equal(errors.length, 1);
  assert.equal(queue.getSnapshot().processed, 2);
  assert.equal(queue.getSnapshot().failed, 1);
  assert.equal(queue.getSnapshot().outcome, "partial");
});

test("MPD update pauses before the next item and resumes only with a fresh catalog", async () => {
  const gate = deferred();
  const covers = new Map();
  const calls = [];
  const resolver = {
    get: (id) => covers.get(id) ?? null,
    resolve: (item) => {
      calls.push(item.id);
      return item.id === "A" ? gate.promise.then((cover) => { covers.set(item.id, cover); return cover; }) : Promise.resolve(null);
    },
  };
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  const original = [album("A"), album("B")];
  queue.setCatalog(original);
  await until(() => calls.length === 1);
  queue.setUpdating(true);
  gate.resolve("cover:A");
  await until(() => !queue.getSnapshot().active);
  assert.deepEqual(calls, ["A"]);
  assert.equal(queue.getSnapshot().processed, 0);
  queue.setUpdating(false);
  queue.setCatalog(original);
  assert.deepEqual(calls, ["A"]);
  queue.setCatalog([album("A"), album("B")]);
  await until(() => queue.getSnapshot().processed === 2 && !queue.getSnapshot().active);
  assert.deepEqual(calls, ["A", "B"]);
  assert.equal(queue.getSnapshot().processed, 2);
});

test("a fresh catalog arriving before the global update effect is applied still resumes", async () => {
  const calls = [];
  const resolver = { get: () => null, resolve: async (item) => { calls.push(item.id); return null; } };
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setCatalog([album("A")]);
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  queue.setUpdating(true);
  queue.setCatalog([album("A"), album("B")]);
  queue.setUpdating(false);
  await until(() => queue.getSnapshot().processed === 2 && !queue.getSnapshot().active);
  assert.deepEqual(calls, ["A", "B"]);
});

test("offline items retry when preference turns on; later items use the current preference", async () => {
  const first = deferred();
  const flags = [];
  let firstCall = true;
  const resolver = {
    get: () => null,
    resolve: async (item, onlineEnabled) => {
      if (item.id === "A" && firstCall) { firstCall = false; await first.promise; }
      flags.push([item.id, onlineEnabled()]);
      return null;
    },
  };
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setOnlineEnabled(true);
  queue.setCatalog([album("A"), album("B")]);
  await until(() => queue.getSnapshot().active);
  queue.setOnlineEnabled(false);
  first.resolve();
  await until(() => queue.getSnapshot().processed === 2 && !queue.getSnapshot().active);
  assert.deepEqual(flags, [["A", false], ["B", false]]);
  queue.setOnlineEnabled(true);
  await until(() => flags.length === 4 && !queue.getSnapshot().active);
  assert.deepEqual(flags, [["A", false], ["B", false], ["A", true], ["B", true]]);
  assert.equal(queue.getSnapshot().processed, 2);
});

test("a preference enabled during an unfinished offline item retries that item", async () => {
  const gate = deferred();
  const calls = [];
  const resolver = {
    get: () => null,
    resolve: async (item, enabled) => {
      calls.push(enabled());
      if (calls.length === 1) await gate.promise;
      return null;
    },
  };
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setCatalog([album("A")]);
  await until(() => calls.length === 1);
  queue.setOnlineEnabled(true);
  gate.resolve();
  await until(() => calls.length === 2 && !queue.getSnapshot().active);
  assert.deepEqual(calls, [false, true]);
  assert.equal(queue.getSnapshot().processed, 1);
});

test("new catalog keeps existing IDs processed and adds only new IDs", async () => {
  const calls = [];
  const resolver = { get: () => null, resolve: async (item) => { calls.push(item.id); return null; } };
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setOnlineEnabled(true);
  queue.setCatalog([album("A")]);
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  queue.setCatalog([album("A"), album("B")]);
  await until(() => queue.getSnapshot().processed === 2 && !queue.getSnapshot().active);
  assert.deepEqual(calls, ["A", "B"]);
  assert.equal(queue.getSnapshot().total, 2);
  assert.equal(queue.getSnapshot().processed, 2);
  queue.setCatalog([album("B")]);
  await until(() => queue.getSnapshot().total === 1);
  assert.equal(queue.getSnapshot().total, 1);
  assert.equal(queue.getSnapshot().processed, 1);
});

test("a stale generation cannot publish its old progress", async () => {
  const old = deferred();
  const next = deferred();
  const calls = [];
  const resolver = { get: () => null, resolve: (item) => { calls.push(item.id); return item.id === "A" ? old.promise : next.promise; } };
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setCatalog([album("A")]);
  await until(() => calls.length === 1);
  queue.setCatalog([album("B")]);
  old.resolve("old cover");
  await until(() => calls.length === 2);
  assert.equal(queue.getSnapshot().total, 1);
  assert.equal(queue.getSnapshot().processed, 0);
  assert.equal(queue.getSnapshot().found, 0);
  next.resolve("new cover");
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  assert.equal(queue.getSnapshot().processed, 1);
  assert.equal(queue.getSnapshot().found, 1);
});

test("lazy card and background share one in-flight resolution", async () => {
  const gate = deferred();
  let localCalls = 0;
  let onlineCalls = 0;
  const resolver = new LocalArtworkResolver(async () => { localCalls++; return gate.promise; }, async () => { onlineCalls++; return null; });
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setOnlineEnabled(true);
  queue.setCatalog([album("A")]);
  await until(() => localCalls === 1);
  const lazy = resolver.resolve(album("A"), true, false);
  assert.equal(localCalls, 1);
  gate.resolve("local cover");
  assert.equal(await lazy, "local cover");
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  assert.equal(onlineCalls, 0);
  assert.equal(queue.getSnapshot().found, 1);
});

test("an older online result cannot replace a cover published during its request", async () => {
  const online = deferred();
  let localCalls = 0;
  let onlineCalls = 0;
  const resolver = new LocalArtworkResolver(async () => ++localCalls === 1 ? null : "local cover", async () => { onlineCalls++; return online.promise; });
  const full = resolver.resolve(album("A"), true, false);
  await until(() => onlineCalls === 1);
  assert.equal(await resolver.resolveLocalOnly(album("A")), "local cover");
  online.resolve("online cover");
  assert.equal(await full, "local cover");
  assert.equal(resolver.get("A"), "local cover");
});

test("disabled online lookup stays offline and missing albums retry when enabled", async () => {
  let onlineCalls = 0;
  const resolver = new LocalArtworkResolver(async () => null, async () => { onlineCalls++; return "online cover"; });
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setCatalog([album("A")]);
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  assert.equal(onlineCalls, 0);
  assert.equal(queue.getSnapshot().processed, 1);
  queue.setOnlineEnabled(true);
  await until(() => onlineCalls === 1 && !queue.getSnapshot().active);
  assert.equal(onlineCalls, 1);
  assert.equal(queue.getSnapshot().found, 1);
});

test("four disc folders keep their existing order before the online phase", async () => {
  const paths = [];
  let onlineCalls = 0;
  const resolver = new LocalArtworkResolver(async (path) => {
    paths.push(path);
    return path === "Album/CD4" ? "embedded cover" : null;
  }, async () => { onlineCalls++; return "online cover"; });
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setOnlineEnabled(true);
  queue.setCatalog([{
    ...album("A"), folder_path: "Album/CD1",
    discs: [1, 2, 3, 4].map((n) => ({ folder_path: `Album/CD${n}` })),
  }]);
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  assert.deepEqual(paths, ["Album/CD1", "Album/CD2", "Album/CD3", "Album/CD4"]);
  assert.equal(onlineCalls, 0);
  assert.equal(queue.getSnapshot().found, 1);
});

test("cover progress labels exist in both locales", () => {
  for (const locale of ["en", "pt-BR"]) {
    const artwork = JSON.parse(readFileSync(new URL(`../locales/${locale}.json`, import.meta.url), "utf8")).artwork;
    assert.ok(artwork.progressOnline);
    assert.ok(artwork.progressLabel);
    assert.ok(artwork.progressBarLabel);
  }
});

test("onlineFound counts only covers with observed online provenance", async () => {
  const gate = deferred();
  const resolver = new LocalArtworkResolver(
    async (path) => path === "local" ? "local cover" : null,
    async () => gate.promise,
  );
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setOnlineEnabled(true);
  queue.setCatalog([album("local"), album("online")]);
  await until(() => queue.getSnapshot().onlineActivity?.kind === "searching");
  assert.equal(queue.getSnapshot().processed, 1);
  assert.equal(queue.getSnapshot().total, 2);
  assert.equal(queue.getSnapshot().found, 1);
  assert.equal(queue.getSnapshot().onlineFound, 0);
  gate.resolve("online cover");
  await until(() => queue.getSnapshot().processed === 2 && !queue.getSnapshot().active);
  assert.equal(queue.getSnapshot().found, 2);
  assert.equal(queue.getSnapshot().onlineFound, 1);
  assert.equal(resolver.getSource("local"), "local");
  assert.equal(resolver.getSource("online"), "online");
});

test("persisted local, embedded, online and valid negative skip the global queue on restart", async () => {
  const items = ["local", "embedded", "online", "negative", "new"].map(album);
  const entries = Object.fromEntries([
    ...["local", "embedded"].map(id => [id, { result: id, online_complete: false, checked_at: 100 }]),
    ...["online", "negative"].map(id => {
      const item = items.find(value => value.id === id);
      return [onlineArtworkCacheKey(item), { result: id === "negative" ? "none" : id, online_complete: true, checked_at: 100 }];
    }),
  ]);
  const calls = [];
  const store = { load: async () => entries, save: async () => {} };
  const queue = new LocalArtworkEnrichment({ get: () => null, resolve: async (item) => { calls.push(item.id); return null; } }, immediate, console.error, store);
  queue.setOnlineEnabled(true);
  queue.setCatalog(items);
  await until(() => queue.getSnapshot().processed === 5 && !queue.getSnapshot().active);
  assert.deepEqual(calls, ["new"]);
});

test("a cover found first by a lazy card keeps its online cache origin", async () => {
  const writes = [];
  const resolver = new LocalArtworkResolver(async () => null, async () => "online cover", 150, async () => "positive");
  await resolver.resolve(album("A"), true, false);
  const store = { load: async () => ({}), save: async (changes) => { writes.push(...changes); } };
  const queue = new LocalArtworkEnrichment(resolver, immediate, console.error, store);
  queue.setCatalog([album("A")]);
  await until(() => writes.length === 1);
  assert.deepEqual(writes[0], { album_id: onlineArtworkCacheKey(album("A")), result: "online", online_complete: true });
});

test("saved online progress is not reused after search metadata changes under the same album ID", async () => {
  const previous = { ...album("stable-id"), title: "Old title", artist: "Old artist", year: "1999" };
  const current = { ...previous, title: "Corrected title", artist: "Corrected artist", year: "2000" };
  const calls = [], writes = [];
  const queue = new LocalArtworkEnrichment({
    get: () => null,
    resolve: async item => { calls.push(item); return null; },
  }, immediate, assert.fail, {
    load: async () => ({
      [onlineArtworkCacheKey(previous)]: { result: "ineligible", online_complete: true, checked_at: 100 },
      [previous.id]: { result: "online", online_complete: true, checked_at: 100 }, // pre-profile legacy progress
    }),
    save: async changes => writes.push(...changes),
  });
  queue.setOnlineEnabled(true);
  queue.setCatalog([current]);
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  await until(() => writes.length === 1);
  assert.deepEqual(calls, [current], "the changed search is resolved again");
  assert.equal(writes[0].album_id, onlineArtworkCacheKey(current));
  assert.notEqual(writes[0].album_id, previous.id);
});

test("offline progress remains eligible when preference is enabled later", async () => {
  const entries = { A: { result: "none", online_complete: false, checked_at: 100 } };
  const calls = [];
  const store = { load: async () => entries, save: async (changes) => { for (const change of changes) entries[change.album_id] = { result: change.result, online_complete: change.online_complete, checked_at: 101 }; } };
  const queue = new LocalArtworkEnrichment({ get: () => null, resolve: async (item, enabled) => { calls.push([item.id, enabled()]); return null; } }, immediate, console.error, store);
  queue.setCatalog([album("A")]);
  await until(() => queue.getSnapshot().processed === 1);
  assert.deepEqual(calls, []);
  queue.setOnlineEnabled(true);
  await until(() => calls.length === 1 && !queue.getSnapshot().active);
  assert.deepEqual(calls, [["A", true]]);
});

test("progress writes are batched instead of one write per album", async () => {
  const writes = [];
  const store = { load: async () => ({}), save: async (changes) => { writes.push(changes); } };
  const queue = new LocalArtworkEnrichment({ get: () => null, resolve: async () => null }, immediate, console.error, store);
  queue.setCatalog(Array.from({ length: 201 }, (_, n) => album(String(n))));
  await until(() => queue.getSnapshot().processed === 201 && !queue.getSnapshot().active);
  await until(() => writes.flat().length === 201);
  assert.equal(writes.length, 2);
});

test("local and cache hits are silent; real online request and success are shown", async () => {
  const gate = deferred();
  const resolver = new LocalArtworkResolver(
    async (path) => path === "local" ? "local cover" : null,
    async () => gate.promise,
    150,
    async (item) => item.id === "negative" ? "negative" : "miss",
  );
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  queue.setOnlineEnabled(true);
  queue.setCatalog([album("local"), album("negative"), album("online")]);
  await until(() => queue.getSnapshot().onlineActivity?.kind === "searching");
  assert.equal(queue.getSnapshot().onlineActivity.title, "Album online");
  gate.resolve("online cover");
  await until(() => queue.getSnapshot().onlineActivity?.kind === "found");
  assert.equal(queue.getSnapshot().onlineActivity.title, "Album online");
});

test("online no-match and temporary errors leave no user-facing notification", async () => {
  const noMatch = new LocalArtworkResolver(async () => null, async () => null, 150, async () => "miss");
  const queue = new LocalArtworkEnrichment(noMatch, immediate);
  queue.setOnlineEnabled(true);
  queue.setCatalog([album("A")]);
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  assert.equal(queue.getSnapshot().onlineActivity, undefined);

  const errors = [];
  const failing = new LocalArtworkResolver(async () => null, async () => { throw new Error("temporary"); }, 150, async () => "miss");
  const failedQueue = new LocalArtworkEnrichment(failing, immediate, (error) => errors.push(error));
  failedQueue.setOnlineEnabled(true);
  failedQueue.setCatalog([album("B")]);
  await until(() => failedQueue.getSnapshot().processed === 1 && !failedQueue.getSnapshot().active);
  assert.equal(failedQueue.getSnapshot().onlineActivity, undefined);
  assert.equal(errors.length, 1);
});

test("catalog reconciliation waits for browser yield and stale generation stays safe", async () => {
  const paint = deferred();
  const calls = [];
  const queue = new LocalArtworkEnrichment({ get: () => null, resolve: async (item) => { calls.push(item.id); return null; } }, () => paint.promise);
  queue.setCatalog([album("old")]);
  queue.setCatalog([album("new")]);
  assert.deepEqual(calls, []);
  paint.resolve();
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  assert.deepEqual(calls, ["new"]);
  assert.equal(queue.getSnapshot().outcome, "completed");
});

test("progress stays running until its final persistence write completes", async () => {
  const save = deferred();
  let saveStarted = false;
  const queue = new LocalArtworkEnrichment({ get: () => null, resolve: async () => null }, immediate, assert.fail, {
    load: async () => ({}), save: async () => { saveStarted = true; return save.promise; },
  });
  queue.setOnlineEnabled(true);
  queue.setCatalog([album("A")]);
  await until(() => queue.getSnapshot().processed === 1 && queue.getSnapshot().active);
  await until(() => saveStarted);
  assert.equal(queue.getSnapshot().outcome, "running");
  assert.equal(queue.getSnapshot().total, 1);
  save.resolve();
  await until(() => !queue.getSnapshot().active);
  assert.equal(queue.getSnapshot().outcome, "completed");
});

test("an explicit cancellation remains visible after an in-flight cover request settles", async () => {
  const gate = deferred();
  const item = sqliteAlbum("sqlite:8:Y2FuY2Vs");
  const job = new LocalArtworkEnrichment({
    get: () => null,
    resolve: async (_album, enabled, _updating, phase) => {
      phase("online_request");
      assert.equal(enabled(), true);
      return gate.promise;
    },
  }, immediate, assert.fail, { load: async () => ({}), save: async () => {} });
  job.setOnlineEnabled(true);
  job.setUpdating(true);
  assert.equal(job.searchMissing([item], () => true), true);
  await until(() => job.getSnapshot().active);

  job.setOnlineEnabled(false);
  assert.equal(job.getSnapshot().outcome, "cancelled");
  gate.resolve(null);
  await until(() => !job.getSnapshot().active);

  assert.equal(job.getSnapshot().outcome, "cancelled");
  assert.equal(job.getSnapshot().processed, 0);
});


test("local artwork progress preserves the browser activity snapshot and all progress writes", async () => {
  const writes = [];
  const queue = new LocalArtworkEnrichment({ get: () => null, resolve: async () => null }, immediate, assert.fail, {
    load: async () => ({}), save: async changes => writes.push(...changes),
  });
  const initialActivity = queue.getOnlineActivitySnapshot();
  let fullSnapshot = queue.getSnapshot(), fullChanges = 0, activityChanges = 0;
  const unsubscribe = queue.subscribe(() => {
    if (!Object.is(fullSnapshot, queue.getSnapshot())) fullChanges++;
    fullSnapshot = queue.getSnapshot();
    if (!Object.is(initialActivity, queue.getOnlineActivitySnapshot())) activityChanges++;
  });
  queue.setCatalog(Array.from({length: 20}, (_, id) => album(String(id))));
  await until(() => queue.getSnapshot().processed === 20 && !queue.getSnapshot().active);
  await until(() => writes.length === 20);
  unsubscribe();
  assert.ok(fullChanges >= 20);
  assert.equal(activityChanges, 0);
  assert.deepEqual(writes.map(row => row.album_id).sort(), Array.from({length: 20}, (_, id) => onlineArtworkCacheKey(album(String(id)))).sort());
});

test("the selected browser activity snapshot retains online search, success and clearing", async () => {
  const gate = deferred();
  const resolver = new LocalArtworkResolver(async () => null, async () => gate.promise, 150, async () => "miss");
  const queue = new LocalArtworkEnrichment(resolver, immediate);
  const notices = [];
  let previous = queue.getOnlineActivitySnapshot();
  const unsubscribe = queue.subscribe(() => {
    const current = queue.getOnlineActivitySnapshot();
    if (!Object.is(previous, current)) notices.push(current?.kind ?? null);
    previous = current;
  });
  queue.setOnlineEnabled(true);
  queue.setCatalog([album("online")]);
  await until(() => queue.getOnlineActivitySnapshot()?.kind === "searching");
  assert.equal(queue.getOnlineActivitySnapshot().title, "Album online");
  gate.resolve("online cover");
  await until(() => queue.getSnapshot().processed === 1 && !queue.getSnapshot().active);
  assert.equal(queue.getOnlineActivitySnapshot().title, "Album online");
  queue.setUpdating(true);
  unsubscribe();
  assert.deepEqual(notices, ["searching", null, "found", null]);
});

const sqliteAlbum = (id, artist = "Artist") => ({ id, title: "Same title", artist, year: "2000", folder_path: `sqlite-album://${id}`, track_count: 1, discs: [] });

test("an explicit SQLite search uses canonical ids and never replaces an existing cover", async () => {
  const albums = [sqliteAlbum("sqlite:1:YWxwaGE"), sqliteAlbum("sqlite:2:YWxwaGE", "Different Artist"), sqliteAlbum("sqlite-cue-album:3:Q3Vl")];
  const calls = [], saved = [], covers = new Map([[albums[0].id, "local-cover"]]);
  const resolver = {
    get: id => covers.get(id) ?? null,
    getSource: () => "local",
    resolve: async (value, enabled, updating, phase) => {
      assert.equal(enabled(), true);
      assert.equal(updating(), false);
      calls.push(value.id);
      phase("online_request");
      return value.id === albums[1].id ? "online-cover" : null;
    },
  };
  const job = new LocalArtworkEnrichment(resolver, immediate, assert.fail, {
    load: async () => ({}), save: async changes => saved.push(...changes),
  });
  job.setOnlineEnabled(true);
  job.setUpdating(true); // SQLite keeps the ordinary background worker gated.
  assert.equal(job.searchMissing(albums, () => true), true);
  await until(() => job.getSnapshot().processed === 3 && !job.getSnapshot().active);
  assert.deepEqual(calls, [albums[1].id, albums[2].id]);
  assert.equal(job.getSnapshot().onlineFound, 1);
  assert.ok(saved.some(change => change.album_id === onlineArtworkCacheKey(albums[1]) && change.result === "online"));
  assert.equal(covers.get(albums[0].id), "local-cover");
  assert.ok(albums.every(value => value.id.startsWith("sqlite")));
});

test("manual search retries negative cache results but catalog loading alone stays gated", async () => {
  let requests = 0;
  const item = sqliteAlbum("sqlite:7:cmV0cnk");
  const job = new LocalArtworkEnrichment({
    get: () => null,
    resolve: async (_album, _enabled, _updating, phase) => { requests++; phase("online_request"); return null; },
  }, immediate, assert.fail, {
    load: async () => ({ [onlineArtworkCacheKey(item)]: { result: "none", online_complete: true, checked_at: 1 } }), save: async () => {},
  });
  job.setOnlineEnabled(true);
  job.setUpdating(true);
  job.setCatalog([item]);
  await immediate();
  assert.equal(requests, 0);
  assert.equal(job.searchMissing([item], () => true), true);
  await until(() => job.getSnapshot().processed === 1 && !job.getSnapshot().active);
  assert.equal(requests, 1);
});

test("manual SQLite search stops when its catalog guard becomes stale and stays off when disabled", async () => {
  const albums = [sqliteAlbum("sqlite:3:YQ"), sqliteAlbum("sqlite:3:Yg")];
  let allowed = true, requests = 0;
  const job = new LocalArtworkEnrichment({
    get: () => null,
    resolve: async (_album, _enabled, _updating, phase) => { requests++; phase("online_request"); allowed = false; return null; },
  }, immediate, assert.fail);
  job.setUpdating(true);
  assert.equal(job.searchMissing(albums, () => allowed), false);
  job.setOnlineEnabled(true);
  assert.equal(job.searchMissing(albums, () => allowed), true);
  await until(() => requests > 0 && !job.getSnapshot().active);
  assert.equal(requests, 1);
  assert.equal(job.getSnapshot().processed, 0);
  assert.equal(job.getSnapshot().outcome, "cancelled");
});

test("SQLite Sources exposes a manual artwork search and cards subscribe to resolved covers", () => {
  const settings = readFileSync(new URL("../components/SqliteSourcesSettings.tsx", import.meta.url), "utf8");
  const modal = readFileSync(new URL("../components/SettingsModal.tsx", import.meta.url), "utf8");
  const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const browser = readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8");
  assert.match(settings, /data-settings-section="sqlite-online-artwork"/);
  assert.match(settings, /onSearchMissingArtwork/);
  assert.match(settings, /artworkSearch\.processed[\s\S]*artworkSearch\.total/);
  assert.match(modal, /onOnlineArtworkEnabledChange=\{enabled => setConfig\(\{ \.\.\.config, online_artwork_enabled: enabled \}\)\}/);
  assert.match(app, /localArtworkEnrichment\.searchMissing\(localCatalog\.albums, \(\) =>/);
  assert.match(browser, /localArtworkResolver\.subscribe\(album\.id, setCover\)/);
});
