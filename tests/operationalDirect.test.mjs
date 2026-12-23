import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import * as operationalRoute from "../src/utils/operationalRoute.ts";
import { confirmDirectVolumeConfig } from "../src/utils/directVolumeChoice.ts";

// AUDIO-RELIABILITY-04A: Direct is an operational transition from every control.

const source = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
const ast = ts.createSourceFile("App.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
function expression(name) {
  let value;
  const visit = n => { if (ts.isVariableDeclaration(n) && n.name.getText(ast) === name) value = n.initializer.getText(ast); ts.forEachChild(n, visit); };
  visit(ast);
  assert.ok(value, name);
  return value;
}
function compileApp(name, scope) {
  const code = ts.transpileModule(`return (${expression(name)});`, { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText;
  return new Function(...Object.keys(scope), code)(...Object.values(scope));
}

const device = (id, name = id) => ({ id, name });
const configOf = (over = {}) => ({
  first_run: false, audio_output_type: "pipewire", alsa_device: "hw:CARD=E70,DEV=0", local_folders: ["/music"],
  dop_enabled: false, audio_buffer_size_kb: 4096, replay_gain: "off", online_artwork_enabled: true,
  direct_volume_choice: null, coordinated_audio_mode: null, ...over,
});
const consentFor = c => ({ version: 1, endpoint: c.alsa_device, dop_enabled: c.dop_enabled });

function io(over = {}) {
  const events = [];
  const base = {
    events,
    getConfig: async () => configOf(),
    getDevices: async () => [device("hw:CARD=E70,DEV=0", "E70")],
    chooseDevice: async () => { events.push("choose"); return null; },
    rememberDevice: d => events.push(["remember", d.id]),
    askConsent: async () => { events.push("consent"); return true; },
    begin: restart => { events.push(["begin", restart]); return true; },
    save: async c => { events.push(["save", c]); return { status: "completed" }; },
    accepted: () => events.push("accepted"),
    finished: () => events.push("finished"),
  };
  return Object.assign(base, over);
}
const names = events => events.map(e => Array.isArray(e) ? e[0] : e);

test("Direct with a present device and a stored consent is one click: one Save, no prompt, no Preferences", async () => {
  const stored = configOf({ direct_volume_choice: consentFor(configOf()) });
  const f = io({ getConfig: async () => stored });
  const outcome = await operationalRoute.switchToDirectOperationally(f);
  assert.deepEqual(outcome, { status: "confirmed", warning: undefined });
  assert.deepEqual(names(f.events), ["begin", "save", "finished"]);
  const saved = f.events.find(e => e[0] === "save")[1];
  // Only the output route changes: every unrelated field is the confirmed value.
  assert.deepEqual(saved, { ...stored, audio_output_type: "alsa" });
});

test("consent is asked first, before the transaction gate, and the Save continues automatically after the accept", async () => {
  const f = io();
  const outcome = await operationalRoute.switchToDirectOperationally(f);
  assert.equal(outcome.status, "confirmed");
  assert.deepEqual(names(f.events), ["consent", "begin", "save", "finished"]);
  assert.deepEqual(f.events.find(e => e[0] === "save")[1].direct_volume_choice, consentFor(configOf()));
});

test("a refused consent preserves the previous mode: no gate, no Save, nothing to release", async () => {
  const f = io({ askConsent: async () => { f.events.push("consent"); return false; } });
  assert.deepEqual(await operationalRoute.switchToDirectOperationally(f), { status: "cancelled" });
  assert.deepEqual(names(f.events), ["consent"]);
});

test("an absent endpoint asks for a present device, then consent, then continues with that device", async () => {
  const f = io({
    getConfig: async () => configOf({ alsa_device: "hw:CARD=Velvet,DEV=0" }),
    getDevices: async () => [device("hw:CARD=E70,DEV=0", "E70")],
    chooseDevice: async (devices, current) => { f.events.push(["choose", devices.map(d => d.id), current]); return "hw:CARD=E70,DEV=0"; },
  });
  const outcome = await operationalRoute.switchToDirectOperationally(f);
  assert.equal(outcome.status, "confirmed");
  assert.deepEqual(names(f.events), ["choose", "remember", "consent", "begin", "save", "finished"]);
  assert.deepEqual(f.events[0].slice(1), [["hw:CARD=E70,DEV=0"], "hw:CARD=Velvet,DEV=0"]);
  const saved = f.events.find(e => e[0] === "save")[1];
  assert.equal(saved.alsa_device, "hw:CARD=E70,DEV=0");
  assert.equal(saved.audio_output_type, "alsa");
  assert.deepEqual(saved.direct_volume_choice, consentFor(saved), "consent is bound to the chosen endpoint");
});

test("cancelling the device choice, or having no device, changes nothing", async () => {
  for (const devices of [[device("hw:CARD=E70,DEV=0")], []]) {
    const f = io({ getConfig: async () => configOf({ alsa_device: "default" }), getDevices: async () => devices });
    assert.deepEqual(await operationalRoute.switchToDirectOperationally(f), { status: "cancelled" });
    assert.deepEqual(names(f.events), ["choose"]);
  }
  // A choice that is not one of the enumerated devices is never accepted.
  const f = io({ getConfig: async () => configOf({ alsa_device: "default" }), chooseDevice: async () => "hw:CARD=Ghost,DEV=0" });
  assert.equal((await operationalRoute.switchToDirectOperationally(f)).status, "cancelled");
  assert.ok(!names(f.events).includes("save"));
});

test("a failed transition reports the failure, settles while the gate is held, then releases it", async () => {
  const order = [];
  const f = io({
    save: async () => { order.push("save"); throw "Falha ao iniciar nova saída: fixture"; },
    begin: () => { order.push("begin"); return true; },
    finished: () => order.push("finished"),
  });
  const outcome = await operationalRoute.switchToDirectOperationally(f, async o => { order.push(`settle:${o.status}:${o.stage}`); });
  assert.equal(outcome.status, "failed");
  assert.equal(outcome.error, "Falha ao iniciar nova saída: fixture");
  assert.deepEqual(order, ["begin", "save", "settle:failed:save", "finished"]);
});

test("a concurrent operation owning the gate refuses without sending anything", async () => {
  const f = io({ begin: () => { f.events.push("begin"); return false; } });
  assert.deepEqual(await operationalRoute.switchToDirectOperationally(f), { status: "blocked" });
  assert.ok(!names(f.events).includes("save") && !names(f.events).includes("finished"));
});

test("an accepted (monitored) Save keeps the gate with the monitor", async () => {
  const f = io({ save: async () => ({ status: "accepted", operation: { id: 1 } }) });
  assert.deepEqual(await operationalRoute.switchToDirectOperationally(f), { status: "accepted" });
  assert.deepEqual(names(f.events), ["consent", "begin", "accepted"]);
});

test("the endpoint presence rule is shared with Preferences and never re-proposes an unplugged device", () => {
  const present = [device("hw:CARD=E70,DEV=0")];
  assert.equal(operationalRoute.directEndpointIsPresent(configOf(), present), true);
  for (const alsa_device of ["default", "", "hw:CARD=Velvet,DEV=0"]) {
    assert.equal(operationalRoute.directEndpointIsPresent(configOf({ alsa_device }), present), false);
  }
  const text = key => key;
  assert.match(operationalRoute.routeSaveFailureMessage("CONFIG_PERSISTENCE_UNCERTAIN: x", text), /^settings\.configPersistenceUncertain\n\nsettings\.backendReportedStep\nCONFIG_PERSISTENCE_UNCERTAIN: x$/);
  assert.match(operationalRoute.routeSaveFailureMessage("Falha ao iniciar nova saída: x", text), /^settings\.outputStartError/);
  assert.match(operationalRoute.routeSaveFailureMessage("OTHER", text), /^settings\.outputConfigChangeError/);
});

// --- the real App handlers -------------------------------------------------

function appScope(over = {}) {
  const events = [];
  const gate = { current: false };
  const scope = {
    events,
    operationalDirectRef: { current: false },
    audioModeBusy: false,
    operationalModeBusy: false,
    audioModeBusyRef: { current: false },
    configSaveInProgressRef: gate,
    setAudioModeError: e => events.push(["error", e]),
    switchToDirectOperationally: operationalRoute.switchToDirectOperationally,
    routeSaveFailureMessage: operationalRoute.routeSaveFailureMessage,
    configService: {
      getConfig: async () => configOf(),
      getAudioDevices: async () => [device("hw:CARD=E70,DEV=0", "E70")],
      saveConfig: async c => { events.push(["save", c]); return { status: "completed" }; },
    },
    requestDirectDevice: async () => { events.push("choose"); return null; },
    rememberAudioDeviceName: id => events.push(["remember", id]),
    requestDirectVolumeChoice: async () => { events.push("consent"); return true; },
    beginRouteSave: restart => { events.push(["begin", restart]); gate.current = true; return true; },
    configSaveMonitorRef: { current: { accepted: () => events.push("accepted") } },
    finishConfigSave: () => { events.push("finished"); gate.current = false; },
    handleConfigSaved: (restart, warning) => events.push(["saved", restart, warning]),
    formatConfigError: e => String(e),
    logError: () => {},
    setConfig: c => events.push(["setConfig", c.audio_output_type]),
    alert: message => events.push(["alert", message]),
    t: key => key,
    refreshAudioModeConfig: async () => events.push("refresh-config"),
    refreshAudioStatusRef: { current: async () => events.push("refresh-status") },
    ...over,
  };
  return scope;
}
const direct = scope => compileApp("switchDirectOperationally", scope);
const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };

test("App: Direct runs end to end through the shared flow and refreshes the confirmed state afterwards", async () => {
  const scope = appScope();
  await direct(scope)();
  assert.deepEqual(names(scope.events), ["error", "consent", "begin", "save", "saved", "finished", "refresh-config", "refresh-status"]);
  assert.deepEqual(scope.events.find(e => e[0] === "saved").slice(1), [true, undefined]);
  assert.equal(scope.operationalDirectRef.current, false);
});

test("App: cancelled consent or device choice leaves the mode, the gate and the config untouched", async () => {
  const refused = appScope({ requestDirectVolumeChoice: async () => false });
  await direct(refused)();
  assert.ok(!names(refused.events).some(n => ["begin", "save", "alert", "setConfig"].includes(n)));
  const noDevice = appScope({ configService: { ...appScope().configService, getConfig: async () => configOf({ alsa_device: "default" }) } });
  await direct(noDevice)();
  assert.ok(!names(noDevice.events).some(n => ["begin", "save", "alert"].includes(n)));
  assert.deepEqual(noDevice.events.filter(e => e === "choose"), ["choose"]);
  assert.equal(noDevice.configSaveInProgressRef.current, false);
});

test("App: a backend failure releases the gate, reads back the confirmed config and tells the user why", async () => {
  const scope = appScope();
  scope.configService.saveConfig = async () => { throw "Falha ao iniciar nova saída: fixture. Estado anterior restaurado."; };
  await direct(scope)();
  const labels = names(scope.events);
  assert.ok(labels.indexOf("begin") < labels.indexOf("setConfig") && labels.indexOf("setConfig") < labels.indexOf("alert")
    && labels.indexOf("alert") < labels.indexOf("finished"), labels.join(","));
  assert.match(scope.events.find(e => e[0] === "alert")[1], /settings\.outputStartError[\s\S]*Estado anterior restaurado/);
  assert.equal(scope.configSaveInProgressRef.current, false);
  assert.equal(scope.operationalDirectRef.current, false);
  assert.ok(!names(scope.events).includes("saved"), "a failed route is never presented as confirmed");
});

test("App: concurrent requests are refused, whether in flight, busy or while another Save owns the gate", async () => {
  let release;
  const scope = appScope({ requestDirectVolumeChoice: () => new Promise(resolve => { release = resolve; }) });
  const first = direct(scope)();
  await flush();
  await direct(scope)(); // second click while the consent is pending
  release(true);
  await first;
  assert.equal(names(scope.events).filter(n => n === "save").length, 1);
  for (const blocked of [{ operationalModeBusy: true }, { audioModeBusyRef: { current: true } }, { configSaveInProgressRef: { current: true } }]) {
    const other = appScope(blocked);
    await direct(other)();
    assert.deepEqual(other.events, [], "nothing is asked, claimed or sent");
  }
});

test("App: requests go to the shared flow only for Direct while coordinated, never to Preferences", async () => {
  const run = async (overrides, mode = "direct") => {
    const events = [];
    const request = compileApp("requestAudioMode", {
      coordinatedAudio: { confirmed: "shared" }, routeRecoveryOpen: false, audioModeBusy: false, audioModeBusyRef: { current: false },
      configSaveInProgressRef: { current: false }, showSettings: false,
      setAudioModeRequest: () => {}, setAudioModeError: () => {}, equalizerService: { coordinateMode: async () => {} },
      logError: () => {}, audioModeFailureKey: () => "", finishAudioModeRequest: () => {}, refreshAudioModeConfig: () => {},
      refreshAudioStatusRef: { current: null },
      setSettingsInitialPage: p => events.push(["page", p]), setShowSettings: o => events.push(["settings", o]),
      switchDirectOperationally: async () => events.push("operational-direct"), ...overrides,
    });
    await request(mode);
    return events;
  };
  assert.deepEqual(await run({}), ["operational-direct"]);
  assert.deepEqual(await run({ coordinatedAudio: { confirmed: "equalizer" } }), ["operational-direct"]);
  assert.deepEqual(await run({ coordinatedAudio: { confirmed: "direct" } }), [], "already Direct");
  assert.deepEqual(await run({ showSettings: true }), [], "Preferences own their own cards");
  // Without coordinated audio the legacy Preferences entry remains the only route.
  assert.deepEqual(await run({ coordinatedAudio: undefined }), [["page", "audio"], ["settings", true]]);
});

test("App: the Appliance Direct shortcut and the Equalizer screen use the same request, without opening Preferences", () => {
  const events = [];
  const shortcut = compileApp("handleApplianceShortcut", {
    coordinatedAudio: { confirmed: "equalizer" }, routeRecoveryOpen: false, configSaveInProgressRef: { current: false },
    setSettingsInitialPage: p => events.push(["page", p]), setShowSettings: o => events.push(["settings", o]),
    requestAudioMode: mode => events.push(["request", mode]), openApplianceEqualizer: () => events.push("open-eq"),
  });
  shortcut("direct");
  shortcut("equalizer"); // already Shared EQ: just opens its page
  assert.deepEqual(events, [["request", "direct"], "open-eq"]);
  // In Direct it opens too: only the button on the page changes the mode.
  const inDirect = [];
  compileApp("handleApplianceShortcut", {
    coordinatedAudio: { confirmed: "direct" }, routeRecoveryOpen: false, configSaveInProgressRef: { current: false },
    setSettingsInitialPage: () => {}, setShowSettings: () => {},
    requestAudioMode: mode => inDirect.push(["request", mode]), openApplianceEqualizer: () => inDirect.push("open-eq"),
  })("equalizer");
  assert.deepEqual(inDirect, ["open-eq"]);
  // The Equalizer screen asks for Direct through the same function.
  assert.match(source, /switchMode: \(\) => void requestAudioMode\(equalizerActive \? "direct" : "equalizer"\)/);
  // Preferences keep their own cards and Save for conventional edits.
  assert.match(source, /request: mode => void requestAudioMode\(mode\)/);
});

test("App: with the engine unavailable Direct is requested from the normal controls, not from Preferences", async () => {
  const run = async overrides => {
    const events = [];
    const request = compileApp("requestAudioMode", {
      coordinatedAudio: undefined, routeRecoveryOpen: true, audioModeBusy: true, audioModeBusyRef: { current: false },
      configSaveInProgressRef: { current: false }, showSettings: false,
      setAudioModeRequest: () => {}, setAudioModeError: () => {}, equalizerService: { coordinateMode: async () => events.push("coordinator") },
      logError: () => {}, audioModeFailureKey: () => "", finishAudioModeRequest: () => {}, refreshAudioModeConfig: () => {},
      refreshAudioStatusRef: { current: null },
      setSettingsInitialPage: p => events.push(["page", p]), setShowSettings: o => events.push(["settings", o]),
      switchDirectOperationally: async () => events.push("operational-direct"), ...overrides,
    });
    await request("direct");
    return events;
  };
  assert.deepEqual(await run({}), ["operational-direct"], "recovery_required keeps the generic busy flag on, yet Direct proceeds");
  // Shared EQ goes to the backend coordinator, which proves the absence itself.
  const requestEq = async overrides => {
    const events = [];
    const request = compileApp("requestAudioMode", {
      coordinatedAudio: undefined, routeRecoveryOpen: true, operationalModeBusy: false, audioModeBusy: true, audioModeBusyRef: { current: false },
      configSaveInProgressRef: { current: false }, showSettings: false,
      setAudioModeRequest: m => events.push(["request", m]), setAudioModeError: () => {},
      equalizerService: { coordinateMode: async mode => events.push(["coordinator", mode]) },
      logError: () => {}, audioModeFailureKey: () => "", finishAudioModeRequest: () => {}, refreshAudioModeConfig: () => {},
      refreshAudioStatusRef: { current: null }, setSettingsInitialPage: () => {}, setShowSettings: () => {},
      switchDirectOperationally: async () => events.push("operational-direct"), ...overrides,
    });
    await request("equalizer");
    return events;
  };
  assert.deepEqual(await requestEq({}), [["request", "equalizer"], ["coordinator", "equalizer"]]);
  assert.deepEqual(await requestEq({ operationalModeBusy: true }), [], "restoring or transitioning: nothing starts");
  assert.deepEqual(await requestEq({ routeRecoveryOpen: false }), [], "no coordinated route and no recovery: unchanged");
  // The shared Direct flow itself refuses only while the queue is restoring or another transition runs.
  const scope = appScope({ operationalModeBusy: true });
  await direct(scope)();
  assert.deepEqual(scope.events, []);
  assert.match(source, /const operationalModeBusy = startupPlayback === "restoring" \|\| audioModeTransitioning;/);
  assert.match(source, /const routeRecoveryOpen = startupPlayback === "recovery_required" && !coordinatedAudio;/);
});

test("App: the Appliance shortcuts recover Direct and Shared EQ without Preferences or an intermediate mode while the engine is gone", () => {
  const events = [];
  const shortcut = compileApp("handleApplianceShortcut", {
    coordinatedAudio: undefined, routeRecoveryOpen: true, configSaveInProgressRef: { current: false },
    setSettingsInitialPage: p => events.push(["page", p]), setShowSettings: o => events.push(["settings", o]),
    requestAudioMode: mode => events.push(["request", mode]), openApplianceEqualizer: () => events.push("open-eq"),
  });
  shortcut("direct");
  assert.deepEqual(events.splice(0), [["request", "direct"]]);
  shortcut("equalizer"); // Shared EQ is a recovery destination too: no intermediate mode
  assert.deepEqual(events.splice(0), [["request", "equalizer"]]);
  // Without recovery and without a coordinated route the legacy Preferences entry remains.
  const legacy = compileApp("handleApplianceShortcut", {
    coordinatedAudio: undefined, routeRecoveryOpen: false, configSaveInProgressRef: { current: false },
    setSettingsInitialPage: p => events.push(["page", p]), setShowSettings: o => events.push(["settings", o]),
    requestAudioMode: mode => events.push(["request", mode]), openApplianceEqualizer: () => events.push("open-eq"),
  });
  legacy("equalizer");
  assert.deepEqual(events.splice(0), [["page", "audio"], ["settings", true]]);
});

// --- the real dialog and its presenter -------------------------------------

function compile(file, deps = {}) {
  const exports = {};
  const output = ts.transpileModule(readFileSync(new URL(`../src/${file}`, import.meta.url), "utf8"), {
    fileName: file, compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  new Function("require", "exports", output)(name => { assert.ok(name in deps, name); return deps[name]; }, exports);
  return exports;
}
const prompt = compile("utils/directDevicePrompt.ts");
let dictionary = {};
const t = key => key.split(".").reduce((value, part) => value?.[part], dictionary) ?? key;
const { DirectDeviceDialog } = compile("components/DirectDeviceDialog.tsx", {
  react: React, "react/jsx-runtime": jsx, "react-i18next": { useTranslation: () => ({ t }) },
  "../utils/directDevicePrompt": prompt,
});

test("the device dialog lists the present devices, answers the chosen id and serializes requests", async () => {
  const unsubscribe = prompt.subscribeDirectDevicePrompt(() => {});
  try {
    for (const language of ["pt-BR", "en"]) {
      dictionary = JSON.parse(readFileSync(new URL(`../src/locales/${language}.json`, import.meta.url), "utf8"));
      const answer = prompt.requestDirectDevice([device("hw:CARD=E70,DEV=0", "E70 DAC"), device("hw:CARD=B,DEV=0", "Other")], "hw:CARD=Velvet,DEV=0");
      assert.equal(prompt.getDirectDevicePromptSnapshot().open, true);
      assert.equal(await Promise.race([prompt.requestDirectDevice([], ""), Promise.resolve("pending")]), null, "a second concurrent request is refused");
      const html = renderToStaticMarkup(React.createElement(DirectDeviceDialog));
      for (const key of ["player.directDeviceTitle", "player.directDeviceDescription", "player.directDeviceCancel", "player.directDeviceContinue"]) {
        assert.ok(html.includes(t(key)), key);
        assert.notEqual(t(key), key, `${language}: ${key} is translated`);
      }
      assert.ok(html.includes("E70 DAC") && html.includes("Other"));
      prompt.respondToDirectDevicePrompt("hw:CARD=B,DEV=0");
      assert.equal(await answer, "hw:CARD=B,DEV=0");
      assert.equal(prompt.getDirectDevicePromptSnapshot().open, false);
    }
    const none = prompt.requestDirectDevice([], "hw:CARD=Velvet,DEV=0");
    const html = renderToStaticMarkup(React.createElement(DirectDeviceDialog));
    assert.ok(html.includes(t("player.directDeviceNone")) && !html.includes(t("player.directDeviceContinue")));
    prompt.respondToDirectDevicePrompt(null);
    assert.equal(await none, null);
  } finally {
    unsubscribe();
  }
});

test("without a mounted presenter, or when it unmounts mid-question, the device choice resolves as cancelled", async () => {
  assert.equal(await prompt.requestDirectDevice([device("hw:CARD=E70,DEV=0")], ""), null);
  const unsubscribe = prompt.subscribeDirectDevicePrompt(() => {});
  const pending = prompt.requestDirectDevice([device("hw:CARD=E70,DEV=0")], "");
  unsubscribe();
  assert.equal(await pending, null);
  assert.equal(prompt.getDirectDevicePromptSnapshot().open, false);
});

test("App mounts both presenters wherever the operational flow can run", () => {
  assert.equal((source.match(/<DirectDeviceDialog \/>/g) ?? []).length, 2);
  assert.equal((source.match(/<DirectVolumeChoiceDialog \/>/g) ?? []).length, 2);
});

test("consent reuse: the shared consent helper keeps its binding to endpoint and DoP", async () => {
  const stored = configOf({ alsa_device: "hw:CARD=E70,DEV=0", audio_output_type: "alsa", direct_volume_choice: consentFor(configOf()) });
  let asked = 0;
  await confirmDirectVolumeConfig(stored, async () => { asked++; return true; });
  assert.equal(asked, 0);
  await confirmDirectVolumeConfig({ ...stored, dop_enabled: true }, async () => { asked++; return true; });
  assert.equal(asked, 1);
});

test("a preserved queue cache is announced as not restored, never as discarded, and can be dismissed", () => {
  assert.match(source, /queue_cache_notice === "preserved"/);
  assert.match(source, /data-queue-cache-notice[\s\S]{0,200}player\.queueCachePreserved/);
  assert.match(source, /setQueueCacheNoticeDismissed\(true\)/);
  for (const language of ["pt-BR", "en"]) {
    const player = JSON.parse(readFileSync(new URL(`../src/locales/${language}.json`, import.meta.url), "utf8")).player;
    assert.ok(player.queueCachePreserved && player.queueCacheDismiss, language);
    assert.doesNotMatch(player.queueCachePreserved, /descartad|discard|perdid|lost|deleted|apagad/i, language);
  }
});
