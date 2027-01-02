import * as layoutHelpers from "./nowPlayingLayout.ts";
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import i18next from "i18next";
import { configuredSignalRoute, parseReportedMpdFormat, signalPathInformation, observedAlsaOutput, observedDsdTransport, requiresDeviceVolumeControl, bitPerfectEvidence, suggestsOtherUsbPort } from "./signalPath.ts";
import { currentMediaKey } from "./playerNavigation.ts";
import * as playbackNoticeHelpers from "./playbackNoticePresentation.ts";

const config = { first_run: false, audio_output_type: "alsa", alsa_device: "hw:CARD=Fixture,DEV=0", plex_token: "secret-token", local_folders: ["/home/private/music"] };
const status = { state: "play", audio_format: "96000:24:2", current_media: { kind: "local", uri: "private.cue/track0001" }, volume: { backend: "mpd_software" } };
const health = { state: "available" };
const resource = language => JSON.parse(readFileSync(new URL(`../locales/${language}.json`, import.meta.url)));
function signalComponent(t, view="SignalPath") {
  const source = readFileSync(new URL("../components/SignalPath.tsx", import.meta.url), "utf8");
  const js = ts.transpileModule(source, { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS } }).outputText;
  const exports = {};
  const dependencies = {
    react: { ...React, default: React }, "react/jsx-runtime": jsx, "lucide-react": icons,
    "react-i18next": { useTranslation: () => ({ t }) }, "../utils/signalPath": { signalPathInformation, observedAlsaOutput, observedDsdTransport, requiresDeviceVolumeControl, bitPerfectEvidence, suggestsOtherUsbPort },
  };
  if (view === "BitPerfectDetails") {
    // The details of the badge live in a dialog that renders only when open: render its content.
    dependencies["react/jsx-runtime"] = { ...jsx, jsx: (type, props, key) => jsx.jsx(type?.name === "SignalPathInfo" ? "div" : type, type?.name === "SignalPathInfo" ? { children: props.children } : props, key),
      jsxs: (type, props, key) => jsx.jsxs(type?.name === "SignalPathInfo" ? "div" : type, type?.name === "SignalPathInfo" ? { children: props.children } : props, key) };
  }
  new Function("require", "exports", js)(id => { assert.ok(id in dependencies, id); return dependencies[id]; }, exports);
  return exports[view === "BitPerfectDetails" ? "BitPerfectBadge" : view];
}

test("configured route projection is minimal and never publishes arbitrary PCM names or configuration secrets", () => {
  assert.deepEqual(configuredSignalRoute(config), { mode: "direct", endpoint: config.alsa_device });
  for (const choice of [{ audio_output_type: "pipewire" }, { alsa_device: "default" }]) {
    assert.deepEqual(configuredSignalRoute({ ...config, ...choice }), { mode: "shared", endpoint: "default" });
  }
  for (const endpoint of ["/home/private/pcm", "https://user:secret@server", "hw:Fixture,0?token=secret", "custom", "hw:../../private,0"]) {
    const route = configuredSignalRoute({ ...config, alsa_device: endpoint });
    assert.equal(route.endpoint, null);
    assert.doesNotMatch(JSON.stringify(route), /private|secret|https/);
  }
  assert.equal(configuredSignalRoute(null), null);
  assert.equal(configuredSignalRoute({ ...config, first_run: true }), null);
  assert.deepEqual(Object.keys(configuredSignalRoute(config)), ["mode", "endpoint"]);
});
test("configured Signal Path accepts bounded physical ALSA IDs with hyphens", () => {
  for (const endpoint of ["hw:CARD=USB-DAC,DEV=0", "hw:Audio-USB,255", "hw:0,255", "hw:CARD=A_B-C,DEV=001"]) {
    assert.equal(configuredSignalRoute({ ...config, alsa_device: endpoint }).endpoint, endpoint);
  }
  for (const endpoint of [
    `hw:CARD=${"A".repeat(33)},DEV=0`, "hw:1024,0", "hw:Card,256", "hw:Card,0000",
    "hw:../Card,0", "hw:CARD=USB/DAC,DEV=0", "plughw:USB-DAC,0", "/dev/snd/pcmC0D0p",
  ]) {
    assert.equal(configuredSignalRoute({ ...config, alsa_device: endpoint }).endpoint, null, endpoint);
  }
});
test("known decoded PCM structures are parsed, without codec or source quality inference", () => {
  for (const [value, rate, bits] of [["44100:16:2", 44.1,16], ["96000:24:2",96,24], ["192000:24:2",192,24]]) {
    assert.deepEqual(parseReportedMpdFormat(value), { kind: "pcm", rateKhz: rate, bits, channels: 2 });
  }
  assert.deepEqual(parseReportedMpdFormat(""), { kind: "absent" });
  assert.deepEqual(parseReportedMpdFormat("352800:f:2"), { kind: "pcm_float", rateKhz: 352.8, channels: 2 });
  for (const value of ["48000:dop:2", "0:f:2", "48000:f:0", "FLAC", "0:24:2", "96000:24:0", "96000:24:999", "secret /private"]) {
    assert.deepEqual(parseReportedMpdFormat(value), { kind: "unknown" });
  }
});

test("float32 MPD format is shown as decoded PCM, never as the source file codec", async () => {
  for (const language of ["en", "pt-BR"]) {
    const i18n = i18next.createInstance();
    await i18n.init({ lng: language, resources: { [language]: { translation: resource(language) } }, interpolation: { escapeValue: false } });
    const t = i18n.t.bind(i18n), SignalPath = signalComponent(t);
    const playback = { ...status, audio_format: "352800:f:2", current_media: { kind: "plex" } };
    const html = renderToStaticMarkup(React.createElement(SignalPath, { route: configuredSignalRoute(config), status: playback, health }));
    assert.ok(html.includes(t("signalPath.reported")));
    assert.ok(html.includes(t("signalPath.pcmFloat", { rate: 352.8, channels: 2 })));
    assert.doesNotMatch(html, /DSD64|DoP|Formato não reconhecido|Unrecognized format/);
  }
});

test("source comes from current_media, while paused, stopped and unavailable states are explicit", () => {
  for (const kind of ["local", "plex", "navidrome", "upnp", "radio"]) {
    const playback = { ...status, current_media: { kind } };
    assert.equal(signalPathInformation(playback, health).source, kind);
    assert.equal(signalPathInformation(playback, { state: "unavailable" }).source, null);
  }
  for (const current_media of [null, undefined, {}, { kind: "unknown" }]) {
    assert.equal(signalPathInformation({ ...status, current_media }, health).source, null);
  }
  const paused = signalPathInformation({ ...status, state: "pause" }, health);
  assert.equal(paused.state, "paused"); assert.equal(paused.format.kind, "pcm");
  const stopped = signalPathInformation({ ...status, state: "stop" }, health);
  assert.equal(stopped.state, "stopped"); assert.equal(stopped.format.kind, "absent");
  for (const state of ["starting", "unavailable", "stopping"]) {
    const unavailable = signalPathInformation(status, { state });
    assert.deepEqual(unavailable, { state: "unavailable", source: null, format: { kind: "absent" }, volumeBackend: "unavailable" });
  }
});

test("detailed Desktop Signal Path shows Subsonic in English and Portuguese", async () => {
  const playback = { ...status, current_media: { kind: "navidrome", connection_id: "fixture", song_id: "track", queue_index: 0 } };
  for (const language of ["en", "pt-BR"]) {
    const i18n = i18next.createInstance();
    await i18n.init({ lng: language, resources: { [language]: { translation: resource(language) } } });
    const component = signalComponent(i18n.t.bind(i18n));
    const render = (options = {}) => renderToStaticMarkup(React.createElement(component, {
      route: configuredSignalRoute(config), status: playback, health, horizontal: true, ...options,
    }));
    assert.match(render(), /<span>Subsonic<\/span>/);
    assert.doesNotMatch(render({ compact: true }), /Subsonic/);
    assert.doesNotMatch(render({ health: { state: "unavailable" } }), /Subsonic/);
  }
});

test("both variants show reported metadata without certification badges or Signal Path help", async () => {
  for (const language of ["en", "pt-BR"]) {
    const i18n = i18next.createInstance();
    await i18n.init({ lng: language, resources: { [language]: { translation: resource(language) } }, interpolation: { escapeValue: false } });
    const t = i18n.t.bind(i18n), SignalPath = signalComponent(t);
    for (const mode of ["shared", "direct"]) {
      const route = configuredSignalRoute({ ...config, audio_output_type: mode === "shared" ? "pipewire" : "alsa" });
      const html = renderToStaticMarkup(React.createElement(SignalPath, { route, status, health }));
      assert.ok(html.includes(t(`signalPath.${mode}`)));
      assert.match(html, /96 kHz/); assert.match(html, /24-bit/);
      assert.doesNotMatch(html, /data-route-conditions|data-route-assessment|data-bitperfect|data-signal-info/);
      assert.match(html, /<ol/);
      assert.match(html, /np-signal-format/); assert.match(html, /width="24"/);
      for (const key of ["rate", "depth", "channels"]) assert.ok(html.includes(t(`signalPath.${key}`)));
      assert.match(html, /<dd[^>]*>2<\/dd>/);
      assert.ok(html.includes(`grid-template-columns:repeat(${mode === "shared" ? 5 : 4}, minmax(0, 1fr))`));
      assert.doesNotMatch(html, /flex-col items-center gap-1 rounded-lg/);
      assert.equal(html.includes(`${t("signalPath.endpointShort")}:`), mode === "direct");
      assert.ok(html.includes(mode === "shared" ? "ALSA default" : "ALSA hw"));
      assert.ok(html.includes(t("signalPath.reported")));
      assert.doesNotMatch(html, /<p[^>]*>Configured route|<p[^>]*>Rota configurada/);
      const noEndpoint = renderToStaticMarkup(React.createElement(SignalPath, { route: { mode: "direct", endpoint: null }, status, health }));
      assert.ok(!noEndpoint.includes(`${t("signalPath.endpointShort")}:`));
      const stopped = renderToStaticMarkup(React.createElement(SignalPath, { route, status: { ...status, state: "stop" }, health }));
      assert.ok(stopped.includes(t("signalPath.stopped"))); assert.doesNotMatch(stopped, /96 kHz|24-bit/);
      assert.doesNotMatch(html, /secret-token|private\.cue|\/home\/private/);
      const compact = renderToStaticMarkup(React.createElement(signalComponent(t,"SignalPath"), { route, status, health, compact: true }));
      assert.doesNotMatch(compact, /data-signal-info|data-bitperfect|<button/);
      assert.match(compact, /aria-label=/); assert.match(compact, /96 kHz/); assert.match(compact, /24-bit/); assert.doesNotMatch(compact, /<input|<details/);
      const unavailable = renderToStaticMarkup(React.createElement(SignalPath, { route, status, health: { state: "unavailable" } }));
      assert.ok(unavailable.includes(t("signalPath.unavailable"))); assert.doesNotMatch(unavailable, /96 kHz|24-bit/);
      assert.deepEqual(Object.keys(resource("en").signalPath).sort(), Object.keys(resource("pt-BR").signalPath).sort());
      for (const key of ["conditions", "assessment", "evidence", "seal", "modal"]) assert.equal(resource(language).signalPath[key], undefined, `${language}.${key}`);
    }
  }
});

test("snapshot route follows confirmed config and shared presentation leaves playback controls intact", () => {
  const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const snapshotEffect = app.slice(app.indexOf("nowPlayingSnapshotRef.current = {"), app.indexOf("// Atualiza favoritos Plex"));
  assert.match(snapshotEffect, /route: configuredSignalRoute\(config\)/);
  assert.match(snapshotEffect, /playback: presentationPlayback,/);
  assert.match(snapshotEffect, /queueArtwork,/);
  assert.match(snapshotEffect, /\[config, mpdHealth, presentationPlayback, sourceInfo, queueArtwork, publishCurrentNowPlayingSnapshot\]/);
  assert.doesNotMatch(snapshotEffect, /settingsDraft|setInterval|setTimeout|invoke/);
  const before = { route: configuredSignalRoute(config), playback: status, health };
  const draft = { ...config, audio_output_type: "pipewire" };
  assert.equal(before.route.mode, "direct");
  const after = { ...before, route: configuredSignalRoute(draft) };
  assert.equal(JSON.parse(JSON.stringify(after)).route.mode, "shared");
  const window = readFileSync(new URL("../components/NowPlayingWindow.tsx", import.meta.url), "utf8");
  assert.match(window, /register<NowPlayingSnapshot>\(NOW_PLAYING_SNAPSHOT_EVENT/);
  const presentation = readFileSync(new URL("../components/NowPlayingPresentation.tsx", import.meta.url), "utf8");
  assert.match(presentation, /<SignalPath route=\{props.snapshot\?\.route \?\? null\}/);
  const player = readFileSync(new URL("../components/PlayerBar.tsx", import.meta.url), "utf8");
  assert.match(player, /<footer className="player-compact-grid /);
  for (const callback of ["handlePlayToggle", "handleSeekCommit", "handleNext", "handlePrevious", "setVolume", "toggleMute", "onToggleQueue", "onNavigateToAlbum", "onNavigateToArtist"]) assert.ok(player.includes(callback));
  const component = readFileSync(new URL("../components/SignalPath.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(component, /audioService|invoke\(|setInterval|setTimeout/);
});

test("Now Playing receives route changes through the existing snapshot event and never commands playback", async () => {
  const i18n = i18next.createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: resource("en") } }, interpolation: { escapeValue: false } });
  const t = i18n.t.bind(i18n), SignalPath = signalComponent(t);
  let index = 0;
  const slots = [], effects = [], listeners = {}, playbackCalls = [];
  const hooks = {
    ...React,
    useState(initial) { const key = index++; if (!(key in slots)) slots[key] = initial; return [slots[key], value => { slots[key] = value; }]; },
    useRef(initial) { const key = index++; return slots[key] ??= { current: initial }; },
    useEffect(effect) { effects.push(effect); },
  };
  const source = readFileSync(new URL("../components/NowPlayingWindow.tsx", import.meta.url), "utf8");
  const js = ts.transpileModule(source, { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS } }).outputText;
  let fullscreen = false;
  const dependencies = {
    "../utils/playbackNoticePresentation": playbackNoticeHelpers,
    "./TrackLyrics": { TrackLyrics: () => null },
    "./DirectVolumeChoiceDialog": { DirectVolumeChoiceDialog: () => null },
    "./SleepTimerControl": { SleepTimerControl: () => null },
    "./NowPlayingImmersive": { NowPlayingImmersive: ({children}) => React.createElement("main",null,children) },
    "../utils/nowPlayingLayout": layoutHelpers, "./NowPlayingLayoutPicker": { NowPlayingLayoutPicker: () => null }, "./visualizer/PsychoVisualizer": { PsychoVisualizer: () => null },
    react: { ...hooks, default: hooks, __esModule: true }, "react/jsx-runtime": jsx, "lucide-react": icons,
    "react-i18next": { useTranslation: () => ({ t }) },
    "../utils/signalPath": { requiresDeviceVolumeControl },
    "./SignalPath": { SignalPath }, "./TrackArtwork": { TrackArtwork: () => null },
    "./SourceAudioBadges": { SourceAudioBadges: () => null }, "../utils/playerNavigation": { currentMediaKey },
    "./NowPlayingQueue": { NowPlayingQueue: () => null }, "./nowPlaying.css": {},
    "../utils/nowPlayingHosting": { analyzerOwnerMatches: () => true },
    "./NowPlayingHost": { NowPlayingHost: ({ snapshot }) => snapshot ? React.createElement(SignalPath, { route: snapshot.route, status: snapshot.playback, health: snapshot.health, horizontal: true }) : null },
    "./visualizer/VisualizerPanel": { VisualizerPanel: () => null },
    "../utils/frontendDiagnostics": { logError() { assert.fail("Unexpected diagnostic"); } },
    "../services/audio": { audioService: Object.fromEntries(["togglePlay", "next", "previous", "seek", "setVolume"].map(key => [key, () => { playbackCalls.push(key); }])) },
    "@tauri-apps/api/event": {
      listen: async (name, callback) => { listeners[name] = callback; return () => { delete listeners[name]; }; },
      emitTo: async () => {},
    },
    "@tauri-apps/api/window": { getCurrentWindow: () => ({ isFullscreen: async () => fullscreen, setFullscreen: async value => { fullscreen = value; } }) },
    "../services/nowPlayingWindow": {
      NOW_PLAYING_SNAPSHOT_EVENT: "snapshot", NOW_PLAYING_READY_EVENT: "ready", AUDIO_LEVEL_EVENT: "levels", ANALYZER_STATUS_EVENT: "analyzer",
      startAudioAnalyzer: async () => {}, stopAudioAnalyzer: async () => {},
    },
  };
  const presentationSource = readFileSync(new URL("../components/NowPlayingPresentation.tsx", import.meta.url), "utf8");
  const presentationJs = ts.transpileModule(presentationSource, { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS } }).outputText;
  const presentationExports = {};
  new Function("require", "exports", presentationJs)(id => { assert.ok(id in dependencies, id); return dependencies[id]; }, presentationExports);
  dependencies["./NowPlayingPresentation"] = presentationExports;
  const exports = {};
  new Function("require", "exports", js)(id => { assert.ok(id in dependencies, id); return dependencies[id]; }, exports);
  const originalWindow = globalThis.window;
  globalThis.window = { crypto: { randomUUID: () => "isolated-test" }, clearTimeout() {} };
  let cleanups = [];
  try {
    let tree;
    const render = () => { index = 0; tree = exports.NowPlayingWindow(); return renderToStaticMarkup(tree); };
    const nodes = element => React.isValidElement(element) ? [element, ...nodes(element.props.children)] : Array.isArray(element) ? element.flatMap(nodes) : [];
    render();
    cleanups = effects.splice(0).map(effect => effect());
    for (let i = 0; i < 10; i++) await Promise.resolve();
    const playback = { ...status, title: "Track", artist: "Artist", album: "Album", elapsed: 0, duration: 60, volume: { ...status.volume, available: true, writable: true, value: 50, muted: false } };
    listeners.snapshot({ payload: { health, playback, route: configuredSignalRoute(config) } });
    const direct = render();
    assert.match(direct, /ALSA hw/);
    listeners.snapshot({ payload: { health, playback: { ...playback, state: "pause", current_media: { kind: "plex" } }, route: configuredSignalRoute({ ...config, audio_output_type: "pipewire" }) } });
    const paused = render();
    assert.match(paused, /ALSA default/); assert.match(paused, /Paused/); assert.ok(paused.includes(t("player.source.plex")));
    listeners.snapshot({ payload: { health: { state: "unavailable", reason: "socket_unavailable" }, playback, route: configuredSignalRoute(config) } });
    const unavailable = render();
    assert.match(unavailable, /MPD unavailable/); assert.doesNotMatch(unavailable, /96 kHz|24-bit/);
    assert.deepEqual(playbackCalls, []);
  } finally {
    cleanups.forEach(cleanup => cleanup?.());
    if (originalWindow === undefined) delete globalThis.window;
    else globalThis.window = originalWindow;
  }
});

test("compact route shows route and MPD format without a fidelity explanation dialog",async()=>{
 for(const language of ["en","pt-BR"]){
  const i18n=i18next.createInstance();await i18n.init({lng:language,resources:{[language]:{translation:resource(language)}}});
  const t=i18n.t.bind(i18n),Main=signalComponent(t,"SignalPath");
  for(const state of ["play","pause","stop"]){
   const html=renderToStaticMarkup(React.createElement(Main,{route:{mode:'direct',endpoint:'hw:Fixture,0'},status:{...status,state},health,compact:true}));
   assert.match(html,/data-signal-summary/);assert.doesNotMatch(html,/data-signal-info|aria-haspopup="dialog"|<dialog/);
   assert.match(html,/data-signal-route/);assert.match(html,/data-signal-state/);
   assert.doesNotMatch(html,/hw:Fixture|<dialog|data-route-conditions/);
   if(state==="play") { assert.match(html,/96 kHz/); assert.match(html,/24-bit/); }
   if(state==="stop") assert.doesNotMatch(html,/kHz|24-bit/);
   if(state!=="play")assert.ok(html.includes(t(`signalPath.${state==='pause'?'paused':'stopped'}`)));
  }
 }
});

test("reported DSD short and byte-rate forms are normalized independently of routes or source codec", () => {
 for (const level of [32,64,128,256,512,1024]) {
  const expected={kind:"dsd",rateMhz:44100*level/1e6,level,channels:2};
  assert.deepEqual(parseReportedMpdFormat(`dsd${level}:2`),expected);
  assert.deepEqual(parseReportedMpdFormat(`${44100*level/8}:dsd:2`),expected);
 }
 assert.deepEqual(parseReportedMpdFormat("384000:dsd:6"),{kind:"dsd",rateMhz:3.072,level:null,channels:6});
 for(const value of ["dsd:2","dsd63:2","dsd64:0","dsd64:65","dsd64:2:1","DSD64:2","0:dsd:2","352800:dsd:0","352800:dsd:999","99999999999999999:dsd:2","352800.5:dsd:2"," ds d64:2","352800:DoP:2"])
  assert.deepEqual(parseReportedMpdFormat(value),{kind:"unknown"},value);
});

test("DSD report appears in compact and detailed SignalPath without PCM depth, Hi-Res or DAC assertions",async()=>{
 for(const language of ["en","pt-BR"]){
  const i18n=i18next.createInstance();await i18n.init({lng:language,resources:{[language]:{translation:resource(language)}},interpolation:{escapeValue:false}});
  const t=i18n.t.bind(i18n),SignalPath=signalComponent(t);
  for(const mode of ["shared","direct"])for(const kind of ["local","plex"])for(const level of [64,128,256]) {
   const route={mode,endpoint:mode==="shared"?"default":"hw:Fixture,0"};
   const playback={...status,audio_format:`dsd${level}:2`,current_media:{kind}};
   for(const props of [{},{horizontal:true},{compact:true}]){
    const html=renderToStaticMarkup(React.createElement(SignalPath,{route,status:playback,health,...props}));
    assert.ok(html.includes(`DSD${level}`));assert.ok(html.includes(`${44100*level/1e6} MHz`));

    assert.ok(!html.includes(t("signalPath.unknownFormat")));assert.doesNotMatch(html,/Hi-Res|1-bit|16-bit|24-bit|48 kHz|data-source-audio/);
    if(!props.compact){assert.ok(html.includes(t("signalPath.reported")));assert.ok(html.includes(t("signalPath.format")));assert.ok(!html.includes(t("signalPath.depth")));assert.match(html,/<dd[^>]*>2<\/dd>/);}
   }
   for(const change of [{status:{...playback,state:"stop"}},{health:{state:"unavailable"}},{status:{...playback,audio_format:""}}]){
    const html=renderToStaticMarkup(React.createElement(SignalPath,{route,status:playback,health,...change}));assert.doesNotMatch(html,/DSD64|DSD128|DSD256|MHz/);
   }
  }
 }
});

test("observed ALSA output is shown separately from MPD format and only for the current configured Direct route", async () => {
  const observation = { state: "observed", configured_endpoint: config.alsa_device, card: 2, device: 0, subdevice: 0, format: "S32_LE", rate: 192000, channels: 2 };
  for (const language of ["en", "pt-BR"]) {
    const instance = i18next.createInstance();
    await instance.init({ lng: language, resources: { [language]: { translation: resource(language) } }, fallbackLng: false });
    const t = instance.t.bind(instance), SignalPath = signalComponent(t);
    for (const kind of ["local", "plex"]) for (const horizontal of [false, true]) {
      const playback = { ...status, current_media: { kind }, output_observation: observation };
      const html = renderToStaticMarkup(React.createElement(SignalPath, { route: configuredSignalRoute(config), status: playback, health, horizontal }));
      assert.match(html, /data-alsa-observation="observed"/);
      assert.ok(html.includes(t("signalPath.observation.observedTitle")));
      assert.match(html, /hw:2,0 · S32_LE/); assert.match(html, /192 kHz · 2 (?:channels|canais)/);
      assert.match(html, /np-signal-format/); assert.match(html, /np-signal-stages/);
      if (horizontal) {
        const signalStart = html.indexOf('data-signal-summary');
        const signalEnd = html.indexOf('</section>', signalStart);
        const observationStart = html.indexOf('data-alsa-observation="observed"');
        assert.ok(signalEnd >= 0 && observationStart < signalEnd, 'Audiophile observation stays inside the main signal card');
        assert.match(html, /<p[^>]*data-alsa-observation="observed"[^>]*class="[^"]*np-signal-observation[^"]*break-words/);
        assert.doesNotMatch(html, /<div[^>]*data-alsa-observation="observed"/);
      } else {
        assert.match(html, /<div[^>]*data-alsa-observation="observed"/);
      }
      assert.doesNotMatch(html, /bit-perfect|data-bitperfect|data-route-assessment|data-signal-info|owner_pid|verified-badge/);
      const compact = renderToStaticMarkup(React.createElement(signalComponent(t,"SignalPath"),{route:configuredSignalRoute(config),status:playback,health,compact:true}));
      assert.doesNotMatch(compact,/S32_LE|192 kHz|hw:2,0/);assert.doesNotMatch(compact,/data-signal-info|data-bitperfect/);
      for (const change of [{ status: { ...playback, state: "pause" } }, { status: { ...playback, state: "stop" } }, { status: { ...playback, snapshot_consistent: false } }, { status: { ...playback, output_observation: { ...observation, state: "unverified" } } }, { health: { state: "unavailable" } }, { route: { mode: "shared", endpoint: "default" } }, { route: { mode: "direct", endpoint: "hw:Other,0" } }]) {
        const stale = renderToStaticMarkup(React.createElement(SignalPath, { route: configuredSignalRoute(config), status: playback, health, ...change }));
        assert.doesNotMatch(stale, /data-alsa-observation="observed"|S32_LE|192 kHz|hw:2,0/);
      }
      const missingReportedFormat = renderToStaticMarkup(React.createElement(SignalPath, {
        route: configuredSignalRoute(config), status: { ...playback, audio_format: "" }, health, horizontal: true,
      }));
      assert.match(missingReportedFormat, /data-alsa-observation="observed"/);
      assert.ok(missingReportedFormat.includes(t("signalPath.noSignal")));
    }
  }
});

test("effective ALSA observation rejects stale, inconsistent, shared and malformed snapshots", () => {
  const route = configuredSignalRoute(config);
  const output = { state: "observed", configured_endpoint: route.endpoint, card: 2, device: 0, subdevice: 0, format: "S16_LE", rate: 48000, channels: 2 };
  const playback = { ...status, output_observation: output };
  assert.deepEqual(observedAlsaOutput(route, playback, health), output);
  for (const [selected, current, liveHealth] of [
    [{ mode: "shared", endpoint: "default" }, playback, health],
    [{ mode: "direct", endpoint: "hw:Other,0" }, playback, health],
    [route, { ...playback, state: "pause" }, health],
    [route, { ...playback, snapshot_consistent: false }, health],
    [route, { ...playback, output_observation: { ...output, configured_endpoint: "hw:Other,0" } }, health],
    [route, { ...playback, output_observation: { ...output, card: -1 } }, health],
    [route, playback, { state: "unavailable" }],
  ]) assert.equal(observedAlsaOutput(selected, current, liveHealth), null);
});

test("hyphenated ALSA card identity still requires an exact bounded live observation", () => {
  const endpoint = "hw:CARD=USB-DAC,DEV=1";
  const route = configuredSignalRoute({ ...config, alsa_device: endpoint });
  const output = { state: "observed", configured_endpoint: endpoint, card: 2, device: 1, subdevice: 0, format: "S32_LE", rate: 192000, channels: 2 };
  assert.deepEqual(observedAlsaOutput(route, { ...status, output_observation: output }, health), output);
  for (const invalidEndpoint of ["hw:CARD=USB-DAC-LONG-LONG-LONG-LONG-LONG-LONG,DEV=1", "hw:1024,1", "hw:Card,256"]) {
    const staleRoute = { mode: "direct", endpoint: invalidEndpoint };
    assert.equal(observedAlsaOutput(staleRoute, { ...status, output_observation: { ...output, configured_endpoint: invalidEndpoint } }, health), null);
  }
});

// Checked against MpdEngine's real serde output by the Rust contract test.
const dsdEngineEvidence = JSON.parse(readFileSync(new URL("../../tests/fixtures/dsd-engine-evidence.json", import.meta.url)));

test("Rust DSD evidence renders in Desktop and rejects incompatible snapshots", async () => {
  const i18n = i18next.createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: resource("en") } } });
  const component = signalComponent(i18n.t.bind(i18n));
  const route = { mode: "direct", endpoint: "hw:Fixture,0" };
  const render = (playback, selectedRoute = route, liveHealth = health) =>
    renderToStaticMarkup(React.createElement(component, { route: selectedRoute, status: playback, health: liveHealth }));

  for (const [kind, format, rate] of [["native_dsd", "DSD_U32_LE", 88200], ["dop", "S32_LE", 176400]]) {
    const output = { state: "observed", configured_endpoint: route.endpoint, card: 0, device: 0, subdevice: 0, format, rate, channels: 2 };
    const transport = { kind, source_rate: 352800, output_rate: rate, channels: 2, epoch: 1 };
    for (const engine_evidence of [
      dsdEngineEvidence.x86_64, dsdEngineEvidence.arm64, dsdEngineEvidence.private,
      { ...dsdEngineEvidence.private, evidence_id: "mpd-route-20261017", scope: "pcm_dsd_route" },
      { ...dsdEngineEvidence.private, evidence_id: "mpd-strict-ubuntu2204-remap-20261018" },
    ]) {
      const playback = { ...status, snapshot_consistent: true, audio_format: "352800:dsd:2", output_observation: output, engine_evidence, processing: { transport } };
      const html = render(playback);
      assert.match(html, new RegExp(`data-signal-transport="${kind}"`));
      assert.doesNotMatch(html, /bit-perfect/);
    }

    const engine_evidence = dsdEngineEvidence.arm64;
    const playback = { ...status, snapshot_consistent: true, audio_format: "352800:dsd:2", output_observation: output, engine_evidence, processing: { transport } };
    const rejected = [
      ["unknown runtime", { engine_evidence: { ...engine_evidence, evidence_id: "mpd-strict-arm64-dop-tail-20991231" } }],
      ["wrong scope", { engine_evidence: { ...engine_evidence, scope: "pcm_dsd_route" } }],
      ["flush disabled", { engine_evidence: dsdEngineEvidence.shared }],
      ["missing engine evidence", { engine_evidence: undefined }],
      ["missing transport evidence", { processing: null }],
      ["paused", { state: "pause" }],
      ["stopped", { state: "stop" }],
      ["inconsistent snapshot", { snapshot_consistent: false }],
      ["missing ALSA observation", { output_observation: undefined }],
      ["wrong endpoint", { output_observation: { ...output, configured_endpoint: "hw:Other,0" } }],
      ["wrong format", { output_observation: { ...output, format: kind === "dop" ? "DSD_U32_LE" : "S32_LE" } }],
      ["not DSD in MPD", { audio_format: "96000:24:2" }],
      ["wrong DSD rate", { audio_format: "705600:dsd:2" }],
      ["wrong output rate", { output_observation: { ...output, rate: rate * 2 } }],
      ["wrong channels", { output_observation: { ...output, channels: 1 } }],
    ];
    for (const epoch of [0, -1, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
      rejected.push([`invalid epoch ${epoch}`, { processing: { transport: { ...transport, epoch } } }]);
    }
    for (const [why, patch] of rejected) {
      assert.doesNotMatch(render({ ...playback, ...patch }), /data-signal-transport=/, why);
    }
    assert.doesNotMatch(render(playback, { mode: "shared", endpoint: "default" }), /data-signal-transport=/);
    assert.doesNotMatch(render(playback, route, { state: "unavailable" }), /data-signal-transport=/);
  }
});

test("DSD transport remains visible only when engine, MPD transport and observed ALSA agree", async () => {
  const engine_evidence = { state: "identified", evidence_id: "mpd-strict-ubuntu2204-remap-20261018", scope: "pcm_dsd_route_strict", pcm_eof_flush: true };
  for (const [kind, format, rate] of [["native_dsd", "DSD_U32_LE", 88200], ["dop", "S32_LE", 176400]]) {
    const route = { mode: "direct", endpoint: "hw:Fixture,0" };
    const output = { state: "observed", configured_endpoint: route.endpoint, card: 0, device: 0, subdevice: 0, format, rate, channels: 2 };
    const playback = { ...status, audio_format: "352800:dsd:2", output_observation: output, engine_evidence, processing: { transport: { kind, source_rate: 352800, output_rate: rate, channels: 2, epoch: 1 } } };
    assert.equal(observedDsdTransport(playback, output), kind);
    const i18n = i18next.createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: resource("en") } } });
    const html = renderToStaticMarkup(React.createElement(signalComponent(i18n.t.bind(i18n)), { route, status: playback, health, horizontal: true }));
    assert.match(html, new RegExp(`data-signal-transport="${kind}"`));
    assert.match(html, /data-alsa-observation="observed"/);
    const signalStart = html.indexOf('data-signal-summary');
    const signalEnd = html.indexOf('</section>', signalStart);
    const observationStart = html.indexOf('data-alsa-observation="observed"');
    assert.ok(observationStart < signalEnd, `${kind} observation remains inside the main signal card`);
    assert.match(html, /class="[^"]*np-signal-observation[^"]*break-words/);
    assert.doesNotMatch(html, /bit-perfect|data-bitperfect|data-route-assessment|data-signal-info/);
    assert.equal(observedDsdTransport({ ...playback, processing: { transport: { ...playback.processing.transport, output_rate: rate * 2 } } }, output), undefined);
  }
});

test("actual App polling carries route evidence and clears it when a newer snapshot cannot confirm it", async () => {
  const source = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const ast = ts.createSourceFile("App.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let effect;
  const visit = node => {
    if (ts.isCallExpression(node) && node.expression.getText(ast) === "useEffect" && node.arguments[0]?.getText(ast).includes("audioService.getMpdStatusSnapshot()")) effect = node.arguments[0].getText(ast);
    ts.forEachChild(node, visit);
  }; visit(ast); assert.ok(effect);
  const observation = { state: "observed", configured_endpoint: config.alsa_device, card: 2, device: 0, subdevice: 0, format: "S32_LE", rate: 96000, channels: 2 };
  const identified = { state: "identified", evidence_id: "mpd-pcm-eof-20261017", scope: "pcm24_96000_stereo_gapless", pcm_eof_flush: true };
  const badge = { media: { kind: "local", uri: "a.flac", queue_index: 0 }, bits: 24, rate: 96000 };
  const audioRoute = { generation: 7, operationId: "mpd:3", operation: "stable", route: null, applied: null, evidence: [], diagnostic: null, pcmAcquired: null, exclusiveAccessConfirmed: null, legacyIssues: [] };
  for (const terminal of ["missing-route", "unavailable", "missing-playback", "rejected", "restoring", "recovery_required", "stale-route"]) {
    let requests = 0, current = status;
    const values = [], updates = [], timerCallbacks = [], healthStates = [], diagnostics = [], startupStates = [], startupQueueStates = [];
    const dsp = { phase: "active", verified: true, in_path: true };
    const vars = {
      audioService: { async getMpdStatusSnapshot() {
        if (requests++ === 0) return { health, playback: status, output_observation: observation, engine_evidence: identified, bit_perfect: badge, bit_perfect_port: badge, shared_dsp: dsp, audio_route: audioRoute };
        if (terminal === "stale-route") return {
          health: { state: "unavailable", reason: "socket_unavailable" }, playback: null,
          audio_route: { ...audioRoute, generation: audioRoute.generation - 1, operation: "transitioning" },
        };
        if (terminal === "rejected") throw new Error("Fixture MPD disconnected");
        if (terminal === "unavailable") return { health: { state: "unavailable", reason: "socket_unavailable" }, playback: null };
        if (terminal === "restoring") return { startup_playback: terminal, health: { state: "starting" }, playback: null };
        if (terminal === "recovery_required") return { startup_playback: terminal, startup_queue: "failed", health: { state: "unavailable", reason: "startup_failed" }, playback: null };
        if (terminal === "missing-playback") return { health, playback: null };
        return { health, playback: status };
      } },
      refreshAudioStatusRef: { current: null }, statusRequestGenerationRef: { current: 0 },
      audioRouteGenerationRef: { current: -1 }, audioRouteSnapshotRef: { current: null }, acceptsAudioRouteGeneration: (candidate, latest) => Number.isSafeInteger(candidate) && candidate >= latest,
      localAlbumCatalog: { onMpdStatus: value => updates.push(value) },
      setMpdHealth: value => healthStates.push(value),
      setStartupPlayback: value => startupStates.push(value),
      setStartupQueue: value => startupQueueStates.push(value),
      setQueueCachePreserved: () => {},
      setPlaybackStatus: value => { current = typeof value === "function" ? value(current) : value; values.push(current); },
      logError: (...args) => diagnostics.push(args),
      window: { setTimeout(fn, milliseconds) { assert.equal(milliseconds, 1000); timerCallbacks.push(fn); return timerCallbacks.length; }, clearTimeout() {} },
    };
    const effectJs = ts.transpileModule(`const effect = (${effect});`, { compilerOptions: { target: ts.ScriptTarget.ES2020 } }).outputText;
    const cleanup = new Function(...Object.keys(vars), `${effectJs}; return effect();`)(...Object.values(vars));
    for (let i = 0; i < 10; i++) await Promise.resolve();
    assert.equal(requests, 1); assert.equal(timerCallbacks.length, 1);
    assert.deepEqual(values[0], { ...status, output_observation: observation, engine_evidence: identified, bit_perfect: badge, bit_perfect_port: badge, shared_dsp: dsp, audio_route: audioRoute });
    assert.equal(vars.audioRouteGenerationRef.current, audioRoute.generation);
    assert.equal(vars.audioRouteSnapshotRef.current, audioRoute);
    assert.equal(typeof vars.refreshAudioStatusRef.current, "function");
    await timerCallbacks[0]();
    assert.equal(requests, 2); assert.equal(timerCallbacks.length, 2);
    if (terminal === "stale-route") {
      assert.equal(values.length, 1);
      assert.deepEqual(healthStates, [health]);
      assert.deepEqual(startupStates, ["ready"]);
      assert.deepEqual(startupQueueStates, ["ready"]);
      assert.equal(vars.audioRouteSnapshotRef.current, audioRoute);
      cleanup();
      continue;
    }
    assert.deepEqual(values[1], { ...status, output_observation: null, engine_evidence: null, bit_perfect: null, bit_perfect_port: null, shared_dsp: null, audio_route: null }, terminal);
    assert.equal(vars.audioRouteSnapshotRef.current, null);
    // Healthy without a reading is an engine silent for a moment: the evidence goes, no notice.
    assert.equal(healthStates.at(-1).state, ["missing-route", "missing-playback"].includes(terminal) ? "available" : terminal === "restoring" ? "starting" : "unavailable");
    assert.equal(startupStates.at(-1), ["restoring", "recovery_required"].includes(terminal) ? terminal : "ready");
    assert.equal(startupQueueStates.at(-1), terminal === "recovery_required" ? "failed" : "ready");
    assert.equal(diagnostics.length, terminal === "rejected" ? 1 : 0);
    assert.equal(updates.length, terminal === "missing-route" ? 2 : 1);
    cleanup();
    assert.equal(vars.refreshAudioStatusRef.current, null);
  }
});


test("the grid reserves one column per real stage, including Shared EQ's sixth output stage", async () => {
  for (const language of ["en", "pt-BR"]) {
    const i18n = i18next.createInstance();
    await i18n.init({ lng: language, resources: { [language]: { translation: resource(language) } } });
    const SignalPath = signalComponent(i18n.t.bind(i18n));
    for (const horizontal of [false, true]) {
      const playback = { ...status, shared_dsp: { in_path: true, phase: "active", verified: true } };
      const html = renderToStaticMarkup(React.createElement(SignalPath, { route: { mode: "shared", endpoint: "default" }, status: playback, health, horizontal }));
      const stages = html.match(/<ol[^>]*>(.*?)<\/ol>/s)[1];
      assert.equal((stages.match(/<li /g) ?? []).length, 6);
      assert.match(html, /grid-template-columns:repeat\(6, minmax\(0, 1fr\)\)/);
      assert.match(html, /data-shared-dsp/);
      assert.ok(stages.includes(i18n.t("signalPath.output")));
      assert.ok(stages.includes(i18n.t("equalizer.state.active")));
      assert.match(stages, /PipeWire/);
    }
  }
});

test("horizontal Shared route puts EQ facts in a full-width compact band and keeps limitations accessible", async () => {
  const i18n = i18next.createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: resource("en") } } });
  const SignalPath = signalComponent(i18n.t.bind(i18n));
  const playback = { ...status, shared_dsp: {
    in_path: true, phase: "active", verified: true,
    applied: { name: "Fixture preset" },
    protection: { effective_preamp_db: -2, requested_preamp_db: 0 },
  } };
  const html = renderToStaticMarkup(React.createElement(SignalPath, {
    route: { mode: "shared", endpoint: "default" }, status: playback, health, horizontal: true,
  }));
  assert.match(html, /data-shared-dsp="true" class="np-signal-dsp/);
  assert.ok(html.includes("Fixture preset"));
  assert.ok(html.includes(i18n.t("equalizer.sharedProcessingHelp")));
  assert.ok(html.includes(i18n.t("settings.signal.details")));
  assert.match(html, /<details class="np-signal-dsp-details">/);

  const css = readFileSync(new URL("../components/nowPlaying.css", import.meta.url), "utf8");
  assert.match(css, /\.np-signal-path \[data-shared-dsp\]\s*\{[^}]*grid-column:\s*1\s*\/\s*-1/);
  assert.match(css, /@container signal-strip \(max-width:\s*540px\)[\s\S]*?\.np-signal-path \[data-shared-dsp\]\s*\{\s*grid-column:\s*1/);
  assert.match(css, /\.np-signal-dsp\s*\{[^}]*grid-template-columns:\s*minmax\(0,1fr\) auto/);
});

test("Direct volume names the MPD software gain and never claims Equipment or the DAC level", async () => {
  const expected = { en: "MPD software gain: 100%", "pt-BR": "Ganho de software do MPD: 100%" };
  for (const language of ["en", "pt-BR"]) {
    const i18n = i18next.createInstance();
    await i18n.init({ lng: language, resources: { [language]: { translation: resource(language) } }, interpolation: { escapeValue: false } });
    const t = i18n.t.bind(i18n), SignalPath = signalComponent(t);
    const route = configuredSignalRoute(config);
    const playback = { ...status, volume: { backend: "direct_equipment", available: true, value: 100, muted: false, writable: false } };
    const html = renderToStaticMarkup(React.createElement(SignalPath, { route, status: playback, health }));
    assert.ok(html.includes(expected[language]), `${language}: ${html}`);
    // The instruction about where to control volume stays; the number is the MPD gain.
    assert.ok(html.includes(t("player.volumeOnDevice")));
    assert.doesNotMatch(html, /100% · |DAC volume|Volume no DAC|volumeBackend/u);
    assert.ok(html.indexOf(expected[language]) > html.indexOf(t("player.volumeOnDevice")));
    // Unavailable gain shows only the instruction, never a number.
    const unavailable = renderToStaticMarkup(React.createElement(SignalPath, { route, status: { ...playback, volume: { ...playback.volume, available: false } }, health }));
    assert.ok(unavailable.includes(t("player.volumeOnDevice")));
    assert.ok(!unavailable.includes("data-direct-gain"));
    // The backend labels can no longer pair a percentage with Equipment or the DAC.
    const backend = resource(language).player;
    assert.doesNotMatch(`${backend.volumeBackend.direct_equipment}|${backend.volumeBackendCompact.direct_equipment}`, /Equipment|Equipamento|DAC/u);
  }
});

test("labels keep the word 'observed' for ALSA samples and never say confirmed, Equipment or original file", () => {
  const banned = { en: /confirmed output|Equipment\b|Original file/iu, "pt-BR": /sa[ií]da confirmada|transporte de sa[ií]da confirmado|Equipamento\b|Arquivo original/iu };
  const forbiddenKeys = [
    ["player", "volumeBackend", "direct_equipment"], ["player", "volumeBackendCompact", "direct_equipment"],
    ["appliance", "sourceProvenance", "plex"], ["appliance", "sourceProvenance", "local"], ["signalPath", "directGain"], ["signalPath", "observation", "observedTitle"],
  ];
  const pick = (object, path) => path.reduce((value, key) => value?.[key], object);
  for (const language of ["en", "pt-BR"]) {
    const locale = resource(language);
    for (const path of forbiddenKeys) {
      const text = pick(locale, path);
      assert.equal(typeof text, "string", `${language}:${path.join(".")}`);
      assert.doesNotMatch(text, banned[language], `${language}:${path.join(".")}`);
    }
  }
  assert.equal(resource("en").appliance.originalFormat, undefined);
  assert.equal(resource("pt-BR").appliance.originalFormat, undefined);
  assert.equal(resource("en").signalPath.directGain, "MPD software gain: {{value}}%");
  assert.equal(resource("pt-BR").signalPath.directGain, "Ganho de software do MPD: {{value}}%");
  const app = readFileSync(new URL("../../src-tauri/remote-web-ui/src/App.tsx", import.meta.url), "utf8");
  assert.match(app, /outputTransport: "Observed output transport"/u);
  assert.match(app, /outputTransport: "Transporte de saída observado"/u);
  assert.match(app, /observedOutput: "Observed ALSA output"/u);
  assert.match(app, /observedOutput: "Saída ALSA observada"/u);
  assert.doesNotMatch(app, /Confirmed output|Saída confirmada|Transporte de saída confirmado|confirmedOutput/u);
  // The same words as the Desktop's own observation title.
  assert.equal(resource("en").signalPath.observation.observedTitle, "Observed ALSA output");
  assert.equal(resource("pt-BR").signalPath.observation.observedTitle, "Saída ALSA observada");
});

const bitPerfectRoute = { mode: "direct", endpoint: "hw:CARD=Fixture,DEV=0" };
const bitPerfectStatus = () => ({
  state: "play", snapshot_consistent: true, audio_format: "44100:16:2", playback_error: null,
  current_media: { kind: "local", uri: "a/01.flac", queue_index: 0 },
  volume: { backend: "direct_equipment", available: true, muted: false, value: 100, direct_gain: "unity", writable: false },
  output_observation: { state: "observed", configured_endpoint: "hw:CARD=Fixture,DEV=0", card: 4, device: 0, subdevice: 0, format: "S32_LE", rate: 44100, channels: 2 },
  bit_perfect: { media: { kind: "local", uri: "a/01.flac", queue_index: 0 }, audio_format: "44100:16:2", bits: 16, rate: 44100, channels: 2,
    output_format: "S32_LE", device_model: "Fixture DAC", usb_controller: "xhci_hcd", engine_sha256: "63b9906909ee", capture: "x/16-44100", capture_with_analyzer: true },
});

test("the bit-perfect badge shows with matching evidence, in Portuguese and English, and says it stops at the USB output", async () => {
  for (const [language, limit] of [["pt-BR", /saída USB/], ["en", /USB output/]]) {
    const instance = i18next.createInstance();
    await instance.init({ lng: language, resources: { [language]: { translation: resource(language) } } });
    const t = instance.t.bind(instance);
    for (const compact of [true, false]) {
      const html = renderToStaticMarkup(React.createElement(signalComponent(t), { route: bitPerfectRoute, status: bitPerfectStatus(), health, compact }));
      assert.match(html, /data-bitperfect/);
      assert.match(html, limit);
      assert.match(t("signalPath.bitPerfect.controller", { controller: "xhci_hcd" }), /USB.*xhci_hcd/);
      assert.doesNotMatch(html, /signalPath\.bitPerfect/);
    }
  }
});

test("a server track says the file came from the server and what was watched on the way", async () => {
  for (const [language, source] of [["pt-BR", /recebido do servidor/], ["en", /received from the server/]]) {
    const instance = i18next.createInstance();
    await instance.init({ lng: language, resources: { [language]: { translation: resource(language) } } });
    const t = instance.t.bind(instance);
    for (const media of [{ kind: "plex", server_id: "s", part_key: "/p.flac", queue_index: 0 },
      { kind: "jellyfin", connection_id: "c", song_id: "s", queue_index: 0 },
      { kind: "navidrome", connection_id: "c", song_id: "s", queue_index: 0 }]) {
      const evidence = { ...bitPerfectStatus().bit_perfect, media };
      const html = renderToStaticMarkup(React.createElement(signalComponent(t, "BitPerfectDetails"), { evidence }));
      assert.match(html, /data-bitperfect/, media.kind);
      assert.match(html, source);
      assert.doesNotMatch(html, /signalPath\.bitPerfect/);
    }
    const local = renderToStaticMarkup(React.createElement(signalComponent(t, "BitPerfectDetails"), { evidence: bitPerfectStatus().bit_perfect }));
    assert.match(local, /FLAC/);
    assert.doesNotMatch(local, source);
  }
});

const otherPortStatus = () => {
  const { bit_perfect: { media, audio_format, rate, output_format }, ...status } = bitPerfectStatus();
  return { ...status, bit_perfect: null, bit_perfect_port: { media, audio_format, rate, output_format } };
};

test("when only the USB controller is missing, the technical details suggest another port, discreetly, in both languages", async () => {
  for (const [language, text] of [["pt-BR", /A reprodução é normal\..*outra porta USB pode habilitá-lo/], ["en", /Playback is normal\..*another USB port may enable it/]]) {
    const instance = i18next.createInstance();
    await instance.init({ lng: language, resources: { [language]: { translation: resource(language) } } });
    const t = instance.t.bind(instance), SignalPath = signalComponent(t);
    const render = (status, props) => renderToStaticMarkup(React.createElement(SignalPath, { route: bitPerfectRoute, status, health, ...props }));
    for (const horizontal of [true, false]) {
      const html = render(otherPortStatus(), { horizontal });
      assert.match(html, /<p data-bitperfect-port/);
      assert.match(html, text);
      assert.doesNotMatch(html, /data-bitperfect="|data-bitperfect class|role="(alert|status|dialog)"|<dialog/);
      assert.doesNotMatch(render(bitPerfectStatus(), { horizontal }), /data-bitperfect-port/, "never together with the badge");
      assert.doesNotMatch(render({ ...otherPortStatus(), bit_perfect_port: null }, { horizontal }), /data-bitperfect-port/);
    }
    assert.doesNotMatch(render(otherPortStatus(), { compact: true }), /data-bitperfect-port/, "not in the player bar");
  }
});

test("every change the interface already knows removes the badge and the port notice at once", () => {
  assert.ok(suggestsOtherUsbPort(bitPerfectRoute, otherPortStatus(), health));
  assert.ok(bitPerfectEvidence(bitPerfectRoute, bitPerfectStatus(), health));
  const changes = {
    "previous track's evidence": s => { s.current_media = { kind: "local", uri: "a/02.flac", queue_index: 1 }; },
    "format changed": s => { s.audio_format = "96000:24:2"; },
    "paused": s => { s.state = "pause"; },
    "incoherent snapshot": s => { s.snapshot_consistent = false; },
    "playback error": s => { s.playback_error = { code: "playback_error" }; },
    "muted": s => { s.volume = { ...s.volume, muted: true, value: 0, direct_gain: "muted" }; },
    "volume 99": s => { s.volume.value = 99; },
    "gain pending": s => { s.volume.direct_gain = "pending"; },
    "other volume backend": s => { s.volume.backend = "mpd_software"; },
    "S16 DAC": s => { s.output_observation.format = "S16_LE"; },
    "other rate": s => { s.output_observation.rate = 48000; },
    "other DAC": s => { s.output_observation.configured_endpoint = "hw:CARD=Other,DEV=0"; },
    "observation lost": s => { s.output_observation = { state: "unverified", reason: "changed" }; },
    "no evidence": s => { s.bit_perfect = null; },
  };
  for (const [name, change] of Object.entries(changes)) {
    const changed = bitPerfectStatus(); change(changed);
    assert.equal(bitPerfectEvidence(bitPerfectRoute, changed, health), null, name);
    if (name === "no evidence") continue;
    const noticed = otherPortStatus(); change(noticed);
    assert.equal(suggestsOtherUsbPort(bitPerfectRoute, noticed, health), false, name);
  }
  assert.equal(suggestsOtherUsbPort({ mode: "shared", endpoint: "default" }, otherPortStatus(), health), false, "shared");
  assert.equal(suggestsOtherUsbPort(bitPerfectRoute, { ...otherPortStatus(), bit_perfect_port: null }, health), false, "no notice");
  assert.equal(bitPerfectEvidence({ mode: "shared", endpoint: "default" }, bitPerfectStatus(), health), null, "shared");
  assert.equal(bitPerfectEvidence(bitPerfectRoute, bitPerfectStatus(), { state: "starting" }), null, "engine unavailable");
});
