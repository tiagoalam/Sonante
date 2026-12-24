import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import ts from "typescript";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");
async function open(answer) {
  const slots = []; let cursor = 0, tree, tell;
  const hooks = { ...React, useState(v) { const i = cursor++; slots[i] ??= { v }; return [slots[i].v, n => { slots[i].v = n; }]; },
    useEffect(fn) { const i = cursor++; if (!slots[i]) { slots[i] = {}; fn(); } } };
  const deps = { react: hooks, "react/jsx-runtime": jsx, "react-i18next": { useTranslation: () => ({ t: key => key }) },
    "@tauri-apps/api/core": { invoke: async command => { assert.equal(command, "network_folders_missing"); return answer(); } },
    "@tauri-apps/api/event": { listen: async (name, receive) => { assert.equal(name, "network-folders-missing"); tell = payload => receive({ payload }); return () => {}; } } };
  const exported = {};
  new Function("require", "exports", ts.transpileModule(read("../src/components/NetworkFoldersNotice.tsx"), { fileName: "x.tsx", compilerOptions: {
    jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText)(id => deps[id], exported);
  const paint = async () => { for (let i = 0; i < 6; i++) { cursor = 0; tree = exported.NetworkFoldersNotice(); await new Promise(setImmediate); } return tree; };
  await paint();
  return { paint, tell: value => tell(value) };
}

test("nothing is shown until a network folder is missing, and it goes when the folder comes", async () => {
  const view = await open(() => false);
  assert.equal(await view.paint(), null);
  view.tell(true);
  assert.ok(JSON.stringify(await view.paint()).includes("player.networkFoldersMissing"));
  view.tell(false);
  assert.equal(await view.paint(), null);
});
test("a window that opens later still learns about it, and it can be dismissed", async () => {
  const view = await open(() => true);
  const tree = await view.paint();
  assert.equal(tree.props.role, "alert");
  tree.props.children[1].props.onClick();
  assert.equal(await view.paint(), null);
});
test("the notice says what to do, on the PC and on the phone, in both languages", () => {
  for (const [language, folder, reopen] of [["pt-BR", /pasta de música da rede/u, /reabra o Sonante/u], ["en", /network music folder/u, /reopen Sonante/u]]) {
    const text = JSON.parse(read(`../src/locales/${language}.json`)).player.networkFoldersMissing;
    assert.match(text, folder); assert.match(text, reopen);
  }
  const phone = read("../src-tauri/remote-web-ui/src/App.tsx");
  assert.equal(phone.match(/foldersMissing: ".*(reabra o Sonante|reopen Sonante)/gu).length, 2);
  assert.equal(phone.match(/foldersMissingRestart: ".*(Reiniciar o aparelho|Restart the device)/gu).length, 2);
  assert.match(read("../src/App.tsx"), /<NetworkFoldersNotice \/>/u);
});
