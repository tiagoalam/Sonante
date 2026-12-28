import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const compile = path => ts.transpileModule(read(path), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX } }).outputText;
function module(path, mocks) {
  const module = { exports: {} };
  vm.runInNewContext(compile(path), { module, exports: module.exports, require: name => { assert.ok(name in mocks, name); return mocks[name]; }, Date, Set, JSON });
  return module.exports;
}
const preferences = module("src/utils/backupPreferences.ts", { "./appearance": module("src/utils/appearance.ts", {}), "./interfaceMode": module("src/utils/interfaceMode.ts", { "@tauri-apps/api/core": {}, react: React }) });
const memory = (values = {}) => {
  const map = new Map(Object.entries(values));
  return { getItem: key => map.get(key) ?? null, setItem: (key, value) => map.set(key, value), removeItem: key => map.delete(key), all: () => Object.fromEntries(map) };
};

function panel(language, props) {
  const locale = JSON.parse(read(`src/locales/${language}.json`));
  const t = (key, values = {}) => {
    const find = name => name.split(".").reduce((value, part) => value?.[part], locale);
    const text = find(values.count === undefined ? key : `${key}_${values.count === 1 ? "one" : "other"}`) ?? values.defaultValue;
    assert.equal(typeof text, "string", key);
    return text.replace(/\{\{(\w+)\}\}/g, (_, name) => { assert.notEqual(values[name], undefined, `${key} ${name}`); return values[name]; });
  };
  const buttons = {};
  const jsx = (type, properties) => { if (type === "button") buttons[properties.children] = properties; return React.createElement(type, properties); };
  const { BackupPanel } = module("src/components/BackupSetting.tsx", {
    react: React, "react/jsx-runtime": { jsx, jsxs: jsx, Fragment: React.Fragment }, "react-i18next": { useTranslation: () => ({ t, i18n: { resolvedLanguage: language } }) },
    "@tauri-apps/api/core": {}, "@tauri-apps/api/event": {}, "../utils/backupPreferences": preferences, "../utils/frontendDiagnostics": {},
  });
  const noop = () => {};
  const html = renderToStaticMarkup(React.createElement(BackupPanel, { readOnly: false, status: null, busy: null, progress: null, created: null, inspected: null, asking: null, errorText: null, create: noop, inspect: noop, confirm: noop, cancel: noop, dismiss: noop, find: noop, ask: noop, close: noop, ...props }));
  return { text: html.replace(/<[^>]+>/g, " ").replace(/\s+/g, " "), buttons };
}
const status = values => ({ kind: "restore", phase: "seen", reason: null, relinked: 0, waiting: 0, found: 0, undo: null, ...values });
const summary = { sonanteVersion: "0.9.0", createdAt: 1_790_000_000, totalBytes: 10, digest: "d", components: [{ id: "Favorites", size: 1, items: 12 }, { id: "InterfacePreferences", size: 1, items: 1 }, { id: "LocalReferences", size: 1, items: 9 }] };

test("the same list of interface choices is in both halves", () => {
  const rust = read("src-tauri/src/portable_backup.rs");
  const list = rust.slice(rust.indexOf("const REMEMBERED"), rust.indexOf("];\n", rust.indexOf("const REMEMBERED")));
  assert.deepEqual([...list.matchAll(/"(sonante\.[^"]+)"/g)].map(match => match[1]).sort(), [...preferences.BACKUP_PREFERENCE_KEYS].sort());
});

test("restoring the choices keeps what was there first and leaves everything else alone", async () => {
  const look = "sonante.nowPlaying.look.v1", queue = "sonante.appliance.queue-open.v1";
  const before = { sonante_lang: "en", sonante_appearance_v1: JSON.stringify({ version: 1, value: "zen", revision: { counter: 4, origin: "x" } }), [queue]: "true", other: "kept" };
  const storage = memory(before), calls = [];
  const restored = { appearance: "light", language: "pt-BR", interface_mode: "appliance", values: { [look]: "\"cover\"" } };
  const invoke = async (command, args) => { calls.push([command, args, storage.getItem("sonante_lang")]); return command === "restored_preferences" ? restored : undefined; };
  assert.equal(await preferences.takeRestoredPreferences(invoke, storage), true);
  assert.deepEqual(calls.map(call => [call[0], call[2]]), [["restored_preferences", "en"], ["keep_interface_preferences", "en"], ["restored_preferences_done", "pt-BR"]]);
  const kept = JSON.parse(calls[1][1].current);
  assert.deepEqual(kept, { appearance: "zen", language: "en", interface_mode: null, values: { [queue]: "true" } });
  const after = storage.all();
  assert.deepEqual([JSON.parse(after.sonante_appearance_v1).value, JSON.parse(after.sonante_appearance_v1).revision.counter, after[look], after[queue], after.other], ["light", 5, "\"cover\"", undefined, "kept"]);
  // Undoing writes the kept ones.
  preferences.writeBackupPreferences(kept, storage);
  assert.equal(storage.getItem(queue), "true"); assert.equal(storage.getItem(look), null); assert.equal(storage.getItem("sonante_interface_mode_v1"), null);
  assert.equal(await preferences.takeRestoredPreferences(async () => null, storage), false);
});

test("the first format says nothing about the other choices", () => {
  const storage = memory({ "sonante.nowPlaying.look.v1": "\"x\"" });
  preferences.writeBackupPreferences({ appearance: null, language: null, interface_mode: null }, storage);
  assert.deepEqual(storage.all(), { "sonante.nowPlaying.look.v1": "\"x\"" });
});

test("nothing is written when keeping the current choices fails", async () => {
  const storage = memory({ sonante_lang: "en" });
  await assert.rejects(preferences.takeRestoredPreferences(async command => { if (command !== "restored_preferences") throw new Error("disk"); return { appearance: "light", language: "pt-BR", interface_mode: null, values: {} }; }, storage));
  assert.deepEqual(storage.all(), { sonante_lang: "en" });
});

test("creating says what went in and what stayed out", () => {
  const { text } = panel("pt-BR", { created: { fileName: "meu.snb", summary, omitted: [{ id: "headphones", reason: "unreadable", items: null }, { id: "playlists", reason: "unsafe", items: 2 }], localWithoutProof: 1 } });
  for (const part of [/meu\.snb/, /Favoritos \(Local e Plex\) 12/, /Preferências da interface/, /Fones e ajustes: o Sonante não conseguiu ler/, /Playlists: 2 itens/, /1 música local não pôde ser lida/, /senhas/, /não é cifrado/]) assert.match(text, part);
  assert.doesNotMatch(text, /Provas das músicas/);
});

test("restoring shows the content, explains the replacement and only then asks", () => {
  const inspected = { summary, absent: ["radio_favorites"], sameLibrary: false, localReferences: 40, localWithProof: 38 };
  let shown = panel("pt-BR", { inspected });
  for (const part of [/Sonante 0\.9\.0/, /não tem: Rádios favoritas/, /Das 40 referências a músicas locais, 38/]) assert.match(shown.text, part);
  assert.doesNotMatch(shown.text, /Restaurar na próxima abertura/);
  shown = panel("pt-BR", { inspected, asking: "restore" });
  assert.match(shown.text, /substitui os dados atuais.*guarda antes uma cópia.*Nada muda agora/);
  assert.match(shown.text, /Restaurar na próxima abertura/);
});

test("the state after opening is told, and the last restore can be undone", () => {
  let shown = panel("en", { status: status({ phase: "armed" }) });
  assert.match(shown.text, /Restore ready\. Close and open Sonante/);
  assert.ok("Give up" in shown.buttons); assert.equal(shown.buttons["Open a backup…"].disabled, true);
  shown = panel("en", { status: status({ phase: "committed", undo: { appliedAt: 1, backupCreatedAt: 1 } }) });
  assert.match(shown.text, /Backup restored and checked/); assert.ok("Undo the last restore…" in shown.buttons);
  assert.match(panel("en", { asking: "undo", status: status({ undo: {} }) }).text, /changed after it is lost/);
  assert.match(panel("en", { status: status({ phase: "rolled_back", reason: "BACKUP_INTERRUPTED" }) }).text, /your data is as it was\. It was interrupted/);
  assert.match(panel("en", { status: status({ phase: "refused", reason: "BACKUP_SQLITE_FAILED" }) }).text, /your data is as it was\. Could not finish/);
  assert.match(panel("pt-BR", { status: status({ waiting: 6 }) }).text, /6 itens do backup ainda não foram reconhecidos.*comprovadamente o mesmo arquivo/);
  assert.match(panel("pt-BR", { status: status({ waiting: 6, found: 5 }) }).text, /5 itens reconhecidos\. Feche e abra/);
  assert.ok(Object.values(panel("en", { readOnly: true, status: status({ waiting: 1, undo: {} }) }).buttons).every(button => button.disabled));
});

test("both languages have the same texts", () => {
  const keys = value => typeof value === "string" ? "" : Object.entries(value).map(([key, inner]) => [key, keys(inner)]);
  const [en, pt] = ["en", "pt-BR"].map(language => JSON.parse(read(`src/locales/${language}.json`)).backup);
  assert.deepEqual(keys(en), keys(pt));
});

test("the commands exist, and an album that was not recognized does not open", () => {
  const lib = read("src-tauri/src/lib.rs");
  for (const command of read("src/components/BackupSetting.tsx").matchAll(/invoke(?:<[^(]+>)?\("(\w+)"/g)) assert.match(lib, new RegExp(`backup_restore::${command[1]}\\b`));
  for (const command of ["restored_preferences", "keep_interface_preferences", "restored_preferences_done"]) assert.match(lib, new RegExp(`backup_restore::${command}\\b`));
  assert.ok(preferences.unresolvedBackupReference("sonante-unresolved-plex://-/NDI")); assert.ok(!preferences.unresolvedBackupReference("sqlite-album://x"));
  assert.match(read("src/components/FavoritesView.tsx"), /if \(fav\.exists === false \|\| moved\(fav\)\)/);
  assert.match(read("src/utils/homeShelves.ts"), /favorite\.exists === false\) continue/);
});

test("a restore left by an older version still recovers before startup opens the profile, and never runs by itself", () => {
  const lib = read("src-tauri/src/lib.rs");
  const backup = read("src-tauri/src/portable_backup.rs");
  assert.ok(lib.indexOf("portable_backup::startup_restore(") < lib.indexOf("backup_restore::at_startup("));
  assert.match(lib, /BACKUP_RESTORE_RECOVERY_REQUIRED/);
  assert.match(backup, /"armed" => \{[\s\S]*?journal\.state = "deferred"/);
  assert.match(backup, /"applying" => \{[\s\S]*?apply_recovery_components/);
  assert.doesNotMatch(backup.slice(backup.indexOf("pub(crate) fn startup_restore"), backup.indexOf("fn read_private_file")), /staged\.snb/);
});

test("a backup from before 0.9.5 does not take the Jellyfin sessions away", () => {
  const storage = memory({ "sonante.listeningSessions.jellyfin.v1": "mine", "sonante.listeningSessions.v1": "old" });
  preferences.writeBackupPreferences({ appearance: null, language: null, interface_mode: null, values: {} }, storage);
  assert.deepEqual(storage.all(), { "sonante.listeningSessions.jellyfin.v1": "mine" });
  preferences.writeBackupPreferences({ appearance: null, language: null, interface_mode: null, values: { "sonante.listeningSessions.jellyfin.v1": "theirs" } }, storage);
  assert.equal(storage.getItem("sonante.listeningSessions.jellyfin.v1"), "theirs");
});
