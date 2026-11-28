import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import * as icons from "lucide-react";

function loadTs(path, dependencies = {}) {
  const code = ts.transpileModule(readFileSync(new URL(path, import.meta.url), "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  const exports = {};
  new Function("require", "exports", code)(name => {
    assert.ok(name in dependencies, `unexpected import ${name} in ${path}`);
    return dependencies[name];
  }, exports);
  return exports;
}

const service = loadTs("../src/services/updateChecker.ts", { "@tauri-apps/api/core": { invoke: () => Promise.resolve() } });
const text = {
  "updates.newVersion": "Nova versão do Sonante disponível",
  "updates.message": ({ latest, installed }) => `A versão ${latest} está disponível. Você está usando a ${installed}.`,
  "updates.viewRelease": "Ver release",
  "updates.later": "Mais tarde",
  "updates.dismiss": "Dispensar aviso de atualização",
  "updates.releaseOpenError": "Não foi possível abrir a página da release.",
  "updates.preferencesTitle": "Atualizações",
  "updates.preference": "Verificar atualizações automaticamente",
  "updates.privacy": "A conexão automática usa HTTPS do GitHub.",
  "updates.preferenceError": "Não foi possível salvar.",
};
const t = (key, options) => typeof text[key] === "function" ? text[key](options ?? {}) : text[key] ?? key;
const noticeModule = loadTs("../src/components/UpdateAvailableNotice.tsx", {
  react: React,
  "react/jsx-runtime": await import("react/jsx-runtime"),
  "lucide-react": icons,
  "@tauri-apps/plugin-opener": { openUrl: () => Promise.resolve() },
  "react-i18next": { useTranslation: () => ({ t }) },
  "../services/updateChecker": service,
});
const preferenceModule = loadTs("../src/components/UpdateCheckPreference.tsx", {
  react: React,
  "react/jsx-runtime": await import("react/jsx-runtime"),
  "react-i18next": { useTranslation: () => ({ t }) },
  "../services/updateChecker": service,
  "../utils/frontendDiagnostics": { logError: () => {} },
});

test("release links can only be constructed for stable SemVer tags on the official repo", () => {
  assert.equal(service.officialReleaseUrl("v0.7.3"), "https://github.com/tiagoalam/Sonante/releases/tag/v0.7.3");
  assert.equal(service.officialReleaseUrl("0.7.10"), "https://github.com/tiagoalam/Sonante/releases/tag/0.7.10");
  assert.equal(service.officialReleaseUrl("v0.7.3+linux"), "https://github.com/tiagoalam/Sonante/releases/tag/v0.7.3%2Blinux");
  for (const unsafe of ["https://evil.example", "../evil", "v0.7.3/evil", "v0.7.3-rc.1", "v01.2.3", "v0.7.3?next=evil"]) {
    assert.equal(service.officialReleaseUrl(unsafe), null, unsafe);
  }
});

test("update notice is polite, keyboard-operable and does not take focus", () => {
  const markup = renderToStaticMarkup(React.createElement(noticeModule.UpdateAvailableNotice, {
    update: {
      status: "update_available", installed_version: "0.7.3", latest_version: "0.7.4",
      release_tag: "v0.7.4", notification_available: true, checked: true,
    },
    onDismiss() {},
  }));
  assert.match(markup, /role="status"/);
  assert.match(markup, /aria-live="polite"/);
  assert.match(markup, /Nova versão do Sonante disponível/);
  assert.match(markup, /Ver release/);
  assert.match(markup, /Mais tarde/);
  assert.match(markup, /type="button"/);
  assert.doesNotMatch(markup, /autofocus/i);
});

test("automatic-check preference is a labeled native checkbox", () => {
  const markup = renderToStaticMarkup(React.createElement(preferenceModule.UpdateCheckPreference));
  assert.match(markup, /<label/);
  assert.match(markup, /type="checkbox"/);
  assert.match(markup, /Verificar atualizações automaticamente/);
  assert.match(markup, /HTTPS do GitHub/);
});

test("update-check backend does not depend on playback or library commands", () => {
  const source = readFileSync(new URL("../src-tauri/src/update_checker.rs", import.meta.url), "utf8");
  assert.doesNotMatch(source, /AudioState|MpdSupervisor|play_tracks|seek_playback|sqlite_library/);
  assert.match(source, /REQUEST_TIMEOUT: Duration = Duration::from_secs\(5\)/);
  assert.match(source, /redirect\(Policy::none\(\)\)/);
});
