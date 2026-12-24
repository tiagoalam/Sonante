import test from "node:test";
import assert from "node:assert/strict";
import { parseRemoteSnapshot } from "../src/remoteApi.ts";
import { playbackNotice } from "../src/remoteModel.ts";
import { audioRetryOffered, makePowerCommand, makeSleepCommand, sleepMinutesLeft } from "../src/remoteDevice.ts";

const state = (extra) => parseRemoteSnapshot({ schema: 1, available: true, state: "play", elapsed: 0, duration: 1, media: "", title: "",
  artist: "", album: "", source: "", audio_format: "", index: null, volume: 1, muted: false, volume_writable: false, ...extra });
const ticket = "a".repeat(32);

test("the phone shows the timer of the computer and changes only that one", () => {
  const armed = state({ sleep: { revision: 7, phase: "armed", remaining_ms: 840_001 } });
  assert.equal(sleepMinutesLeft(armed), 15);
  assert.equal(sleepMinutesLeft(state({ sleep: { revision: 7, phase: "armed", remaining_ms: 200 } })), 1);
  assert.equal(sleepMinutesLeft(state({ sleep: { revision: 8, phase: "expired", remaining_ms: 0 } })), null);
  assert.deepEqual(makeSleepCommand(armed.sleep, 30), { action: "sleep_timer", minutes: 30, revision: 7 });
  assert.deepEqual(makeSleepCommand(armed.sleep, null), { action: "sleep_timer", minutes: null, revision: 7 });
});

test("an older Sonante, or an offer this page does not know, shows no button and keeps playback working", () => {
  assert.deepEqual([state({}).sleep, state({}).power], [undefined, undefined]);
  const odd = state({ sleep: { revision: 1, phase: "later", remaining_ms: 1 }, power: { ticket, actions: ["halt"] } });
  assert.deepEqual([odd.sleep, odd.power, odd.state], [undefined, undefined, "play"]);
  assert.equal(state({ power: { ticket: "x", actions: ["restart"] } }).power, undefined);
  assert.equal(state({ power: { ticket, actions: [] } }).power, undefined);
});

test("only an offered action can be sent, with the ticket that was confirmed", () => {
  const { power } = state({ power: { ticket, actions: ["restart"] } });
  assert.deepEqual(makePowerCommand(power, "restart"), { action: "power", operation: "restart", ticket });
  assert.equal(makePowerCommand(power, "power_off"), null);
});

test("without audio the phone says why, and offers another try only when Sonante is not already at it", () => {
  const seen = (audio) => { const now = state({ available: false, state: "", audio }); return [playbackNotice(now), audioRetryOffered(now)]; };
  assert.deepEqual(seen("starting"), ["audioStarting", false]);
  assert.deepEqual(seen("waiting_source"), ["audioWaitingSource", false]);
  assert.deepEqual(seen("failed"), ["audioFailed", true]);
  assert.deepEqual(seen("not_responding"), ["audioNotResponding", true]);
  // An older Sonante, or a trouble this page does not know.
  for (const audio of [undefined, null, "exploded", 1]) assert.deepEqual(seen(audio), [null, false]);
});

test("a network folder that did not come is told with what the phone can do about it", () => {
  const seen = (extra) => playbackNotice(state({ state: "stop", folders_missing: true, ...extra }));
  assert.equal(seen({}), "foldersMissing");
  assert.equal(seen({ power: { ticket, actions: ["power_off"] } }), "foldersMissing");
  assert.equal(seen({ power: { ticket, actions: ["restart"] } }), "foldersMissingRestart");
  assert.equal(seen({ state: "play" }), null, "music from another source is playing");
  assert.equal(seen({ audio: "failed" }), "audioFailed");
  assert.deepEqual([undefined, "yes", 1].map((folders_missing) => seen({ folders_missing })), [null, null, null]);
});
