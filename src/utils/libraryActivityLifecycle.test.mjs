import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsxRuntime from "react/jsx-runtime";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import * as catalogErrorText from "./catalogErrorText.ts";
import { createLibraryActivityVisibility, LIBRARY_ACTIVITY_SUCCESS_HIDE_MS } from "./libraryActivityLifecycle.ts";

function scheduler() {
  const tasks = new Map(); let next = 0;
  return {
    tasks,
    schedule(callback, delay) { const id = ++next; tasks.set(id, { callback, delay }); return id; },
    cancel(id) { tasks.delete(id); },
    fire(id) { const task = tasks.get(id); if (task) { tasks.delete(id); task.callback(); } },
  };
}

function visibilityFixture() {
  const clock = scheduler(), published = [];
  const visibility = createLibraryActivityVisibility(value => published.push(value), clock.schedule, clock.cancel);
  return { clock, published, visibility };
}

test("successful activity hides after 30 seconds even while Local is unmounted", () => {
  const { clock, published, visibility } = visibilityFixture();
  visibility.begin("op-1");
  visibility.update({ operationId: "op-1", phase: "completed" });
  const [[id, timer]] = clock.tasks;
  assert.equal(LIBRARY_ACTIVITY_SUCCESS_HIDE_MS, 30_000);
  assert.equal(timer.delay, LIBRARY_ACTIVITY_SUCCESS_HIDE_MS);
  assert.equal(visibility.isHidden("op-1"), false, "completion does not hide immediately");
  // The controller belongs to App, not LocalBrowserView; navigating away only
  // unmounts the consumer and leaves this deadline alive.
  clock.fire(id);
  assert.equal(visibility.isHidden("op-1"), true);
  assert.deepEqual(published, [null, "op-1"]);
});

test("manual dismissal persists across view remounts and a new operation reactivates the panel", () => {
  const { clock, published, visibility } = visibilityFixture();
  visibility.begin("op-1");
  visibility.update({ operationId: "op-1", phase: "failed" });
  assert.equal(clock.tasks.size, 0, "errors do not auto-hide");
  visibility.dismiss("op-1");
  assert.equal(visibility.isHidden("op-1"), true);
  // Re-rendering or remounting the Local view does not recreate this state.
  assert.equal(visibility.isHidden("op-1"), true);
  visibility.begin("op-2");
  assert.equal(visibility.isHidden("op-2"), false);
  assert.deepEqual(published, [null, "op-1", null]);
});

test("new operations cancel old timers and stale operation events cannot revive old results", () => {
  const { clock, visibility } = visibilityFixture();
  visibility.begin("op-1");
  visibility.update({ operationId: "op-1", phase: "completed" });
  const id = [...clock.tasks.keys()][0];
  visibility.begin("op-2");
  assert.equal(clock.tasks.size, 0);
  visibility.update({ operationId: "op-1", phase: "failed" });
  clock.fire(id);
  assert.equal(visibility.isHidden("op-1"), false);
  assert.equal(visibility.isHidden("op-2"), false);
  assert.equal(clock.tasks.size, 0);
});

test("duplicate completion events do not restart the success deadline; failures remain visible", () => {
  const { clock, visibility } = visibilityFixture();
  visibility.update({ operationId: "op-1", phase: "metadata" });
  assert.equal(clock.tasks.size, 0);
  visibility.update({ operationId: "op-1", phase: "completed" });
  const firstId = [...clock.tasks.keys()][0];
  visibility.update({ operationId: "op-1", phase: "completed" });
  assert.deepEqual([...clock.tasks.keys()], [firstId]);
  clock.fire(firstId);
  visibility.begin("op-2");
  visibility.update({ operationId: "op-2", phase: "failed" });
  assert.equal(clock.tasks.size, 0);
  assert.equal(visibility.isHidden("op-2"), false);
});

test("StrictMode effect replay re-arms one completion timer without reviving a dismissed result", () => {
  const { clock, visibility } = visibilityFixture();
  visibility.update({ operationId: "op-1", phase: "completed" });
  const firstId = [...clock.tasks.keys()][0];
  visibility.dispose();
  assert.equal(clock.tasks.size, 0);
  visibility.update({ operationId: "op-1", phase: "completed" });
  assert.equal(clock.tasks.size, 1);
  const replayId = [...clock.tasks.keys()][0];
  assert.notEqual(replayId, firstId);
  clock.fire(replayId);
  assert.equal(visibility.isHidden("op-1"), true);
  visibility.dispose();
  visibility.update({ operationId: "op-1", phase: "completed" });
  assert.equal(clock.tasks.size, 0);
  assert.equal(visibility.isHidden("op-1"), true);
});

const panelSource = readFileSync(new URL("../components/LibraryActivityPanel.tsx", import.meta.url), "utf8");
const panelJs = ts.transpileModule(panelSource, {
  compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText;
const panelModule = { exports: {} };
const Icon = ({ children, ...props }) => React.createElement("svg", props, children);
new Function("exports", "require", "module", panelJs)(panelModule.exports, name => {
  if (name === "react") return { ...React, default: React, __esModule: true };
  if (name === "react/jsx-runtime") return jsxRuntime;
  if (name === "lucide-react") return { Database: Icon, FolderOpen: Icon, RotateCw: Icon, X: Icon };
  if (name === "../utils/catalogErrorText") return catalogErrorText;
  if (name === "react-i18next") return { useTranslation: () => ({ t: key => key }) };
  throw new Error(`Unexpected module: ${name}`);
}, panelModule);
const { LibraryActivityPanel } = panelModule.exports;

function renderActivity(visibility, activity) {
  return renderToStaticMarkup(React.createElement(LibraryActivityPanel, {
    activity,
    hidden: visibility.isHidden(activity?.operationId),
    onDismiss: operationId => visibility.dismiss(operationId),
  }));
}

function activity(operationId, phase) {
  return {
    operationId, phase, operation: "add", sourceName: "Test library", metadataTotal: 0,
    metadataProcessed: 0, filesExamined: 10, audioFilesFound: 2, identifiedAlbums: 1,
    identifiedArtists: 1, countsProvisional: false,
    ...(phase === "failed" ? { errorMessage: "Test failure" } : {}),
  };
}

test("integrated activity panel stays visible while running and hides after success deadline", () => {
  const { clock, visibility } = visibilityFixture();
  const running = activity("ui-op-1", "scanning");
  visibility.begin(running.operationId);
  visibility.update(running);
  assert.match(renderActivity(visibility, running), /data-library-activity="scanning"/);

  const completed = activity("ui-op-1", "completed");
  visibility.update(completed);
  assert.match(renderActivity(visibility, completed), /data-library-activity="completed"/);
  const [[timerId, timer]] = clock.tasks;
  assert.equal(timer.delay, 30_000);
  clock.fire(timerId);
  assert.equal(renderActivity(visibility, completed), "");
});

test("integrated activity panel keeps failures visible and its dismiss action hides the matching operation", () => {
  const { clock, visibility } = visibilityFixture();
  const failed = activity("ui-op-failed", "failed");
  visibility.begin(failed.operationId);
  visibility.update(failed);
  assert.equal(clock.tasks.size, 0);
  const html = renderActivity(visibility, failed);
  assert.match(html, /data-library-activity="failed"/);
  assert.match(html, /Test failure/);
  assert.match(html, /aria-label="sqliteLibrary\.activity\.dismiss"/);
  // The panel's onDismiss callback is wired to this same lifecycle controller.
  visibility.dismiss(failed.operationId);
  assert.equal(renderActivity(visibility, failed), "");
});

test("App connects the lifecycle controller's hidden state to the rendered activity panel", () => {
  const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const browser = readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8");
  assert.match(app, /sqliteActivityVisibilityRef\.current\?\.update\(sqliteProgress\)/);
  assert.match(app, /sqliteActivityHidden:\s*hiddenSqliteActivityId === sqliteProgress\?\.operationId/);
  assert.match(browser, /<LibraryActivityPanel activity=\{sqliteProgress\} hidden=\{sqliteActivityHidden\}\s+onDismiss=\{onSqliteActivityDismiss\} onRetry=\{onSqliteRetryInitialIndex\}/);
  assert.match(panelSource, /if \(!activity \|\| hidden\) return null/);
});
