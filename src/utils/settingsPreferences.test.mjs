import * as usageMode from "./usageMode.ts";
import * as musicSources from "./musicSources.ts";
import * as frontendDiagnostics from "./frontendDiagnostics.ts";
import * as catalogErrorText from "./catalogErrorText.ts";
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import { audioRestartExpected, localFoldersOnlyChanged } from "./audioConfigChange.ts";
import { createDeviceAvailabilityQuery, newPhysicalOutputChoice, releasesSharedBeforeDirect, shouldCheckContextualDevice } from "./deviceAvailability.ts";
import * as audioRoute from "./audioRoute.ts";
import * as audioDeviceNames from "./audioDeviceNames.ts";
import * as audioExperience from "./audioExperience.ts";
import * as directVolumeChoice from "./directVolumeChoice.ts";
import * as directVolumePrompt from "./directVolumeChoicePrompt.ts";
import * as operationalRoute from "./operationalRoute.ts";

const source = name => readFileSync(new URL(`../components/${name}.tsx`, import.meta.url), "utf8");
const t = key => key;
const flush = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };

// A small hook harness runs the actual components and their event handlers,
// without starting Tauri, a browser, MPD or timers. Effects retain React's deps.
function component(name, dependencies = {}) {
  let index = 0, sequence = 0;
  const slots = [], pending = [];
  const hooks = {
    ...React,
    useState(initial) {
      const key = index++;
      if (!(key in slots)) slots[key] = typeof initial === "function" ? initial() : initial;
      return [slots[key], value => { slots[key] = typeof value === "function" ? value(slots[key]) : value; }];
    },
    useRef(initial) { const key = index++; return slots[key] ??= { current: initial }; },
    useId() { const key = index++; return slots[key] ??= `fixture-${sequence++}`; },
    useEffect(effect, deps) {
      const key = index++, old = slots[key];
      if (!old || !deps || deps.some((value, i) => !Object.is(value, old.deps[i]))) {
        pending.push(() => { old?.cleanup?.(); slots[key] = { deps, cleanup: effect() }; });
      }
    },
  };
  const defaults = {
    react: { ...hooks, default: hooks, __esModule: true }, "react/jsx-runtime": jsx,
    "../utils/frontendDiagnostics": frontendDiagnostics,
    "../utils/catalogErrorText": catalogErrorText,
    "../utils/audioDeviceNames": audioDeviceNames,
    "../utils/audioExperience": audioExperience,
    "lucide-react": icons,
    "../utils/musicSources": musicSources,
    "../utils/audioRoute.ts": audioRoute,
    "./settings.css": {},
    "./SourcesSettings": { SourcesSettings: function SourcesSettings() {} },
    "./SqliteSourcesSettings": { SqliteSourcesSettings: function SqliteSourcesSettings() {} },
    "react-i18next": { useTranslation: () => ({ t, i18n: { language: "en", changeLanguage() {} } }) },
  };
  const js = ts.transpileModule(source(name), { compilerOptions: {
    jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020,
  } }).outputText;
  const exports = {};
  new Function("require", "exports", js)(id => {
    if (id in dependencies) return dependencies[id];
    if (id in defaults) return defaults[id];
    throw new Error(`Unexpected import: ${id}`);
  }, exports);
  return {
    type: exports[name],
    render(props) { index = 0; return exports[name](props); },
    effects() { pending.splice(0).forEach(run => run()); },
    dispose() { slots.forEach(slot => slot?.cleanup?.()); },
  };
}
function nodes(tree) {
  if (!React.isValidElement(tree)) return Array.isArray(tree) ? tree.flatMap(nodes) : [];
  const children = tree.type?.name === "SettingsPages"
    ? [tree.props.interfacePage, tree.props.appearance, tree.props.audio, tree.props.sources, tree.props.network, tree.props.backup]
    : tree.type?.name === "SourcesSettings" ? [tree.props.local, tree.props.plex] : tree.props.children;
  const rendered = ["AudioModeSelector", "AudioRouteStatus", "EqualizerToggle"].includes(tree.type?.name) ? tree.type(tree.props) : children;
  return [tree, ...nodes(rendered)];
}
const find = (tree, predicate) => { const result = nodes(tree).find(predicate); assert.ok(result, "Expected control exists"); return result; };
const text = tree => React.isValidElement(tree) ? text(tree.props.children) : Array.isArray(tree) ? tree.map(text).join("") : typeof tree === "string" || typeof tree === "number" ? String(tree) : "";
const renderedText = tree => nodes(tree).map(text).join("");
const button = (tree, key) => find(tree, node => node.type === "button" && text(node) === key);
const select = (tree, suffix) => find(tree, node => node.type === "select" && node.props.id?.endsWith(suffix));
const pageKey = id => `settings.pages.${["local", "plex", "navidrome"].includes(id) ? "sources" : id}`;
const pageProps = tree => find(tree, node => node.type?.name === "SettingsPages").props;
const base = {
  first_run: false, audio_output_type: "alsa", alsa_device: "hw:Fixture,0", local_folders: ["/fixture"],
  online_artwork_enabled: false, plex_token: "", plex_url: "", playback_mode: "http",
  local_mount_path: "", remote_share_path: "", dop_enabled: false, audio_buffer_size_kb: 8192, replay_gain: "off",
};
async function modal(overrides = {}) {
  const calls = { config: 0, devices: 0, save: [], started: [], saved: [], accepted: [], local: [], closed: 0, finished: 0, availability: 0, scans: 0, pins: 0, servers: 0 };
  const query = { resolve: null, requests: [] };
  const configService = {
    async getConfig() { calls.config++; return structuredClone(calls.confirmedConfig ?? overrides.config ?? base); },
    async getAudioDevices() { calls.devices++; return overrides.devices ?? [{ id: base.alsa_device, name: "Fixture DAC" }]; },
    async getNullOutputTestMode() { return overrides.nullOutputTestMode ?? false; },
    async checkDirectDeviceAvailability(id) { calls.availability++; return new Promise((resolve, reject) => { query.resolve = resolve; query.requests.push({ id, resolve, reject }); }); },
    // Same first step as services/config.ts: Direct volume consent through the shared prompt.
    async saveConfig(config) {
      const confirmed = await directVolumeChoice.confirmDirectVolumeConfig(config, directVolumePrompt.requestDirectVolumeChoice);
      calls.save.push(confirmed);
      return overrides.save ? overrides.save(confirmed) : overrides.response ?? { status: "completed" };
    },
  };
  // Stand-in for the mounted DirectVolumeChoiceDialog: the user answers when it opens.
  calls.prompts = 0;
  let presenter = null;
  const mountPresenter = () => { presenter ??= directVolumePrompt.subscribeDirectVolumeChoicePrompt(() => {
    if (!directVolumePrompt.getDirectVolumeChoicePromptSnapshot().open) return;
    calls.prompts++;
    if (overrides.holdConsent) { calls.heldConsent = answer => directVolumePrompt.respondToDirectVolumeChoice(answer); return; }
    queueMicrotask(() => directVolumePrompt.respondToDirectVolumeChoice(overrides.consent ?? true));
  }); };
  const unmountPresenter = () => { presenter?.(); presenter = null; };
  mountPresenter();
  const audioService = { async pickDirectory() { return "/new-fixture"; }, async checkLocalLibrary() { calls.scans++; return false; }, async rescanLibrary() { calls.scans++; } };
  const plexService = { async getServers() { calls.servers++; return []; }, async createPin() { calls.pins++; return { id: 7, code: "fixture", auth_url: "https://example.invalid" }; }, async openExternalUrl() {} };
  const h = component("SettingsModal", {
    "./SettingsPages": { SettingsPages: function SettingsPages() {} },
    "./BackupSetting": { BackupSetting: function BackupSetting() {} },
    "./AboutModal": { AboutModal: function AboutModal() {} },
    "./AudioModeSelector": { AudioModeSelector: function AudioModeSelector({ selected, onSelect, disabled = false, pendingSave = false, availableModes }) {
      return React.createElement("div", { role: "group", "data-audio-mode-selector": true }, [
        ...(availableModes ?? ["direct", "shared"]),
      ].map(mode => React.createElement("button", { key: mode, type: "button", "data-audio-mode": mode,
        "aria-pressed": selected === mode, "data-pending-save": selected === mode && pendingSave ? "true" : undefined,
        disabled, onClick: () => onSelect(mode) }, `audioExperience.mode.${mode}`)));
    } },
    "./AudioRouteStatus": { AudioRouteStatus: function AudioRouteStatus({ pendingSave }) { return pendingSave ? React.createElement("p", { "data-audio-route-status": true }, "audioExperience.status.pendingSave") : null; } },
    "./EqualizerToggle": { EqualizerToggle: function EqualizerToggle(props) { return props.bypassOnly
      ? React.createElement("button", { type: "button", "data-audio-mode": "shared", "aria-pressed": props.activeMode === "shared", disabled: props.disabled || props.activeMode === "shared", onClick: () => props.onRequestShared?.() }, "audioExperience.mode.shared")
      : React.createElement("div", { "data-equalizer-toggle": true, "data-shared": props.shared }, React.createElement("input", { type: "checkbox", role: "switch", disabled: props.disabled })); } },
    "./LyricsOnlinePreference": { LyricsOnlinePreference: function LyricsOnlinePreference() {} },
    "./ScrobblingSetting": { ScrobblingSetting: () => null },
    "./ServerListensSetting": { ServerListensSetting: () => null },
    "./ContinueSimilarSetting": { ContinueSimilarSetting: () => null },
    "./AppearanceSetting": { AppearanceSetting: function AppearanceSetting() {} },
    "../utils/usageMode": usageMode,
    "./UsageModeSetting": { UsageModeSetting: function UsageModeSetting() {} },
    "./UpdateCheckPreference": { UpdateCheckPreference: function UpdateCheckPreference() {} },
    "./AutostartPreference": { AutostartPreference: function AutostartPreference() {} },
    "./KeepScreenOnPreference": { KeepScreenOnPreference: function KeepScreenOnPreference() {} },
    "./ExperimentalFeatures": { ExperimentalFeaturesSetting: function ExperimentalFeaturesSetting() {} },
    "./UpnpSetting": { UpnpSetting: function UpnpSetting() {} },
    "./RemoteControlSetting": { RemoteControlSetting: function RemoteControlSetting() {} },
    "./LocalIndexCoverage": { LocalIndexCoverageStatus: function LocalIndexCoverageStatus() {} },
    "./AudioSignalDiagram": { AudioSignalDiagram: function AudioSignalDiagram() {} },
    "../utils/platform": { isWindowsPreview: () => Boolean(overrides.windowsPreview) },
    "../utils/directVolumeChoice": directVolumeChoice, "../utils/operationalRoute": operationalRoute, "../utils/directVolumeChoicePrompt": directVolumePrompt,
    "../services/config": { configService }, "../services/audio": { audioService }, "../services/plex": { plexService },
    "../utils/audioConfigChange": { audioRestartExpected, localFoldersOnlyChanged },
    "../utils/deviceAvailability": { createDeviceAvailabilityQuery, newPhysicalOutputChoice, releasesSharedBeforeDirect, shouldCheckContextualDevice },
    "../utils/localAlbumCatalog": {
      async refreshCatalogAfterSuccessfulCheck(read, notify) { const changed = await read(); if (changed) notify(); return changed; },
      async refreshCatalogAfterSuccessfulRescan(read, notify) { await read(); notify(); },
    },
  });
  const props = {
    onClose() { calls.closed++; }, onSaveStarted(restart) {
      calls.started.push(restart);
      // App.beginConfigSave -> invalidateStatusRequests puts the whole App on the
      // audio-restart screen, unmounting every dialog presenter, whenever audio restarts.
      if (restart && overrides.appUnmountsOnRestart !== false) unmountPresenter();
      return true;
    },
    onSaved(restart) { calls.saved.push(restart); }, onSaveFinished() { calls.finished++; },
    onSaveAccepted(operation) { calls.accepted.push(operation); },
    onStartLocalFoldersSave(config) { calls.local.push(config); return true; },
    onLibraryRescanned() {}, isLibraryUpdating: false, ...overrides.props,
  };
  let tree;
  const render = (next = {}) => { Object.assign(props, next); tree = h.render(props); h.effects(); return tree; };
  assert.equal(render(), null);
  await flush(); render();
  const dispose = h.dispose; h.dispose = () => { unmountPresenter(); dispose(); };
  return { h, calls, query, render, tree: () => tree };
}

// Only DOM focus is used by the mount effect; no real UI is opened.
const previousDocument = globalThis.document;
const previousHTMLElement = globalThis.HTMLElement;
globalThis.document = { activeElement: null };
globalThis.HTMLElement = class {};
test.after(() => { globalThis.document = previousDocument; globalThis.HTMLElement = previousHTMLElement; });

test("six settings categories stay mounted and support keyboard navigation", () => {
  const h = component("SettingsPages");
  const pageIds = ["interface", "appearance", "audio", "sources", "network", "backup"];
  const contentProps = Object.fromEntries(pageIds.map(id => [id === "interface" ? "interfacePage" : id, React.createElement("input", { defaultValue: id })]));
  let tree = h.render(contentProps);
  const panels = () => nodes(tree).filter(node => node.props.role === "tabpanel");
  const tabs = () => nodes(tree).filter(node => node.props.role === "tab");
  assert.equal(panels().length, 6);
  assert.deepEqual(tabs().map(node => node.props.id.match(/tab-(.+)$/)?.[1]), pageIds);
  assert.deepEqual(panels().map(node => node.props.hidden), pageIds.map((_, index) => index !== 0));
  const retained = panels().map(node => node.props.children[1]);
  for (let i = 0; i < pageIds.length; i++) {
    tabs()[i].props.onClick(); tree = h.render(contentProps);
    assert.deepEqual(panels().map(node => node.props.hidden), pageIds.map((_, index) => index !== i));
    assert.deepEqual(panels().map(node => node.props.children[1]), retained);
    assert.equal(tabs()[i].props.tabIndex, 0);
    assert.equal(panels()[i].props["aria-labelledby"], tabs()[i].props.id);
  }
  let focused = false, prevented = false;
  tabs()[0].props.ref({ focus() { focused = true; } });
  tabs()[5].props.onKeyDown({ key: "ArrowDown", preventDefault() { prevented = true; } });
  tree = h.render(contentProps);
  assert.equal(panels()[0].props.hidden, false);
  assert.equal(focused && prevented, true);
  tabs()[0].props.onKeyDown({ key: "End", preventDefault() {} }); tree = h.render(contentProps);
  assert.equal(panels()[5].props.hidden, false);
  tabs()[5].props.onKeyDown({ key: "Home", preventDefault() {} }); tree = h.render(contentProps);
  assert.equal(panels()[0].props.hidden, false);
  const scroll = find(tree, node => node.props.className?.includes("overflow-y-auto"));
  scroll.props.ref.current = { scrollTop: 200 };
  tabs()[2].props.onClick(); assert.equal(scroll.props.ref.current.scrollTop, 0);
  assert.equal(nodes(tree).filter(node => node.props.className?.includes("overflow-y-auto")).length, 1);
  h.dispose();
});

test("SQLite Settings opens on audio and keeps isolated pages inaccessible", () => {
  const h = component("SettingsPages");
  const tree = h.render({
    initialPage: "sources",
    interfacePage: React.createElement("input", { defaultValue: "interface" }),
    appearance: React.createElement("input", { defaultValue: "appearance" }),
    audio: React.createElement("input", { defaultValue: "audio" }),
    sources: React.createElement("input", { defaultValue: "sources" }),
    network: React.createElement("input", { defaultValue: "network" }),
    disabledPages: ["interface", "appearance", "sources", "network"],
  });
  const tabs = nodes(tree).filter(node => node.props.role === "tab");
  const panels = nodes(tree).filter(node => node.props.role === "tabpanel");
  assert.deepEqual(tabs.map(tab => tab.props.disabled === true), [true, true, false, true, true, false]);
  assert.deepEqual(panels.map(panel => panel.props.hidden), [true, true, false, true, true, true]);
  assert.equal(panels[3].props.children[1].props.inert, true);
  tabs[0].props.onClick();
  assert.deepEqual(nodes(h.render({
    initialPage: "sources", interfacePage: null, appearance: null, audio: null, sources: null, network: null,
    disabledPages: ["interface", "appearance", "sources", "network"],
  })).filter(node => node.props.role === "tabpanel").map(panel => panel.props.hidden), [true, true, false, true, true, true]);
  h.dispose();
});

test("disabling Network while it is selected moves focusable navigation to an enabled page", () => {
  const h = component("SettingsPages");
  const props = {
    interfacePage: null, appearance: null, audio: null, sources: null, network: null, experimental: null,
    disabledPages: [],
  };
  let tree = h.render(props); h.effects();
  const tabs = () => nodes(tree).filter(node => node.props.role === "tab");
  const panels = () => nodes(tree).filter(node => node.props.role === "tabpanel");
  tabs()[4].props.onClick(); tree = h.render(props); h.effects();
  assert.equal(tabs()[4].props["aria-selected"], true);

  tree = h.render({ ...props, disabledPages: ["network"] });
  assert.equal(tabs()[0].props["aria-selected"], true);
  assert.equal(tabs()[4].props.disabled, true);
  assert.equal(panels()[0].props.hidden, false);
  h.effects(); tree = h.render({ ...props, disabledPages: [] });
  assert.equal(tabs()[0].props["aria-selected"], true, "reenabling Network does not unexpectedly reopen it");
  h.dispose();
});

test("ReplayGain keeps the preference and follows the confirmed route through transition and rollback", async () => {
  const cfg = { ...base, replay_gain: "album" };
  const coordinated = (confirmed, busy = false) => ({ confirmed, busy, error: null, config: cfg, request() {} });
  const f = await modal({ config: cfg, props: {
    equalizerAvailable: true, coordinatedAudio: coordinated("shared"),
  } });
  const field = () => select(f.tree(), "-replaygain");
  const hint = () => nodes(f.tree()).find(node => node.props.id?.endsWith("-replaygain-direct"));
  assert.equal(field().props.disabled, false);
  f.render({ coordinatedAudio: coordinated("equalizer") });
  assert.equal(field().props.disabled, false);
  f.render({ coordinatedAudio: coordinated("shared", true) });
  assert.equal(field().props.disabled, true);
  assert.equal(hint(), undefined);
  f.render({ coordinatedAudio: coordinated("direct") });
  assert.equal(field().props.value, "album");
  assert.equal(field().props.disabled, true);
  assert.equal(text(hint()), "settings.replayGainDirect");
  assert.equal(field().props["aria-describedby"], hint().props.id);
  field().props.onChange({ target: { value: "off" } });
  f.render({ equalizerAvailable: false });
  assert.equal(field().props.value, "album");
  assert.equal(field().props.disabled, true);
  assert.equal(hint(), undefined);
  f.render({ equalizerAvailable: true, coordinatedAudio: coordinated(null), audioRoute: { operation: "uncertain" } });
  assert.equal(field().props.disabled, true);
  assert.equal(hint(), undefined);
  f.render({ coordinatedAudio: coordinated("equalizer"), audioRoute: { operation: "failed" } });
  assert.equal(field().props.disabled, false);
  assert.equal(field().props.value, "album");
  f.h.dispose();

  for (const [locale, expected] of [
    ["en", "ReplayGain is disabled in Direct mode. Your preference will be restored when switching to Shared or Shared EQ."],
    ["pt-BR", "O ReplayGain está desativado no modo Direct. Sua preferência será restaurada ao retornar ao Shared ou Shared EQ."],
  ]) {
    assert.equal(JSON.parse(readFileSync(new URL(`../locales/${locale}.json`, import.meta.url))).settings.replayGainDirect, expected);
  }
});

test("draft Direct selection does not claim ReplayGain is disabled on the active Shared route", async () => {
  const cfg = { ...base, audio_output_type: "pipewire", replay_gain: "track" };
  const f = await modal({ config: cfg, props: { equalizerAvailable: true, audioRoute: {
    operation: "stable", applied: { access: "shared" },
  } } });
  find(f.tree(), node => node.props["data-audio-mode"] === "direct").props.onClick();
  const tree = f.render();
  assert.equal(select(tree, "-replaygain").props.value, "track");
  assert.equal(select(tree, "-replaygain").props.disabled, true);
  assert.equal(select(tree, "-replaygain").props["aria-describedby"], undefined);
  f.h.dispose();
});

test("audio draft survives page changes and saving retains existing controls and restart semantics", async () => {
  const f = await modal({ props: { equalizerAvailable: true, audioRoute: {
    operation: "stable", applied: { access: "shared" },
  } } });
  const pages = component("SettingsPages");
  let tree = f.tree();
  const options = suffix => nodes(select(tree, suffix)).filter(node => node.type === "option").map(node => node.props.value);
  assert.deepEqual(options("-buffer"), [4096, 8192, 16384, 32768]);
  assert.deepEqual(options("-replaygain"), ["off", "album", "track"]);
  select(tree, "-buffer").props.onChange({ target: { value: "32768" } }); tree = f.render();
  select(tree, "-replaygain").props.onChange({ target: { value: "album" } }); tree = f.render();
  find(tree, node => node.type === "input" && node.props["aria-label"] === "settings.dop").props.onChange({ target: { checked: true } }); tree = f.render();
  for (const id of ["plex", "local", "interface", "network", "audio"]) {
    const p = pages.render(pageProps(tree));
    button(p, pageKey(id)).props.onClick();
    tree = f.render();
  }
  assert.equal(select(tree, "-buffer").props.value, 32768);
  assert.equal(select(tree, "-replaygain").props.value, "album");
  assert.equal(find(tree, node => node.type === "input" && node.props["aria-label"] === "settings.dop").props.checked, true);
  button(tree, "settings.save").props.onClick(); await flush(); f.render();
  assert.equal(f.calls.save.length, 1);
  assert.equal(f.calls.save[0].dop_enabled, true);
  assert.deepEqual(f.calls.started, [true]); assert.deepEqual(f.calls.saved, [true]);
  assert.equal(f.calls.finished, 1); assert.equal(f.calls.closed, 1);
  assert.equal(f.calls.config, 1); assert.equal(f.calls.devices, 1);
  pages.dispose(); f.h.dispose();
});

test("the two output cards stay a saved draft until the existing configuration command runs", async () => {
  const f = await modal();
  let tree = f.tree();
  assert.deepEqual(nodes(tree).filter(node => node.props["data-audio-mode"]).map(node => node.props["data-audio-mode"]), ["direct", "shared"]);
  assert.equal(modeButton(tree, "direct").props["aria-pressed"], true);
  modeButton(tree, "shared").props.onClick(); tree = f.render();
  assert.equal(modeButton(tree, "shared").props["aria-pressed"], true);
  assert.equal(modeButton(tree, "shared").props["data-pending-save"], "true");
  assert.ok(find(tree, node => node.props["data-audio-route-status"]));
  assert.equal(nodes(tree).some(node => node.type?.name === "AudioSignalDiagram"), false);
  assert.equal(find(tree, node => node.type === "input" && node.props["aria-label"] === "settings.dop").props.disabled, true);
  modeButton(tree, "direct").props.onClick(); tree = f.render();
  select(tree, "-device").props.onChange({ target: { value: "hw:Another,0" } }); tree = f.render();
  assert.equal(select(tree, "-device").props.value, "hw:Another,0");
  assert.equal(f.calls.availability, 0, "no automatic device probes on page/mode changes");
  f.h.dispose();
});

test("coordinated audio cards reflect the confirmed backend route and keep Shared as a saved legacy route", async () => {
  const requests = [];
  const f = await modal({ props: { coordinatedAudio: {
    confirmed: "equalizer", busy: false, error: null, config: { ...base, audio_output_type: "pipewire" },
    request: mode => requests.push(mode),
  } } });
  const modes = () => nodes(f.tree()).filter(node => node.props["data-audio-mode"]);
  assert.deepEqual(modes().map(node => node.props["data-audio-mode"]), ["direct", "equalized", "shared"]);
  assert.deepEqual(modes().map(node => node.props["aria-pressed"]), [false, true, false]);
  modes().find(node => node.props["data-audio-mode"] === "equalized").props.onClick();
  assert.deepEqual(requests, ["equalizer"]);
  f.h.dispose();

  // Operational mode change: Shared applies now, through the transactional Save path, without the Save button.
  const shared = await modal({ props: { coordinatedAudio: {
    confirmed: "direct", busy: false, error: null, config: { ...base }, request() { assert.fail("Shared is not a coordinator EQ request"); },
  } } });
  const sharedModes = () => nodes(shared.tree()).filter(node => node.props["data-audio-mode"]);
  sharedModes().find(node => node.props["data-audio-mode"] === "shared").props.onClick();
  await flush(); shared.render();
  assert.equal(shared.calls.save.length, 1);
  assert.equal(shared.calls.save[0].audio_output_type, "pipewire");
  assert.equal(shared.calls.closed, 0, "the preferences stay open");
  shared.h.dispose();
});

test("Direct from Shared EQ opens the saved device-selection flow instead of routing to the stale endpoint", async () => {
  const stale = "hw:CARD=Velvet,DEV=0";
  const device = { id: "hw:CARD=E70,DEV=0", name: "E70 USB DAC" };
  const requests = [];
  const f = await modal({
    config: { ...base, audio_output_type: "pipewire", alsa_device: stale },
    devices: [device],
    props: { coordinatedAudio: {
      confirmed: "equalizer", busy: false, error: null,
      config: { ...base, audio_output_type: "pipewire", alsa_device: stale },
      request: mode => requests.push(mode),
    } },
  });
  modeButton(f.tree(), "direct").props.onClick(); await flush();
  let tree = f.render();
  assert.deepEqual(requests, [], "Direct must not dispatch a mode request bound to the missing persisted endpoint");
  assert.equal(select(tree, "-device").props.value, stale);
  assert.ok(nodes(select(tree, "-device")).some(node => node.type === "option" && node.props.value === device.id));
  assert.equal(modeButton(tree, "direct").props["aria-pressed"], true, "the pending route draft exposes device selection");
  assert.equal(button(tree, "settings.save").props.disabled, true,
    "a disconnected saved endpoint cannot be re-proposed for Direct; a present device must be chosen");
  button(tree, "settings.save").props.onClick(); await flush();
  assert.equal(f.calls.save.length, 0);

  select(tree, "-device").props.onChange({ target: { value: device.id } });
  tree = f.render();
  assert.deepEqual(f.query.requests.map(request => request.id), [device.id], "only the connected DAC is probed");
  f.query.requests[0].resolve([{ id: device.id, state: "available" }]); await flush();
  tree = f.render();
  assert.ok(find(tree, node => node.props["data-audio-route-status"]), "the new device is a pending route draft");
  assert.equal(button(tree, "settings.save").props.disabled, false);
  button(tree, "settings.save").props.onClick(); await flush(); f.render();
  assert.equal(f.calls.save.length, 1);
  assert.equal(f.calls.save[0].audio_output_type, "alsa");
  assert.equal(f.calls.save[0].alsa_device, device.id, "Save binds Direct to the connected DAC, not the stale endpoint");
  assert.deepEqual(requests, []);
  f.h.dispose();
});

test("Direct from Shared EQ exposes device selection when the saved ALSA endpoint is the system default", async () => {
  const config = { ...base, audio_output_type: "pipewire", alsa_device: "default" };
  const f = await modal({
    config,
    devices: availableDevices,
    props: { coordinatedAudio: {
      confirmed: "equalizer", busy: false, error: null, config,
      request: mode => assert.fail(`Direct selection must remain a config draft, got ${mode}`),
    } },
  });
  modeButton(f.tree(), "direct").props.onClick(); await flush();
  const tree = f.render();
  assert.equal(modeButton(tree, "direct").props["aria-pressed"], true);
  assert.equal(select(tree, "-device").props.value, "default");
  assert.ok(nodes(select(tree, "-device")).some(node => node.type === "option" && node.props.value === "hw:Fixture,0"));
  assert.equal(button(tree, "settings.save").props.disabled, true, "Direct cannot be saved before a physical endpoint is selected");
  f.h.dispose();
});

test("legacy ALSA default remains Shared until the user chooses a physical Direct endpoint", async () => {
  const f = await modal({ config: { ...base, audio_output_type: "alsa", alsa_device: "default" }, devices: availableDevices });
  const modes = () => nodes(f.tree()).filter(node => node.props["data-audio-mode"]);
  assert.deepEqual(modes().map(node => node.props["data-audio-mode"]), ["direct", "shared"]);
  assert.equal(modeButton(f.tree(), "shared").props["aria-pressed"], true);
  assert.equal(nodes(f.tree()).some(node => node.type === "select" && node.props.id?.endsWith("-device")), false);
  assert.match(renderedText(f.tree()), /audioExperience\.systemDefault/);

  modeButton(f.tree(), "direct").props.onClick(); f.render();
  assert.equal(modeButton(f.tree(), "direct").props["aria-pressed"], true);
  assert.equal(button(f.tree(), "settings.save").props.disabled, true);
  const endpoint = select(f.tree(), "-device");
  assert.equal(endpoint.props.value, "default");
  assert.equal(nodes(endpoint).find(node => node.type === "option" && node.props.value === "default").props.disabled, true);
  choose(f, availableDevices[0].id);
  assert.equal(select(f.tree(), "-device").props.value, availableDevices[0].id);
  if (f.query.requests.length) {
    f.query.requests.at(-1).resolve([{ id: availableDevices[0].id, state: "available" }]);
    await flush(); f.render();
  }
  assert.equal(button(f.tree(), "settings.save").props.disabled, false);
  f.h.dispose();
});

test("Windows Audio keeps the two output cards and Direct endpoint without Linux controls", async () => {
  const f = await modal({ windowsPreview: true, devices: availableDevices });
  const selectorModes = nodes(f.tree()).filter(node => node.props["data-audio-mode"]).map(node => node.props["data-audio-mode"]);
  assert.deepEqual(selectorModes, ["direct", "shared"]);
  assert.equal(nodes(f.tree()).some(node => node.type?.name === "AudioSignalDiagram"), false);
  assert.equal(nodes(f.tree()).some(node => node.props["data-equalizer-toggle"]), true);
  assert.ok(nodes(f.tree()).some(node => node.type === "input" && node.props["aria-label"] === "settings.dop"));
  assert.ok(select(f.tree(), "-device"));
  f.h.dispose();
});

test("Cancel and X discard unsaved edits; reopening loads persisted configuration", async () => {
  for (const close of ["cancel", "X"]) {
    const f = await modal();
    select(f.tree(), "-buffer").props.onChange({ target: { value: "16384" } }); const tree = f.render();
    if (close === "cancel") button(tree, "settings.cancel").props.onClick();
    else find(tree, node => node.type === "button" && node.props["aria-label"] === "settings.close").props.onClick();
    assert.equal(f.calls.closed, 1); assert.equal(f.calls.save.length, 0);
    f.h.dispose();
    const reopened = await modal(); assert.equal(select(reopened.tree(), "-buffer").props.value, base.audio_buffer_size_kb); reopened.h.dispose();
  }
});

test("folders-only Save and accepted Save keep existing ownership transfer", async () => {
  const local = await modal();
  await button(local.tree(), "settings.addFolder").props.onClick(); local.render();
  await button(local.tree(), "settings.save").props.onClick();
  assert.deepEqual(local.calls.local[0].local_folders, ["/fixture", "/new-fixture"]);
  assert.equal(local.calls.save.length, 0); assert.equal(local.calls.closed, 1); local.h.dispose();
  const operation = { id: "fixture-operation", phase: "preparing", error: null };
  const accepted = await modal({ response: { status: "accepted", operation } });
  await button(accepted.tree(), "settings.save").props.onClick();
  assert.deepEqual(accepted.calls.accepted, [operation]); assert.equal(accepted.calls.saved.length, 0);
  assert.equal(accepted.calls.finished, 0); assert.equal(accepted.calls.closed, 1); accepted.h.dispose();
});

test("explicit availability request survives page changes without another request", async () => {
  const f = await modal(); const pages = component("SettingsPages");
  const request = button(f.tree(), "settings.deviceAvailability.check").props.onClick();
  f.render();
  for (const id of ["local", "plex", "audio"]) {
    button(pages.render(pageProps(f.tree())), pageKey(id)).props.onClick(); f.render();
  }
  assert.equal(f.calls.availability, 1);
  f.query.resolve([{ id: base.alsa_device, state: "available" }]); await request; await flush();
  assert.ok(nodes(f.render()).some(node => node.props.role === "status" && text(node).includes("settings.deviceAvailability.available")));
  pages.dispose(); f.h.dispose();
});

test("signal diagrams render ordered routes and clearly label a draft, without inspecting audio", () => {
  const h = component("AudioSignalDiagram");
  for (const mode of ["shared", "direct"]) {
    const tree = h.render({ mode, device: "hw:Fixture,0" });
    const markup = renderToStaticMarkup(tree);
    const labels = nodes(tree).filter(node => node.type === "li").map(text);
    assert.equal(labels.length, mode === "shared" ? 5 : 4);
    assert.ok(labels[0].includes("settings.signal.source"));
    assert.ok(labels[1].includes("settings.signal.mpd"));
    assert.ok(labels[2].includes(mode === "shared" ? "default" : "hw:Fixture,0"));
    assert.equal(markup.includes("settings.signal.system"), mode === "shared");
    assert.ok(markup.includes("settings.signal.notice"));
    assert.doesNotMatch(markup, /<(a|input|audio)\b|href=/);
    assert.equal(nodes(tree).filter(node => node.type === "button").length, mode === "shared" ? 5 : 4);
    assert.equal(find(tree, node => node.type === "details").props.open, undefined);
  }
  h.dispose();
});

test("Plex PIN polling stays mounted across page changes and is cleaned up once", async () => {
  const oldWindow = globalThis.window, oldClear = globalThis.clearInterval;
  const started = [], cleared = [];
  globalThis.window = { setInterval(callback, delay) { started.push({ callback, delay }); return 1; } };
  globalThis.clearInterval = id => cleared.push(id);
  let f, pages;
  try {
    f = await modal(); pages = component("SettingsPages");
    await button(f.tree(), "settings.connectPlex").props.onClick(); f.render();
    assert.equal(started.length, 1);
    for (const id of ["interface", "audio", "local", "plex", "audio", "plex"]) {
      button(pages.render(pageProps(f.tree())), pageKey(id)).props.onClick(); f.render();
    }
    assert.equal(f.calls.pins, 1); assert.equal(started.length, 1); assert.equal(cleared.length, 0);
    assert.ok(nodes(f.tree()).some(node => text(node).includes("settings.waitingBrowser")));
    f.h.dispose(); f = null;
    assert.deepEqual(cleared, [1]);
  } finally {
    f?.h.dispose(); pages?.dispose(); globalThis.window = oldWindow; globalThis.clearInterval = oldClear;
  }
});

test("pending Save fences duplicate submissions and disables global closing controls", async () => {
  let complete;
  const f = await modal({ save: () => new Promise(resolve => { complete = resolve; }) });
  const save = button(f.tree(), "settings.save");
  const pending = save.props.onClick(); f.render();
  await flush(); f.render(); // Direct volume consent (the prompt) precedes the backend call.
  await save.props.onClick();
  assert.equal(f.calls.save.length, 1); assert.equal(f.calls.prompts, 1);
  assert.equal(button(f.tree(), "settings.cancel").props.disabled, true);
  assert.equal(button(f.tree(), "settings.savingSettings").props.disabled, true);
  assert.equal(find(f.tree(), node => node.props["aria-label"] === "settings.close").props.disabled, true);
  complete({ status: "completed" }); await pending; f.render();
  assert.equal(f.calls.finished, 1); assert.equal(f.calls.closed, 1); f.h.dispose();
});

test("Save failure preserves sanitized diagnostics, reloads confirmed config and never announces success", async () => {
  const alerts = [], oldAlert = globalThis.alert, oldError = console.error;
  globalThis.alert = message => alerts.push(message); console.error = () => {};
  let f;
  try {
    f = await modal({ save: async () => { throw "fixture failure"; } });
    select(f.tree(), "-buffer").props.onChange({ target: { value: "32768" } }); f.render();
    await button(f.tree(), "settings.save").props.onClick(); f.render();
    assert.equal(f.calls.config, 2); assert.equal(f.calls.closed, 0); assert.equal(f.calls.saved.length, 0);
    assert.equal(f.calls.finished, 1); assert.equal(select(f.tree(), "-buffer").props.value, base.audio_buffer_size_kb);
    assert.deepEqual(alerts, ["settings.outputConfigChangeError\n\nsettings.backendReportedStep\nfixture failure"]);
  } finally { f?.h.dispose(); globalThis.alert = oldAlert; console.error = oldError; }
});

test("dialog focus trap ignores hidden pages, disabled controls and inactive tabs", async () => {
  const f = await modal(); const dialog = find(f.tree(), node => node.props.role === "dialog");
  assert.equal(dialog.props["aria-modal"], "true");
  assert.ok(nodes(f.tree()).some(node => node.type === "h2" && node.props.id === dialog.props["aria-labelledby"]));
  const focused = [];
  const control = (name, options = {}) => ({
    tabIndex: options.inactive ? -1 : 0, closest: () => options.hidden,
    hasAttribute: () => options.disabled, focus: () => focused.push(name),
  });
  const first = control("close"), last = control("save");
  dialog.props.ref.current = { querySelectorAll: () => [first, control("hidden", { hidden: true }),
    control("inactive", { inactive: true }), last, control("disabled", { disabled: true })] };
  let prevented = 0;
  document.activeElement = last;
  dialog.props.onKeyDown({ key: "Tab", shiftKey: false, preventDefault() { prevented++; } });
  document.activeElement = first;
  dialog.props.onKeyDown({ key: "Tab", shiftKey: true, preventDefault() { prevented++; } });
  assert.deepEqual(focused, ["close", "save"]); assert.equal(prevented, 2);
  document.activeElement = null; f.h.dispose();
});

const availableDevices = [base.alsa_device, "hw:Other,0", "hw:Third,0", "hw:Last,0", "null"].map(id => ({ id, name: id }));
const choose = (f, id) => { select(f.tree(), "-device").props.onChange({ target: { value: id } }); f.render(); };
const statusText = f => nodes(f.tree()).filter(node => node.props.role === "status").map(text).join(" ");

test("new enumerated physical selection checks once; opening, virtual choices and duplicate events do not probe", async () => {
  const f = await modal({ devices: availableDevices });
  assert.equal(f.calls.availability, 0); assert.ok(statusText(f).includes("settings.deviceAvailability.indeterminate"));
  choose(f, "hw:Other,0");
  assert.deepEqual(f.query.requests.map(request => request.id), ["hw:Other,0"]);
  assert.ok(statusText(f).includes("settings.deviceAvailability.checking"));
  assert.equal(button(f.tree(), "settings.save").props.disabled, true);
  choose(f, "hw:Other,0"); assert.equal(f.calls.availability, 1);
  f.query.requests[0].resolve([{ id: "hw:Other,0", state: "available" }]); await flush(); f.render();
  assert.ok(statusText(f).includes("settings.deviceAvailability.available"));
  choose(f, "null"); assert.equal(f.calls.availability, 1);
  choose(f, "hw:NotEnumerated,0"); assert.equal(f.calls.availability, 1);
  f.h.dispose();
});

test("rapid physical selection ignores stale results and requests only the latest queued endpoint", async () => {
  const f = await modal({ devices: availableDevices });
  choose(f, "hw:Other,0"); choose(f, "hw:Third,0"); choose(f, "hw:Last,0");
  assert.equal(f.calls.availability, 1);
  f.query.requests[0].resolve([{ id: "hw:Other,0", state: "busy" }]); await flush(); f.render();
  assert.deepEqual(f.query.requests.map(request => request.id), ["hw:Other,0", "hw:Last,0"]);
  assert.ok(!statusText(f).includes("settings.deviceAvailability.busy"));
  f.query.requests[1].resolve([{ id: "hw:Last,0", state: "available" }]); await flush(); f.render();
  assert.ok(statusText(f).includes("settings.deviceAvailability.available"));
  f.h.dispose();
});

test("Shared selection and closing discard pending checks; selecting the current device preserves ownership status", async () => {
  const f = await modal({ devices: availableDevices });
  choose(f, "hw:Other,0");
  modeButton(f.tree(), "shared").props.onClick(); f.render();
  f.query.requests[0].resolve([{ id: "hw:Other,0", state: "busy" }]); await flush(); f.render();
  assert.ok(!nodes(f.tree()).some(node => node.props.role === "alert" && text(node).includes("settings.deviceAvailability.busyAction")));
  modeButton(f.tree(), "direct").props.onClick(); f.render();
  assert.equal(f.query.requests[1].id, "hw:Other,0");
  choose(f, base.alsa_device);
  f.query.requests[1].resolve([{ id: "hw:Other,0", state: "busy" }]); await flush(); f.render();
  f.query.requests[2].resolve([{ id: base.alsa_device, state: "current_sonante" }]); await flush(); f.render();
  assert.ok(statusText(f).includes("settings.deviceAvailability.indeterminate"));
  assert.ok(!statusText(f).includes("settings.deviceAvailability.current_sonante"), "configuration ownership does not prove an open PCM");
  choose(f, "hw:Other,0");
  button(f.tree(), "settings.cancel").props.onClick(); f.h.dispose();
  f.query.requests[3].resolve([{ id: "hw:Other,0", state: "busy" }]); await flush();
  assert.equal(f.calls.save.length, 0); assert.equal(f.calls.closed, 1);
});

test("busy selection retries on Save and refuses only a freshly confirmed conflict", async () => {
  const f = await modal({ devices: availableDevices });
  choose(f, "hw:Other,0");
  f.query.requests[0].resolve([{ id: "hw:Other,0", state: "busy" }]); await flush(); f.render();
  assert.ok(nodes(f.tree()).some(node => node.props.role === "alert" && text(node).includes("settings.deviceAvailability.busyAction")));
  assert.equal(button(f.tree(), "settings.save").props.disabled, false, "old busy observation does not prevent a fresh check");
  const refused = button(f.tree(), "settings.save").props.onClick(); f.render();
  assert.equal(f.calls.save.length, 0); assert.equal(f.calls.started.length, 0);
  f.query.requests[1].resolve([{ id: "hw:Other,0", state: "busy" }]); await refused; await flush(); f.render();
  assert.equal(f.calls.save.length, 0); assert.equal(f.calls.started.length, 0); assert.equal(f.calls.closed, 0);
  const retry = button(f.tree(), "settings.save").props.onClick(); f.render();
  f.query.requests[2].resolve([{ id: "hw:Other,0", state: "available" }]); await retry; await flush(); f.render();
  assert.equal(f.calls.save.length, 1); assert.equal(f.calls.save[0].alsa_device, "hw:Other,0");
  assert.deepEqual(f.calls.started, [true]); f.h.dispose();
});

test("Shared to Direct does not reject the current shared owner before Sonante releases its route", async () => {
  const sharedConfig = { ...base, audio_output_type: "pipewire" };
  const f = await modal({ config: sharedConfig, devices: availableDevices });
  modeButton(f.tree(), "direct").props.onClick();
  f.render();
  assert.equal(f.query.requests.length, 1, "the UI may show a momentary availability observation");
  f.query.requests[0].resolve([{ id: base.alsa_device, state: "busy" }]); await flush(); f.render();
  assert.ok(nodes(f.tree()).some(node => node.props.role === "alert" && text(node).includes("settings.deviceAvailability.busyAfterRelease")));
  const save = button(f.tree(), "settings.save").props.onClick();
  await save; await flush(); f.render();
  assert.equal(f.calls.availability, 1, "Save does not repeat the pre-release open probe");
  assert.equal(f.calls.save.length, 1, "the backend owns the serialized release-then-acquire attempt");
  assert.equal(f.calls.save[0].audio_output_type, "alsa");
  assert.deepEqual(f.calls.started, [true]);
  f.h.dispose();
});

test("stale busy recheck during Save cannot authorize an outdated device choice", async () => {
  const f = await modal({ devices: availableDevices });
  choose(f, "hw:Other,0"); f.query.requests[0].resolve([{ id: "hw:Other,0", state: "busy" }]); await flush(); f.render();
  const save = button(f.tree(), "settings.save").props.onClick(); f.render();
  choose(f, "hw:Third,0"); await save;
  f.query.requests[1].resolve([{ id: "hw:Other,0", state: "available" }]); await flush(); f.render();
  assert.equal(f.calls.save.length, 0); assert.equal(f.calls.started.length, 0);
  f.query.requests[2].resolve([{ id: "hw:Third,0", state: "available" }]); await flush(); f.render();
  assert.equal(select(f.tree(), "-device").props.value, "hw:Third,0"); f.h.dispose();
});

test("an indeterminate check does not block Save and busy results never block edits to the current endpoint", async () => {
  for (const state of ["indeterminate", "current_sonante"]) {
    const f = await modal({ devices: availableDevices });
    choose(f, "hw:Other,0"); f.query.requests[0].resolve([{ id: "hw:Other,0", state }]); await flush(); f.render();
    await button(f.tree(), "settings.save").props.onClick();
    assert.equal(f.calls.save.length, 1, "the mandatory backend preflight remains authoritative"); f.h.dispose();
  }
  const f = await modal();
  button(f.tree(), "settings.deviceAvailability.check").props.onClick();
  f.query.requests[0].resolve([{ id: base.alsa_device, state: "busy" }]); await flush(); f.render();
  select(f.tree(), "-buffer").props.onChange({ target: { value: "32768" } }); f.render();
  await button(f.tree(), "settings.save").props.onClick();
  assert.equal(f.calls.availability, 1); assert.equal(f.calls.save.length, 1); f.h.dispose();
});

test("diagram stages are keyboard-native buttons; descriptions and collapsed details follow the draft route", () => {
  const h = component("AudioSignalDiagram"); const shared = { mode: "shared", device: "hw:Fixture,0" };
  let tree = h.render(shared);
  assert.ok(text(find(tree, node => node.props.role === "status")).includes("settings.signal.inspect"));
  const stage = button(tree, "settings.signal.system");
  assert.equal(stage.props.type, "button"); assert.equal(stage.props.tabIndex, undefined);
  stage.props.onClick(); tree = h.render(shared);
  assert.equal(button(tree, "settings.signal.system").props["aria-pressed"], true);
  assert.equal(button(tree, "settings.signal.system").props["aria-describedby"], find(tree, node => node.props.role === "status").props.id);
  assert.ok(text(find(tree, node => node.props.role === "status")).includes("settings.signal.systemDescription"));
  tree = h.render({ ...shared, mode: "direct" });
  assert.ok(text(find(tree, node => node.props.role === "status")).includes("settings.signal.inspect"));
  const alsa = find(tree, node => node.type === "button" && text(node).includes("settings.signal.alsa"));
  alsa.props.onClick(); tree = h.render({ ...shared, mode: "direct" });
  assert.ok(text(find(tree, node => node.props.role === "status")).includes("settings.signal.alsaDirect"));
  tree = h.render(shared);
  assert.ok(text(find(tree, node => node.props.role === "status")).includes("settings.signal.alsaShared"));
  const details = find(tree, node => node.type === "details");
  assert.equal(details.props.open, undefined); assert.equal(nodes(details).filter(node => node.type === "summary").length, 1);
  assert.ok(text(details).includes("settings.signal.notice")); h.dispose();
});

test("long processing/buffer explanations are collapsed while controls and urgent incompatibilities remain visible", async () => {
  const f = await modal();
  const audio = pageProps(f.tree()).audio;
  assert.equal(nodes(audio).filter(node => node.type === "details").length, 2);
  for (const details of nodes(audio).filter(node => node.type === "details")) assert.equal(details.props.open, undefined);
  assert.ok(nodes(audio).filter(node => node.type === "details").some(node => text(node).includes("settings.processingNotice")));
  assert.ok(nodes(audio).filter(node => node.type === "details").some(node => text(node).includes("settings.bufferNotice")));
  modeButton(f.tree(), "shared").props.onClick(); f.render();
  assert.ok(text(pageProps(f.tree()).audio).includes("settings.dopOnlyDirect"));
  assert.equal(find(f.tree(), node => node.type === "input" && node.props["aria-label"] === "settings.dop").props.disabled, true);
  assert.ok(nodes(f.tree()).some(node => node.props.role === "status" && text(node).includes("settings.audioChangeNotice")));
  f.h.dispose();
});


test("first-run configuration is not presented as a PCM already owned by Sonante", async () => {
  const f = await modal({ config: { ...base, first_run: true } });
  assert.equal(f.calls.availability, 0);
  assert.ok(statusText(f).includes("settings.deviceAvailability.indeterminate"));
  assert.ok(!statusText(f).includes("settings.deviceAvailability.current_sonante"));
  f.h.dispose();
});

test("Sonante names the first interactive diagram stage in both languages", () => {
  for (const language of ["en", "pt-BR"]) {
    const resources = JSON.parse(readFileSync(new URL(`../locales/${language}.json`, import.meta.url), "utf8"));
    const translate = key => key.split(".").reduce((value, part) => value?.[part], resources);
    const h = component("AudioSignalDiagram", {
      "react-i18next": { useTranslation: () => ({ t: translate }) },
    });
    for (const mode of ["shared", "direct"]) {
      const props = { mode, device: base.alsa_device };
      let tree = h.render(props);
      const stage = button(tree, "Sonante");
      assert.equal(nodes(stage).find(node => node.type === icons.Music2).props.size, 24);
      stage.props.onClick(); tree = h.render(props);
      assert.equal(button(tree, "Sonante").props["aria-pressed"], true);
      assert.equal(text(find(tree, node => node.props.role === "status")), resources.settings.signal.sourceDescription);
      assert.match(resources.settings.signal.sourceDescription, /Sonante.*Local.*Plex/);
    }
    h.dispose();
  }
});

const modeButton = (tree, mode) => find(tree, node => node.type === "button" && node.props["data-audio-mode"] === ({ pipewire: "shared", alsa: "direct" }[mode] ?? mode));

test("only an explicit Shared to Direct transition checks the previously selected enumerated DAC once", async () => {
  const f = await modal({ config: { ...base, audio_output_type: "pipewire" }, devices: availableDevices });
  assert.equal(f.calls.availability, 0, "opening Preferences never queries availability");
  modeButton(f.tree(), "shared").props.onClick(); f.render();
  assert.equal(f.calls.availability, 0);
  modeButton(f.tree(), "direct").props.onClick(); f.render();
  assert.deepEqual(f.query.requests.map(request => request.id), [base.alsa_device]);
  modeButton(f.tree(), "direct").props.onClick(); f.render();
  assert.equal(f.calls.availability, 1, "clicking the already selected mode is not another transition");
  f.query.requests[0].resolve([{ id: base.alsa_device, state: "available" }]); await flush(); f.render();
  assert.ok(statusText(f).includes("settings.deviceAvailability.available"));
  f.h.dispose();
});

test("returning to Direct never contextually queries Sonante's current DAC or unenumerated/virtual endpoints", async () => {
  for (const config of [base, { ...base, audio_output_type: "pipewire", alsa_device: "null" },
    { ...base, audio_output_type: "pipewire", alsa_device: "hw:NotEnumerated,0" }]) {
    const f = await modal({ config, devices: availableDevices });
    modeButton(f.tree(), "shared").props.onClick(); f.render();
    modeButton(f.tree(), "direct").props.onClick(); f.render();
    select(f.tree(), "-device").props.onFocus(); f.render();
    assert.equal(f.calls.availability, 0); f.h.dispose();
  }
});

test("a fresh selector focus refreshes a busy observation once for mouse or keyboard, keeping manual retry", async () => {
  for (const input of ["mouse", "keyboard"]) {
    const f = await modal({ devices: availableDevices });
    choose(f, "hw:Other,0");
    f.query.requests[0].resolve([{ id: "hw:Other,0", state: "busy" }]); await flush(); f.render();
    const device = select(f.tree(), "-device");
    assert.equal(device.props.onMouseDown, undefined);
    assert.equal(device.props.onKeyDown, undefined, "no fragile popup-open gesture combination");
    device.props.onFocus({ input });
    device.props.onFocus({ input }); // Even repeated delivery before a render shares the pending IPC.
    f.render();
    assert.equal(f.calls.availability, 2);
    assert.ok(statusText(f).includes("settings.deviceAvailability.checking"));
    assert.equal(button(f.tree(), "settings.deviceAvailability.check").props.disabled, true);
    f.query.requests[1].resolve([{ id: "hw:Other,0", state: "available" }]); await flush(); f.render();
    assert.ok(statusText(f).includes("settings.deviceAvailability.available"));
    assert.ok(!nodes(f.tree()).some(node => node.props.role === "alert" && text(node).includes("settings.deviceAvailability.busyAction")));
    select(f.tree(), "-device").props.onFocus(); f.render();
    assert.equal(f.calls.availability, 2, "focus with an available/unknown/current status does not query");
    button(f.tree(), "settings.deviceAvailability.check").props.onClick(); f.render();
    assert.equal(f.calls.availability, 3); f.h.dispose();
    f.query.requests[2].resolve([{ id: "hw:Other,0", state: "available" }]); await flush();
  }
});

test("mode/focus contextual requests remain serialized, discard late results, and cannot interfere with Save", async () => {
  const f = await modal({ config: { ...base, audio_output_type: "pipewire" }, devices: availableDevices });
  modeButton(f.tree(), "direct").props.onClick(); f.render();
  modeButton(f.tree(), "shared").props.onClick(); f.render();
  modeButton(f.tree(), "direct").props.onClick(); f.render();
  choose(f, "hw:Other,0");
  assert.equal(f.calls.availability, 1);
  f.query.requests[0].resolve([{ id: base.alsa_device, state: "busy" }]); await flush(); f.render();
  assert.deepEqual(f.query.requests.map(request => request.id), [base.alsa_device, "hw:Other,0"]);
  f.query.requests[1].resolve([{ id: "hw:Other,0", state: "busy" }]); await flush(); f.render();
  const save = button(f.tree(), "settings.save").props.onClick(); f.render();
  select(f.tree(), "-device").props.onFocus();
  modeButton(f.tree(), "direct").props.onClick(); f.render();
  assert.equal(f.calls.availability, 2, "a Shared to Direct transition never opens a second PCM before releasing Shared");
  await save; await flush(); f.render();
  assert.equal(f.calls.save.length, 1); f.h.dispose();
});

test("compact availability uses short status text and a decorative icon without duplicating status in the selector", async () => {
  for (const [state, displayed] of [["available", "available"], ["busy", "busy"],
    ["indeterminate", "indeterminate"], ["current_sonante", "indeterminate"]]) {
    const f = await modal({ devices: availableDevices });
    choose(f, "hw:Other,0");
    let status = find(f.tree(), node => node.props.role === "status" && text(node).includes("settings.deviceAvailability.checking"));
    assert.equal(status.props["aria-live"], "polite");
    assert.equal(nodes(status).find(node => node.type === icons.LoaderCircle).props["aria-hidden"], "true");
    f.query.requests[0].resolve([{ id: "hw:Other,0", state }]); await flush(); f.render();
    status = find(f.tree(), node => node.props.role === "status" && text(node) === `settings.deviceAvailability.${displayed}`);
    assert.equal(nodes(status).filter(node => node.props["aria-hidden"] === "true").length, 1);
    const optionText = nodes(select(f.tree(), "-device")).filter(node => node.type === "option").map(text);
    assert.deepEqual(optionText, availableDevices.map(device => device.name));
    assert.equal(select(f.tree(), "-device").props.value, "hw:Other,0", "selecting the draft does not apply it");
    assert.equal(f.calls.save.length, 0); f.h.dispose();
  }
});

test("help is collapsed, keyboard-native and labelled; toggling it never queries or saves", async () => {
  const f = await modal();
  const help = () => find(f.tree(), node => node.type === "button" && node.props["aria-label"] === "settings.deviceAvailability.helpLabel");
  const panel = () => find(f.tree(), node => node.props.id === help().props["aria-controls"]);
  assert.equal(help().props.type, "button");
  assert.equal(help().props.tabIndex, undefined, "native button participates in keyboard focus");
  assert.equal(help().props.title, help().props["aria-label"]);
  assert.equal(help().props["aria-expanded"], false); assert.equal(panel().props.hidden, true);
  assert.equal(nodes(help()).find(node => node.type === icons.CircleHelp).props["aria-hidden"], "true");
  for (const key of ["helpObservation", "helpShared", "helpBusy", "helpLimits"]) {
    assert.ok(text(panel()).includes(`settings.deviceAvailability.${key}`));
  }
  help().props.onClick(); f.render();
  assert.equal(help().props["aria-expanded"], true); assert.equal(panel().props.hidden, false);
  help().props.onClick(); f.render();
  assert.equal(help().props["aria-expanded"], false); assert.equal(panel().props.hidden, true);
  assert.equal(f.calls.availability, 0); assert.equal(f.calls.save.length, 0); f.h.dispose();
});

test("inconclusive reads and configured ownership cannot claim that MPD is using the PCM", async () => {
  const f = await modal({ devices: availableDevices });
  assert.ok(statusText(f).includes("settings.deviceAvailability.indeterminate"));
  assert.ok(!statusText(f).includes("settings.deviceAvailability.current_sonante"));
  assert.equal(f.calls.availability, 0);
  choose(f, "hw:Other,0");
  f.query.requests[0].reject(new Error("private raw ALSA diagnostic")); await flush(); f.render();
  assert.ok(statusText(f).includes("settings.deviceAvailability.indeterminate"));
  assert.ok(!text(f.tree()).includes("private raw ALSA diagnostic"));
  const pages = component("SettingsPages");
  for (const id of ["local", "plex", "audio"]) {
    button(pages.render(pageProps(f.tree())), pageKey(id)).props.onClick(); f.render();
  }
  assert.equal(f.calls.availability, 1); pages.dispose(); f.h.dispose();
});

test("busy Shared owner stays visible with collapsed help while Save delegates release and acquisition to the backend", async () => {
  const f = await modal({ config: { ...base, audio_output_type: "pipewire" }, devices: availableDevices });
  modeButton(f.tree(), "direct").props.onClick(); f.render();
  f.query.requests[0].resolve([{ id: base.alsa_device, state: "busy" }]); await flush(); f.render();
  const conflict = () => find(f.tree(), node => node.props.role === "alert" && text(node) === "settings.deviceAvailability.busyAfterRelease");
  assert.equal(conflict().props.hidden, undefined);
  assert.equal(select(f.tree(), "-device").props.value, base.alsa_device);
  const help = find(f.tree(), node => node.type === "button" && node.props["aria-label"] === "settings.deviceAvailability.helpLabel");
  assert.equal(find(f.tree(), node => node.props.id === help.props["aria-controls"]).props.hidden, true);
  button(f.tree(), "settings.deviceAvailability.check").props.onClick(); f.render();
  assert.equal(f.calls.availability, 2);
  f.query.requests[1].resolve([{ id: base.alsa_device, state: "busy" }]); await flush(); f.render();
  const save = button(f.tree(), "settings.save").props.onClick(); f.render();
  await save; await flush(); f.render();
  assert.equal(f.calls.save.length, 1); assert.equal(f.calls.availability, 2);
  assert.deepEqual(f.calls.started, [true]);
  assert.equal(f.calls.save[0].audio_output_type, "alsa");
  f.h.dispose();
});

test("overlap refusal in Settings retains the proposal and shows translated feedback", async () => {
  const alerts = [], oldAlert = globalThis.alert, oldError = console.error;
  globalThis.alert = message => alerts.push(message); console.error = () => {};
  let f;
  try {
    const draft = { ...base, first_run: true, local_folders: ["/music", "/music/reggae"] };
    f = await modal({ config: { ...base, first_run: true },
      props: { initialPage: "local", initialDraft: draft, initialFolderOverlap: true },
      save: async () => { throw "LOCAL_SOURCE_NEW_OVERLAP"; } });
    assert.ok(nodes(f.tree()).some(node => node.props.role === "alert" && text(node).includes("settings.localFolderOverlap")));
    select(f.tree(), "-buffer").props.onChange({ target: { value: "32768" } }); f.render();
    await button(f.tree(), "settings.save").props.onClick(); f.render();
    assert.equal(f.calls.config, 1, "no confirmed-config reload discards this refused draft");
    assert.equal(f.calls.closed, 0); assert.equal(f.calls.saved.length, 0);
    assert.equal(select(f.tree(), "-buffer").props.value, 32768);
    assert.deepEqual(f.calls.save[0].local_folders, draft.local_folders);
    assert.deepEqual(alerts, ["settings.localFolderOverlap"]);
  } finally { f?.h.dispose(); globalThis.alert = oldAlert; console.error = oldError; }
});

test("initial page survives config loading, tab selection survives rerenders, and all panels remain mounted", async () => {
  for (const initialPage of [undefined, "interface", "local", "plex"]) {
    const f = await modal({ props: { initialPage } });
    assert.equal(pageProps(f.tree()).initialPage, initialPage, "forwarded after async config load");
    const pages = component("SettingsPages");
    let tree = pages.render(pageProps(f.tree()));
    const check = expected => {
      const tabs = nodes(tree).filter(node => node.props.role === "tab");
      const panels = nodes(tree).filter(node => node.props.role === "tabpanel");
      assert.equal(tabs.length, 6); assert.equal(panels.length, 6);
      for (let i = 0; i < tabs.length; i++) {
        const active = tabs[i].props.id.endsWith(`-tab-${expected}`);
        assert.equal(tabs[i].props["aria-selected"], active);
        assert.equal(tabs[i].props.tabIndex, active ? 0 : -1);
        assert.equal(panels[i].props.hidden, !active);
        assert.equal(tabs[i].props["aria-controls"], panels[i].props.id);
        assert.equal(panels[i].props["aria-labelledby"], tabs[i].props.id);
      }
    };
    check(!initialPage ? "interface" : ["local", "plex", "navidrome"].includes(initialPage) ? "sources" : initialPage);
    const retained = nodes(tree).filter(node => node.props.role === "tabpanel").map(node => node.props.children[1]);
    button(tree, "settings.pages.audio").props.onClick();
    tree = pages.render(pageProps(f.tree())); check("audio");
    assert.deepEqual(nodes(tree).filter(node => node.props.role === "tabpanel").map(node => node.props.children[1]), retained);
    select(f.tree(), "-buffer").props.onChange({ target: { value: "32768" } });
    f.render(); tree = pages.render(pageProps(f.tree())); check("audio");
    tree = pages.render({ ...pageProps(f.tree()), initialPage: "plex" }); check("audio");
    assert.equal(select(f.tree(), "-buffer").props.value, 32768);
    pages.dispose(); f.h.dispose();
  }
});


test("local library offers one explicit incremental check and no full-rescan action", async () => {
  const f = await modal();
  const tree = f.tree();
  assert.equal(nodes(tree).filter(node => node.type === "button" && node.props.title === "settings.checkNew").length, 1);
  assert.equal(nodes(tree).filter(node => node.type === "button" && node.props.title === "settings.fullRescan").length, 0);
  const action = nodes(tree).find(node => node.type === "button" && node.props.title === "settings.checkNew");
  await action.props.onClick(); f.render();
  assert.equal(f.calls.scans, 1);
  assert.equal(f.calls.save.length, 0);
  f.h.dispose();
});

test('local Settings keeps the all-folder check and omits the technical coverage panel',()=>{
 const text=readFileSync(new URL('../components/SettingsModal.tsx',import.meta.url),'utf8');
 assert.doesNotMatch(text,/LocalIndexCoverageStatus/);
 assert.match(text,/audioService\.checkLocalLibrary/);
 assert.match(text,/t\("settings\.checkNew"\)/);
});


test("source switches save without restarting audio, changing folders or deleting credentials", async () => {
  const config={...base, plex_token:'fixture-token'}; const f=await modal({config});
  const panel=pageProps(f.tree()).sources;
  panel.props.onChange(musicSources.withSourceEnabled(config,'plex',false));f.render();
  await button(f.tree(),'settings.save').props.onClick();
  assert.equal(f.calls.save.length,1);assert.equal(f.calls.save[0].sources.plex,false);
  assert.equal(f.calls.save[0].plex_token,config.plex_token);assert.deepEqual(f.calls.save[0].local_folders,config.local_folders);
  assert.deepEqual(f.calls.started,[false]);assert.equal(f.calls.scans,0);assert.equal(f.calls.local.length,0);f.h.dispose();
});
test("refusing to disable a queued source preserves its complete settings draft and playback", async () => {
  const alerts=[]; const previous=globalThis.alert;globalThis.alert=message=>alerts.push(message);
  const f=await modal({save:async()=>{throw 'SOURCE_IN_QUEUE';}});
  try{const draft=musicSources.withSourceEnabled(base,'local',false);pageProps(f.tree()).sources.props.onChange(draft);f.render();
    await button(f.tree(),'settings.save').props.onClick();f.render();
    assert.deepEqual(alerts,['sources.inQueue']);assert.equal(f.calls.closed,0);assert.equal(f.calls.config,1);
    assert.equal(pageProps(f.tree()).sources.props.config.sources.local,false);assert.equal(f.calls.scans,0);
  }finally{f.h.dispose();globalThis.alert=previous;}
});




test("SQLite experimental settings expose writable audio without triggering provider discovery", async () => {
  const config = { ...base, audio_output_type: "pipewire", alsa_device: "hw:CARD=K17,DEV=0" };
  const sqliteCalls = [];
  const sqliteSources = [{ id: 11, displayName: "Fixture NAS", generation: 8, trackCount: 26 }];
  const f = await modal({ config, devices: [{ id: config.alsa_device, name: "K17" }], props: { sqliteExperimental: true, sqliteSources, sqliteIndexing: false,
    onSqliteAddFolder: () => sqliteCalls.push("add"), onSqliteVerifySource: async id => { sqliteCalls.push(["verify", id]); return false; },
    onSqliteReindexSource: async id => sqliteCalls.push(["reindex", id]), onSqliteRemoveSource: async id => sqliteCalls.push(["remove", id]) } });
  const pages = pageProps(f.tree());
  assert.equal(pages.readOnly, false);
  assert.equal(pages.disabledPages, undefined);
  const sourceSettings = find(f.tree(), node => node.type?.name === "SqliteSourcesSettings");
  assert.deepEqual(sourceSettings.props.sources, sqliteSources);
  sourceSettings.props.onAddFolder();
  await sourceSettings.props.onVerify("sqlite-11");
  await sourceSettings.props.onReindex("sqlite-11");
  await sourceSettings.props.onRemove("sqlite-11");
  assert.deepEqual(sqliteCalls, ["add", ["verify", "sqlite-11"], ["reindex", "sqlite-11"], ["remove", "sqlite-11"]]);
  assert.doesNotMatch(text(f.tree()), /sqliteLibrary\.profileAudioSettings/);
  assert.doesNotMatch(source("SettingsModal"), /profileAudioSettings/);
  assert.equal(f.calls.devices, 1);
  const direct = find(f.tree(), node => node.type === "button" && node.props["aria-pressed"] === false);
  assert.equal(direct.props.disabled, false);
  direct.props.onClick(); f.render();
  button(f.tree(), "settings.save").props.onClick(); await flush(); f.render();
  assert.equal(f.calls.save.length, 1);
  assert.equal(f.calls.save[0].audio_output_type, "alsa");
  assert.equal(f.calls.pins, 0);
  assert.equal(f.calls.servers, 0);
  assert.equal(f.calls.availability, 1, "only the selected enumerated Direct device is checked");
  f.h.dispose();
});

test("SQLite profile exposes original service controls regardless of legacy preferences", async () => {
  const config = { ...base, usage_mode: "simple", experimental_features: false };
  const f = await modal({ config, props: { sqliteExperimental: true } });
  const network = pageProps(f.tree()).network;
  assert.ok(find(network, node => node.type?.name === "UpnpSetting"));
  assert.ok(find(network, node => node.type?.name === "RemoteControlSetting"));
  assert.ok(find(network, node => node.type?.name === "ScrobblingSetting"));
  assert.equal(f.calls.servers, 0, "mounting service settings must not discover providers or talk to the network");
  f.h.dispose();
});

test("SQLite null-output profile keeps network restrictions in the Network category", async () => {
  const config = { ...base, usage_mode: "simple", experimental_features: false };
  const f = await modal({ config, nullOutputTestMode: true, props: { sqliteExperimental: true } });
  const network = pageProps(f.tree()).network;
  assert.equal(nodes(network).some(node => ["UpnpSetting", "RemoteControlSetting", "ScrobblingSetting"].includes(node.type?.name)), false);
  assert.match(text(network), /sqliteLibrary\.nullOutputServicesUnavailable/);
  assert.equal(f.calls.servers, 0);
  f.h.dispose();
});

test("interface language and usage mode are the Interface settings; appearance has its own page under it", async () => {
  const f = await modal();
  const pages = pageProps(f.tree());
  const primarySettings = React.Children.toArray(pages.interfacePage.props.children)[0];
  assert.equal(primarySettings.props["data-settings-interface-primary"], true);
  assert.match(primarySettings.props.className, /settings-section-list/);
  const [presentation, ...sections] = React.Children.toArray(primarySettings.props.children);
  assert.equal(presentation.props["data-settings-interface-mode"], true, "the presentation is the first choice of the page");
  assert.deepEqual(sections.map(section => section.type === "fieldset" ? "language" : section.type.name), ["language", undefined, "AutostartPreference", "KeepScreenOnPreference", "UpdateCheckPreference"]);
  assert.equal(pages.appearance.type.name, "AppearanceSetting");
  assert.match(sections[0].props.className, /settings-section/);
  const languageBlock = sections[0];
  assert.equal(text(languageBlock), "settings.languagePortuguês (Brasil)English (US)");
  assert.equal(languageBlock.props.children[0].props.className, "settings-section-title");
  const choices = nodes(languageBlock).filter(node => node.type === "button");
  assert.deepEqual(choices.map(text), ["Português (Brasil)", "English (US)"]);
  assert.ok(choices.every(choice => /min-h-10/.test(choice.props.className)));
  assert.match(languageBlock.props.children[1].props.className, /grid-cols-1.*sm:grid-cols-2/);
  assert.equal(nodes(pages.interfacePage).filter(node => node.type === "legend" && text(node) === "settings.language").length, 1);
  assert.equal([...nodes(pages.appearance), ...nodes(pages.audio), ...nodes(pages.sources), ...nodes(pages.network), ...nodes(pages.experimental)].some(node => node.type === "legend" && text(node) === "settings.language"), false);
  assert.equal(Object.hasOwn(pages, "general"), false);
  f.h.dispose();
});

test("Desktop and Appliance presentation preference stays independent of playback settings", async () => {
  const changes = [];
  const f = await modal({ props: { interfaceMode: "desktop", onInterfaceModeChange: mode => changes.push(mode) } });
  const section = find(f.tree(), node => node.props["data-settings-interface-mode"] === true);
  const radios = nodes(section).filter(node => node.type === "input" && node.props.type === "radio");
  assert.deepEqual(radios.map(node => node.props.value), ["desktop", "appliance"]);
  assert.equal(radios[0].props.checked, true);
  assert.equal(radios[1].props.checked, false);
  radios[1].props.onChange();
  assert.deepEqual(changes, ["appliance"]);
  assert.equal(f.calls.save.length, 0);
  assert.equal(f.calls.started.length, 0);
  f.h.dispose();
});

test("null-output test mode disables physical route and device actions", async () => {
  const f = await modal({ nullOutputTestMode: true, props: { sqliteExperimental: true } });
  assert.match(text(f.tree()), /sqliteLibrary\.nullOutputTestSettings/);
  const routes = nodes(f.tree()).filter(node => node.type === "button" && Object.hasOwn(node.props, "aria-pressed"));
  assert.equal(routes.length, 2);
  assert.ok(routes.every(route => route.props.disabled === true));
  assert.equal(find(f.tree(), node => node.props.role === "switch").props.disabled, true);
  assert.equal(select(f.tree(), "device").props.disabled, true);
  assert.equal(f.calls.availability, 0);
  f.h.dispose();
});


test("legacy Simple preferences expose network controls without saving or changing audio", async () => {
  const config = { ...base, usage_mode: "simple", experimental_features: false };
  const f = await modal({ config });
  const pages = pageProps(f.tree());
  assert.ok(find(pages.network, node => node.type?.name === "RemoteControlSetting"));
  assert.ok(find(pages.network, node => node.type?.name === "UpnpSetting"));
  assert.equal(nodes(f.tree()).some(node => ["UsageModeSetting", "ExperimentalFeaturesSetting"].includes(node.type?.name)), false);
  assert.equal(f.calls.save.length, 0);
  f.h.dispose();
});

test("equipment name uses ordinary Preferences Save without changing audio or sources", async () => {
  const config = { ...base, equipment_name: "Sala", audio_output_type: "alsa",
    direct_volume_choice: { version: 1, endpoint: base.alsa_device, dop_enabled: false } };
  const f = await modal({ config });
  const field = () => find(pageProps(f.tree()).interfacePage, node => node.type === "input" && node.props.placeholder === "Sonante");
  assert.equal(field().props.value, "Sala");
  field().props.onChange({ target: { value: "Escritório" } });
  f.render();
  assert.equal(f.calls.save.length, 0);
  await button(f.tree(), "settings.save").props.onClick();
  assert.deepEqual(f.calls.save, [{ ...config, equipment_name: "Escritório" }]);
  assert.deepEqual(f.calls.started, [false]);
  f.h.dispose();
});

// AUDIO-RELIABILITY-02 — observed on the Orange Pi: Velvet unplugged, E70 ESS present, saved route Shared EQ
// with direct_volume_choice null. Gravar called App.onSaveStarted, whose audio-restart screen unmounted the
// dialog presenter before the Direct volume consent was shown. The prompt was cancelled silently, save_config
// was never invoked and the modal reset with the draft lost.
const velvet = "hw:CARD=Velvet,DEV=0";
const presentDevices = [
  { id: "hw:CARD=E70,DEV=0", name: "E70 — DAC USB (hw:CARD=E70,DEV=0)" },
  { id: "hw:CARD=rockchipes8388,DEV=0", name: "rockchip,es8388 — onboard (hw:CARD=rockchipes8388,DEV=0)" },
];
for (const target of presentDevices) {
  test(`Shared EQ with the saved DAC unplugged saves Direct on ${target.id} through the normal Save`, async () => {
    const order = [];
    const config = { ...base, audio_output_type: "pipewire", alsa_device: velvet, direct_volume_choice: null };
    const f = await modal({
      config, devices: presentDevices,
      props: { coordinatedAudio: { confirmed: "equalizer", busy: false, error: null, config, request() {} },
        onSaveStarted(restart) { order.push("started"); f.calls.started.push(restart); return true; } },
      appUnmountsOnRestart: true,
    });
    modeButton(f.tree(), "direct").props.onClick(); await flush(); f.render();
    select(f.tree(), "-device").props.onChange({ target: { value: target.id } });
    let tree = f.render();
    f.query.requests.at(-1).resolve([{ id: target.id, state: "available" }]); await flush(); tree = f.render();
    assert.equal(button(tree, "settings.save").props.disabled, false);
    // The same Direct volume confirmation protection applies; it is asked once, before the App leaves this screen.
    const unsubscribed = directVolumePrompt.subscribeDirectVolumeChoicePrompt(() => {
      if (directVolumePrompt.getDirectVolumeChoicePromptSnapshot().open) order.push("prompt");
    });
    const save = button(tree, "settings.save").props.onClick(); f.render();
    await save; await flush(); f.render(); unsubscribed();
    assert.deepEqual(order, ["prompt", "started"], "consent is requested while the presenter is still mounted");
    assert.equal(f.calls.prompts, 1);
    assert.equal(f.calls.save.length, 1, "save_config is reached");
    assert.equal(f.calls.save[0].audio_output_type, "alsa");
    assert.equal(f.calls.save[0].alsa_device, target.id);
    assert.deepEqual(f.calls.save[0].direct_volume_choice, { version: 1, endpoint: target.id, dop_enabled: base.dop_enabled });
    assert.deepEqual(f.calls.started, [true]);
    assert.equal(f.calls.closed, 1); assert.equal(f.calls.finished, 1);
    f.h.dispose();
  });
}

test("declining the Direct volume confirmation changes nothing, keeps the draft and allows another attempt", async () => {
  const config = { ...base, audio_output_type: "pipewire", alsa_device: velvet, direct_volume_choice: null };
  const f = await modal({ config, devices: presentDevices, consent: false,
    props: { coordinatedAudio: { confirmed: "equalizer", busy: false, error: null, config, request() {} } } });
  modeButton(f.tree(), "direct").props.onClick(); await flush(); f.render();
  select(f.tree(), "-device").props.onChange({ target: { value: presentDevices[0].id } });
  f.render(); f.query.requests.at(-1).resolve([{ id: presentDevices[0].id, state: "available" }]); await flush(); f.render();
  await button(f.tree(), "settings.save").props.onClick(); await flush(); const tree = f.render();
  assert.equal(f.calls.prompts, 1);
  assert.deepEqual(f.calls.started, [], "no restart screen, no effects");
  assert.equal(f.calls.save.length, 0);
  assert.equal(f.calls.closed, 0); assert.equal(f.calls.finished, 0);
  assert.equal(select(tree, "-device").props.value, presentDevices[0].id, "the chosen DAC remains in the draft");
  assert.equal(button(tree, "settings.save").props.disabled, false);
  await button(tree, "settings.save").props.onClick(); await flush();
  assert.equal(f.calls.prompts, 2, "Save can be retried; it is not left fenced");
  f.h.dispose();
});

// AUDIO-RELIABILITY-03 R1 — the App shell must stay mounted during an output Save.
// The real expressions are extracted from App.tsx so the test fails if the gate there changes.
const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
function appNode(match) {
  const ast = ts.createSourceFile("App.tsx", appSource, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let found; (function visit(n) { if (!found && match(n)) found = n; ts.forEachChild(n, visit); })(ast);
  assert.ok(found, "App.tsx fragment exists"); return found;
}
const declaration = name => appNode(n => ts.isVariableDeclaration(n) && n.name.getText() === name).initializer.getText();
const js = code => ts.transpileModule(code, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
const evaluate = (expression, scope) => new Function(...Object.keys(scope), `${js(`const result = (${expression});`)}\nreturn result;`)(...Object.values(scope));
const latchIf = appNode(n => ts.isIfStatement(n) && n.getText().includes("setAudioStartupLatched(true)")).getText();
const startupMod = await import("./audioStartup.ts");
function appShell(initial = {}) {
  const s = { health: "starting", latched: false, config: { first_run: false }, retrying: false, savePhase: null, audioModeRequest: null, route: null, ...initial };
  const scope = () => ({ audioStartupLatched: s.latched, mpdHealth: { state: s.health }, config: s.config, bootstrapError: null,
    startupRetryRef: { current: s.retrying }, configSavePhase: s.savePhase, audioModeRequest: s.audioModeRequest, playbackStatus: { audio_route: s.route },
    audioStartupSettled: startupMod.audioStartupSettled, awaitingAudioStartupScreen: startupMod.awaitingAudioStartup,
    setAudioStartupLatched: v => { s.latched = v; } });
  return Object.assign(s, {
    // One App render: the render-phase latch, then the early-return gate.
    screen() {
      new Function(...Object.keys(scope()), js(latchIf))(...Object.values(scope()));
      return evaluate(declaration("awaitingAudioStartup"), scope()) ? "startup" : "app";
    },
    transitioning() { return evaluate(declaration("audioModeTransitioning"), scope()); },
  });
}

test("App keeps the real startup screen, then never returns to it for later 'starting' values", () => {
  const app = appShell();
  assert.equal(app.screen(), "startup", "real startup");
  app.health = "available"; assert.equal(app.screen(), "app");
  app.health = "starting"; assert.equal(app.screen(), "app", "invalidateStatusRequests during a Save");
  app.health = "starting"; assert.equal(app.screen(), "app", "a late status response that still says starting");
  app.health = "unavailable"; assert.equal(app.screen(), "app");
  assert.equal(app.health, "unavailable", "an unavailable engine stays visible as unavailable");
});

test("first-run completion still shows the startup screen for the real first engine start", () => {
  const app = appShell({ config: { first_run: true }, health: "unavailable" });
  assert.equal(app.screen(), "app", "wizard is rendered by its own branch");
  assert.equal(app.latched, false, "first run does not latch");
  app.config = { first_run: false }; app.health = "starting";
  assert.equal(app.screen(), "startup");
});

test("an output Save is an audio transition that blocks conflicting audio requests", () => {
  const app = appShell({ health: "available" });
  assert.equal(app.transitioning(), false);
  app.savePhase = "other"; assert.equal(app.transitioning(), true);
  app.savePhase = "local"; assert.equal(app.transitioning(), false, "a library-only Save is not an audio transition");
  app.savePhase = null; app.audioModeRequest = "equalizer"; assert.equal(app.transitioning(), true);
});

for (const outcome of ["success", "failure"]) {
  test(`Direct Save to a new DAC keeps the whole UI mounted until ${outcome}; controls are released and nothing is lost`, async () => {
    const app = appShell({ health: "available" }); app.screen();
    const screens = [];
    let settle, finished = 0;
    const alerts = [], oldAlert = globalThis.alert, oldError = console.error;
    globalThis.alert = message => alerts.push(message); console.error = () => {};
    const config = { ...base, audio_output_type: "pipewire", alsa_device: velvet, direct_volume_choice: null };
    const f = await modal({
      config, devices: presentDevices, appUnmountsOnRestart: false,
      props: {
        coordinatedAudio: { confirmed: "equalizer", busy: false, error: null, config, request() {} },
        // Same as App: begin the Save, mark the engine as starting, and re-render the shell.
        onSaveStarted(restart) {
          if (app.savePhase) return false;
          app.savePhase = "other"; if (restart) app.health = "starting"; screens.push(app.screen()); return true;
        },
        onSaveFinished() { finished++; app.savePhase = null; screens.push(app.screen()); },
      },
      save: () => new Promise((resolve, reject) => { settle = outcome === "success" ? () => resolve({ status: "completed" }) : () => reject("fixture failure"); }),
    });
    try {
      modeButton(f.tree(), "direct").props.onClick(); await flush(); f.render();
      select(f.tree(), "-device").props.onChange({ target: { value: presentDevices[0].id } });
      f.render(); f.query.requests.at(-1).resolve([{ id: presentDevices[0].id, state: "available" }]); await flush(); f.render();
      const first = button(f.tree(), "settings.save").props.onClick(); f.render();
      await flush(); const tree = f.render();
      // In flight: consent given once, shell mounted, modal still the same instance with its draft.
      assert.equal(f.calls.prompts, 1);
      assert.deepEqual(screens, ["app"], "no startup screen while the Save is in flight");
      assert.equal(app.transitioning(), true);
      assert.equal(button(tree, "settings.savingSettings").props.disabled, true, "Save is fenced");
      assert.equal(button(tree, "settings.cancel").props.disabled, true);
      assert.equal(select(tree, "-device").props.value, presentDevices[0].id, "draft is preserved");
      // A conflicting second Save is refused: no second prompt, no second backend call.
      await button(tree, "settings.savingSettings").props.onClick?.();
      assert.equal(f.calls.save.length, 1); assert.equal(f.calls.prompts, 1);
      app.health = "starting"; assert.equal(app.screen(), "app", "a late status response does not bring the startup screen back");
      settle(); await first; await flush(); const after = f.render();
      assert.equal(app.screen(), "app");
      assert.equal(app.savePhase, null, "transition state released");
      assert.equal(finished, 1);
      if (outcome === "success") { assert.equal(f.calls.closed, 1); assert.deepEqual(alerts, []); }
      else {
        assert.equal(f.calls.closed, 0, "the modal stays open on failure");
        assert.equal(alerts.length, 1);
        assert.equal(button(after, "settings.save").props.disabled, false, "controls are released after failure");
      }
      assert.ok(screens.every(screen => screen === "app"));
    } finally { f.h.dispose(); globalThis.alert = oldAlert; console.error = oldError; }
  });
}


// AUDIO-RELIABILITY-03 R3 — one-click operational transitions, independent of Save.
const e70 = "hw:CARD=E70,DEV=0";
const r3Devices = [{ id: e70, name: "Topping E70" }, { id: "hw:CARD=Onboard,DEV=0", name: "Onboard" }];
const r3Config = (mode, extra = {}) => ({ ...base, alsa_device: e70, dop_enabled: true,
  audio_output_type: mode === "direct" ? "alsa" : "pipewire",
  direct_volume_choice: mode === "direct" ? { version: 1, endpoint: e70, dop_enabled: true } : null, ...extra });
async function r3(confirmed, over = {}) {
  const config = over.config ?? r3Config(confirmed === "direct" ? "direct" : "shared");
  const requests = [];
  const alerts = [];
  const shell = appShell({ health: "available" }); shell.screen();
  const f = await modal({ config, devices: over.devices ?? r3Devices, ...over.modal, props: {
    coordinatedAudio: { confirmed, busy: false, error: null, config, request: mode => requests.push(mode) },
    onSaveStarted(restart) {
      if (shell.savePhase) return false;
      shell.savePhase = "other"; if (restart) shell.health = "starting"; shell.screen(); f.calls.started.push(restart); return true;
    },
    onSaveFinished() { shell.savePhase = null; shell.screen(); f.calls.finished++; },
    ...over.props } });
  return Object.assign(f, { requests, alerts, shell, config,
    card: mode => modeButton(f.tree(), mode),
    click: async mode => { modeButton(f.tree(), mode).props.onClick(); await flush(); await flush(); return f.render(); } });
}
const withAlerts = async (fn) => {
  const alerts = [], oldAlert = globalThis.alert, oldError = console.error;
  globalThis.alert = message => alerts.push(message); console.error = () => {};
  try { await fn(alerts); } finally { globalThis.alert = oldAlert; console.error = oldError; }
};

test("R3: Direct -> Shared is one click, needs no consent and no Save, and keeps the UI mounted", async () => {
  const f = await r3("direct");
  await f.click("shared");
  assert.equal(f.calls.save.length, 1);
  assert.equal(f.calls.save[0].audio_output_type, "pipewire");
  assert.equal(f.calls.save[0].direct_volume_choice, null, "Direct authorization is cleared on Shared");
  assert.equal(f.calls.prompts, 0);
  assert.deepEqual(f.calls.started, [true]);
  assert.equal(f.calls.closed, 0); assert.equal(f.calls.finished, 1);
  assert.equal(f.shell.screen(), "app"); assert.equal(f.shell.savePhase, null);
  f.h.dispose();
});

test("R3: Shared EQ and Shared reach Shared EQ through the coordinator, with no config Save", async () => {
  for (const origin of ["direct", "shared"]) {
    const f = await r3(origin);
    nodes(f.tree()).find(node => node.props["data-audio-mode"] === "equalized").props.onClick();
    await flush();
    assert.deepEqual(f.requests, ["equalizer"], `${origin} -> Shared EQ`);
    assert.equal(f.calls.save.length, 0); assert.equal(f.calls.started.length, 0);
    f.h.dispose();
  }
});

for (const origin of ["shared", "equalizer"]) {
  test(`R3: ${origin} -> Direct is one click: consent on click, automatic continuation, no Save`, async () => {
    const f = await r3(origin, { config: r3Config("shared") });
    const order = [];
    const off = directVolumePrompt.subscribeDirectVolumeChoicePrompt(() => {
      if (directVolumePrompt.getDirectVolumeChoicePromptSnapshot().open) order.push("prompt");
    });
    await f.click("direct"); off();
    assert.deepEqual(order, ["prompt"]); assert.equal(f.calls.prompts, 1);
    assert.equal(f.calls.save.length, 1, "accepting continues the original intent");
    assert.equal(f.calls.save[0].audio_output_type, "alsa");
    assert.equal(f.calls.save[0].alsa_device, e70, "the same confirmed endpoint, never another device");
    assert.deepEqual(f.calls.save[0].direct_volume_choice, { version: 1, endpoint: e70, dop_enabled: true }, "consent is bound to endpoint and DoP");
    assert.deepEqual(f.calls.started, [true]);
    assert.equal(f.calls.closed, 0); assert.equal(f.shell.screen(), "app");
    f.h.dispose();
  });
}

test("R3: cancelling the Direct consent changes nothing and leaves the UI usable", async () => {
  const f = await r3("shared", { config: r3Config("shared"), modal: { consent: false } });
  await f.click("direct");
  assert.equal(f.calls.prompts, 1);
  assert.equal(f.calls.save.length, 0); assert.deepEqual(f.calls.started, []);
  assert.equal(f.calls.closed, 0); assert.equal(f.shell.savePhase, null);
  assert.equal(f.card("direct").props.disabled, false, "controls released after cancel");
  await f.click("direct");
  assert.equal(f.calls.prompts, 2, "a new request asks again; no stale consent is reused");
  assert.equal(f.calls.save.length, 0);
  f.h.dispose();
});

test("R3: a stored consent for the same endpoint and DoP is reused; a different DoP or endpoint is not", async () => {
  const matching = r3Config("shared", { direct_volume_choice: { version: 1, endpoint: e70, dop_enabled: true } });
  // Shared normally holds no choice; a matching one is reusable when present.
  const reused = await r3("shared", { config: matching });
  await reused.click("direct");
  assert.equal(reused.calls.prompts, 0); assert.equal(reused.calls.save.length, 1);
  reused.h.dispose();
  for (const stale of [{ version: 1, endpoint: e70, dop_enabled: false }, { version: 1, endpoint: "hw:CARD=Other,DEV=0", dop_enabled: true }]) {
    const f = await r3("shared", { config: r3Config("shared", { direct_volume_choice: stale }) });
    await f.click("direct");
    assert.equal(f.calls.prompts, 1, "consent for another intent is invalidated");
    assert.deepEqual(f.calls.save[0].direct_volume_choice, { version: 1, endpoint: e70, dop_enabled: true });
    f.h.dispose();
  }
});

test("R3: an absent Direct endpoint never saves or prompts; the device flow opens and Shared stays reachable", async () => {
  const gone = "hw:CARD=Velvet,DEV=0";
  const f = await r3("shared", { config: r3Config("shared", { alsa_device: gone }) });
  await f.click("direct");
  assert.equal(f.calls.save.length, 0); assert.equal(f.calls.prompts, 0);
  assert.ok(select(f.tree(), "-device"), "the user is taken to choose a present device");
  assert.equal(select(f.tree(), "-device").props.value, gone, "the absent device is not silently replaced");
  assert.equal(f.card("shared").props.disabled, false, "Shared stays reachable while choosing a device");
  assert.equal(f.card("direct").props.disabled, false, "cards are not locked while choosing");
  f.h.dispose();
  // Leaving the device flow: from Direct, Shared discards the draft and applies.
  const g = await r3("direct", { config: r3Config("direct", { alsa_device: e70 }) });
  await g.click("shared");
  assert.equal(g.calls.save.length, 1); assert.equal(g.calls.save[0].alsa_device, e70);
  g.h.dispose();
});

test("R3: a backend failure releases the controls, keeps the modal and allows a new request", async () => {
  await withAlerts(async alerts => {
    let fail = true;
    const f = await r3("shared", { modal: { consent: true, save: () => { if (fail) throw "Falha ao iniciar nova saída: fixture"; return { status: "completed" }; } } });
    await f.click("direct");
    assert.equal(f.calls.save.length, 1);
    assert.equal(alerts.length, 1, "the failure is reported, not masked");
    assert.equal(f.calls.closed, 0); assert.equal(f.calls.finished, 1); assert.equal(f.shell.savePhase, null);
    assert.equal(f.shell.screen(), "app");
    assert.equal(f.card("direct").props["data-pending-save"], undefined, "no draft route is left behind");
    assert.equal(f.card("shared").props["aria-pressed"], true, "the confirmed mode is still shown");
    fail = false;
    await f.click("direct");
    assert.equal(f.calls.save.length, 2, "a new operation can be requested after the failure");
    f.h.dispose();
  });
});

test("R3: a second request cannot overlap an in-flight or consent-pending operation", async () => {
  let finish;
  const f = await r3("shared", { modal: { holdConsent: true, save: () => new Promise(resolve => { finish = () => resolve({ status: "completed" }); }) } });
  modeButton(f.tree(), "direct").props.onClick(); await flush();
  assert.ok(f.calls.heldConsent, "consent is pending on click");
  modeButton(f.tree(), "direct").props.onClick(); await flush();
  assert.equal(f.calls.prompts, 1, "no second intent while consent is pending");
  f.calls.heldConsent(true); await flush(); await flush(); f.render();
  assert.equal(f.calls.save.length, 1); assert.equal(f.shell.transitioning(), true);
  assert.equal(f.card("direct").props.disabled, true, "conflicting controls are fenced while in flight");
  modeButton(f.tree(), "shared").props.onClick(); await flush();
  assert.equal(f.calls.save.length, 1, "the replacement intent is refused");
  assert.equal(f.shell.screen(), "app");
  finish(); await flush(); await flush(); f.render();
  assert.equal(f.shell.savePhase, null); assert.equal(f.calls.finished, 1);
  f.h.dispose();
});

test("R3: the operation applies only the route; unrelated draft edits are neither saved nor lost", async () => {
  const confirmed = r3Config("shared");
  const f = await r3("shared", { config: confirmed, modal: { initialDraft: { ...confirmed, replay_gain: "track" } } });
  assert.equal(button(f.tree(), "settings.save").props.disabled, false, "draft is dirty");
  await f.click("direct");
  assert.equal(f.calls.save[0].replay_gain, "off", "the confirmed configuration is the base");
  assert.equal(f.calls.save[0].audio_output_type, "alsa");
  assert.equal(button(f.tree(), "settings.save").props.disabled, false, "the unrelated edit is still pending for Save");
  f.h.dispose();
});

test("R3: after success the draft adopts the confirmed route, so nothing is left pending for Save", async () => {
  const config = r3Config("shared");
  const f = await r3("shared", { config, modal: { save: () => { f.calls.confirmedConfig = r3Config("direct"); return { status: "completed" }; } } });
  await f.click("direct");
  assert.equal(f.calls.save.length, 1);
  // App now reports the confirmed Direct route; a stale draft would show up as a pending Save.
  f.render({ coordinatedAudio: { confirmed: "direct", busy: false, error: null, config: r3Config("direct"), request() {} } });
  assert.equal(modeButton(f.tree(), "direct").props["aria-pressed"], true, "the persisted result is what the cards show");
  assert.equal(nodes(f.tree()).some(node => node.props["data-pending-save"] === "true"), false, "no pending route draft");
  f.h.dispose();
});
