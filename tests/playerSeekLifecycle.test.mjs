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
const iconsStub = new Proxy({}, { get: () => () => null });

function fixture() {
  const previousWindow = globalThis.window;
  const listeners = new Map(), calls = [], errors = [];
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
    "../services/audio": { audioService: { seek: async value => calls.push(value) } },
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
    state: "play", title: "Fixture track", artist: "Fixture artist", album: "Fixture album",
    current_media: { kind: "local", uri: "fixture.flac" }, options: { repeat: false, single: "off", random: false },
    elapsed: 12, duration: 100, volume: { backend: "pipewire", available: true, writable: true, value: 50, muted: false },
  };
  const props = { status, health: { state: "available" }, route: { mode: "shared", endpoint: "default" },
    isQueueOpen: false, onToggleQueue() {} };
  const render = () => {
    cursor = 0;
    const tree = exports.PlayerBar(props);
    pendingEffects.splice(0).forEach(effect => effect());
    return tree;
  };
  const seek = tree => {
    const visit = node => {
      if (Array.isArray(node)) return node.flatMap(visit);
      if (!React.isValidElement(node)) return [];
      return [...(node.props["data-player-seek"] !== undefined ? [node] : []), ...visit(node.props.children)];
    };
    const input = visit(tree)[0];
    assert.ok(input, "PlayerBar seek input exists");
    return input;
  };
  return {
    calls, errors, listeners, render, seek,
    unmount() {
      slots.forEach(slot => slot?.cleanup?.());
      globalThis.window = previousWindow;
    },
  };
}

test("seek completes outside pointer releases, cancels cleanly, and commits keyboard/focus once", async () => {
  const f = fixture();
  try {
    let input = f.seek(f.render());
    input.props.onPointerDown({ pointerId: 7, currentTarget: { value: "12" } });
    input.props.onChange({ target: { value: "42.5" } });
    window.dispatch("pointerup", { pointerId: 7, target: { matches: () => false } });
    await flush();
    assert.deepEqual(f.calls, [42.5], "window-level pointerup completes a drag released outside the input");
    input = f.seek(f.render());
    assert.equal(Number(input.props.value), 12, "idle progress follows the confirmed MPD status");

    input.props.onPointerDown({ pointerId: 8, currentTarget: { value: "12" } });
    input.props.onChange({ target: { value: "55" } });
    window.dispatch("pointercancel", { pointerId: 8, target: {} });
    await flush();
    assert.deepEqual(f.calls, [42.5], "pointer cancellation restores status without seeking");
    assert.equal(Number(f.seek(f.render()).props.value), 12);

    input = f.seek(f.render());
    input.props.onKeyDown({ key: "ArrowRight", currentTarget: { value: "12" } });
    input.props.onChange({ target: { value: "18.5" } });
    input.props.onKeyUp({ key: "ArrowRight", currentTarget: { value: "18.5" } });
    input.props.onBlur();
    window.dispatch("blur");
    await flush();
    assert.deepEqual(f.calls, [42.5, 18.5], "keyboard and later blur events submit only once");

    input = f.seek(f.render());
    input.props.onKeyDown({ key: "ArrowLeft", currentTarget: { value: "18.5" } });
    input.props.onChange({ target: { value: "16.5" } });
    window.dispatch("blur");
    input.props.onBlur();
    await flush();
    assert.deepEqual(f.calls, [42.5, 18.5, 16.5], "window focus loss commits the active keyboard gesture once");

    input = f.seek(f.render());
    input.props.onPointerDown({ pointerId: 10, currentTarget: { value: "12" } });
    input.props.onChange({ target: { value: "27.5" } });
    input.props.onPointerUp({ pointerId: 10, currentTarget: { value: "27.5" } });
    input.props.onBlur();
    window.dispatch("pointerup", { pointerId: 10, target: {} });
    await flush();
    assert.deepEqual(f.calls, [42.5, 18.5, 16.5, 27.5], "pointerup, blur and the global listener cannot duplicate a commit");
  } finally {
    f.unmount();
  }
});

test("unmount cancels an active seek and releases global pointer/focus listeners", () => {
  const f = fixture();
  const input = f.seek(f.render());
  input.props.onPointerDown({ pointerId: 9, currentTarget: { value: "12" } });
  input.props.onChange({ target: { value: "70" } });
  // Besides the three seek listeners, the bar listens for the shortcut's empty-queue announcement.
  assert.deepEqual([...f.listeners.keys()].sort(), ["blur", "pointercancel", "pointerup", "sonante:queue-empty"]);
  f.unmount();
  assert.deepEqual(f.calls, [], "unmount never submits an unfinished gesture");
  assert.equal(f.listeners.size, 0);
});
