import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import ts from "typescript";

const source = readFileSync(new URL("../src/components/AutostartPreference.tsx", import.meta.url), "utf8");
const nodes = (tree, match) => !tree || typeof tree !== "object" ? [] : Array.isArray(tree) ? tree.flatMap(n => nodes(n, match))
  : [...(match(tree) ? [tree] : []), ...nodes(tree.props?.children, match)];
async function open(answer) {
  const slots = [], calls = []; let cursor = 0, tree;
  const hooks = { ...React, useState(v) { const i = cursor++; slots[i] ??= { v }; return [slots[i].v, n => { slots[i].v = n; }]; },
    useEffect(fn) { const i = cursor++; if (!slots[i]) { slots[i] = {}; fn(); } } };
  const deps = { react: hooks, "react/jsx-runtime": jsx, "react-i18next": { useTranslation: () => ({ t: key => key }) },
    "@tauri-apps/api/core": { invoke: async (command, args) => { calls.push([command, args]); return answer(command, args); } } };
  const exported = {};
  new Function("require", "exports", ts.transpileModule(source, { fileName: "x.tsx", compilerOptions: { jsx: ts.JsxEmit.ReactJSX,
    module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText)(id => deps[id], exported);
  const paint = async () => { for (let i = 0; i < 4; i++) { cursor = 0; tree = exported.AutostartPreference({}); await new Promise(setImmediate); } };
  await paint();
  return { calls, paint, box: () => nodes(tree, n => n.type === "input")[0].props, text: () => JSON.stringify(tree) };
}
const status = extra => ({ entry: "off", path: "/home/x/.config/autostart/sonante.desktop", installed: true, ...extra });

test("opening Preferences only reads, and the choice is off until made", async () => {
  const view = await open((_, args) => status(args ? { entry: args.enabled ? "on" : "off" } : {}));
  assert.deepEqual(view.calls, [["get_autostart", undefined]]);
  assert.deepEqual([view.box().checked, view.box().disabled], [false, false]);
  view.box().onChange({ target: { checked: true } }); await view.paint();
  assert.deepEqual(view.calls[1], ["set_autostart", { enabled: true }]);
  assert.equal(view.box().checked, true);
});
test("a test folder and a file changed by the user are explained and cannot be switched", async () => {
  for (const [extra, key] of [[{ installed: false }, "autostart.notInstalled"], [{ entry: "changed" }, "autostart.changed"]]) {
    const view = await open(() => status(extra));
    assert.ok(view.text().includes(key)); assert.equal(view.box().disabled, true);
  }
});
test("a failure is said and the box shows what is really on disk", async () => {
  const view = await open(command => { if (command === "set_autostart") throw Error("AUTOSTART_UNAVAILABLE"); return status({}); });
  view.box().onChange({ target: { checked: true } }); await view.paint();
  assert.ok(view.text().includes("autostart.error")); assert.equal(view.box().checked, false);
});
