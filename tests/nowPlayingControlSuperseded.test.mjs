import * as instrumentMotion from "../src/utils/instrumentMotion.ts";
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import ts from "typescript";
import { isPlaybackSuperseded } from "../src/utils/playbackIntent.ts";

const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
function deferred() {
  let resolve, reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

function hostWith(audioService) {
  let cursor = 0;
  const slots = [], writes = [], errors = [];
  const hooks = {
    ...React,
    default: React,
    useState(initial) {
      const index = cursor++;
      if (!(index in slots)) slots[index] = typeof initial === "function" ? initial() : initial;
      return [slots[index], value => {
        slots[index] = typeof value === "function" ? value(slots[index]) : value;
        writes.push(slots[index]);
      }];
    },
    useRef(initial) { const index = cursor++; return slots[index] ??= { current: initial }; },
    useEffect() {},
  };
  const layouts = {
    NOW_PLAYING_LAYOUTS: ["combo", "spectrum-neon", "spectrum-segmented", "vu-amber", "vu-blue"],
    NOW_PLAYING_LOOK_KEY: "look", NOW_PLAYING_QUEUE_PANELS_KEY: "queue",
    nowPlayingLayout: () => "combo", nowPlayingVisualizersEnabled: () => false,
    readNowPlayingLook: () => ({ layout: "combo", psychoPlacement: "cover" }),
    saveNowPlayingLook() {}, parseNowPlayingLook: () => ({ layout: "combo", psychoPlacement: "cover" }),
    readQueuePanels: () => ({ combo: false }), saveQueuePanels() {},
    normalizeQueuePanels: value => value, parseQueuePanels: value => value,
  };
  const dependencies = {
    "../utils/instrumentMotion": instrumentMotion,
    react: hooks,
    "react/jsx-runtime": jsx,
    "react-i18next": { useTranslation: () => ({ t: key => key }) },
    "../utils/signalPath": { canToggleMute: () => false, directMuteRequest: () => null, sharedMuteRequest: () => null },
    "../utils/playbackIntent": { isPlaybackSuperseded },
    "../utils/nowPlayingLayout": layouts,
    "../utils/nowPlayingFullscreen": { NowPlayingFullscreen: class {} },
    "../utils/nowPlayingHosting": { analyzerOwnerMatches: () => true },
    "../utils/frontendDiagnostics": { logError: (...args) => errors.push(args) },
    "../services/audio": { audioService },
    "../services/nowPlayingWindow": {
      ANALYZER_STATUS_EVENT: "analyzer", AUDIO_LEVEL_EVENT: "levels",
      startAudioAnalyzer: async () => {}, stopAudioAnalyzer: async () => {},
    },
    "@tauri-apps/api/event": { listen: async () => () => {} },
    "@tauri-apps/api/window": { getCurrentWindow: () => ({}) },
    "./PlaybackOptionsControls": { PlaybackOptionsControls: () => null },
    "./NowPlayingPresentation": { NowPlayingPresentation: () => null },
    "./NowPlayingQueue": { NowPlayingQueue: () => null },
  };
  const source = readFileSync(new URL("../src/components/NowPlayingHost.tsx", import.meta.url), "utf8");
  const compiled = ts.transpileModule(source, {
    compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  const exports = {};
  new Function("require", "exports", compiled)(name => {
    assert.ok(name in dependencies, name);
    return dependencies[name];
  }, exports);

  const view = exports.NowPlayingHost({
    snapshot: { health: { state: "available" }, playback: {
      state: "play", elapsed: 0, duration: 60, current_media: { kind: "local" },
      options: {}, volume: { available: true, writable: true, backend: "pipewire", value: 50, muted: false },
    } },
    owner: { host: "now-playing", sessionId: "fixture", generation: 1 },
    embedded: false, onReady() {},
  });
  return { controls: view.props, writes, errors };
}

test("superseded controls stay silent and older completions cannot overwrite the latest result", async () => {
  const older = deferred(), newer = deferred();
  const host = hostWith({ previous: () => older.promise, togglePlay: () => newer.promise });
  host.controls.onPrevious();
  host.controls.onTogglePlay();

  newer.reject(new Error("latest control failed"));
  await flush();
  older.resolve();
  await flush();

  // The control failure state holds its kind ("failed" here), not a boolean.
  assert.deepEqual(host.writes, ["failed"], "the older success must not clear the newer failure");
  assert.equal(host.errors.length, 1);
  assert.equal(host.errors[0][0], "now-playing.control");

  const superseded = deferred();
  const quiet = hostWith({ next: () => superseded.promise });
  quiet.controls.onNext();
  superseded.reject("PLAYBACK_SUPERSEDED");
  await flush();
  assert.deepEqual(quiet.writes, []);
  assert.deepEqual(quiet.errors, []);
});
