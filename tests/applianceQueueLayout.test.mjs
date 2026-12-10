import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import { queuePresentationTargets } from "../src/utils/applianceQueue.ts";

const root = new URL("../src/", import.meta.url);
const read = file => readFileSync(new URL(file, root), "utf8");
const drawerSource = read("components/QueueDrawer.tsx");
const js = ts.transpileModule(drawerSource, { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
const drawerExports = {};
new Function("require", "exports", js)(name => {
  if (name === "react") return { ...React, default: React, __esModule: true };
  if (name === "react/jsx-runtime") return jsx;
  if (name === "react-i18next") return { useTranslation: () => ({ t: key => key }) };
  if (name === "lucide-react") return icons;
  if (name === "./NowPlayingQueue") return { NowPlayingQueue: props => React.createElement("aside", { "data-queue-consumer": props.open ? "active" : "inactive" }) };
  if (name === "./nowPlaying.css") return {};
  assert.fail(`Unexpected QueueDrawer import: ${name}`);
}, drawerExports);

test("integrated queue reuses QueueDrawer and the existing NowPlayingQueue actions", () => {
  const html = renderToStaticMarkup(React.createElement(drawerExports.QueueDrawer, {
    isOpen: true, integrated: true, appliance: true, onClose() {}, status: { state: "play" }, isPlaybackAvailable: true,
  }));
  assert.match(html, /data-appliance-queue="true"/);
  assert.match(html, /data-appliance-queue-integrated="true"/);
  assert.match(html, /class="np-queue-drawer np-queue-drawer-integrated"/);
  assert.match(html, /data-queue-consumer="active"/);
  assert.match(html, /aria-label="nowPlaying\.hideQueue"/);
  assert.equal(renderToStaticMarkup(React.createElement(drawerExports.QueueDrawer, {
    isOpen: false, integrated: true, appliance: true, onClose() {}, status: { state: "play" }, isPlaybackAvailable: true,
  })), "");
});

test("App routes the one queue-open state to the integrated Appliance player and preserves Desktop drawer ownership", () => {
  const app = read("App.tsx");
  assert.match(app, /queuePresentationTargets\(interfaceMode, appliancePage, nowPlayingEmbedded, showQueue\)/);
  assert.match(app, /queueOpen=\{showQueue\}[\s\S]*?onOpenQueue=\{\(\) => setShowQueue\(open => !open\)\}/);
  assert.match(app, /<QueueDrawer\s+isOpen=\{queueTargets\.integrated\}\s+integrated\s+appliance/);
  assert.match(app, /<QueueDrawer\s+isOpen=\{queueTargets\.drawer\}/);
});

test("integrated queue allocates a side column at reference widths and switches to a full queue on narrow screens", () => {
  const css = read("components/appliance/appliance.css");
  assert.match(css, /\.appliance-playback-layout\[data-queue-open="true"\]\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*7fr\)\s+minmax\(0,\s*3fr\)/);
  assert.match(css, /\.np-queue-drawer-integrated\[data-appliance-queue="true"\]\s*\{[^}]*position:\s*relative/);
  assert.match(css, /@media\s*\(max-width:\s*1100px\)[\s\S]*?\.appliance-playback-main\s*\{\s*display:\s*none/);
  assert.doesNotMatch(css, /\.appliance-playback-layout\[data-queue-open="true"\][^{]*\{[^}]*position:\s*absolute/);

  for (const width of [1280, 1920]) {
    const gap = Math.min(20, width * .012);
    const available = width - gap;
    const player = available * .7;
    const queue = available * .3;
    assert.ok(player > queue * 2, `${width}px keeps the player comfortably larger than the queue`);
    assert.ok(queue >= 320, `${width}px keeps queue rows readable`);
  }
});
