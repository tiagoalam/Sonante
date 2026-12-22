import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const settings = readFileSync(new URL("../src/components/SettingsModal.tsx", import.meta.url), "utf8");
const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");

test("Desktop Linux presents one grid even when the coordinated projection is absent", () => {
  assert.match(settings, /const showUnifiedAudioModes = .*interfaceMode === "desktop"/);
  assert.match(settings, /\{showUnifiedAudioModes \? <>[\s\S]*?availableModes=\{\["direct", "equalized"\]\}[\s\S]*?bypassOnly/);
  assert.doesNotMatch(settings, /!coordinatedAudio && interfaceMode !== "appliance" && <EqualizerToggle/);
});

test("saved queue, audio engine, and output use separate status messages", () => {
  assert.match(app, /snapshot\.startup_queue/);
  for (const locale of ["pt-BR", "en"]) {
    const strings = JSON.parse(readFileSync(new URL(`../src/locales/${locale}.json`, import.meta.url), "utf8")).player;
    assert.ok(strings.savedQueueRestoreFailed && strings.audioOutputUnconfirmed && strings.engineUnavailable);
    assert.equal(new Set([strings.savedQueueRestoreFailed, strings.audioOutputUnconfirmed, strings.engineUnavailable]).size, 3);
  }
});
