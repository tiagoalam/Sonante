import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsxRuntime from "react/jsx-runtime";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import { formatBackupSize } from "./migrationBackups.ts";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");
const locales = { en: JSON.parse(read("../locales/en.json")), "pt-BR": JSON.parse(read("../locales/pt-BR.json")) };
const lookup = (language, key) => key.split(".").reduce((node, part) => node?.[part], locales[language]);
const translator = language => (key, values = {}) => {
  const plural = values.count === undefined ? undefined : `${key}_${values.count === 1 ? "one" : "other"}`;
  const text = lookup(language, plural ?? key) ?? lookup(language, key);
  assert.ok(text, `${language} ${plural ?? key}`);
  return String(text).replace(/{{(\w+)}}/g, (_, name) => String(values[name]));
};

function load(language) {
  const source = read("../components/MigrationBackupsNotice.tsx");
  const js = ts.transpileModule(source, { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
  const module = { exports: {} };
  new Function("exports", "require", "module", js)(module.exports, name => {
    if (name === "react") return { ...React, default: React, __esModule: true };
    if (name === "react/jsx-runtime") return jsxRuntime;
    if (name === "react-i18next") return { useTranslation: () => ({ t: translator(language) }) };
    if (name === "../services/sqliteLibrary") return { sqliteLibrary: {} };
    if (name === "../utils/migrationBackups") return { formatBackupSize };
    if (name === "../utils/frontendDiagnostics") return { logError() {} };
    throw new Error(`Unexpected module: ${name}`);
  }, module);
  return module.exports.MigrationBackupsPanel;
}
const backups = { count: 2, totalBytes: 150 * 1024 * 1024, folder: "/home/user/.local/share/sonante/data/catalog", beyondKept: 0 };

test("sizes are written for people", () => {
  assert.equal(formatBackupSize(500), "1 KiB");
  assert.equal(formatBackupSize(5 * 1024 * 1024), "5.0 MiB");
  assert.equal(formatBackupSize(150 * 1024 * 1024), "150 MiB");
  assert.equal(formatBackupSize(3 * 1024 ** 3), "3.0 GiB");
});

test("the notice states how many backups, their total size and the folder, in both languages", () => {
  for (const language of ["en", "pt-BR"]) {
    const html = renderToStaticMarkup(React.createElement(load(language), { backups }));
    assert.match(html, /2 backups/, language);
    assert.ok(html.includes("150 MiB"), language);
    assert.ok(html.includes("/home/user/.local/share/sonante/data/catalog"), language);
    assert.ok(html.includes(lookup(language, "sqliteLibrary.backups.policy")), language);
    assert.doesNotMatch(html, /{{|undefined|_other|_one/, language);
  }
  const single = renderToStaticMarkup(React.createElement(load("en"), { backups: { ...backups, count: 1 } }));
  assert.match(single, /1 backup of your catalog/);
});

test("more than three backups say so; three or fewer do not", () => {
  const many = renderToStaticMarkup(React.createElement(load("en"), { backups: { ...backups, count: 5, beyondKept: 2 } }));
  assert.match(many, /2 backups are older than the three most recent ones/);
  const few = renderToStaticMarkup(React.createElement(load("pt-BR"), { backups: { ...backups, count: 3, beyondKept: 0 } }));
  assert.doesNotMatch(few, /mais antigos? que os três/);
});

test("the notice cannot delete anything: no control, no command other than the read-only listing", () => {
  const source = read("../components/MigrationBackupsNotice.tsx");
  assert.doesNotMatch(source, /<button|onClick|confirm\(|remove|delete|purge/i);
  const service = read("../services/sqliteLibrary.ts");
  assert.match(service, /migrationBackups: \(\) => invoke<MigrationBackups>\("sqlite_library_migration_backups"\)/);
  assert.doesNotMatch(service, /migration[_-]?backups?[A-Za-z_]*(remove|delete|purge)|(remove|delete|purge)[A-Za-z_]*migration[_-]?backups/i);
  const settings = read("../components/SqliteSourcesSettings.tsx");
  assert.match(settings, /<MigrationBackupsNotice \/>/);
});

test("english and portuguese carry the same keys and none is empty", () => {
  for (const key of ["title_one", "title_other", "summary_one", "summary_other", "folder", "policy", "beyond_one", "beyond_other"]) {
    const en = lookup("en", `sqliteLibrary.backups.${key}`), pt = lookup("pt-BR", `sqliteLibrary.backups.${key}`);
    assert.ok(en && pt, key);
    if (key !== "folder") assert.notEqual(en, pt, key);
  }
});
