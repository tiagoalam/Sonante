import assert from "node:assert/strict";
import test from "node:test";
import { ConnectionBudget } from "../src/remoteConnections.ts";
import { RemoteApiClient, RemoteApiError } from "../src/remoteApi.ts";
import { StatePoller, stateWatch, panelPoll } from "../src/remoteAsync.ts";

const SLOTS = 6, SYSTEM_GIVES_UP = 131_000;

/**
 * The browser and the network: six connections to the PC for each kind; one that was opening when the
 * network was away keeps its place, even given up, until the system gives up. Two for the first one.
 */
function phone(context) {
  context.mock.timers.enable({ apis: ["setTimeout", "setInterval", "Date"] });
  const now = () => Date.now(), stuck = { "omit": [], "same-origin": [] }, sent = [];
  let up = true, answered = -1;
  const open = (kind) => stuck[kind].filter((until) => until > now()).length;
  const fetcher = (path, { credentials: kind, signal }) => new Promise((resolve, reject) => {
    signal.addEventListener("abort", () => reject(new Error("aborted")));
    if (open(kind) >= SLOTS) return;
    if (!up) { for (let i = open(kind) ? 1 : 2; i > 0; i -= 1) stuck[kind].push(now() + SYSTEM_GIVES_UP); return; }
    sent.push(path);
    setTimeout(() => resolve(new Response("{}", { status: 200 })), 20);
  });
  const client = new RemoteApiClient(fetcher);
  client.setToken("a".repeat(64));
  const read = (path) => (signal) => client.requestJson(path, undefined, signal);
  const poller = new StatePoller(read("/api/v1/state"), () => true, () => { answered = now(); watch.fresh(); }, () => {});
  const watch = stateWatch({ wanted: () => true, stale: () => { client.abortStale(8_000); poller.kick(new RemoteApiError("unavailable")); } });
  const panels = [["/api/v1/output", 5_000], ["/api/v1/library/audio", 8_000]].map(([path, wait]) =>
    panelPoll({ read: read(path), onValue: () => wait, onFailure: () => wait }));
  poller.start();
  context.after(() => { watch.stop(); poller.stop(); panels.forEach((panel) => panel.stop()); });
  const pass = async (seconds) => {
    for (let i = 0; i < seconds * 10; i += 1) { context.mock.timers.tick(100); await new Promise((resolve) => setImmediate(resolve)); }
  };
  return { client, sent, pass, stuck: () => open("omit") + open("same-origin"),
    leave(told) { up = false; if (told) client.networkLost(); },
    /** Seconds until a state arrives. */
    async back(told) {
      up = true; const since = now();
      if (told) { client.networkBack(); poller.restart(); panels.forEach((panel) => panel.restart()); }
      for (let i = 0; i < 1_500 && answered < since; i += 1) await pass(0.1);
      return answered < since ? Infinity : (answered - since) / 1_000;
    } };
}

for (const seconds of [5, 20, 45, 60, 90, 200, 600]) {
  test(`with the Signal Path open and ${seconds} s without network, the state comes back at once when the page is told`, async (context) => {
    const page = phone(context);
    await page.pass(6);
    page.leave(true); await page.pass(seconds);
    assert.ok(await page.back(true) <= 1);
    page.sent.length = 0;
    await page.pass(12);
    for (const path of ["/api/v1/state", "/api/v1/output", "/api/v1/library/audio"]) assert.ok(page.sent.includes(path), path);
  });
  test(`${seconds} s without network and without a notice, it comes back by itself`, async (context) => {
    const page = phone(context);
    await page.pass(6);
    page.leave(false); await page.pass(seconds);
    const wait = await page.back(false);
    assert.ok(wait <= 60, `${wait} s`);
  });
}

test("a second outage right after the first one also comes back", async (context) => {
  const page = phone(context);
  await page.pass(6);
  for (let i = 0; i < 3; i += 1) { page.leave(true); await page.pass(20); assert.ok(await page.back(true) <= 1, `outage ${i + 1}`); await page.pass(5); }
});

test("while everything answers, nothing waits and leaving a screen counts for nothing", async () => {
  let at = 0;
  const budget = new ConnectionBudget(() => at);
  for (let i = 0; i < 50; i += 1) { assert.equal(budget.admit("read"), "omit"); budget.begin("read", "omit")(null); at += 100; }
  assert.equal(budget.doubtful, false);
  const ended = budget.begin("state", "omit");
  at += 2_900;
  assert.equal(budget.admit("read"), "omit", "a state that takes a little is not a lost network");
  at += 200;
  assert.equal(budget.admit("read"), null);
  assert.equal(budget.admit("command"), "omit", "what the person asks still goes");
  ended(true);
  assert.equal(budget.admit("read"), "omit");
});
