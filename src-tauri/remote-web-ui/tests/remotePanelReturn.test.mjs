// The panels of the Signal Path after the phone's network drops and comes back, run as written
// in App.tsx against the real client and a network that never answers what was asked while down.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import * as remoteAsync from "../src/remoteAsync.ts";
import * as remoteOutput from "../src/remoteOutput.ts";
import { remoteConnectionNotice } from "../src/remoteModel.ts";
import { RemoteApiClient } from "../src/remoteApi.ts";
import { hookRunner, wait } from "../../../tests/support/hookRunner.mjs";

const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
const source = (name, next) => app.slice(app.indexOf(`function ${name}(`), app.indexOf(`function ${next}(`));

/** A phone's page: the events of the window and the document, and a PC behind a network. */
function phone() {
  const page = new EventTarget(), screen = Object.assign(new EventTarget(), { visibilityState: "visible" });
  const net = { down: false, output: "shared", asked: [] };
  const answers = {
    "/api/v1/output": () => ({ revision: "0".repeat(64), mode: net.output, device: null, devices: [], playing: false, confirmPending: false, bypassDb: null, refusal: null, phase: "idle" }),
    "/api/v1/library/audio": () => ({ health: "available", playbackConsistent: true, inputFormat: null, playbackOptions: null, route: null, dsp: null,
      signalPath: null, mode: net.output, outputDevice: `saída ${net.output}`, controls: null, signalPathDetails: null }),
  };
  const client = new RemoteApiClient((path, init) => {
    const request = { path, aborted: false };
    net.asked.push(request);
    init.signal.addEventListener("abort", () => { request.aborted = true; });
    if (net.down) return new Promise((_, reject) => init.signal.addEventListener("abort", () => reject(new Error("aborted"))));
    return Promise.resolve(new Response(JSON.stringify(answers[path]()), { headers: { "content-type": "application/json" } }));
  });
  client.setToken("a".repeat(64));
  return { page, screen, net, client,
    drop() { net.down = true; page.dispatchEvent(new Event("offline")); },
    restore() { net.down = false; page.dispatchEvent(new Event("online")); } };
}

/** Renders one panel; every element becomes a plain object. */
function panel(t, name, next, phone, props, extra = {}) {
  const runner = hookRunner();
  t.after(() => runner.close());
  const code = ts.transpileModule(source(name, next), { compilerOptions: { jsx: ts.JsxEmit.React, jsxFactory: "h", jsxFragmentFactory: "Fragment", target: ts.ScriptTarget.ES2022 } }).outputText;
  const text = new Proxy({}, { get: (_, key) => String(key) });
  const scope = {
    ...runner.react, ...remoteAsync, ...remoteOutput, h: (type, attributes, ...children) => ({ type, props: attributes ?? {}, children }), Fragment: "fragment",
    copy: { "pt-BR": text }, errorCode: error => error?.code ?? "unavailable", errorText: (_, code) => code, requestId: () => "request-0001",
    RemoteDialog: "dialog", RemoteEqualizerControls: "equalizer", OutputPanel: "output", RefreshCw: "icon", formatAudioFormat: value => value,
    window: phone.page, document: phone.screen, ...extra,
  };
  const component = new Function(...Object.keys(scope), `${code}; return ${name};`)(...Object.values(scope));
  const values = { client: phone.client, locale: "pt-BR", onUnauthorized() {}, ...props };
  runner.render(() => component(values));
  const nodes = (node = runner.result) => Array.isArray(node) ? node.flatMap(item => nodes(item))
    : node && typeof node === "object" ? [node, ...nodes(node.children)] : node === null || node === false || node === undefined ? [] : [node];
  return {
    text: () => nodes().filter(node => typeof node !== "object").join(" "),
    buttons: () => nodes().filter(node => node.type === "button"),
  };
}
const output = (t, world) => panel(t, "OutputPanel", "AudioPanel", world, {});
const signal = (t, world) => panel(t, "AudioPanel", "RemoteEqResponse", world, { snapshot: { media: "m", state: "play", source: "Local", audio_format: "" }, showControls: false });
const asked = (world, path) => world.net.asked.filter(request => request.path === path);

for (const [title, event] of [["the network comes back", world => world.restore()],
  ["the app returns to the front", world => { world.net.down = false; world.screen.dispatchEvent(new Event("visibilitychange")); }],
  ["the page is shown again", world => { world.net.down = false; world.page.dispatchEvent(new Event("pageshow")); }]]) {
  test(`when ${title}, both panels drop the stuck request and ask again at once`, async t => {
    const world = phone();
    const panels = [output(t, world), signal(t, world)];
    await wait(30);
    world.drop();
    world.net.output = "equalizer";
    // Asked again while the network was still down: these requests are never answered.
    event({ ...world, net: {}, restore: () => world.page.dispatchEvent(new Event("online")) });
    await wait(30);
    const stuck = ["/api/v1/output", "/api/v1/library/audio"].map(path => asked(world, path).at(-1));
    event(world);
    await wait(30);
    assert.deepEqual(stuck.map(request => request.aborted), [true, true]);
    assert.match(panels[0].text(), /outputEqualizer/);
    assert.match(panels[1].text(), /saída equalizer/);
  });
}

test("while the network is away the last state stays, cannot change the output, and only the page speaks of it", async t => {
  const world = phone();
  const panels = [output(t, world), signal(t, world)];
  await wait(30);
  assert.ok(panels[0].buttons().length);
  assert.ok(panels[0].buttons().every(button => !button.props.disabled));
  world.drop();
  await wait(30);
  assert.match(panels[0].text(), /outputShared/);
  assert.match(panels[1].text(), /saída shared/);
  for (const item of panels) assert.doesNotMatch(item.text(), /connectionReconnecting/);
  assert.ok(panels[0].buttons().every(button => button.props.disabled));
  world.restore();
  await wait(30);
  assert.ok(panels[0].buttons().every(button => !button.props.disabled));
});

test("a request that runs out of time keeps the last state on screen", async t => {
  const world = phone();
  const quick = new RemoteApiClient(world.client.fetcher, 20);
  quick.setToken("a".repeat(64));
  world.client = quick;
  // The panel's five seconds between reads, shortened for the test.
  const real = globalThis.setTimeout;
  globalThis.setTimeout = (run, ms, ...rest) => real(run, Math.min(ms, 40), ...rest);
  t.after(() => { globalThis.setTimeout = real; });
  const item = output(t, world);
  await wait(30);
  world.net.down = true;
  await wait(150);
  assert.match(item.text(), /outputShared/);
  assert.doesNotMatch(item.text(), /connectionReconnecting/);
  assert.ok(item.buttons().every(button => button.props.disabled));
});

test("the page shows one connection notice, and says reconnecting only after ten seconds of it", t => {
  const notice = remoteConnectionNotice;
  assert.equal(notice("connected", true, true), null);
  assert.equal(notice("reconnecting", false, false), null);
  assert.equal(notice("reconnecting", false, true), "reconnecting");
  assert.equal(notice("reconnecting", true, true), "network");
  assert.equal(notice("disconnected", false, true), "closed");
  assert.equal(app.split('"collection-message connection-problem"').length, 2, "a single element carries them all");
  assert.equal(app.split("t.connectionReconnecting}").length, 2, "no panel says it on its own");

  const runner = hookRunner();
  t.after(() => runner.close());
  const code = ts.transpileModule(source("useLasting", "errorCode").split("/** Lists already")[0], { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText;
  const timers = [];
  const clock = { setTimeout: (run, ms) => timers.push({ run, ms }), clearTimeout: id => { timers[id - 1].run = () => {}; } };
  const scope = { ...runner.react, globalThis: clock };
  const useLasting = new Function(...Object.keys(scope), `${code}; return useLasting;`)(...Object.values(scope));
  let on = true;
  const show = () => { runner.render(() => useLasting(on, 10_000)); return runner.result; };
  assert.equal(show(), false);
  assert.equal(timers.at(-1).ms, 10_000);
  timers.at(-1).run();
  assert.equal(show(), true);
  on = false;
  assert.equal(show(), false);
  on = true;
  assert.equal(show(), false, "a new break counts from zero");
});

test("servers that do not answer the Home hold back neither the rest nor the open tab", async t => {
  const started = [];
  const client = new RemoteApiClient((path, init) => {
    started.push(path);
    if (/source=(?:plex|navidrome|jellyfin)/u.test(path)) return new Promise((_, reject) => init.signal.addEventListener("abort", () => reject(new Error("aborted"))));
    return Promise.resolve(new Response(JSON.stringify({ items: [] }), { headers: { "content-type": "application/json" } }));
  });
  client.setToken("a".repeat(64));
  t.after(() => client.close());
  for (const kind of ["plex", "navidrome", "jellyfin"]) client.getLibraryFavorites(0, undefined, kind, true).catch(() => {});
  client.getLibraryExplore(undefined, "plex", true).catch(() => {});
  await client.getRecentListening(6);
  await wait(10);
  assert.ok(started.some(path => path.includes("history")));
  assert.equal(started.filter(path => /source=/u.test(path)).length, 3);
});
