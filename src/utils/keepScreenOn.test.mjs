import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { publishKeepScreenOn, readKeepScreenOn, writeKeepScreenOn, KEEP_SCREEN_ON_EVENT } from "./keepScreenOn.ts";

const memory = () => {
  const data = new Map();
  return { getItem: (key) => data.get(key) ?? null, setItem: (key, value) => data.set(key, value) };
};

test("the Appliance keeps the screen on until told otherwise, and the Desktop only when asked", () => {
  const store = memory();
  assert.equal(readKeepScreenOn("appliance", store), true);
  assert.equal(readKeepScreenOn("desktop", store), false);
  writeKeepScreenOn(false, store);
  assert.equal(readKeepScreenOn("appliance", store), false);
  writeKeepScreenOn(true, store);
  assert.equal(readKeepScreenOn("desktop", store), true);
});

test("the player hears the choice at once and on every change", async () => {
  const target = new EventTarget();
  target.localStorage = memory();
  const sent = [];
  const stop = publishKeepScreenOn("appliance", async (enabled) => { sent.push(enabled); }, target);
  writeKeepScreenOn(false, target.localStorage);
  target.dispatchEvent(new Event(KEEP_SCREEN_ON_EVENT));
  stop();
  target.dispatchEvent(new Event(KEEP_SCREEN_ON_EVENT));
  assert.deepEqual(sent, [true, false]);
});

test("Preferences offers the choice and the App publishes it for the current mode", () => {
  const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
  assert.match(read("../components/SettingsModal.tsx"), /<KeepScreenOnPreference interfaceMode=\{interfaceMode\}/u);
  assert.match(read("../App.tsx"), /publishKeepScreenOn\(interfaceMode, enabled => invoke\("set_keep_screen_on"/u);
  assert.match(read("../../src-tauri/src/lib.rs"), /energy_inhibition::set_keep_screen_on,/u);
});
