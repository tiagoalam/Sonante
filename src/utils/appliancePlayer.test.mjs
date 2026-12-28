import { volumeHook } from "./volumeHookForTests.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import i18next from "i18next";
import * as audioExperience from "./audioExperience.ts";
import * as playerNavigation from "./playerNavigation.ts";
import * as signalPath from "./signalPath.ts";
import * as presentation from "./appliancePlayerPresentation.ts";

const resource = language => JSON.parse(readFileSync(new URL("../locales/" + language + ".json", import.meta.url), "utf8"));
const source = file => readFileSync(new URL("../components/" + file + ".tsx", import.meta.url), "utf8");
const compile = (file, dependencies) => {
  const exports = {};
  const js = ts.transpileModule(source(file), { fileName: file + ".tsx", compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
  new Function("require", "exports", js)(id => { assert.ok(id in dependencies, `${file}: ${id}`); return dependencies[id]; }, exports);
  return exports;
};

async function fixture(language = "en", storage, hooks = {}) {
  const i18n = i18next.createInstance();
  await i18n.init({ lng: language, resources: { [language]: { translation: resource(language) } }, interpolation: { escapeValue: false } });
  const diagnostics = [];
  const calls = [];
  const audioService = Object.fromEntries(["previous", "togglePlay", "next", "seek", "changePlaybackOption"].map(name => [name, async (...args) => { calls.push([name, ...args]); return {}; }]));
  const common = {
    react: { ...React, ...hooks, default: React, __esModule: true },
    "react/jsx-runtime": jsx,
    "lucide-react": icons,
    "react-i18next": { useTranslation: () => ({ t: i18n.t.bind(i18n), i18n }) },
    "../../services/audio": { audioService },
    "../../utils/audioExperience": audioExperience,
    "../../utils/frontendDiagnostics": { logError: (...args) => diagnostics.push(args) },
    "../../utils/playerNavigation": playerNavigation,
    "../../utils/signalPath": signalPath,
    "../SignalPath": compile("SignalPath", {
      react: { ...React, ...hooks, default: React, __esModule: true }, "react/jsx-runtime": jsx, "lucide-react": icons,
      "react-i18next": { useTranslation: () => ({ t: i18n.t.bind(i18n), i18n }) }, "../utils/signalPath": signalPath,
    }),
    "../../utils/appliancePlayerPresentation": {
      ...presentation,
      readApplianceInstrument: view => presentation.readApplianceInstrument(view, storage),
      saveApplianceInstrument: (view, value) => presentation.saveApplianceInstrument(view, value, storage),
    },
  };
  const playbackOptions = compile("PlaybackOptionsControls", {
    ...common,
    "../services/audio": { audioService },
    "../utils/frontendDiagnostics": common["../../utils/frontendDiagnostics"],
  });
  const artwork = compile("TrackArtwork", {
    react: common.react, "react/jsx-runtime": jsx, "lucide-react": icons,
    "./PlexImage": { PlexImage: () => null },
  });
  const instrument = ({ active, variant, style }) => React.createElement("canvas", { "data-active": String(active), "data-model": variant ?? style });
  const { ApplianceAnalyzerVisual } = compile("appliance/ApplianceAnalyzerVisual", {
    ...common,
    "../../utils/applianceAnalyzer": { useApplianceAnalyzer: () => ({ levels: { spectrum: [0.4] }, status: { available: true, reason: null } }) },
    "../visualizer/AnalogVu": { AnalogVu: instrument },
    "../visualizer/SpectrumCanvas": { SpectrumCanvas: instrument },
    "../visualizer/AnalyzerUnavailableNotice": { AnalyzerUnavailableNotice: ({ label }) => React.createElement("p", { role: "status", "data-analysis-failure": true }, label) },
  });
  const playerModule = compile("appliance/AppliancePlayer", {
    ...common,
    "../PlaybackOptionsControls": { repeatMode: playbackOptions.repeatMode },
    "../TrackArtwork": { TrackArtwork: artwork.TrackArtwork },
    "../../utils/useVolumeControl": volumeHook({ react: common.react, i18n: common["react-i18next"], audioService,
      diagnostics: common["../../utils/frontendDiagnostics"] }),
    "../SleepTimerControl": { SleepTimerControl: ({ disabled }) => React.createElement("button", { type: "button", "data-sleep-timer": true, disabled }) },
    "../TrackLyrics": { TrackLyrics: ({ track, presentation }) => React.createElement("div", {
      "data-track-lyrics": track?.current_media?.uri ?? "none", "data-presentation": presentation,
    }) },
    "./ApplianceAnalyzerVisual": { ApplianceAnalyzerVisual },
  });
  const player = playerModule.AppliancePlayer;
  const miniPlayer = playerModule.ApplianceMiniPlayer;
  const status = {
    state: "play", elapsed: 31, duration: 210, audio_format: "44100:16:2",
    current_media: { kind: "local", uri: "fixture.flac", queue_index: 0 },
    title: "A quiet morning", artist: "The Example", album: "Small Rooms", thumb: null, plex_image: null,
    options: { repeat: false, single: "off", random: false },
    volume: { value: 100, muted: false, writable: true, available: true, backend: "mpd_software" }, is_updating: false,
  };
  // The App keeps the chosen drawings; here they live in the same storage it uses.
  const props = { immersiveView: "cover", onChooseImmersiveView() {},
    get vuModel() { return presentation.readApplianceInstrument("vu", storage); },
    get spectrumModel() { return presentation.readApplianceInstrument("spectrum", storage); },
    onChooseInstrument: (view, model) => presentation.saveApplianceInstrument(view, model, storage), status, health: { state: "available" }, route: { mode: "direct", endpoint: "hw:CARD=Fixture,DEV=0" }, selectedOutputName: "Topping E70 Velvet", onOpenLibrary() {} };
  return {
    i18n, player, miniPlayer, props, calls, diagnostics,
    render: changes => renderToStaticMarkup(React.createElement(player, { ...props, ...changes })),
    renderWithView: (view, changes) => renderToStaticMarkup(
      React.createElement(player, { ...props, immersiveView: view, ...changes }),
    ),
    renderMini: changes => renderToStaticMarkup(React.createElement(miniPlayer, {
      status, health: props.health, onOpenPlayer() {}, onOpenQueue() {}, ...changes,
    })),
  };
}

test("Appliance keeps VU and spectrum visible through Pause, Stop, and an empty queue", async () => {
  const { renderWithView, props } = await fixture();
  for (const view of ["vu", "spectrum"]) {
    assert.match(renderWithView(view), /<canvas data-active="true"/);
    for (const state of ["pause", "stop"]) {
      const html = renderWithView(view, { status: { ...props.status, state } });
      assert.match(html, /<canvas data-active="false"/);
      assert.doesNotMatch(html, /data-analysis-failure/);
    }
    const empty = renderWithView(view, { status: { ...props.status, state: "stop", current_media: null } });
    assert.match(empty, /<canvas data-active="false"/);
    assert.doesNotMatch(empty, /data-analysis-failure/);
    const failure = renderWithView(view, { health: { state: "unavailable" } });
    assert.match(failure, /data-analysis-failure/);
  }
});

test("Appliance selects existing instruments without changing Desktop preferences or Analyzer demand", async () => {
  const desktopKey = "sonante.nowPlaying.visualizerMode";
  const data = new Map([[desktopKey, "combo"]]);
  const storage = { getItem: key => data.get(key) ?? null, setItem: (key, value) => data.set(key, value) };
  const slots = [];
  let index = 0, effectIndex = 0;
  const effects = [];
  const demand = [];
  const hooks = {
    useState(initial) {
      const at = index++;
      if (!(at in slots)) slots[at] = typeof initial === "function" ? initial() : initial;
      return [slots[at], value => { slots[at] = value; }];
    },
    useRef: value => ({ current: value }),
    useEffect(effect, deps) {
      const at = effectIndex++;
      const old = effects[at];
      if (!old || deps.some((dependency, n) => dependency !== old.deps[n])) {
        old?.cleanup?.();
        effects[at] = { deps, cleanup: effect() };
      }
    },
  };
  const { player, props } = await fixture("en", storage, hooks);
  const search = (node, type) => {
    if (node?.props?.className === type) return node;
    return React.Children.toArray(node?.props?.children).map(child => search(child, type)).find(Boolean);
  };
  const onAnalyzerDemandChange = value => demand.push(value);
  const control = view => {
    index = effectIndex = 0;
    return search(player({ ...props, immersiveView: view, onAnalyzerDemandChange }), "appliance-instrument-model");
  };
  const current = view => control(view).props.children[2].props["data-instrument-model"];
  const move = (view, direction) => control(view).props.children[direction === 0 ? 0 : 3].props.onClick();
  assert.equal(current("vu"), "vu-amber");
  move("vu", 2);
  assert.equal(current("vu"), "vu-blue");
  move("vu", 2);
  assert.equal(current("vu"), "vu-radial");
  move("vu", 2);
  assert.equal(current("vu"), "vu-studio-silver");
  move("vu", 2);
  assert.equal(current("vu"), "vu-broadcast-green");
  move("vu", 2);
  assert.equal(current("vu"), "vu-amber");
  move("vu", 0);
  assert.equal(current("vu"), "vu-broadcast-green");
  assert.equal(current("spectrum"), "spectrum-neon");
  move("spectrum", 2);
  assert.equal(current("spectrum"), "spectrum-segmented");
  move("spectrum", 2);
  assert.equal(current("spectrum"), "spectrum-contour");
  move("spectrum", 2);
  assert.equal(current("spectrum"), "spectrum-orbit");
  move("spectrum", 2);
  assert.equal(current("spectrum"), "spectrum-neon");
  move("spectrum", 0);
  assert.equal(current("spectrum"), "spectrum-orbit");
  assert.deepEqual(demand, [true]);
  assert.equal(data.get(desktopKey), "combo");
  const reloaded = await fixture("pt-BR", storage);
  const navigation = reloaded.renderWithView("vu", { status: { ...props.status, current_media: null } });
  assert.match(navigation, /appliance-instrument-model[\s\S]*?Visualização anterior[\s\S]*?<canvas[\s\S]*?class="sr-only"[\s\S]*?Próxima visualização/);
  assert.match(reloaded.renderWithView("vu"), /data-model="broadcast-green"/);
  assert.match(reloaded.renderWithView("spectrum"), /data-model="orbit"/);
  assert.match(reloaded.renderWithView("vu"), /aria-label="Visualização anterior"/);
  data.set(presentation.applianceInstrumentKey("vu"), "spectrum-neon");
  data.set(presentation.applianceInstrumentKey("spectrum"), "constructor");
  assert.match(reloaded.renderWithView("vu"), /data-model="amber"/);
  assert.match(reloaded.renderWithView("spectrum"), /data-model="neon"/);
  assert.equal(control("cover"), undefined);
  assert.deepEqual(demand, [true, false, false]);
});

test("Appliance mini-player shows real playback state, elapsed/total time, progress and transport actions", async () => {
  const { i18n, renderMini, props } = await fixture("pt-BR");
  const playing = renderMini();
  assert.ok(playing.includes(i18n.t("signalPath.playingCompact")));
  assert.ok(playing.includes("0:31"));
  assert.ok(playing.includes("3:30"));
  assert.ok(playing.includes('max="210"'));
  assert.ok(playing.includes('value="31"'));
  assert.ok(playing.includes(i18n.t("appliance.progress")));
  for (const label of [i18n.t("player.previous"), i18n.t("player.pause"), i18n.t("player.next"), i18n.t("appliance.queue")]) {
    assert.ok(playing.includes(`aria-label="${label}"`));
  }

  const paused = renderMini({ status: { ...props.status, state: "pause", elapsed: 94 } });
  assert.ok(paused.includes(i18n.t("signalPath.pausedCompact")));
  assert.ok(paused.includes("1:34"));
  assert.ok(paused.includes(i18n.t("player.play")));
  assert.ok(!paused.includes(i18n.t("signalPath.playingCompact")));
});

test("Appliance mini-player omits made-up duration/progress when duration is unknown", async () => {
  const { i18n, renderMini, props } = await fixture("en");
  const unknown = renderMini({ status: { ...props.status, duration: 0, elapsed: 18 } });
  assert.ok(unknown.includes("0:18"));
  assert.ok(!unknown.includes('type="range"'));
  assert.ok(!unknown.includes("3:30"));

  const radio = renderMini({ status: { ...props.status, current_media: { kind: "radio", uri: "station", queue_index: 0 } } });
  assert.ok(!radio.includes('type="range"'), "a radio has no position to drag");

  const unavailable = renderMini({ health: { state: "unavailable" } });
  assert.ok(unavailable.includes(i18n.t("signalPath.unavailableCompact")));
  assert.match(unavailable, /<input[^>]*type="range"[^>]*disabled=""/, "the same lock as the player screen");
});

test("the bottom bar and the player screen send one seek, on release or on a key", () => {
  const source = readFileSync(new URL("../components/appliance/AppliancePlayer.tsx", import.meta.url), "utf8");
  assert.equal((source.match(/useSeekBar\(status, available, hasTrack\)/g) ?? []).length, 2);
  assert.equal((source.match(/<input \{\.\.\.seek\.input\}/g) ?? []).length, 2);
  assert.equal((source.match(/audioService\.seek\(/g) ?? []).length, 1);
});

test("idle and paused playback are distinct, and an idle player offers the real collection action", async () => {
  const { i18n, render, props } = await fixture("pt-BR");
  const idle = render({ status: { ...props.status, state: "pause", current_media: null, title: "", artist: "", album: "", audio_format: "" }, sourceInfo: null });
  assert.ok(idle.includes(i18n.t("appliance.idleTitle")));
  assert.ok(idle.includes(i18n.t("appliance.openCollection")));
  assert.ok(!idle.includes(i18n.t("player.noTrack")));
  assert.ok(!idle.includes(i18n.t("appliance.artistUnavailable")));
  assert.ok(!idle.includes("data-audio-format"));
  assert.ok(idle.includes('data-appliance-view="cover"'));
  for (const view of ["cover", "vu", "spectrum", "technical", "lyrics"]) assert.ok(idle.includes(i18n.t(`appliance.views.${view}`)));

  const paused = render({ status: { ...props.status, state: "pause" } });
  assert.ok(paused.includes(i18n.t("player.play")));
  assert.ok(paused.includes("A quiet morning"));
  assert.ok(!paused.includes(i18n.t("player.pause")));
  assert.ok(paused.includes('data-appliance-immersive="true"'));
  assert.ok(!paused.includes(i18n.t("appliance.exitImmersive")));
});

test("the persisted Appliance view accepts only supported choices and analyzer demand follows playback", () => {
  const values = new Map();
  const storage = { getItem: key => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) };
  assert.equal(presentation.readAppliancePlayerView(storage), "cover");
  for (const view of ["cover", "vu", "spectrum", "technical", "lyrics"]) {
    presentation.saveAppliancePlayerView(view, storage);
    assert.equal(presentation.readAppliancePlayerView(storage), view);
  }
  values.set(presentation.APPLIANCE_PLAYER_VIEW_KEY, "immersive");
  assert.equal(presentation.readAppliancePlayerView(storage), "cover");
  for (const view of ["vu", "spectrum"]) {
    assert.equal(presentation.applianceAnalyzerDemand(view, true, "play"), true);
    assert.equal(presentation.applianceAnalyzerDemand(view, true, "pause"), false);
    assert.equal(presentation.applianceAnalyzerDemand(view, false, "play"), false);
  }
  assert.equal(presentation.applianceAnalyzerDemand("cover", true, "play"), false);
  assert.equal(presentation.applianceAnalyzerDemand("technical", true, "play"), false);
  assert.equal(presentation.applianceAnalyzerDemand("lyrics", true, "play"), false);
});

test("Appliance Lyrics reuses the current track identity and shows an empty state without stale lyrics", async () => {
  const { renderWithView, props } = await fixture();
  const playing = renderWithView("lyrics");
  assert.ok(playing.includes('data-track-lyrics="fixture.flac"'));
  assert.ok(playing.includes('data-presentation="appliance"'));
  const empty = renderWithView("lyrics", { status: { ...props.status, current_media: null, state: "stop" } });
  assert.ok(empty.includes('data-track-lyrics="none"'));
  assert.match(empty, /class="appliance-player-art" aria-label="[^"]+"><div class="appliance-lyrics-panel">/);
});

test("playing screen keeps all five main controls ordered, accessible, and reflects shuffle/repeat state", async () => {
  const { i18n, render, props } = await fixture();
  const status = { ...props.status, title: "An unusually long track title that remains fully present in the document and wraps to fit the player", options: { repeat: true, single: "on", random: true } };
  const html = render({ status });
  const expected = [i18n.t("player.random.on"), i18n.t("player.previous"), i18n.t("player.pause"), i18n.t("player.next"), i18n.t("player.repeat.one")];
  const positions = expected.map(label => html.indexOf(`aria-label="${label}"`));
  assert.ok(positions.every(position => position >= 0));
  assert.deepEqual([...positions].sort((a, b) => a - b), positions);
  assert.equal((html.match(/aria-pressed="true"/g) ?? []).length, 3);
  assert.ok(html.includes(status.title));
  assert.ok(html.includes("Topping E70 Velvet"));
  assert.ok(!html.includes("hw:CARD=Fixture"));
  assert.ok(html.includes("44.1 kHz / 16 bit"));
  assert.ok(html.includes("PCM · stereo"));
  assert.ok(!html.includes("bit-perfect"));
  assert.ok(!html.includes("<img"), "missing artwork uses the existing disc fallback");

  const unnamed = render({ selectedOutputName: null });
  assert.ok(unnamed.includes(i18n.t("appliance.outputUnavailable")));
  assert.ok(!unnamed.includes("hw:CARD=Fixture"), "internal ALSA identifiers never replace the friendly DAC name");

  const internalName = render({ selectedOutputName: "hw:CARD=Fixture,DEV=0" });
  assert.ok(internalName.includes(i18n.t("appliance.outputUnavailable")));
  assert.ok(!internalName.includes("hw:CARD=Fixture"), "an ALSA endpoint is not a user-facing DAC name");

  const enumeratedName = render({ selectedOutputName: "FIIO K17 — DAC USB (hw:CARD=K17,DEV=0)" });
  assert.ok(enumeratedName.includes("FIIO K17 — DAC USB"));
  assert.ok(!enumeratedName.includes("hw:CARD=K17"), "enumerator suffixes do not leak into the player summary or tooltip");
});

test("source facts and an observed ALSA output remain separate from MPD's decoded format", async () => {
  const { renderWithView, props } = await fixture();
  const sourceInfo = { media: props.status.current_media, info: { provenance: "local", codec: "FLAC", compression: "lossless", sample_type: "integer", sample_rate: 96000, bit_depth: 24, dsd_level: null, revision: "fixture" } };
  const observation = { state: "observed", configured_endpoint: "hw:CARD=Fixture,DEV=0", card: 1, device: 0, subdevice: 0, format: "S24_LE", rate: 192000, channels: 2 };
  const playing = renderWithView("technical", { status: { ...props.status, output_observation: observation }, sourceInfo });
  assert.ok(playing.includes("FLAC · 96 kHz / 24 bit"));
  assert.ok(playing.includes("S24_LE"));
  assert.ok(playing.includes("192 kHz · stereo"));
  assert.ok(playing.includes("data-audio-format=\"engine\""));
  assert.ok(playing.includes("data-audio-format=\"source\""));
  assert.ok(playing.includes("data-audio-format=\"observed\""));

  const paused = renderWithView("technical", { status: { ...props.status, state: "pause", output_observation: observation }, sourceInfo });
  assert.ok(!paused.includes("data-audio-format=\"observed\""), "an output observation is not presented as live while paused");
});

test("the bit-perfect badge appears in the Appliance only while its evidence matches the screen", async () => {
  const { renderWithView, props } = await fixture();
  const status = {
    ...props.status, snapshot_consistent: true,
    volume: { backend: "direct_equipment", available: true, muted: false, value: 100, direct_gain: "unity", writable: false },
    output_observation: { state: "observed", configured_endpoint: "hw:CARD=Fixture,DEV=0", card: 1, device: 0, subdevice: 0, format: "S32_LE", rate: 44100, channels: 2 },
    bit_perfect: { media: props.status.current_media, audio_format: "44100:16:2", bits: 16, rate: 44100, channels: 2, output_format: "S32_LE",
      device_model: "Fixture DAC", usb_controller: "xhci_hcd", engine_sha256: "63b9906909ee", capture: "x/16-44100", capture_with_analyzer: true },
  };
  for (const view of ["cover", "technical"]) {
    assert.match(renderWithView(view, { status }), /data-bitperfect/, view);
    assert.doesNotMatch(renderWithView(view, { status: { ...status, state: "pause" } }), /data-bitperfect/, view);
    assert.doesNotMatch(renderWithView(view, { status: { ...status, current_media: { kind: "local", uri: "next.flac", queue_index: 1 } } }), /data-bitperfect/, view);
  }
});

test("the Appliance suggests another USB port only in the technical view, when nothing else is missing", async () => {
  const { renderWithView, props } = await fixture();
  const port = { media: props.status.current_media, audio_format: "44100:16:2", rate: 44100, output_format: "S32_LE" };
  const status = {
    ...props.status, snapshot_consistent: true, bit_perfect: null, bit_perfect_port: port,
    volume: { backend: "direct_equipment", available: true, muted: false, value: 100, direct_gain: "unity", writable: false },
    output_observation: { state: "observed", configured_endpoint: "hw:CARD=Fixture,DEV=0", card: 1, device: 0, subdevice: 0, format: "S32_LE", rate: 44100, channels: 2 },
  };
  const html = renderWithView("technical", { status });
  assert.match(html, /data-bitperfect-port/);
  assert.match(html, /another USB port may enable it|outra porta USB pode habilitá-lo/);
  assert.doesNotMatch(renderWithView("cover", { status }), /data-bitperfect-port/);
  for (const change of [{ state: "pause" }, { bit_perfect_port: null }, { volume: { ...status.volume, value: 99 } }, { current_media: { kind: "local", uri: "next.flac", queue_index: 1 } }])
    assert.doesNotMatch(renderWithView("technical", { status: { ...status, ...change } }), /data-bitperfect-port/);
});

test("the player labels DSD source and observed DoP transport only with matching engine evidence", async () => {
  const { renderWithView, props } = await fixture();
  const output_observation = { state: "observed", configured_endpoint: "hw:CARD=Fixture,DEV=0", card: 1, device: 0, subdevice: 0, format: "S32_LE", rate: 176400, channels: 2 };
  const status = {
    ...props.status,
    audio_format: "352800:dsd:2",
    snapshot_consistent: true,
    output_observation,
    engine_evidence: { state: "identified", evidence_id: "mpd-route-20261017", scope: "pcm_dsd_route", pcm_eof_flush: true },
    processing: { transport: { kind: "dop", source_rate: 352800, output_rate: 176400, channels: 2, epoch: 4 }, mpd_volume: null },
  };
  const html = renderWithView("technical", { status });
  assert.ok(html.includes("DSD64 · 2.8224 MHz"));
  assert.ok(html.includes("DoP (DSD over PCM) · S32_LE"));
  assert.ok(!html.includes("PCM · stereo"), "DoP output is not described as ordinary PCM audio");
});

test("Appliance Technical keeps its format facts without a Subsonic provider badge", async () => {
  const { renderWithView, props } = await fixture();
  const html = renderWithView("technical", {
    status: {
      ...props.status,
      audio_format: "96000:24:2",
      current_media: { kind: "navidrome", connection_id: "fixture", song_id: "track", queue_index: 0 },
    },
  });
  assert.match(html, /data-audio-format="engine"/);
  assert.doesNotMatch(html, /Subsonic|Navidrome/);
});

test("Appliance Technical consumes serialized Rust evidence for both installed runtimes", async () => {
  const evidence = JSON.parse(readFileSync(new URL("../../tests/fixtures/dsd-engine-evidence.json", import.meta.url)));
  const { renderWithView, props } = await fixture();
  for (const engine_evidence of [evidence.x86_64, evidence.arm64]) {
    for (const [kind, format, rate] of [["native_dsd", "DSD_U32_LE", 88200], ["dop", "S32_LE", 176400]]) {
      const output_observation = { state: "observed", configured_endpoint: "hw:CARD=Fixture,DEV=0", card: 1, device: 0, subdevice: 0, format, rate, channels: 2 };
      const status = {
        ...props.status, snapshot_consistent: true, audio_format: "352800:dsd:2",
        output_observation, engine_evidence,
        processing: { transport: { kind, source_rate: 352800, output_rate: rate, channels: 2, epoch: 1 }, mpd_volume: null },
      };
      const label = resource("en").signalPath.transport[kind] + " · " + format;
      const html = renderWithView("technical", { status });
      assert.ok(html.includes(label), label);
      assert.ok(!renderWithView("technical", { status: { ...status, engine_evidence: evidence.shared } }).includes(label));
      assert.ok(!renderWithView("technical", { status: { ...status, output_observation: undefined } }).includes(label));
    }
  }
});

test("Appliance player CSS keeps the wide composition responsive and the controls touch sized", () => {
  const css = readFileSync(new URL("../components/appliance/appliance.css", import.meta.url), "utf8");
  assert.match(css, /grid-template-columns:\s*minmax\(0,\s*44fr\)\s+minmax\(0,\s*56fr\)/);
  assert.match(css, /\.appliance-player-art\s*\{[^}]*aspect-ratio:\s*1/);
  assert.match(css, /\.appliance-control-button,[\s\S]*?width:\s*56px;[\s\S]*?height:\s*56px;/);
  assert.match(css, /\.appliance-play-button\s*\{[^}]*width:\s*76px;[^}]*height:\s*76px;/);
  assert.match(css, /\.appliance-progress\s*\{[^}]*height:\s*36px;/);
  assert.match(css, /\.appliance-track-title-long/);
  assert.doesNotMatch(css, /\.appliance-track-title\s*\{[^}]*-webkit-line-clamp/);
  for (const [width, height, outer, padding, gap] of [[1280, 720, 1280, 64, 46.08], [1920, 1080, 1680, 88, 64]]) {
    const inside = outer - padding * 2 - gap;
    const info = inside * .56;
    const controls = 4 * 56 + 76 + 4 * Math.max(8, Math.min(width * .012, 22));
    assert.ok(info > controls, `${width}px has room for the five transport controls`);
    const cover = Math.min(inside * .44, 68 * height / 100, 640);
    assert.ok(cover > (width === 1280 ? 450 : 600), `${width}px keeps the cover prominent without a fixed resolution`);
  }
});

test("immersive VU and spectrum use a wide stage with proportionate stereo meters at 1280x720 and 1920x1080", () => {
  const css = readFileSync(new URL("../components/appliance/appliance.css", import.meta.url), "utf8");
  assert.match(css, /\.appliance-player-immersive\[data-appliance-view="vu"\],[\s\S]*?grid-template-columns:\s*minmax\(0,\s*1fr\)/);
  assert.match(css, /\.appliance-player-immersive\[data-appliance-view="vu"\] \.appliance-player-art,[\s\S]*?aspect-ratio:\s*4\s*\/\s*1/);
  assert.match(css, /\.appliance-analyzer-stage > \.np-instrument-canvas[^{]*\{[^}]*width:\s*100%;[^}]*height:\s*100%/);

  for (const [viewportWidth, viewportHeight, playerContentWidth] of [[1280, 720, 1152], [1920, 1080, 1504]]) {
    const canvasWidth = Math.min(playerContentWidth * .9, 1600, viewportHeight * (viewportHeight <= 760 ? 1.3 : 1.36));
    const canvasHeight = canvasWidth / 4;
    const faceGap = Math.max(8, canvasWidth * .025);
    const faceRatio = ((canvasWidth - faceGap) / 2) / canvasHeight;
    assert.ok(faceRatio >= 1.8 && faceRatio <= 2, `${viewportWidth}x${viewportHeight} meter faces are near 2:1`);
    assert.ok(canvasHeight <= viewportHeight * .35, `${viewportWidth}x${viewportHeight} analyzer stage leaves vertical space below`);
  }
});

test("the internal ALSA endpoint is retained in technical details only", () => {
  const source = readFileSync(new URL("../components/appliance/AppliancePlayer.tsx", import.meta.url), "utf8");
  assert.match(source, /data-audio-format="endpoint"[\s\S]*?route\.endpoint/);
  const technicalDetails = source.indexOf('immersiveView === "technical" ? <div className="appliance-technical-facts"');
  const endpointDetails = source.indexOf('data-audio-format="endpoint"');
  const summaryDetails = source.indexOf('className={`appliance-immersive-facts${analyzerView');
  assert.ok(technicalDetails >= 0 && endpointDetails > technicalDetails && endpointDetails < summaryDetails);
});

test("source facts are labelled by provenance and never called the original file", async () => {
  const expected = { en: { plex: "Declared by Plex", local: "Local file header" }, "pt-BR": { plex: "Declarado pelo Plex", local: "Cabeçalho do arquivo local" } };
  for (const language of ["en", "pt-BR"]) {
    const { renderWithView, props } = await fixture(language);
    const facts = provenance => ({ media: props.status.current_media, info: { provenance, codec: "FLAC", compression: "lossless", sample_type: "integer", sample_rate: 96000, bit_depth: 24, dsd_level: null, revision: "fixture" } });
    const section = html => /data-audio-format="source"[^>]*>(.*?)<\/div>/su.exec(html)?.[1] ?? "";
    const plex = section(renderWithView("technical", { sourceInfo: facts("plex") }));
    const local = section(renderWithView("technical", { sourceInfo: facts("local") }));
    assert.ok(plex.includes(expected[language].plex) && plex.includes("FLAC · 96 kHz / 24 bit"), `${language} plex: ${plex}`);
    assert.ok(local.includes(expected[language].local) && local.includes("FLAC · 96 kHz / 24 bit"), `${language} local: ${local}`);
    assert.ok(!local.includes(expected[language].plex), "a local file is never declared by Plex");
    assert.ok(!plex.includes(expected[language].local), "a Plex fact is never a local file header");
    for (const text of [plex, local]) assert.doesNotMatch(text, /Original file|Arquivo original/u);
  }
});

test("the Appliance player follows the volume rules of the Desktop player and offers the sleep timer", async () => {
  const { render, props } = await fixture();
  const shared = render({ route: { mode: "shared" }, status: { ...props.status, volume: { ...props.status.volume, value: 40, shared_token: "a" } } });
  assert.match(shared, /data-appliance-volume-slider="true"[^>]*value="40"/);
  assert.match(shared, /data-sleep-timer="true"/);
  const direct = render({ status: { ...props.status, volume: { available: true, writable: false, value: 30, muted: false, backend: "direct_equipment", direct_token: "d" } } });
  assert.doesNotMatch(direct, /data-appliance-volume-slider/);
  assert.match(direct, /Volume on DAC|data-appliance-volume-status="true">[^<]*DAC/);
  assert.match(direct, /class="appliance-volume"[^>]*>(?:(?!<\/div>).)*<button type="button" aria-label=/);
  const locked = render({ interactionDisabled: true, route: { mode: "shared" } });
  assert.match(locked, /data-appliance-volume-slider="true"[^>]*disabled=""/);
});

test("the Appliance player offers the sleep timer of the Desktop player, with or without a track", async () => {
  const { render, props } = await fixture();
  assert.match(render(), /data-sleep-timer="true"/);
  assert.match(render({ status: { ...props.status, state: "stop", current_media: null } }), /data-sleep-timer="true"/);
});

test("a two-row Appliance header is never squeezed by a tall page", () => {
  const css = readFileSync(new URL("../components/appliance/appliance.css", import.meta.url), "utf8");
  assert.match(css, /@media \(max-width: 1150px\) \{[\s\S]*?\.appliance-header \{ grid-template-columns: 1fr auto; flex-shrink: 0; \}/);
});
