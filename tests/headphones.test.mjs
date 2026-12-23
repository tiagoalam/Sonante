import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import i18next from "i18next";
import ts from "typescript";
import * as headphones from "../src/utils/headphones.ts";
import * as equalizer from "../src/utils/equalizer.ts";
import * as equalizerGraph from "../src/utils/equalizerGraph.ts";
import * as eqNumbers from "../src/components/eqNumbers.ts";

const read = path => readFileSync(new URL("../" + path, import.meta.url), "utf8");
const locales = Object.fromEntries(["pt-BR", "en"].map(language => [language, JSON.parse(read(`src/locales/${language}.json`))]));
const i18n = i18next.createInstance();
await i18n.init({ lng: "pt-BR", resources: Object.fromEntries(Object.entries(locales).map(([key, translation]) => [key, { translation }])) });
const taste = { bass_db: 0, treble_db: 0, tilt_db: 0 };

const compiled = new Map();
const service = {};
const outside = {
  react: { ...React, default: React }, "react/jsx-runtime": jsx, "lucide-react": icons,
  "react-i18next": { useTranslation: () => ({ t: i18n.t.bind(i18n), i18n: { language: "pt-BR" } }) },
  "../../utils/headphones": headphones, "../../utils/equalizer": equalizer, "../../utils/equalizerGraph": equalizerGraph,
  "../eqNumbers": eqNumbers, "../../services/headphones": { headphonesService: service }, "./headphones.css": {},
  "@tauri-apps/api/event": { listen: async () => () => {} },
  "../EqHelp": { EqHelp: ({ title, children }) => React.createElement("details", null, title, children) },
};
function load(name) {
  if (compiled.has(name)) return compiled.get(name);
  const file = name.startsWith("use") ? `${name}.ts` : `${name}.tsx`;
  const code = ts.transpileModule(read(`src/components/headphones/${file}`), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const exports = {};
  compiled.set(name, exports);
  new Function("require", "exports", code)(dependency => {
    if (dependency in outside) return outside[dependency];
    assert.ok(dependency.startsWith("./"), dependency);
    return load(dependency.slice(2));
  }, exports);
  return exports;
}
const render = (name, props) => renderToStaticMarkup(React.createElement(load(name)[name], props));

const preset = { id: "hp-t1", name: "HD 650 · Referência", preamp_db: 0, bands: [] };
const measurement = (source, targets) => ({ id: source, source, rig: null, sample: null, targets, saved: true });
const headphone = {
  id: "h1", name: "HD 650", form: "over-ear",
  measurements: [measurement("oratory1990", ["Harman over-ear 2018"]), measurement("Rtings", ["HMS II.3 Harman over-ear 2018"])],
  tunes: [
    { id: "t1", name: "Referência", settings: { measurement: "oratory1990", target: "Harman over-ear 2018", taste, strength: 100 }, preset },
    { id: "t2", name: "Arquivo", settings: null, preset: { ...preset, id: "hp-t2" } },
  ],
};
const state = (in_use, list = [headphone]) => ({ listing: { revision: "1", downloads_allowed: true, in_use, headphones: list }, error: null, busy: false, edit: async () => null, reload: async () => {}, clearError() {} });
const tab = (in_use, props = {}) => render("HeadphonesTab", { headphones: state(in_use), active: true, playing: true, trial: null, transitioning: false, onTrial() {}, onFineTune: async () => null, ...props });

test("a moving control never piles up requests and always ends on the newest one", async () => {
  const seen = [], release = [];
  const run = headphones.latestOnly(value => { seen.push(value); return new Promise(done => release.push(done)); });
  const all = Promise.all([1, 2, 3, 4, 5].map(run));
  await Promise.resolve();
  assert.deepEqual(seen, [1]);
  release.shift()();
  while (seen.length < 2) await new Promise(setImmediate);
  release.shift()();
  await all;
  assert.deepEqual(seen, [1, 5]);
  const failing = headphones.latestOnly(async value => { seen.push(value); throw new Error("offline"); });
  await failing(6); await failing(7);
  assert.deepEqual(seen.slice(2), [6, 7]);
});

test("changing another adjustment never drops the last change of the first", async () => {
  const seen = [], release = [];
  const save = headphones.latestOnlyBy((key, value) => { seen.push(key + value); return new Promise(done => release.push(done)); });
  const all = Promise.all([save("a", 1), save("a", 2), save("b", 1)]);
  for (let count = 0; count < 3; count += 1) { while (release.length === 0) await new Promise(setImmediate); release.shift()(); }
  await all;
  assert.deepEqual(seen.sort(), ["a1", "a2", "b1"]);
  assert.match(read("src/components/headphones/HeadphoneRoom.tsx"), /latestOnlyBy\(async \(id/);
});

test("changing the measurement keeps the target only when it is compatible", () => {
  const settings = headphone.tunes[0].settings;
  assert.equal(headphones.withMeasurement(settings, headphone.measurements[1]).target, "HMS II.3 Harman over-ear 2018");
  assert.equal(headphones.withMeasurement({ ...settings, target: "B" }, measurement("x", ["A", "B"])).target, "B");
});

test("names, taste starts and labels", () => {
  assert.equal(headphones.freeName("Referência", ["referência", "Referência 2"]), "Referência 3");
  assert.equal(headphones.freeName("x".repeat(80), ["x".repeat(80)]).length, 80);
  assert.equal(headphones.targetLabel("LMG 5128 0.6 without bass"), "LMG 5128 0.6");
  for (const start of headphones.TASTE_STARTS) {
    for (const [key, limits] of Object.entries(headphones.TASTE_LIMITS)) assert.ok(start.taste[key] >= limits.min && start.taste[key] <= limits.max);
    for (const language of Object.values(locales)) assert.ok(language.headphones.start[start.id]);
  }
});

test("everyone in the embedded index is credited in About", () => {
  const sources = new Set(read("src-tauri/src/headphones/index.txt").split("\n").filter(line => line.startsWith(">")).map(line => line.slice(1).split("|")[0]));
  sources.delete("rtings");
  assert.deepEqual([...sources].sort(), [...headphones.MEASUREMENT_AUTHORS].sort());
  assert.match(read("src/components/AboutModal.tsx"), /about\.headphonesDesc.*MEASUREMENT_AUTHORS/);
  assert.match(read("THIRD_PARTY_NOTICES"), /AutoEq[\s\S]*Copyright \(c\) 2018-2022 Jaakko Pasanen/);
});

test("both languages have the same texts and cover every backend error", () => {
  const keys = (value, path = "") => Object.entries(value).flatMap(([key, item]) => typeof item === "object" ? keys(item, `${path}${key}.`) : [path + key]);
  assert.deepEqual(keys(locales["pt-BR"].headphones).sort(), keys(locales.en.headphones).sort());
  const codes = new Set(["mod", "data", "store", "trial", "matching"].flatMap(file => read(`src-tauri/src/headphones/${file}.rs`).split("#[cfg(test)]\nmod tests")[0].match(/"HEADPHONES_[A-Z_]+"/g)).map(code => code.slice(1, -1)));
  const internal = ["HEADPHONES_NOT_FOUND", "HEADPHONES_MEASUREMENT_UNKNOWN", "HEADPHONES_TARGET_UNKNOWN", "HEADPHONES_TARGET_INCOMPATIBLE", "HEADPHONES_SETTINGS_INVALID", "HEADPHONES_FILTERS_INVALID", "HEADPHONES_IMPORTED_FIXED", "HEADPHONES_TRIAL_INVALID"];
  for (const code of codes) assert.ok(internal.includes(code) || locales.en.headphones.errors[code], code);
});

test("the list marks what is in use and Direct keeps the choice waiting", () => {
  const active = tab({ headphone: "h1", tune: "t1" });
  assert.match(active, /hp-badge">Em uso/);
  assert.match(active, /aria-pressed="true"[^>]*aria-label="Usar o ajuste Referência"/);
  assert.doesNotMatch(active, /Mudar para Shared EQ/);
  const direct = tab({ headphone: "h1", tune: "t1" }, { active: false });
  assert.match(direct, /hp-badge">Aguardando Shared EQ/);
  assert.doesNotMatch(direct, /hp-badge">Em uso/);
  assert.doesNotMatch(tab(null), /hp-badge/);
});

test("nothing outside this block is offered", () => {
  const all = ["HeadphonesTab", "HeadphoneRoom", "HeadphoneAdd", "HeadphoneCard", "BlindTest"].map(name => read(`src/components/headphones/${name}.tsx`)).join("") + JSON.stringify(locales["pt-BR"].headphones);
  assert.doesNotMatch(all, /soar parecido|histórico/i);
});

const roomOf = (tune, props = {}) => render("HeadphoneRoom", { headphone, headphones: state({ headphone: "h1", tune }), active: true, playing: true, trial: null, transitioning: false, onTrial() {}, onBack() {}, onFineTune() {}, onError() {}, ...props });
test("comparing needs Shared EQ and music, and says which is missing", () => {
  const ready = roomOf("t1");
  assert.match(ready, /Comparar com<select><option value="" selected="">Sem EQ<\/option><option value="t2">Arquivo/);
  assert.match(ready, /aria-disabled="false"[^>]*>Teste às cegas/);
  assert.match(ready, /aria-disabled="false"[^>]*>Descobrir meu gosto/);
  assert.match(roomOf("t1", { playing: false }), /aria-disabled="true"[^>]*>Teste às cegas[\s\S]*dê play em uma música/);
  assert.match(roomOf("t1", { active: false, playing: false }), /aria-disabled="true"[^>]*>Teste às cegas[\s\S]*é preciso estar em Shared EQ/);
  // A file has no taste to look for, but it can be compared.
  const file = roomOf("t2");
  assert.match(file, /aria-disabled="false"[^>]*>Teste às cegas/);
  assert.match(file, /aria-disabled="true"[^>]*>Descobrir meu gosto[\s\S]*ajustes vindos de arquivo/);
});

const view = (over = {}) => ({ token: "trial_1", kind: "blind", round: 2, rounds: 6, sound: 1, heard: [true, true], outcome: null, ...over });
const blind = (over = {}, props = {}) => render("BlindTest", { view: view(over), pending: false, playing: true, first: "Referência", second: "Arquivo", names: [], onStep() {}, onSave: async () => true, onRepeat() {}, onClose() {}, ...props });
test("nothing on the blind screen tells which sound is which", () => {
  const html = blind();
  assert.doesNotMatch(html, /Referência|Arquivo|Sem EQ|dB|<svg[^>]*data-headphone-graph/);
  assert.equal(html.replaceAll("Referência", ""), blind({}, { first: "X", second: "Y" }));
  // Both sounds have the same markup apart from their number and what plays.
  const [one, two] = [1, 2].map(sound => blind({ sound }).split('<div class="hp-sound"')[sound].split("</div>")[0].replace(/Som \d/g, "Som"));
  assert.equal(one, two);
  assert.match(html, /Rodada 2 de 6/);
  // The snapshot of the engine carries only the number of the sound.
  assert.match(read("src-tauri/src/shared_dsp/trial.rs"), /struct Trial \{ pub token: String, pub sound: u8, pub blind: bool \}/);
  assert.match(blind({ heard: [true, false] }), /aria-disabled="true"[^>]*>Prefiro este[\s\S]*Ouça os dois sons antes de responder/);
  assert.match(blind({}, { playing: false }), /A música está parada/);
  assert.doesNotMatch(html, / disabled=""/);
});

test("the result only claims a clear preference with 5 or 6 of 6", () => {
  const result = (first, second, none) => blind({ outcome: { first, second, none, taste: null } });
  assert.match(result(6, 0, 0), /Preferência clara: Referência, em 6 de 6 rodadas[\s\S]*1 a cada 32/);
  assert.match(result(1, 5, 0), /Preferência clara: Arquivo, em 5 de 6 rodadas[\s\S]*1 a cada 5/);
  assert.match(result(4, 1, 1), /Sem preferência clara\. O mais escolhido foi Referência, em 4 de 6/);
  assert.match(result(3, 3, 0), /empate/);
  assert.match(result(0, 0, 6), /não ouviu diferença em nenhuma rodada/);
  for (const [first, second, none] of [[4, 2, 0], [3, 3, 0], [4, 0, 2], [0, 0, 6]]) assert.doesNotMatch(result(first, second, none), /Preferência clara/);
});

test("the taste result is shown and saved only when asked", () => {
  const outcome = (none, bass) => ({ kind: "taste", outcome: { first: 6 - none, second: 0, none, taste: { measurement: "m", target: "t", strength: 80, taste: { bass_db: bass, treble_db: -1, tilt_db: 0 } } } });
  assert.match(blind(outcome(0, 3)), /graves \+3 dB e agudos -1 dB[\s\S]*Nada foi salvo ainda[\s\S]*Salvar como ajuste novo/);
  assert.doesNotMatch(blind(outcome(6, 0)), /Salvar como/);
  assert.match(read("src/components/headphones/HeadphoneRoom.tsx"), /onSave=\{async name => \{[\s\S]{0,300}action: "add_tune"/);
});

test("the other side is drawn on the scale of the open adjustment", () => {
  const open = { hz: [20, 200], without: [-6, 2], with: [-1, 0] };
  assert.deepEqual(headphones.otherCurve(open, undefined), [-6, 2]);
  assert.deepEqual(headphones.otherCurve(open, { hz: [20, 200], without: [-4, 1], with: [-2, 0] }), [-4, 1]);
  assert.deepEqual(headphones.otherCurve({ ...open, without: null }, undefined), [0, 0]);
  assert.equal(headphones.otherCurve(open, null), null);
  assert.match(render("HeadphoneGraph", { data: { ...open, low: null, high: null, compared: 1, protection: null, treble_from_hz: 6000 }, other: [0, 0] }), /data-curve="other"/);
});

test("a measured adjustment has its controls; an imported one only fine-tuning", () => {
  const room = in_use => render("HeadphoneRoom", { headphone, headphones: state(in_use), active: true, playing: true, trial: null, transitioning: false, onTrial() {}, onBack() {}, onFineTune() {}, onError() {} });
  const measured = room({ headphone: "h1", tune: "t1" });
  for (const text of ["Quem mediu o fone", "oratory1990 · recomendada", "Curva alvo", "Graves", "Agudos", "Inclinação", "Intensidade da correção", "Redução de volume", "Medição: oratory1990"]) assert.ok(measured.includes(text), text);
  assert.doesNotMatch(measured, /<option[^>]*>HMS II\.3/);
  const imported = room({ headphone: "h1", tune: "t2" });
  assert.match(imported, /vieram de um arquivo/);
  assert.doesNotMatch(imported, /type="range"/);
  assert.match(measured, /<nav class="hp-path"[^>]*><button[^>]*>Meus fones<\/button>.*<h2 aria-current="page">HD 650<\/h2><\/nav>/);
  assert.match(measured, /A cópia segue a proteção do manual, então o nível muda/);
});

test("a level that came down says so once and can be restored", async () => {
  const lowered = { ...headphone, tunes: [{ ...headphone.tunes[0], cut_db: 1.5 }] };
  const room = one => render("HeadphoneRoom", { headphone: one, headphones: state({ headphone: "h1", tune: "t1" }, [one]), active: true, playing: true, trial: null, transitioning: false, onTrial() {}, onBack() {}, onFineTune() {}, onError() {} });
  assert.match(room(lowered), /role="status"><p[^>]*>O nível baixou 1,5 dB porque o som saturou\.<\/p><button[^>]*>Restaurar nível/);
  assert.doesNotMatch(room(headphone), /Restaurar nível/);
  assert.match(read("src/components/headphones/HeadphoneRoom.tsx"), /action: "restore_level", headphone: headphone\.id, tune: tune\.id/);
  assert.match(read("src/components/headphones/useHeadphones.ts"), /listen\("headphones-level-changed"/);
  assert.match(read("src-tauri/src/headphones/mod.rs"), /emit\("headphones-level-changed"/);
  assert.ok(read("src-tauri/src/shared_dsp/safety.rs").includes(`HEADPHONE_PREFIX: &str = "${headphones.HEADPHONE_PRESET_PREFIX}"`));
});

test("the graph describes itself and draws the band only when there is one", () => {
  const hz = [20, 200, 2000, 20000], data = { hz, without: [-6, 2, -3, 9], with: [-1, 0.5, 0, 9], low: [-7, 1, -4, 0], high: [-5, 3, -2, 12], compared: 3, protection: null, treble_from_hz: 6000 };
  const full = render("HeadphoneGraph", { data });
  assert.match(full, /Maior desvio entre 100 Hz e 10 kHz: 3 dB sem EQ e 0,5 dB com o ajuste/);
  assert.match(full, /data-curve="band"/);
  assert.match(full, /correção reduzida/);
  // Above the plot, never over the curves.
  const plotTop = Math.min(...[...full.matchAll(/<line[^>]*y1="([\d.]+)"/g)].map(found => Number(found[1])));
  assert.ok(Number(/<text[^>]* y="([\d.]+)"[^>]*>correção reduzida/.exec(full)[1]) < plotTop);
  assert.doesNotMatch(render("HeadphoneGraph", { data: { ...data, low: null, high: null, compared: 1 } }), /data-curve="band"/);
  const alone = render("HeadphoneGraph", { data: { ...data, without: null, low: null, high: null } });
  assert.doesNotMatch(alone, /data-curve="without"|correção reduzida/);
  assert.match(alone, /Efeito do ajuste/);
});

test("the quick choice lists every adjustment and the way out", () => {
  const choice = (in_use, sounding, list) => render("HeadphoneSelect", { headphones: state(in_use, list), manual: "Jazz", sounding, disabled: false });
  const html = choice({ headphone: "h1", tune: "t1" }, "headphone");
  assert.match(html, /Tocando com/);
  assert.match(html, /<option value="">Preset manual · Jazz/);
  assert.match(html, /value="h1\/t1" selected="">HD 650 · Referência/);
  // The manual preset that plays is named, with or without headphones, and wins over a choice that is not playing.
  assert.match(choice(null, "manual"), /<option value="" selected="">Preset manual · Jazz/);
  assert.match(choice({ headphone: "h1", tune: "t1" }, "manual"), /<option value="" selected="">Preset manual · Jazz/);
  assert.match(choice(null, "manual", []), /Tocando com <strong>Preset manual · Jazz/);
  assert.match(choice(null, null, []), /Escolhido para o Shared EQ <strong>Preset manual · Jazz/);
});

test("fine-tuning copies what is saved now, not what was on screen, and leaves the adjustment alone", async () => {
  const created = [], events = [];
  const equalizerService = {
    get: async () => ({ revision: "9", built_ins: [], config: { active_preset: { kind: "built_in", id: "flat" }, user_presets: [{ name: "HD 650 · Referência" }] } }),
    edit: async (revision, edit) => { created.push([revision, edit]); },
  };
  const fresh = { ...headphone, tunes: [{ ...headphone.tunes[0], preset: { ...preset, preamp_db: -3 } }] };
  service.get = async () => ({ ...state(null).listing, headphones: [fresh] });
  let view, tabProps;
  const code = ts.transpileModule(read("src/components/EqualizerPage.tsx"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const page = {}, known = {
    react: { ...React, useState: value => [value === "manual" ? "headphones" : value, () => {}] }, "react/jsx-runtime": jsx, "react-i18next": outside["react-i18next"],
    "./headphones/useHeadphones": { useHeadphones: () => state(null), headphoneErrorCode: load("useHeadphones").headphoneErrorCode },
    "../services/equalizer": { equalizerService }, "../services/headphones": { headphonesService: service },
    "../utils/audioExperience": { equalizerIsActive: () => false }, "../utils/headphones": headphones,
    "./EqualizerView": { EqualizerView: props => { view = props; return props.replacement; } }, "./headphones/HeadphoneSelect": { HeadphoneSelect: () => null },
    "./headphones/HeadphonesTab": { HeadphonesTab: props => { tabProps = props; return null; } },
  };
  new Function("require", "exports", "window", code)(name => { assert.ok(name in known, name); return known[name]; }, page, { dispatchEvent: event => events.push(event.type) });
  renderToStaticMarkup(React.createElement(page.EqualizerPage, { shared: true, available: true }));
  assert.equal(view.panelProps.role, "tabpanel");
  assert.match(view.notice, /O equalizador está desligado/);
  // In Direct both tabs have one notice, above them; the button of the mode is in the header.
  let asked = 0;
  const direct = { shared: false, available: true, coordinated: { active: false, busy: false, switchMode: () => { asked += 1; } } };
  for (const tab of ["manual", "headphones"]) {
    known.react.useState = value => [value === "manual" ? tab : value, () => {}];
    const inside = renderToStaticMarkup(React.createElement(page.EqualizerPage, direct));
    assert.match(view.notice, /Em Direct o som vai intacto/);
    assert.doesNotMatch(inside, /Em Direct o som vai intacto/);
    assert.equal(view.replacement === undefined, tab === "manual");
  }
  assert.equal(view.coordinated.switchMode, direct.coordinated.switchMode);
  assert.equal(asked, 0);
  for (const other of [{ ...direct, coordinated: { ...direct.coordinated, busy: true } }, { ...direct, coordinated: { ...direct.coordinated, active: true } }]) {
    renderToStaticMarkup(React.createElement(page.EqualizerPage, other));
    assert.equal(view.notice, undefined);
  }
  assert.equal(await tabProps.onFineTune("h1", "t1"), null);
  assert.equal(created[0][1].preset.preamp_db, -3);
  assert.equal(created[0][1].action, "create");
  assert.equal(created[0][1].name, "HD 650 · Referência 2");
  assert.deepEqual(events, ["sonante:eq-preset-opened"]);
  // Unsaved edits of the manual equalizer: nothing is copied or chosen before the answer.
  view.leaveDraft.current = async () => false;
  assert.equal(await tabProps.onFineTune("h1", "t1"), null);
  assert.equal(created.length, 1);
  assert.equal(await tabProps.headphones.edit({ action: "use", headphone: "h1", tune: "t1" }), null);
  view.leaveDraft.current = null;
  assert.equal(await tabProps.onFineTune("h1", "gone"), "HEADPHONES_NOT_FOUND");
});

// The hook alone, rendered again for each thing the engine publishes.
function watcher() {
  const code = ts.transpileModule(read("src/components/headphones/useTrial.ts"), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const slots = [], calls = [], errors = []; let at = 0, effects = [];
  const react = {
    useState: value => { const i = at++; slots[i] ??= { value }; return [slots[i].value, next => { slots[i].value = next; }]; },
    useRef: value => slots[at++] ??= { current: value }, useCallback: fn => fn, useEffect: fn => effects.push(fn),
  };
  const view = token => ({ token, kind: "compare", round: 1, rounds: 0, sound: 1, heard: [true, false], outcome: null });
  const headphonesService = { startTrial: async () => view("a"), trial: async (token, step) => { calls.push([token, step]); return step.action === "finish" ? null : view(token); } };
  const exports = {};
  new Function("require", "exports", code)(name => ({ react, "../../services/headphones": { headphonesService }, "./useHeadphones": { headphoneErrorCode: String } })[name], exports);
  const onError = code => errors.push(code);
  const see = (phase, sounding) => { at = 0; effects = []; const hook = exports.useTrial("h1", phase, sounding, onError); effects.forEach(fn => fn()); return hook; };
  return { see, calls, errors };
}
test("swapping the sound, a late reading and a missing reading never end a test", async () => {
  const t = watcher();
  await t.see("active", null).start("compare", "t1", null);
  // Not published yet, still swapping, then published.
  for (const [phase, sounding] of [["active", null], ["updating", null], [null, null], ["active", "a"]]) t.see(phase, sounding);
  await t.see("active", "a").step({ action: "hear", sound: 2 });
  // Readings taken in the middle of the swap, a pause, and no reading at all.
  for (const [phase, sounding] of [["updating", "a"], ["updating", null], [null, null], ["ready", "a"], ["active", "a"]]) t.see(phase, sounding);
  assert.deepEqual(t.errors, []);
  assert.ok(t.see("active", "a").view);
});
test("Direct, a lost DAC or another sound still end it, and the engine is told to finish", async () => {
  for (const [phase, sounding, why] of [["off", null, "engine_stopped"], ["stopping", "a", "engine_stopped"], ["error", "a", "engine_stopped"], ["active", null, "engine_dropped"], ["ready", "b", "engine_dropped"]]) {
    const t = watcher();
    await t.see("active", null).start("compare", "t1", null);
    t.see("active", "a"); t.see(phase, sounding);
    assert.deepEqual(t.errors, ["HEADPHONES_TRIAL_ENDED"], `${phase} ${sounding}`);
    assert.deepEqual(t.calls.at(-1), ["a", { action: "finish", why }]);
    assert.equal(t.see(phase, sounding).view, null);
  }
});
