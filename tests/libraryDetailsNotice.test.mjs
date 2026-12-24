import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
function load(language) {
  const locale = JSON.parse(read(`src/locales/${language}.json`));
  const t = (key, values = {}) => key.split(".").reduce((value, part) => value[part], locale).replace(/\{\{(\w+)\}\}/g, (_, name) => values[name]);
  const module = { exports: {} }, clicks = [];
  const mocks = {
    react: React, "react/jsx-runtime": { jsx: (type, props) => { if (type === "button") clicks.push(props.onClick); return React.createElement(type, props); }, jsxs: (type, props) => React.createElement(type, props), Fragment: React.Fragment },
    "react-i18next": { useTranslation: () => ({ t, i18n: { resolvedLanguage: language } }) },
    "@tauri-apps/api/event": { listen: async () => () => {} }, "../services/sqliteLibrary": { sqliteLibrary: {} }, "../utils/frontendDiagnostics": { logError() {} },
  };
  const code = ts.transpileModule(read("src/components/LibraryDetailsNotice.tsx"), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX } }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports, require: name => mocks[name] });
  return { Panel: module.exports.LibraryDetailsPanel, clicks };
}

test("reading track details shows the progress and can be paused and continued", () => {
  const { Panel, clicks } = load("pt-BR"), asked = [];
  const text = phase => renderToStaticMarkup(React.createElement(Panel, { details: { phase, done: 1200, total: 56000 }, onPause: paused => asked.push(paused) })).replace(/<[^>]+>/g, " ");
  assert.match(text("reading"), /Lendo detalhes das faixas: 1\.200 de 56\.000.*Pausar/s);
  clicks.at(-1)();
  assert.match(text("paused"), /em pausa: 1\.200 de 56\.000.*Continuar/s);
  clicks.at(-1)();
  assert.deepEqual(asked, [true, false]);
  assert.match(load("en").Panel.toString(), /onPause/);
});

test("the library is refreshed once, when the reading ends", () => {
  const app = read("src/App.tsx"), start = app.indexOf('listen<LibraryDetails>("sqlite-library-details"');
  const handler = app.slice(start, start + 520);
  assert.match(handler, /payload\.phase !== "idle"\) \{ reading = true; return; \}\s+if \(!reading\) return;[\s\S]+requestRefresh\(\)/);
});

test("it is in the local library preferences, in both languages", () => {
  assert.match(read("src/components/SqliteSourcesSettings.tsx"), /<LibraryDetailsNotice \/>/);
  for (const language of ["en", "pt-BR"]) {
    const { details } = JSON.parse(read(`src/locales/${language}.json`)).sqliteLibrary;
    assert.deepEqual(Object.keys(details), ["reading", "waiting", "paused", "help", "pause", "continue"]);
  }
});
