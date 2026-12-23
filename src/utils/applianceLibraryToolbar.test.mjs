import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";

const componentSource = readFileSync(new URL("../components/appliance/ApplianceLibraryToolbar.tsx", import.meta.url), "utf8");
const localSource = readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8");
const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
const styles = readFileSync(new URL("../components/appliance/appliance.css", import.meta.url), "utf8");
const queueMenuSource = readFileSync(new URL("../components/QueueInsertionMenu.tsx", import.meta.url), "utf8");

function loadToolbar() {
  const js = ts.transpileModule(componentSource, {
    fileName: "ApplianceLibraryToolbar.tsx",
    compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText;
  const exports = {};
  new Function("require", "exports", js)(id => {
    if (id === "react/jsx-runtime") return jsx;
    if (id === "lucide-react") return icons;
    if (id === "react-i18next") return { useTranslation: () => ({ t: key => key }) };
    assert.fail(`Unexpected module: ${id}`);
  }, exports);
  return exports.ApplianceLibraryToolbar;
}

test("selected library/source is displayed in the Appliance header before the filter disclosure", () => {
  const Toolbar = loadToolbar();
  const html = renderToStaticMarkup(React.createElement(Toolbar, {
    title: "Library",
    sourceNavigation: React.createElement("nav", { "data-source-navigation": true }, "Local"),
    librarySelection: React.createElement("div", { className: "appliance-library-selection", "data-selected-library": true }, "Jazz Collection"),
    filters: React.createElement("button", null, "Search"),
  }));
  const sourceIndex = html.indexOf("data-source-navigation");
  const selectionIndex = html.indexOf("data-selected-library");
  const filtersIndex = html.indexOf("<details");
  assert.ok(sourceIndex >= 0 && selectionIndex > sourceIndex);
  assert.ok(filtersIndex > selectionIndex);
  assert.ok(html.includes("Jazz Collection"));
});

test("Local and Plex selections are wired into the header and absent from filter contents", () => {
  assert.match(localSource, /librarySelection=\{applianceLibrarySelection\}/);
  const localFilters = localSource.slice(localSource.indexOf("const applianceFilters = <>"), localSource.indexOf("const applianceStatus"));
  assert.ok(localFilters.length > 0);
  assert.doesNotMatch(localFilters, /localBrowser\.libraryScope/);

  assert.match(appSource, /librarySelection=\{appliancePlexLibrarySelection\}/);
  const plexFilters = appSource.slice(appSource.indexOf("const appliancePlexFilters = <>"), appSource.indexOf("  const handlePlexContextBack"));
  assert.ok(plexFilters.length > 0);
  assert.doesNotMatch(plexFilters, /selectedLibrary\?\.key|plex\.libraryLabel/);
  assert.match(appSource, /const applianceLibrarySourceNavigation[\s\S]*?labels=\{\{ local:.*plex:.*navidrome:/s);
});

test("Appliance filter controls use consistent touch targets and centered icons", () => {
  assert.match(styles, /\.appliance-library-filter-panel button\s*\{[^}]*display:\s*inline-flex;[^}]*min-width:\s*48px;[^}]*min-height:\s*48px;[^}]*align-items:\s*center;[^}]*justify-content:\s*center;/s);
  assert.match(styles, /\.appliance-library-filter-view-controls \[role="group"\] button\s*\{[^}]*width:\s*48px;[^}]*height:\s*48px;/s);
  assert.match(styles, /\.appliance-library-filter-view-controls select\s*\{[^}]*height:\s*48px;/s);
});


test("filter toolbar stacks above album-card layers while portal context menus remain global", () => {
  assert.match(styles, /\.appliance-library-toolbar\s*\{[^}]*position:\s*relative;[^}]*z-index:\s*1;/s);
  assert.match(styles, /\.appliance-library-content\s*\{[^}]*position:\s*relative;[^}]*z-index:\s*0;/s);
  assert.match(styles, /\.appliance-library-filter-panel\s*\{[^}]*position:\s*absolute;[^}]*z-index:\s*5;/s);
  assert.match(queueMenuSource, /createPortal\([\s\S]*?data-queue-actions-menu className="fixed inset-0 z-\[80\]"/);
});

test("the queue menu never shares the corner of the play button", () => {
  assert.match(styles, /\[data-interface-mode="appliance"\] \.album-queue-trigger\s*\{[^}]*right:\s*auto;[^}]*left:\s*6px;/s);
  assert.match(styles, /@media \(hover: none\)[\s\S]*?justify-content:\s*flex-end;/);
  assert.match(appSource, /data-interface-mode=\{interfaceMode\}/);
});

test("the Appliance panel that gathers everything is called Options, never Filters", () => {
  assert.match(componentSource, /t\("appliance\.options"\)/);
  for (const [language, label] of [["pt-BR", "Opções"], ["en", "Options"]]) {
    const { appliance } = JSON.parse(readFileSync(new URL(`../locales/${language}.json`, import.meta.url), "utf8"));
    assert.equal(appliance.options, label);
    assert.equal(appliance.filters, undefined);
  }
});
