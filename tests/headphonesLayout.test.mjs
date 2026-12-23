// A real browser measures the headphone page: at no size and no scroll position may one box cover another.
import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import * as headphones from "../src/utils/headphones.ts";
import * as equalizer from "../src/utils/equalizer.ts";
import * as equalizerGraph from "../src/utils/equalizerGraph.ts";
import * as eqNumbers from "../src/components/eqNumbers.ts";

const chrome = [process.env.CHROME_BIN, "/usr/bin/google-chrome-stable", "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"].find(path => path && existsSync(path));
const read = path => readFileSync(new URL("../" + path, import.meta.url), "utf8");
const locale = JSON.parse(read("src/locales/pt-BR.json"));
const t = key => key.split(".").reduce((value, part) => value?.[part], locale) ?? key;

/** The real component and the real stylesheet, without the app around them. */
function page() {
  const compiled = new Map();
  const outside = {
    react: { ...React, default: React }, "react/jsx-runtime": jsx, "lucide-react": icons,
    "react-i18next": { useTranslation: () => ({ t, i18n: { language: "pt-BR" } }) },
    "../../utils/headphones": headphones, "../../utils/equalizer": equalizer, "../../utils/equalizerGraph": equalizerGraph,
    "../eqNumbers": eqNumbers, "../../services/headphones": { headphonesService: {} }, "./headphones.css": {},
    "../EqHelp": { EqHelp: () => null }, "@tauri-apps/api/event": { listen: async () => () => {} },
  };
  const load = name => {
    if (compiled.has(name)) return compiled.get(name);
    const code = ts.transpileModule(read(`src/components/headphones/${name}.${name.startsWith("use") ? "ts" : "tsx"}`), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
    const exports = {};
    compiled.set(name, exports);
    new Function("require", "exports", code)(dependency => dependency in outside ? outside[dependency] : load(dependency.slice(2)), exports);
    return exports;
  };
  const taste = { bass_db: 0, treble_db: 0, tilt_db: 0 };
  const preset = { id: "hp-t1", name: "Referência", preamp_db: 0, bands: [] };
  const headphone = { id: "h1", name: "Fone de teste", form: "over-ear",
    measurements: [{ id: "m", source: "oratory1990", rig: null, sample: null, targets: ["Harman over-ear 2018"], saved: true }],
    tunes: [{ id: "t1", name: "Referência", settings: { measurement: "m", target: "Harman over-ear 2018", taste, strength: 100 }, preset }] };
  const state = { listing: { revision: "1", downloads_allowed: true, in_use: { headphone: "h1", tune: "t1" }, headphones: [headphone] }, error: null, busy: false, edit: async () => null };
  const markup = renderToStaticMarkup(React.createElement(load("HeadphoneRoom").HeadphoneRoom, { headphone, headphones: state, active: true, playing: true, trial: null, phase: "active", transitioning: false, onTrial() {}, onBack() {}, onFineTune() {}, onError() {} }));
  // The few rules of the app's base stylesheet that change sizes.
  return `<!DOCTYPE html><meta charset="utf-8"><style>*{box-sizing:border-box;margin:0;padding:0;border:0 solid}ul{list-style:none}button,select,input{font:inherit;background:none;color:inherit}
body{font:14px/1.5 sans-serif;overflow:hidden}#scroller{overflow:auto;padding:0 24px 24px}
${read("src/components/headphones/headphones.css")}</style><div id="scroller">${markup}</div>`;
}

// Window, then the part of it the page scrolls in: under the Appliance bar and over the player, or beside the Desktop menu.
const sizes = [
  ["Appliance", 1280, 600, 1280, 420], ["Appliance", 1280, 720, 1280, 540], ["Appliance", 1280, 800, 1280, 620], ["Appliance", 1280, 1024, 1280, 844],
  ["Appliance", 1024, 768, 1024, 550], ["Appliance", 1366, 768, 1366, 588], ["Appliance", 800, 1280, 800, 1048], ["Appliance", 1920, 1080, 1920, 900],
  ["Desktop", 1280, 720, 1056, 608], ["Desktop", 1280, 800, 1056, 688], ["Desktop", 1440, 950, 1216, 838], ["Desktop", 1024, 768, 800, 656], ["Desktop", 900, 1000, 676, 888], ["Desktop", 1920, 1080, 1696, 968],
];

const measure = `(() => {
  const scroller = document.querySelector("#scroller"), boxes = [...document.querySelectorAll(".hp-figure, .hp-trials, .hp-controls")];
  let covered = 0, steps = 0;
  const end = scroller.scrollHeight - scroller.clientHeight;
  for (let y = 0; ; y = Math.min(end, y + 20)) {
    scroller.scrollTop = y; steps++;
    for (let i = 0; i < boxes.length; i++) for (let j = i + 1; j < boxes.length; j++) {
      const a = boxes[i].getBoundingClientRect(), b = boxes[j].getBoundingClientRect();
      if (Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1) covered = Math.max(covered, Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top));
    }
    if (y >= end) break;
  }
  return { boxes: boxes.length, steps, covered: Math.round(Math.max(0, covered)), sideways: scroller.scrollWidth - scroller.clientWidth };
})()`;

test("nothing on a headphone's page covers anything else, at any size, from top to bottom", { skip: chrome ? false : "no Chrome or Chromium on this machine", timeout: 90_000 }, async () => {
  const folder = await mkdtemp(join(tmpdir(), "sonante-layout-"));
  await writeFile(join(folder, "page.html"), page());
  const browser = spawn(chrome, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${join(folder, "profile")}`, "--no-first-run", "--mute-audio", "--disable-background-networking", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  try {
    const port = await new Promise((done, fail) => { let text = ""; browser.on("exit", () => fail(new Error("the browser closed"))); browser.stderr.on("data", chunk => { text += chunk; const found = text.match(/ws:\/\/127\.0\.0\.1:(\d+)/); if (found) done(found[1]); }); });
    const target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(item => item.type === "page");
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise(done => { socket.onopen = done; });
    let id = 0; const waiting = new Map();
    socket.onmessage = event => { const message = JSON.parse(event.data); waiting.get(message.id)?.(message.result); waiting.delete(message.id); };
    const send = (method, params = {}) => new Promise(done => { waiting.set(++id, done); socket.send(JSON.stringify({ id, method, params })); });
    const run = async expression => (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true })).result.value;
    await send("Page.enable");
    await send("Page.navigate", { url: pathToFileURL(join(folder, "page.html")).href });
    while (!await run(`document.readyState === "complete" && !!document.querySelector(".hp-figure")`)) await new Promise(done => setTimeout(done, 50));
    const wrong = [];
    for (const [mode, width, height, inner, visible] of sizes) {
      await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
      const seen = await run(`(() => { const s = document.querySelector("#scroller"); s.style.width = "${inner}px"; s.style.height = "${visible}px"; return ${measure}; })()`);
      assert.equal(seen.boxes, 3);
      if (seen.covered > 1 || seen.sideways > 0) wrong.push(`${mode} ${width}x${height}: ${seen.covered}px covered, ${seen.sideways}px sideways`);
    }
    socket.close();
    assert.deepEqual(wrong, []);
  } finally {
    const gone = new Promise(done => browser.once("exit", done));
    browser.kill(); await gone;
    await rm(folder, { recursive: true, force: true, maxRetries: 5 });
  }
});
