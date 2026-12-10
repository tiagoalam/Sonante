import test from "node:test";
import assert from "node:assert/strict";
import { createApplianceFullscreenController } from "./applianceWindow.ts";

function fixture(initial = false) {
  let current = initial;
  const changes = [];
  const calls = [];
  const controller = createApplianceFullscreenController({
    isFullscreen: async () => current,
    setFullscreen: async value => { calls.push(value); current = value; },
  }, value => changes.push(value), error => { throw error; });
  return { controller, calls, changes, isFullscreen: () => current };
}

test("Appliance enters fullscreen once and restores the prior Desktop window state", async () => {
  const state = fixture(false);
  await state.controller.enter();
  assert.equal(state.isFullscreen(), true);
  assert.deepEqual(state.calls, [true]);
  await state.controller.leave();
  assert.equal(state.isFullscreen(), false);
  assert.deepEqual(state.calls, [true, false]);
});

test("a temporary fullscreen exit stays out until the Appliance window is left", async () => {
  const state = fixture(false);
  await state.controller.enter();
  await state.controller.exit();
  await state.controller.sync();
  assert.equal(state.isFullscreen(), false);
  assert.deepEqual(state.calls, [true, false]);
  await state.controller.leave();
  assert.equal(state.isFullscreen(), false);
  assert.deepEqual(state.calls, [true, false]);
});

test("return to Desktop preserves a window that was already fullscreen before Appliance", async () => {
  const state = fixture(true);
  await state.controller.enter();
  assert.deepEqual(state.calls, []);
  await state.controller.exit();
  assert.equal(state.isFullscreen(), false);
  await state.controller.leave();
  assert.equal(state.isFullscreen(), true);
  assert.deepEqual(state.calls, [false, true]);
});

test("an immediate Appliance-to-Desktop change cannot race fullscreen entry", async () => {
  let resolveStatus;
  let current = false;
  const calls = [];
  let queries = 0;
  const controller = createApplianceFullscreenController({
    isFullscreen: () => queries++ === 0 ? new Promise(resolve => { resolveStatus = resolve; }) : Promise.resolve(current),
    setFullscreen: async value => { calls.push(value); current = value; },
  }, () => {}, error => { throw error; });
  const entering = controller.enter();
  const leaving = controller.leave();
  await Promise.resolve();
  resolveStatus(current);
  await Promise.all([entering, leaving]);
  assert.equal(current, false);
  assert.deepEqual(calls, []);
});
