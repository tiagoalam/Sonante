import test from "node:test";
import assert from "node:assert/strict";
import {
  applianceAnalyzerRelayMatches,
  getApplianceAnalyzerSnapshot,
  publishApplianceAnalyzerFrame,
  publishApplianceAnalyzerStatus,
  resetApplianceAnalyzer,
  subscribeApplianceAnalyzer,
} from "../src/utils/applianceAnalyzer.ts";

const frame = { leftRms: 0.2, rightRms: 0.3, leftPeak: 0.4, rightPeak: 0.5, spectrum: [0.1, 0.2] };

test("Appliance analyzer store exposes current real frames and clears unavailable data", () => {
  resetApplianceAnalyzer();
  publishApplianceAnalyzerFrame(frame);
  assert.deepEqual(getApplianceAnalyzerSnapshot().levels, frame);
  publishApplianceAnalyzerStatus({ available: true, reason: null });
  assert.equal(getApplianceAnalyzerSnapshot().status.available, true);
  publishApplianceAnalyzerStatus({ available: false, reason: "stopped" });
  assert.equal(getApplianceAnalyzerSnapshot().status.reason, "stopped");
  assert.deepEqual(getApplianceAnalyzerSnapshot().levels.spectrum, []);
  resetApplianceAnalyzer();
});

test("detached analyzer relay is bound to the active window and Appliance consumer", () => {
  const relay = { runtime: "window-1", consumerId: "consumer-1", owner: { host: "now-playing", sessionId: "session", generation: 2 }, data: frame };
  const owner = { host: "now-playing", sessionId: "session", generation: 2 };
  assert.equal(applianceAnalyzerRelayMatches(relay, "window-1", "consumer-1", owner), true);
  assert.equal(applianceAnalyzerRelayMatches(relay, "window-2", "consumer-1", owner), false);
  assert.equal(applianceAnalyzerRelayMatches(relay, "window-1", "consumer-2", owner), false);
  assert.equal(applianceAnalyzerRelayMatches(relay, "window-1", "consumer-1", { ...owner, generation: 3 }), false);
  assert.equal(applianceAnalyzerRelayMatches({ ...relay, owner: { ...relay.owner, host: "main" } }, "window-1", "consumer-1", owner), false);
});

test("detached PCM from a previous playback interval cannot revive the instrument", () => {
  resetApplianceAnalyzer();
  const since = Date.now() - 50;
  const current = { ...frame, pcmReadAtMs: since + 1 };
  publishApplianceAnalyzerFrame(current, null);
  publishApplianceAnalyzerFrame({ ...frame, pcmReadAtMs: since - 1 }, since);
  assert.deepEqual(getApplianceAnalyzerSnapshot().levels.spectrum, []);
  publishApplianceAnalyzerFrame(current, since);
  assert.equal(getApplianceAnalyzerSnapshot().levels, current);
  resetApplianceAnalyzer();
});

test("Appliance analyzer subscribers stop receiving frames after cleanup", () => {
  resetApplianceAnalyzer();
  let updates = 0;
  const unsubscribe = subscribeApplianceAnalyzer(() => { updates += 1; });
  publishApplianceAnalyzerFrame(frame);
  assert.equal(updates, 1);
  unsubscribe();
  publishApplianceAnalyzerFrame({ ...frame, leftRms: 0.6 });
  assert.equal(updates, 1);
  resetApplianceAnalyzer();
});
