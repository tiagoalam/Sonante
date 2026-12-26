import test, { mock } from "node:test";
import assert from "node:assert/strict";
import {
  CurrentArtworkLoader,
  connectionLost,
  LibraryArtworkPool,
  QueueArtworkLoader,
  resolveRemoteBackAction,
  RemoteQueueController,
  StatePoller,
  collectionSources,
  primarySourceChoices,
  searchSources,
} from "../src/remoteAsync.ts";
import { RemoteApiError } from "../src/remoteApi.ts";
import { remoteConnectionFailureState } from "../src/remoteModel.ts";

const artworkKey = (char) => char.repeat(64);
const rev = (char) => "q1:" + char.repeat(64);

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

async function flush() {
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
}

function timers() {
  let next = 0;
  const tasks = new Map();
  return {
    tasks,
    schedule(callback, delay) {
      const id = ++next;
      tasks.set(id, { callback, delay });
      return id;
    },
    cancel(id) {
      tasks.delete(id);
    },
    fire() {
      const task = [...tasks.entries()].sort((a, b) => a[1].delay - b[1].delay)[0];
      assert.ok(task, "expected a scheduled task");
      tasks.delete(task[0]);
      task[1].callback();
      return task[1].delay;
    },
  };
}

function queuePage(revision, offset = 0, tracks = 2, total = 2) {
  return {
    revision,
    total,
    offset,
    tracks: Array.from({ length: tracks }, (_, i) => ({
      index: offset + i,
      title: "Track " + (offset + i),
      artist: "Artist",
      album: "Album",
      duration: 90,
      artwork: null,
    })),
  };
}

test("state poller serializes requests, schedules after completion, and reconnects", async () => {
  const clock = timers();
  const first = deferred();
  let calls = 0;
  let active = 0;
  let peak = 0;
  const seen = [];
  const poller = new StatePoller(
    async () => {
      calls += 1;
      active += 1;
      peak = Math.max(peak, active);
      if (calls === 1) await first.promise;
      active -= 1;
      return { available: true, title: "fresh" };
    },
    () => true,
    (snapshot) => seen.push(snapshot.title),
    () => assert.fail("unexpected polling error"),
    clock.schedule,
    clock.cancel,
    1_500,
    3_000,
  );

  poller.start();
  assert.equal(clock.fire(), 0);
  await flush();
  assert.equal(calls, 1);
  poller.refresh();
  assert.equal(clock.tasks.size, 0);
  first.resolve();
  await flush();
  assert.deepEqual(seen, ["fresh"]);
  assert.equal(clock.fire(), 0);
  await flush();
  assert.equal(calls, 2);
  assert.equal(peak, 1);
  assert.equal(clock.fire(), 1_500);
  poller.stop();
});

test("state polling uses capped backoff, exposes persistent offline state, recovers, and resumes on foreground", async () => {
  const clock = timers();
  let calls = 0;
  const failures = [];
  const states = [];
  const poller = new StatePoller(
    async () => {
      calls += 1;
      if (calls <= 4) throw new RemoteApiError("unavailable");
      return { available: true, title: "fresh" };
    },
    () => true,
    (snapshot) => states.push(snapshot.title),
    () => failures.push(remoteConnectionFailureState(poller.failureCount)),
    clock.schedule,
    clock.cancel,
  );
  poller.start();
  assert.equal(clock.fire(), 0);
  await flush();
  assert.deepEqual(failures, ["reconnecting"]);
  assert.equal(clock.fire(), 3_000);
  await flush();
  assert.equal(clock.fire(), 6_000);
  await flush();
  assert.deepEqual(failures, ["reconnecting", "reconnecting", "disconnected"]);
  assert.equal(clock.fire(), 12_000);
  await flush();
  assert.equal(clock.fire(), 15_000, "retry delay is capped");
  await flush();
  assert.deepEqual(states, ["fresh"]);
  assert.equal(poller.failureCount, 0);
  assert.equal(clock.fire(), 1_500);
  await flush();
  poller.pause();
  assert.equal(clock.tasks.size, 0);
  poller.resume();
  assert.equal(clock.fire(), 0, "foreground resume refreshes immediately");
  await flush();
  poller.stop();
});

test("an isolated artwork failure does not alter the state connection", async () => {
  const clock = timers();
  let connection = "connecting";
  const poller = new StatePoller(
    async () => ({ available: true, title: "fresh" }),
    () => true,
    () => { connection = "connected"; },
    () => { connection = "reconnecting"; },
    clock.schedule,
    clock.cancel,
  );
  poller.start();
  clock.fire();
  await flush();
  const artwork = new LibraryArtworkPool(async () => { throw new RemoteApiError("unavailable"); }, { retries: [] });
  await assert.rejects(artwork.load(artworkKey("e"), new AbortController().signal));
  assert.equal(connection, "connected");
  poller.stop();
  artwork.clear();
});

test("Remote back navigation unwinds overlays and nested screens before the route root", () => {
  const root = { dialogOpen: false, menuOpen: false, collectionLevelOpen: false, albumDetailOpen: false, playlistDetailOpen: false, routeDepth: 0 };
  assert.equal(resolveRemoteBackAction(root), "exit");
  assert.equal(resolveRemoteBackAction({ ...root, routeDepth: 2 }), "route");
  assert.equal(resolveRemoteBackAction({ ...root, routeDepth: 2, albumDetailOpen: true }), "album-detail");
  assert.equal(resolveRemoteBackAction({ ...root, routeDepth: 2, collectionLevelOpen: true, albumDetailOpen: true }), "album-detail");
  assert.equal(resolveRemoteBackAction({ ...root, routeDepth: 2, menuOpen: true, collectionLevelOpen: true }), "close-menu");
  assert.equal(resolveRemoteBackAction({ ...root, routeDepth: 2, dialogOpen: true, menuOpen: true }), "close-dialog");
});

test("poller drops a response that completes after stop and reports an offline error for retry", async () => {
  const clock = timers();
  const pending = deferred();
  const seen = [];
  let errors = 0;
  const poller = new StatePoller(
    async () => pending.promise,
    () => true,
    (value) => seen.push(value),
    () => {
      errors += 1;
    },
    clock.schedule,
    clock.cancel,
  );
  poller.start();
  clock.fire();
  await flush();
  poller.stop();
  pending.resolve({ title: "stale" });
  await flush();
  assert.deepEqual(seen, []);
  assert.equal(clock.tasks.size, 0);
  assert.equal(errors, 0);

  const failingClock = timers();
  const retrying = new StatePoller(
    async () => {
      throw new Error("offline");
    },
    () => true,
    () => assert.fail("should not publish a frame"),
    () => {
      errors += 1;
    },
    failingClock.schedule,
    failingClock.cancel,
  );
  retrying.start();
  failingClock.fire();
  await flush();
  assert.equal(errors, 1);
  assert.equal(failingClock.fire(), 3_000);
  retrying.stop();
});

test("queue refresh replaces stale pages and restarts when a later page has a new revision", async () => {
  const offsets = [];
  const controller = new RemoteQueueController(async (offset) => {
    offsets.push(offset);
    if (offset === 0 && offsets.length === 1) return queuePage(rev("a"), 0, 2, 3);
    if (offset === 2) return queuePage(rev("b"), 2, 1, 3);
    return queuePage(rev("b"), 0, 2, 3);
  });
  await controller.refresh();
  await controller.loadMore();
  assert.deepEqual(offsets, [0, 2, 0]);
  assert.equal(controller.getSnapshot().page.revision, rev("b"));
  assert.equal(controller.getSnapshot().page.tracks.length, 2);
  assert.equal(controller.getSnapshot().loading, false);
  controller.clear();
  assert.equal(controller.getSnapshot().page, null);
});

test("queue restarts from the first page when the backend reports a stale revision", async () => {
  const offsets = [];
  const controller = new RemoteQueueController(async (offset) => {
    offsets.push(offset);
    if (offset === 0 && offsets.length === 1) return queuePage(rev("a"), 0, 2, 3);
    if (offset === 2) {
      throw new RemoteApiError("changed");
    }
    return queuePage(rev("b"), 0, 2, 3);
  });
  await controller.refresh();
  await controller.loadMore();
  assert.deepEqual(offsets, [0, 2, 0]);
  assert.equal(controller.getSnapshot().page.revision, rev("b"));
  assert.equal(controller.getSnapshot().error, null);
});

test("queue coalesces refreshes behind an active page request without overlapping", async () => {
  const pending = deferred();
  const offsets = [];
  let active = 0;
  let peak = 0;
  const controller = new RemoteQueueController(async (offset) => {
    offsets.push(offset);
    active += 1;
    peak = Math.max(peak, active);
    try {
      if (offset === 0 && offsets.length === 1) return queuePage(rev("a"), 0, 2, 3);
      if (offset === 2) return await pending.promise;
      return queuePage(rev("b"), 0, 2, 3);
    } finally {
      active -= 1;
    }
  });

  await controller.refresh();
  const more = controller.loadMore();
  await flush();
  const refresh = controller.refresh();
  const duplicateRefresh = controller.refresh();
  assert.equal(offsets.length, 2);
  pending.reject(new RemoteApiError("cancelled"));
  await Promise.all([more, refresh, duplicateRefresh]);
  assert.deepEqual(offsets, [0, 2, 0]);
  assert.equal(peak, 1);
  assert.equal(controller.getSnapshot().page.revision, rev("b"));
});

test("forced queue refresh waits for an in-flight first page and coalesces duplicates", async () => {
  const pending = deferred();
  const offsets = [];
  let active = 0;
  let peak = 0;
  const controller = new RemoteQueueController(async (offset) => {
    offsets.push(offset);
    active += 1;
    peak = Math.max(peak, active);
    try {
      if (offsets.length === 1) return await pending.promise;
      return queuePage(rev("b"));
    } finally {
      active -= 1;
    }
  });

  const first = controller.refresh();
  await flush();
  const forced = controller.refresh(true);
  const duplicate = controller.refresh(true);
  assert.deepEqual(offsets, [0]);
  pending.resolve(queuePage(rev("a")));
  await Promise.all([first, forced, duplicate]);
  assert.deepEqual(offsets, [0, 0]);
  assert.equal(peak, 1);
  assert.equal(controller.getSnapshot().page.revision, rev("b"));
});

test("queue controller ignores an older response after a newer refresh", async () => {
  const old = deferred();
  let calls = 0;
  const controller = new RemoteQueueController(async () => {
    calls += 1;
    if (calls === 1) return old.promise;
    return queuePage(rev("b"));
  });
  const oldLoad = controller.refresh();
  await flush();
  const newLoad = controller.refresh(true);
  old.resolve(queuePage(rev("a")));
  await Promise.all([oldLoad, newLoad]);
  assert.equal(controller.getSnapshot().page.revision, rev("b"));
});

test("current artwork loader cancels obsolete media and accepts only bounded image blobs", async () => {
  const old = deferred();
  const current = deferred();
  const updates = [];
  const created = [];
  const revoked = [];
  const loader = new CurrentArtworkLoader(
    (key) => (key === artworkKey("a") ? old.promise : current.promise),
    (url, key) => updates.push({ url, key }),
    {
      createURL: () => {
        const value = "blob:cover-" + created.length;
        created.push(value);
        return value;
      },
      revokeURL: (url) => revoked.push(url),
    },
  );
  loader.setKey(artworkKey("a"));
  loader.setKey(artworkKey("b"));
  old.resolve(new Blob(["old"], { type: "image/jpeg" }));
  await flush();
  assert.equal(created.length, 0);
  current.resolve(new Blob(["new"], { type: "image/webp" }));
  await flush();
  assert.equal(updates.at(-1).key, artworkKey("b"));
  assert.equal(updates.at(-1).url, "blob:cover-0");
  loader.failed(artworkKey("b"));
  assert.deepEqual(revoked, ["blob:cover-0"]);
  loader.dispose();
});

test("queue artwork requests are bounded and discarded when their page is replaced", async () => {
  const pending = new Map();
  const events = [];
  const urls = [];
  let active = 0;
  let peak = 0;
  const loader = new QueueArtworkLoader(
    (key) => {
      active += 1;
      peak = Math.max(peak, active);
      const item = deferred();
      pending.set(key, item);
      return item.promise.finally(() => {
        active -= 1;
      });
    },
    (key, url) => events.push({ key, url }),
    {
      limit: 3,
      createURL: () => {
        const url = "blob:queue-" + urls.length;
        urls.push(url);
        return url;
      },
      revokeURL: () => {},
    },
  );

  const keys = ["a", "b", "c", "d"].map(artworkKey);
  keys.forEach((key) => loader.request(key));
  await flush();
  assert.equal(pending.size, 3);
  assert.equal(peak, 3);
  pending.get(keys[0]).resolve(new Blob(["cover"], { type: "image/png" }));
  await flush();
  assert.equal(pending.size, 4);
  pending.get(keys[1]).resolve(new Blob(["cover"], { type: "image/png" }));
  pending.get(keys[2]).resolve(new Blob(["cover"], { type: "image/png" }));
  pending.get(keys[3]).resolve(new Blob(["cover"], { type: "image/png" }));
  await flush();
  assert.equal(peak, 3);
  assert.equal(events.filter((event) => event.url).length, 4);
  loader.dispose();

  const stale = deferred();
  let staleUrlCount = 0;
  const staleLoader = new QueueArtworkLoader(
    () => stale.promise,
    () => {},
    { createURL: () => "blob:stale-" + ++staleUrlCount, revokeURL: () => {} },
  );
  staleLoader.request(artworkKey("e"));
  await flush();
  staleLoader.retain([]);
  stale.resolve(new Blob(["late"], { type: "image/jpeg" }));
  await flush();
  assert.equal(staleUrlCount, 0);
  staleLoader.dispose();
});

test("library artwork pool bounds dozens of covers, deduplicates requests, retries, and caches blobs", async () => {
  let active = 0;
  let peak = 0;
  const reads = new Map();
  const pool = new LibraryArtworkPool(async (key) => {
    reads.set(key, (reads.get(key) ?? 0) + 1);
    active += 1; peak = Math.max(peak, active);
    await Promise.resolve();
    active -= 1;
    return new Blob([key], { type: "image/jpeg" });
  }, { limit: 4, cacheLimit: 8, retries: [0] });
  const signal = new AbortController().signal;
  const covers = Array.from({ length: 36 }, (_, index) => pool.load(`server-a\0${artworkKey(String.fromCharCode(97 + index % 26))}${index}`, signal));
  const shared = pool.load(`server-a\0${artworkKey("z")}`, signal);
  const same = pool.load(`server-a\0${artworkKey("z")}`, signal);
  const [first, second] = await Promise.all([shared, same]);
  assert.equal(first, second);
  await Promise.all(covers);
  assert.ok(peak <= 4);
  assert.equal(reads.get(`server-a\0${artworkKey("z")}`), 1);
  await pool.load(`server-a\0${artworkKey("z")}`, signal);
  assert.equal(reads.get(`server-a\0${artworkKey("z")}`), 1);
  await pool.load(`server-b\0${artworkKey("z")}`, signal);
  assert.equal(reads.get(`server-b\0${artworkKey("z")}`), 1);
  pool.clear();

  let attempts = 0;
  const retryPool = new LibraryArtworkPool(async () => {
    attempts += 1;
    if (attempts === 1) throw new Error("temporary network failure");
    return new Blob(["recovered"], { type: "image/png" });
  }, { retries: [0] });
  await retryPool.load("server\0cover", signal);
  assert.equal(attempts, 2);
  retryPool.clear();
});

test("library artwork pool cancels queued obsolete covers without starting them", async () => {
  const first = deferred();
  const reads = [];
  const pool = new LibraryArtworkPool((key, signal) => {
    reads.push(key);
    if (signal.aborted) return Promise.reject(new RemoteApiError("cancelled"));
    return key === "first" ? first.promise : Promise.resolve(new Blob([key], { type: "image/png" }));
  }, { limit: 1 });
  const controller = new AbortController();
  const loading = pool.load("first", new AbortController().signal);
  const obsolete = pool.load("obsolete", controller.signal);
  controller.abort();
  await assert.rejects(obsolete, (error) => error.code === "cancelled");
  first.resolve(new Blob(["first"], { type: "image/png" }));
  await loading;
  assert.deepEqual(reads, ["first"]);
  pool.clear();
});

test("library artwork pool promotes visible covers ahead of queued prefetches", async () => {
  const first = deferred();
  const order = [];
  const pool = new LibraryArtworkPool(async (key) => {
    order.push(key);
    if (key === "active") return first.promise;
    return new Blob([key], { type: "image/png" });
  }, { limit: 1 });
  const signal = new AbortController().signal;
  const active = pool.load("active", signal);
  const prefetch = pool.load("prefetch", signal);
  const visible = pool.load("visible", signal, true);
  first.resolve(new Blob(["active"], { type: "image/png" }));
  await Promise.all([active, prefetch, visible]);
  assert.deepEqual(order, ["active", "visible", "prefetch"]);
  pool.clear();
});

test("library artwork pool does not retry a confirmed missing cover", async () => {
  let reads = 0;
  const pool = new LibraryArtworkPool(async () => {
    reads += 1;
    throw new RemoteApiError("artwork_missing");
  }, { retries: [0, 0] });
  await assert.rejects(pool.load("server\0missing", new AbortController().signal), (error) => error.code === "artwork_missing");
  assert.equal(reads, 1);
  pool.clear();
});

test("queue polling preserves already loaded positions across unchanged and reordered revisions", async () => {
  const requests = [];
  let revision = rev("a");
  const controller = new RemoteQueueController(async (offset) => {
    requests.push(offset);
    return queuePage(revision, offset, offset === 0 ? 2 : 1, 3);
  });
  await controller.refresh();
  await controller.loadMore();
  await controller.refresh();
  assert.deepEqual(requests, [0, 2, 0]);
  assert.equal(controller.getSnapshot().page.tracks.length, 3);
  revision = rev("b");
  await controller.refresh();
  assert.deepEqual(requests, [0, 2, 0, 0, 2]);
  assert.equal(controller.getSnapshot().page.revision, revision);
  assert.equal(controller.getSnapshot().page.tracks.length, 3);
  controller.clear();
});

test("global search bounds concurrency, labels sources, and keeps successes when a provider fails", async () => {
  const sources = collectionSources([
    { id: "sqlite-1", name: "Library one", trackCount: 50, capabilities: ["search", "artists"] },
    { id: "sqlite-2", name: "Library two", trackCount: 60, capabilities: ["search", "genres"] },
    { id: "plex-" + "a".repeat(64), name: "Plex", trackCount: null, capabilities: ["search"] },
    { id: "navidrome", name: "Subsonic", trackCount: null, capabilities: ["search"] },
  ], "Local");
  const pending = sources.map(deferred);
  const started = [];
  const controller = new AbortController();
  const outcome = searchSources(sources, (source, signal) => {
    assert.equal(signal, controller.signal);
    started.push(source);
    return pending[sources.findIndex(({ id }) => id === source)].promise;
  }, controller.signal);

  assert.deepEqual(sources[0].capabilities, ["search", "artists", "genres"]);
  assert.deepEqual(started, [null, sources[1].id]);
  pending[1].reject(new RemoteApiError("unavailable"));
  await flush();
  assert.equal(started.length, 2);
  pending[0].resolve({ artists: Array.from({ length: 13 }, (_, index) => ({ name: `Artist ${index}` })), albums: [], tracks: [], limited: false });
  await flush();
  assert.deepEqual(started, [null, sources[1].id, "navidrome"]);
  pending[2].resolve({ artists: [], albums: [], tracks: [], limited: false });
  const result = await outcome;
  assert.deepEqual(result.results.map(({ source }) => source.name), ["Local", "Subsonic"]);
  assert.deepEqual(result.failed, ["Plex"]);
  assert.equal(result.results[0].data.artists.length, 12);
  assert.equal(result.limited, true);
});

test("source family picker keeps Local and Plex libraries behind one primary choice", () => {
  const grouped = collectionSources([
    { id: "sqlite-1", name: "Local · One", trackCount: 10, capabilities: ["explore"] },
    { id: "sqlite-2", name: "Local · Two", trackCount: 20, capabilities: ["explore"] },
    { id: "plex-" + "a".repeat(64), name: "Plex · Movies", trackCount: null, capabilities: ["explore"] },
    { id: "plex-" + "b".repeat(64), name: "Plex · Music", trackCount: null, capabilities: ["explore"] },
    { id: "navidrome", name: "Subsonic", trackCount: null, capabilities: ["explore"] },
  ], "Local");
  assert.deepEqual(primarySourceChoices(grouped).map(({ id, name }) => [id, name]), [
    [null, "Local"], ["plex", "Plex"], ["navidrome", "Subsonic"],
  ]);
  assert.equal(grouped.filter(({ id }) => id?.startsWith("plex-")).length, 2);
});

test("obsolete global search starts no additional provider requests after cancellation", async () => {
  const sources = ["first", "second", "third"].map((id) => ({ id, name: id, capabilities: ["search"] }));
  const pending = deferred();
  const started = [];
  const controller = new AbortController();
  const outcome = searchSources(sources, (source) => {
    started.push(source);
    return pending.promise;
  }, controller.signal);
  controller.abort();
  pending.resolve({ artists: [], albums: [], tracks: [], limited: false });
  await assert.rejects(outcome, (error) => error.code === "cancelled");
  assert.deepEqual(started, ["first", "second"]);
});

test("covers of the queue and of the player come back after an outage, with the limit and only on screen", async (t) => {
  mock.timers.enable({ apis: ["setTimeout"] }); t.after(() => mock.timers.reset());
  const pass = async (ms) => { mock.timers.tick(ms); await flush(); };
  let network = false;
  let asked = 0;
  const read = async () => { asked += 1; if (!network) throw new RemoteApiError("source_offline"); return new Blob(["cover"], { type: "image/png" }); };
  const urls = { createURL: () => "blob:back", revokeURL: () => {} };
  const shown = new Map();
  const current = new CurrentArtworkLoader(read, (url) => shown.set("current", url), urls);
  current.setKey(artworkKey("a")); await flush();
  await pass(2_000); assert.equal(asked, 2);
  network = true; await pass(5_000);
  assert.deepEqual([asked, shown.get("current")], [3, "blob:back"]);
  current.dispose();

  network = false; asked = 0;
  const queue = new QueueArtworkLoader(read, (key, url) => shown.set(key, url), urls);
  const key = artworkKey("b");
  queue.request(key); await flush();
  queue.leave(key); await pass(300_000);
  assert.equal(asked, 1, "nothing is asked for a row that left the screen");
  queue.request(key); await flush(); assert.equal(asked, 2);
  await pass(5_000); assert.equal(asked, 3);
  await pass(10_000); await pass(30_000); await pass(300_000);
  assert.equal(asked, 5);
  queue.request(key); await flush(); assert.equal(asked, 5, "scrolling past it does not start again");
  queue.forget(key); network = true; queue.request(key); await flush();
  assert.equal(shown.get(key), "blob:back", "opening the queue again does");
  queue.dispose();

  asked = 0;
  for (const code of ["source_session", "unauthorized"]) {
    const refused = new QueueArtworkLoader(async () => { asked += 1; throw new RemoteApiError(code); }, () => {}, urls);
    refused.request(key); await flush(); await pass(300_000); refused.dispose();
  }
  assert.equal(asked, 2, "a refused cover is asked for once");
});

test("the cover pool leaves an offline source to the card, which knows whether it is on screen", async () => {
  let reads = 0;
  const pool = new LibraryArtworkPool(async () => { reads += 1; throw new RemoteApiError("source_offline"); });
  await assert.rejects(pool.load("plex\0away", new AbortController().signal), (error) => error.code === "source_offline");
  assert.equal(reads, 1);
  assert.deepEqual(["unavailable", "source_offline", "busy", "artwork_missing", "source_session", "unauthorized"].map((code) => connectionLost(new RemoteApiError(code))),
    [true, true, true, false, false, false]);
  pool.clear();
});
