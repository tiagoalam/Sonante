import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsxRuntime from "react/jsx-runtime";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import { catalogErrorText, localizedSqliteError } from "./catalogErrorText.ts";
import { wizardSaveErrorKey } from "./welcomeWizard.ts";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");
const locales = { en: JSON.parse(read("../locales/en.json")), "pt-BR": JSON.parse(read("../locales/pt-BR.json")) };
const lookup = (language, key) => key.split(".").reduce((node, part) => node?.[part], locales[language]);
const translator = language => (key, values = {}) => String(lookup(language, key) ?? key)
  .replace(/{{(\w+)}}/g, (_, name) => String(values[name]));

// The exact sentences the catalog crate produces (experiments/sqlite-catalog/src/lib.rs).
const SPACE = "not enough free disk space to back up the music catalog before updating it: 120 MiB are needed in the catalog folder and 45 MiB are free. Free at least 75 MiB there and open Sonante again. Your catalog was not changed.";
const NEWER = "unsupported future catalog schema version 16: this music catalog was saved by a newer version of Sonante (this version understands catalog schema up to 15). Your catalog was not changed. Update Sonante to open it.";

test("the recognised sentences still exist in the Rust sources", () => {
  const catalog = read("../../experiments/sqlite-catalog/src/lib.rs");
  assert.ok(catalog.includes("not enough free disk space to back up the music catalog before updating it:"));
  assert.ok(catalog.includes("MiB are needed in the catalog folder and"));
  assert.ok(catalog.includes("unsupported future catalog schema version {version}"));
  assert.ok(read("../../src-tauri/src/sqlite_initial_index.rs").includes('"SQLITE_WIZARD_INDEX_BUSY"'));
  assert.ok(read("../../src-tauri/src/first_run_managed.rs").includes('"FIRST_RUN_EXISTING_LIBRARY_REQUIRES_REVIEW"'));
});

test("each condition maps to its own message and unknown errors stay untouched", () => {
  assert.equal(catalogErrorText("SQLITE_WIZARD_INDEX_BUSY").key, "sqliteLibrary.errors.indexBusy");
  assert.equal(catalogErrorText("FIRST_RUN_EXISTING_LIBRARY_REQUIRES_REVIEW").key, "sqliteLibrary.errors.existingLibrary");
  assert.equal(catalogErrorText(NEWER).key, "sqliteLibrary.errors.catalogNewer");
  assert.deepEqual(catalogErrorText(SPACE), { key: "sqliteLibrary.errors.catalogSpace", values: { needed: 120, free: 45, missing: 75 } });
  // The UI truncates raw errors to 180 characters; the numbers still arrive.
  assert.equal(catalogErrorText(SPACE.slice(0, 150))?.values?.missing, 75);
  assert.equal(catalogErrorText("SQLITE_OPERATION_FAILED"), null);
  assert.equal(localizedSqliteError(translator("en"), "SQLITE_OPERATION_FAILED"), "SQLITE_OPERATION_FAILED");
  assert.equal(localizedSqliteError(translator("en"), undefined), undefined);
});

test("English and Portuguese texts exist, differ, never leak a code and keep the number", () => {
  for (const key of ["indexBusy", "existingLibrary", "catalogNewer", "catalogSpace", "catalogOpenFailed"]) {
    const en = lookup("en", `sqliteLibrary.errors.${key}`);
    const pt = lookup("pt-BR", `sqliteLibrary.errors.${key}`);
    assert.ok(en && pt && en !== pt, key);
    for (const text of [en, pt]) assert.doesNotMatch(text, /SQLITE_|FIRST_RUN|schema|\.sqlite|\/home\//, key);
  }
  for (const language of ["en", "pt-BR"]) {
    const shown = localizedSqliteError(translator(language), SPACE);
    assert.match(shown, /\b75 MiB\b/);
    assert.doesNotMatch(shown, /{{|undefined|NaN/);
  }
});

test("the first-run wizard shows the library-review and newer-catalog texts instead of the generic error", () => {
  assert.equal(wizardSaveErrorKey(new Error("FIRST_RUN_EXISTING_LIBRARY_REQUIRES_REVIEW")), "sqliteLibrary.errors.existingLibrary");
  assert.equal(wizardSaveErrorKey(NEWER), "sqliteLibrary.errors.catalogNewer");
  assert.equal(wizardSaveErrorKey(new Error("something else")), "wizard.saveError");
  const wizard = read("../components/WelcomeWizard.tsx");
  for (const key of ["existingLibrary", "catalogNewer"]) {
    assert.match(wizard, new RegExp(`case "sqliteLibrary\\.errors\\.${key}": return t\\("sqliteLibrary\\.errors\\.${key}"\\)`));
  }
});

test("settings save keeps the draft and shows the busy text; both panels translate failures", () => {
  const settings = read("../components/SettingsModal.tsx");
  assert.match(settings, /catalogErrorText\(diagnostic\)\?\.key === "sqliteLibrary\.errors\.indexBusy"[\s\S]{0,80}alert\(t\("sqliteLibrary\.errors\.indexBusy"\)\);\s*return;/);
  assert.match(read("../components/SqliteSourcesSettings.tsx"), /localizedSqliteError\(t, progress\.errorMessage\)/);
  assert.match(read("../components/LibraryActivityPanel.tsx"), /localizedSqliteError\(t, activity\.errorMessage\)/);
});

test("the activity panel renders the translated sentence for a real failure", () => {
  const source = read("../components/LibraryActivityPanel.tsx");
  const js = ts.transpileModule(source, { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
  const Icon = props => React.createElement("svg", props);
  for (const language of ["en", "pt-BR"]) {
    const module = { exports: {} };
    new Function("exports", "require", "module", js)(module.exports, name => {
      if (name === "react") return { ...React, default: React, __esModule: true };
      if (name === "react/jsx-runtime") return jsxRuntime;
      if (name === "lucide-react") return { Database: Icon, FolderOpen: Icon, RotateCw: Icon, X: Icon };
      if (name === "react-i18next") return { useTranslation: () => ({ t: translator(language) }) };
      if (name === "../utils/catalogErrorText") return { localizedSqliteError };
      throw new Error(`Unexpected module: ${name}`);
    }, module);
    const html = renderToStaticMarkup(React.createElement(module.exports.LibraryActivityPanel, {
      activity: { operationId: "op", phase: "failed", operation: "add", sourceName: "Library", metadataTotal: 0, metadataProcessed: 0,
        filesExamined: 0, audioFilesFound: 0, identifiedAlbums: 0, identifiedArtists: 0, countsProvisional: false, errorMessage: SPACE },
    }));
    const short = lookup(language, "sqliteLibrary.errors.catalogSpaceShort").replace("{{missing}}", "75");
    const full = lookup(language, "sqliteLibrary.errors.catalogSpace").replace("{{missing}}", "75");
    // The strip shows the short sentence; the full one stays available as the tooltip.
    assert.ok(html.includes(`>${short}</p>`), language);
    assert.ok(html.includes(`title="${full}"`), language);
    assert.doesNotMatch(html, /MiB are needed|back up the music catalog before updating it:/);
  }
});

test("every short activity sentence fits a one-line strip, in both languages", () => {
  for (const language of ["en", "pt-BR"]) {
    for (const key of ["indexBusy", "existingLibrary", "catalogNewer", "catalogSpace"]) {
      const short = lookup(language, `sqliteLibrary.errors.${key}Short`);
      const full = lookup(language, `sqliteLibrary.errors.${key}`);
      assert.ok(short, `${language} ${key}`);
      assert.ok(short.replace("{{missing}}", "9999").length <= 60, `${language} ${key}: ${short.length}`);
      assert.ok(short.length < full.length / 2, `${language} ${key} is clearly shorter than the full text`);
    }
  }
  assert.equal(localizedSqliteError(translator("en"), "SQLITE_WIZARD_INDEX_BUSY", true), lookup("en", "sqliteLibrary.errors.indexBusyShort"));
});

test("B2: the busy and pending-folder codes show a sentence in English and Portuguese, never the raw code", () => {
  const cases = [
    ["SQLITE_WIZARD_INDEX_BUSY", "sqliteLibrary.errors.indexBusy", { en: "still indexing", "pt-BR": "ainda está indexando" }],
    ["SQLITE_WIZARD_SOURCE_PENDING", "sqliteLibrary.errors.sourcePending", { en: "still indexing for the first time", "pt-BR": "ainda está indexando pela primeira vez" }],
  ];
  for (const [raw, key, expected] of cases) {
    assert.equal(catalogErrorText(raw).key, key);
    for (const language of ["en", "pt-BR"]) {
      for (const short of [false, true]) {
        const shown = localizedSqliteError(translator(language), raw, short);
        assert.ok(shown && !/SQLITE_|WIZARD|sqliteLibrary/.test(shown), `${language} ${short}: ${shown}`);
        assert.notEqual(shown, raw);
      }
      assert.match(localizedSqliteError(translator(language), raw), new RegExp(expected[language]));
    }
    assert.notEqual(lookup("en", key), lookup("pt-BR", key));
    assert.ok(lookup("en", `${key}Short`) && lookup("pt-BR", `${key}Short`), "the one-line strip has its own sentence");
  }
  assert.ok(read("../../src-tauri/src/sqlite_initial_index.rs").includes('"SQLITE_WIZARD_SOURCE_PENDING"'));
});

// s5f: overlap refusal and the generic fallback for the sources screen.
const OVERLAP_NAMED = "SQLITE_SOURCE_OVERLAP: Jazz Albums";
const OLD_BYTES = "overlapping source roots are not supported: [2f, 68, 6f, 6d, 65, 2f, 75, 73, 65, 72, 2f, 4d, 75, 73, 69, 63] (format 1)";
const noBytes = text => assert.doesNotMatch(text, /\[[0-9a-f]{2}, |overlapping source roots|SQLITE_SOURCE_OVERLAP/i, text);

test("the catalog still sends the overlap code the screen recognises", () => {
  const catalog = read("../../experiments/sqlite-catalog/src/lib.rs");
  assert.ok(catalog.includes('pub const SOURCE_OVERLAP_CODE: &str = "SQLITE_SOURCE_OVERLAP";'));
  assert.ok(!catalog.includes("overlapping source roots are not supported"), "the hexadecimal message is gone from the catalog");
});

test("an overlap names the existing source in both languages and never shows bytes or the code", () => {
  assert.deepEqual(catalogErrorText(OVERLAP_NAMED), { key: "sqliteLibrary.errors.sourceOverlap", values: { name: "Jazz Albums" } });
  for (const language of ["en", "pt-BR"]) {
    const t = translator(language);
    const full = localizedSqliteError(t, OVERLAP_NAMED);
    assert.match(full, /Jazz Albums/);
    assert.match(full, language === "en" ? /contains, is inside, or is the same as a music folder.*Nothing was changed/ : /contém, está dentro de, ou é a mesma de uma pasta.*Nada foi alterado/);
    noBytes(full);
    const short = localizedSqliteError(t, OVERLAP_NAMED, true);
    assert.ok(short && short !== OVERLAP_NAMED && short.length < 80, short);
    noBytes(short);
  }
});

test("the other overlap codes and the old hexadecimal sentence show the same refusal without a name", () => {
  for (const raw of ["SQLITE_WIZARD_SOURCE_OVERLAP", "LOCAL_SOURCE_NEW_OVERLAP", "SQLITE_WIZARD_SOURCE_DUPLICATE", OLD_BYTES, "SQLITE_SOURCE_OVERLAP", "SQLITE_SOURCE_OVERLAP: "]) {
    assert.equal(catalogErrorText(raw)?.key, "sqliteLibrary.errors.sourceOverlapNoName", raw);
    for (const language of ["en", "pt-BR"]) {
      const text = localizedSqliteError(translator(language), raw);
      noBytes(text);
      assert.doesNotMatch(text, /{{|undefined/);
      assert.doesNotMatch(localizedSqliteError(translator(language), raw, true), /{{|undefined|\[2f/);
    }
  }
});

test("every untranslated catalog message or code becomes one generic sentence with a short code", () => {
  const cases = [
    ["source is not a directory", "SOURCE_NOT_A_DIRECTORY"],
    ["source root is not a directory", "SOURCE_NOT_A_DIRECTORY"],
    ["source root changed during verification", "SOURCE_ROOT_CHANGED"],
    ["source identity changed; explicit repair required", "SOURCE_IDENTITY_CHANGED"],
    ["source requires explicit reconciliation after a tag edit", "SOURCE_RECONCILIATION_REQUIRED"],
    ["source has a tag edit requiring reconciliation", "SOURCE_RECONCILIATION_REQUIRED"],
    ["source already has a tag edit requiring reconciliation", "SOURCE_RECONCILIATION_REQUIRED"],
    ["SOURCE_TAG_EDIT_REQUIRES_RECONCILIATION", "SOURCE_TAG_EDIT_REQUIRES_RECONCILIATION"],
    ["stale verification discarded: source was removed", "SQLITE_SOURCE_REMOVED"],
    ["SQLITE_SOURCE_REMOVED", "SQLITE_SOURCE_REMOVED"],
    ["SQLITE_CATALOG_CORRUPT", "SQLITE_CATALOG_CORRUPT"],
    ["SQLITE_CATALOG_PARENT_UNAVAILABLE", "SQLITE_CATALOG_PARENT_UNAVAILABLE"],
    ["SQLITE_LEGACY_SOURCE_LEDGER_FULL", "SQLITE_LEGACY_SOURCE_LEDGER_FULL"],
    ["SQLITE_LEGACY_SOURCE_MIGRATION_BUSY", "SQLITE_LEGACY_SOURCE_MIGRATION_BUSY"],
    ["cannot resolve source: No such file or directory (os error 2)", "SOURCE_UNAVAILABLE"],
  ];
  for (const [raw, code] of cases) {
    assert.deepEqual(catalogErrorText(raw), { key: "sqliteLibrary.errors.generic", values: { code } }, raw);
    const en = localizedSqliteError(translator("en"), raw);
    const pt = localizedSqliteError(translator("pt-BR"), raw);
    assert.equal(en, `Could not complete the operation. Technical detail: ${code}`);
    assert.equal(pt, `Não foi possível concluir. Detalhe técnico: ${code}`);
    assert.equal(localizedSqliteError(translator("pt-BR"), raw, true), `Não foi possível concluir. Detalhe: ${code}`);
    assert.ok(!en.includes("os error") && !en.includes("source root"), en);
  }
});

test("a long or byte-list message is never shown raw; short unknown codes and the translated ones are unchanged", () => {
  for (const raw of [OLD_BYTES.replace("overlapping source roots are not supported", "something else"), "x".repeat(150), "unexpected failure " + "y".repeat(120)]) {
    assert.deepEqual(catalogErrorText(raw), { key: "sqliteLibrary.errors.generic", values: { code: "SQLITE_OPERATION_FAILED" } }, raw.slice(0, 30));
    noBytes(localizedSqliteError(translator("en"), raw));
    assert.ok(localizedSqliteError(translator("pt-BR"), raw).length < 90);
  }
  // Unchanged behaviour: short unknown codes stay as they were, translated sentences keep their key and values.
  assert.equal(localizedSqliteError(translator("en"), "SQLITE_OPERATION_FAILED"), "SQLITE_OPERATION_FAILED");
  assert.equal(catalogErrorText("SQLITE_WIZARD_INDEX_BUSY").key, "sqliteLibrary.errors.indexBusy");
  assert.equal(catalogErrorText("SQLITE_WIZARD_SOURCE_PENDING").key, "sqliteLibrary.errors.sourcePending");
  assert.equal(catalogErrorText("FIRST_RUN_EXISTING_LIBRARY_REQUIRES_REVIEW").key, "sqliteLibrary.errors.existingLibrary");
  assert.equal(catalogErrorText(NEWER).key, "sqliteLibrary.errors.catalogNewer");
  assert.deepEqual(catalogErrorText(SPACE), { key: "sqliteLibrary.errors.catalogSpace", values: { needed: 120, free: 45, missing: 75 } });
  for (const language of ["en", "pt-BR"]) {
    const sourcePending = lookup(language, "sqliteLibrary.errors.sourcePending");
    assert.equal(localizedSqliteError(translator(language), "SQLITE_WIZARD_SOURCE_PENDING"), sourcePending);
  }
});

test("the new locale keys exist in both languages with matching placeholders", () => {
  for (const key of ["sourceOverlap", "sourceOverlapShort", "sourceOverlapNoName", "sourceOverlapNoNameShort", "generic", "genericShort"]) {
    const en = lookup("en", `sqliteLibrary.errors.${key}`), pt = lookup("pt-BR", `sqliteLibrary.errors.${key}`);
    assert.ok(en && pt, key);
    assert.deepEqual(en.match(/{{\w+}}/g) ?? [], pt.match(/{{\w+}}/g) ?? [], key);
  }
});
