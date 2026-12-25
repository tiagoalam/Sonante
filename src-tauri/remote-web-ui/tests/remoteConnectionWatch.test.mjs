import assert from "node:assert/strict";
import test from "node:test";
import { StatePoller, stateWatch, followPending, reloadStuckPage, reloadedView, outageEnded, STATE_RELOAD_MS } from "../src/remoteAsync.ts";
import { RemoteApiClient, RemoteApiError } from "../src/remoteApi.ts";
import { homeFavoriteShelves, homeFavorites } from "../src/remoteHome.ts";

const tick = () => new Promise((resolve) => setImmediate(resolve));

function clock() {
  let at = 0, look = () => {};
  return {
    now: () => at,
    every: (callback) => { look = callback; return () => {}; },
    async pass(seconds) { for (let i = 0; i < seconds; i += 1) { at += 1000; look(); await tick(); } },
  };
}

test("a request that never settles does not stop the state: the watch leaves it and asks again", async () => {
  let mode = "stuck", reads = 0, states = 0, failures = 0;
  const timers = [];
  const poller = new StatePoller(
    () => { reads += 1; return mode === "stuck" ? new Promise(() => {}) : Promise.resolve({}); },
    () => true, () => { states += 1; }, () => { failures += 1; },
    (callback) => { timers.push(callback); return timers.length; }, () => {},
  );
  const time = clock();
  const watch = stateWatch({ wanted: () => true, stale: () => poller.kick(new Error("stuck")), now: time.now, every: time.every });
  const run = async () => { while (timers.length) timers.pop()(); await tick(); };
  poller.start(); await run();
  poller.restart(); await run(); // the "online" event that arrived before the network worked
  assert.equal(reads, 2, "a restart no longer waits for the abandoned request to settle");
  await time.pass(7); await run();
  assert.equal(reads, 2);
  await time.pass(1); await run();
  assert.equal(reads, 3);
  await time.pass(16); await run(); await run();
  assert.ok(failures >= 2, "what is left behind counts, so the indicator can turn red");
  mode = "ok";
  await time.pass(8); await run(); await run();
  assert.ok(states >= 1);
  watch.stop(); poller.stop();
});

test("the watch starts counting again while nothing is expected", async () => {
  let wanted = false, steps = 0;
  const time = clock();
  stateWatch({ wanted: () => wanted, stale: () => { steps += 1; }, now: time.now, every: time.every });
  await time.pass(60);
  wanted = true;
  await time.pass(7);
  assert.equal(steps, 0);
  await time.pass(9);
  assert.equal(steps, 2);
});

test("a fetch that ignores being given up does not keep its place in the queue, and commands are not given up", async () => {
  const sent = [];
  const client = new RemoteApiClient((path, init) => { sent.push(`${init.method} ${path}`); return new Promise(() => {}); });
  client.setToken("a".repeat(64));
  const reads = [client.getState(), client.getOutput(), client.getOutput(), client.getOutput(), client.getLyrics(), client.getState()];
  const rejected = reads.map((read) => assert.rejects(read, { code: "unavailable" }));
  void client.sendControl({ action: "pause" }, "1".repeat(32)).catch(() => {});
  await tick();
  assert.ok(sent.length < reads.length + 1, "some wait in the queue");
  client.abortStale(8_000, Date.now() + 9_000);
  await Promise.all(rejected);
  await tick();
  const before = sent.length;
  const next = client.getState();
  await tick();
  assert.equal(sent.length, before + 1, "the places were freed");
  next.catch(() => {});
  assert.equal(sent.filter((line) => line.startsWith("POST")).length, 1);
  client.close();
});

test("a pending answer is asked again, without replacing what is on screen by a part of it", async () => {
  const follow = async (answers, onScreen) => {
    const shown = [];
    let next = 0;
    await followPending({ read: async () => answers[Math.min(next++, answers.length - 1)], show: (items) => shown.push(items.join()),
      shown: () => onScreen || shown.length > 0, signal: new AbortController().signal, wait: async () => {}, attempts: 4 });
    return shown;
  };
  const slow = [{ items: [], pending: true }, { items: ["old"], pending: true }, { items: ["new", "old"], pending: false }];
  assert.deepEqual(await follow(slow, false), ["old", "new,old"]);
  assert.deepEqual(await follow(slow, true), ["new,old"]);
  assert.deepEqual(await follow([{ items: [], pending: false }], false), [""]);
  await assert.rejects(follow([{ items: [], pending: true }], false), RemoteApiError);
});

test("the phone reads the pending mark of the PC", async () => {
  const client = new RemoteApiClient(async () => new Response(JSON.stringify({ suggested: [], added: [], pending: true })));
  assert.equal((await client.getLibraryExplore(undefined, "plex")).pending, true);
});

test("Home favorites keep local and Plex mixed in the PC's order, before the servers", async () => {
  const shelves = homeFavoriteShelves(["local", "plex", "navidrome", "jellyfin"]);
  assert.deepEqual(shelves, ["desktop", "navidrome", "jellyfin"]);
  const desktop = ["local 1", "plex 1", "local 2", "local 3", "local 4", "local 5", "local 6"];
  assert.deepEqual(homeFavorites(shelves, { jellyfin: ["j"], desktop }), desktop.slice(0, 6));
  assert.deepEqual(homeFavorites(shelves, { jellyfin: ["j"], navidrome: ["n"], desktop: ["plex", "local"] }), ["plex", "local", "n", "j"]);
  const asked = [];
  const client = new RemoteApiClient(async (path) => { asked.push(path); return new Response(JSON.stringify({ items: [], offset: 0, limit: 36, total: 0 })); });
  await client.getLibraryFavorites(0, undefined, "desktop", true);
  assert.match(asked[0], /favorites\?source=desktop&/);
});

test("a page is loaded again only when the PC answers a plain request, in the app too", async () => {
  const kept = new Map();
  const store = { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, value), removeItem: (key) => kept.delete(key) };
  let reloads = 0, probes = 0, answers = false;
  const base = { silentFor: STATE_RELOAD_MS, online: true, view: "audio", store,
    reachable: async () => { probes += 1; return answers; }, reload: () => { reloads += 1; } };
  assert.equal(await reloadStuckPage({ ...base, silentFor: STATE_RELOAD_MS - 1 }), false);
  assert.equal(await reloadStuckPage({ ...base, online: false }), false);
  assert.equal(probes, 0);
  // Sonante closed on the PC for a minute: asked at every step, never loaded.
  for (let step = 0; step < 8; step += 1) assert.equal(await reloadStuckPage(base), false);
  assert.equal(reloads, 0);
  // Back: the first answer leaves the state one more step to come by itself.
  answers = true;
  assert.equal(await reloadStuckPage(base), false);
  answers = false;
  assert.equal(await reloadStuckPage(base), false);
  answers = true;
  assert.equal(await reloadStuckPage(base), false, "the two answers have to follow each other");
  assert.equal(await reloadStuckPage(base), true);
  assert.equal(await reloadStuckPage(base), false, "once per outage");
  assert.equal(reloadedView(store), "audio");
  assert.equal(reloadedView(store), null);
  outageEnded(store);
  assert.equal(await reloadStuckPage(base), false);
  assert.equal(await reloadStuckPage(base), true);
  assert.equal(reloads, 2);
});
