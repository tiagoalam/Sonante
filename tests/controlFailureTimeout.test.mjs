import { volumeHookFrom } from "../src/utils/volumeHookForTests.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import ts from "typescript";
import * as playbackNoticeHelpers from "../src/utils/playbackNoticePresentation.ts";

const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
const TIMEOUT_MS = 6000;
const iconsStub = new Proxy({}, { get: () => () => null });

function fixture(initialStatus = {}) {
  const previousWindow = globalThis.window;
  const listeners = new Map(), calls = [], errors = [], failure = { next: null };
  const clock = { now: 0, timers: new Map(), id: 0 };
  const realSetTimeout = globalThis.setTimeout, realClearTimeout = globalThis.clearTimeout;
  globalThis.setTimeout = (fn, ms) => { const id = ++clock.id; clock.timers.set(id, { at: clock.now + ms, fn }); return id; };
  globalThis.clearTimeout = id => { clock.timers.delete(id); };
  globalThis.window = {
    addEventListener(name, listener) { if (!listeners.has(name)) listeners.set(name, new Set()); listeners.get(name).add(listener); },
    removeEventListener(name, listener) { listeners.get(name)?.delete(listener); if (!listeners.get(name)?.size) listeners.delete(name); },
    dispatch(name, event = {}) { for (const listener of [...listeners.get(name) ?? []]) listener(event); },
    setTimeout, clearTimeout,
  };

  let cursor = 0;
  const slots = [], pendingEffects = [];
  const hooks = {
    ...React,
    default: React,
    useState(initial) {
      const index = cursor++;
      if (!(index in slots)) slots[index] = { value: typeof initial === "function" ? initial() : initial };
      return [slots[index].value, value => { slots[index].value = typeof value === "function" ? value(slots[index].value) : value; }];
    },
    useRef(initial) { const index = cursor++; return slots[index] ??= { current: initial }; },
    useEffect(setup, deps) {
      const index = cursor++, previous = slots[index];
      if (!previous || !deps || deps.some((value, offset) => !Object.is(value, previous.deps[offset]))) {
        pendingEffects.push(() => { previous?.cleanup?.(); slots[index] = { deps, cleanup: setup() }; });
      }
    },
  };
  const dependencies = {
    "../utils/playbackNoticePresentation": playbackNoticeHelpers,
    react: hooks,
    "react/jsx-runtime": jsx,
    "react-i18next": { useTranslation: () => ({ t: key => key }) },
    "lucide-react": iconsStub,
    "../utils/playerNavigation": { currentMediaKey: media => JSON.stringify(media) },
    "../utils/playbackIntent": { isPlaybackSuperseded: error => error === "PLAYBACK_SUPERSEDED" },
    "../utils/signalPath": {
      requiresDeviceVolumeControl: () => false, canToggleMute: () => false, muteLabel: () => "mute",
      directMuteRequest: () => null, sharedMuteRequest: () => null,
    },
    "../utils/frontendDiagnostics": { logError: (...args) => errors.push(args) },
    "../services/audio": { audioService: { seek: async value => calls.push(value), togglePlay: async () => { throw failure.next; } } },
    "./SleepTimerControl": { SleepTimerControl: () => null },
    "./SourceAudioBadges": { SourceAudioBadges: () => null },
    "./PlaybackOptionsControls": { PlaybackOptionsControls: () => null },
    "./SignalPath": { SignalPath: () => null },
    "./PlexImage": { PlexImage: () => null },
    "./playerBar.css": {},
  };
  const source = readFileSync(new URL("../src/components/PlayerBar.tsx", import.meta.url), "utf8");
  const compiled = ts.transpileModule(source, {
    compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  const exports = {};
  new Function("require", "exports", compiled)(name => {
    if (name === "../utils/useVolumeControl" && !(name in dependencies)) return volumeHookFrom(dependencies);
    assert.ok(name in dependencies, name);
    return dependencies[name];
  }, exports);

  const status = {
    state: "stop", title: "", artist: "", album: "", current_media: null,
    options: { repeat: false, single: "off", random: false }, elapsed: 0, duration: 0,
    volume: { backend: "pipewire", available: true, writable: true, value: 50, muted: false }, ...initialStatus,
  };
  const props = { status, health: { state: "available" }, route: { mode: "shared", endpoint: "default" }, isQueueOpen: false, onToggleQueue() {} };
  const find = (tree, predicate) => {
    const visit = node => {
      if (Array.isArray(node)) return node.flatMap(visit);
      if (!React.isValidElement(node)) return [];
      return [...(predicate(node) ? [node] : []), ...visit(node.props.children)];
    };
    return visit(tree)[0];
  };
  const render = () => { cursor = 0; const tree = exports.PlayerBar(props); pendingEffects.splice(0).forEach(effect => effect()); return tree; };
  return {
    status, props, errors,
    render,
    message: () => { render(); const node = find(render(), n => n.props["data-player-control-error"] !== undefined); return node ? String(node.props.children) : null; },
    async fail(error) { failure.next = error; find(render(), n => n.props.title === "player.play").props.onClick(); await flush(); },
    announceQueueEmpty() { window.dispatch("sonante:queue-empty"); },
    advance(ms) { clock.now += ms; for (const [id, t] of [...clock.timers]) if (t.at <= clock.now) { clock.timers.delete(id); t.fn(); } },
    pendingTimers: () => clock.timers.size,
    unmount() { slots.forEach(slot => slot?.cleanup?.()); globalThis.window = previousWindow; globalThis.setTimeout = realSetTimeout; globalThis.clearTimeout = realClearTimeout; },
  };
}

const run = async (initial, body) => { const f = fixture(initial); try { await body(f); } finally { f.unmount(); } };

test("transient control failures disappear after 6 seconds and a new message restarts the deadline", async () => {
  for (const [error, key] of [["PLAYBACK_QUEUE_EMPTY", "nowPlaying.queueEmpty"], ["PLAYBACK_MEDIA_UNAVAILABLE", "nowPlaying.mediaUnavailable"],
    ["PLAYBACK_OUTPUT_UNAVAILABLE", "nowPlaying.outputUnavailable"], ["MPD_IO_FAILURE", "nowPlaying.controlFailed"]]) {
    await run({}, async f => {
      await f.fail(error);
      assert.equal(f.message(), key, error);
      f.advance(TIMEOUT_MS - 1);
      assert.equal(f.message(), key, `${error} is still visible just before 6 s`);
      f.advance(1);
      assert.equal(f.message(), null, `${error} disappears at 6 s`);
    });
  }
  await run({}, async f => {
    await f.fail("PLAYBACK_QUEUE_EMPTY");
    f.advance(4000);
    f.announceQueueEmpty();
    assert.equal(f.message(), "nowPlaying.queueEmpty");
    f.advance(4000);
    assert.equal(f.message(), "nowPlaying.queueEmpty", "8 s after the first message, 4 s after the second: still visible");
    f.advance(2000);
    assert.equal(f.message(), null, "6 s after the latest message");
  });
});

test("the resume-pending failure is persistent: it has no deadline of its own", async () => {
  await run({ state: "pause", current_media: { kind: "local", uri: "a.flac" }, elapsed: 5 }, async f => {
    await f.fail("PLAYBACK_RESUME_UNCONFIRMED");
    assert.equal(f.message(), "nowPlaying.resumePending");
    assert.equal(f.pendingTimers(), 0);
    f.advance(60_000);
    assert.equal(f.message(), "nowPlaying.resumePending");
  });
});

test("the empty-queue message disappears at once when a track is loaded or playback starts", async () => {
  await run({}, async f => {
    await f.fail("PLAYBACK_QUEUE_EMPTY");
    assert.equal(f.message(), "nowPlaying.queueEmpty");
    f.status.current_media = { kind: "local", uri: "chosen.flac" };
    assert.equal(f.message(), null, "a chosen track clears it before the deadline");
  });
  await run({}, async f => {
    await f.fail("PLAYBACK_QUEUE_EMPTY");
    f.status.state = "play";
    assert.equal(f.message(), null, "playback starting clears it");
  });
  await run({ current_media: { kind: "local", uri: "stale.flac" } }, async f => {
    await f.fail("PLAYBACK_QUEUE_EMPTY");
    assert.equal(f.message(), "nowPlaying.queueEmpty", "a stale current media already present does not clear it");
    f.status.current_media = { kind: "local", uri: "other.flac" };
    assert.equal(f.message(), null, "a different track does");
  });
});

test("persistent states (engine unavailable, backend playback notice) never expire on their own", async () => {
  await run({ playback_error: { code: "output_busy" } }, async f => {
    f.props.health = { state: "unavailable" };
    const texts = () => JSON.stringify(f.render(), (key, value) => typeof value === "function" ? undefined : value);
    assert.ok(texts().includes("player.engineUnavailable"));
    f.advance(60_000);
    assert.ok(texts().includes("player.engineUnavailable"), "engine-unavailable text is still shown after 60 s");
    f.props.health = { state: "available" };
    assert.ok(/player\.(playbackNotice|outputBusy|output_busy|playbackError)|[Bb]usy/.test(texts()), "backend notice shown");
    f.advance(60_000);
    assert.equal(f.pendingTimers(), 0, "no timer is armed for backend-derived notices");
  });
});
