import test from "node:test";
import assert from "node:assert/strict";
import { audioStartupSettled, awaitingAudioStartup } from "./audioStartup.ts";

const gate = (settled, over = {}) => awaitingAudioStartup({ bootstrapError: null, firstRun: false, retrying: false, health: "starting", settled, ...over });

test("startup screen is only for an engine that has never resolved", () => {
  assert.equal(gate(false), true);
  assert.equal(gate(true), false, "a later starting value is a transition");
  assert.equal(gate(false, { health: "available" }), false);
  assert.equal(gate(false, { health: "unavailable" }), false, "unavailability is shown, not masked as startup");
});

test("bootstrap errors, first run and an explicit retry never use the startup screen", () => {
  assert.equal(gate(false, { bootstrapError: "x" }), false);
  assert.equal(gate(false, { firstRun: true }), false);
  assert.equal(gate(false, { retrying: true }), false);
});

test("the latch needs a configured profile and a resolved health, and never unlatches", () => {
  assert.equal(audioStartupSettled(false, "starting", true), false);
  assert.equal(audioStartupSettled(false, "available", false), false, "first run or unloaded config does not settle");
  assert.equal(audioStartupSettled(false, "available", true), true);
  assert.equal(audioStartupSettled(false, "unavailable", true), true);
  assert.equal(audioStartupSettled(true, "starting", true), true);
});
