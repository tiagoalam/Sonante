import test from "node:test";
import assert from "node:assert/strict";
import {
  APPLIANCE_QUEUE_OPEN_KEY,
  readApplianceQueueOpen,
  saveApplianceQueueOpen,
  queuePresentationTargets,
} from "./applianceQueue.ts";

test("queue preference persists only the open/closed presentation state in the normal local storage", () => {
  const values = new Map();
  const storage = {
    getItem: key => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
  };
  assert.equal(readApplianceQueueOpen(storage), false);
  saveApplianceQueueOpen(true, storage);
  assert.equal(values.get(APPLIANCE_QUEUE_OPEN_KEY), "true");
  assert.equal(readApplianceQueueOpen(storage), true);
  saveApplianceQueueOpen(false, storage);
  assert.equal(readApplianceQueueOpen(storage), false);
});

test("queue routes to one integrated Appliance player column without changing Desktop ownership", () => {
  assert.deepEqual(queuePresentationTargets("appliance", "player", true, true), { integrated: true, drawer: false });
  assert.deepEqual(queuePresentationTargets("appliance", "player", false, true), { integrated: true, drawer: false });
  assert.deepEqual(queuePresentationTargets("appliance", "home", true, true), { integrated: false, drawer: true });
  assert.deepEqual(queuePresentationTargets("appliance", "player", true, false), { integrated: false, drawer: false });
  assert.deepEqual(queuePresentationTargets("desktop", "player", true, true), { integrated: false, drawer: false });
  assert.deepEqual(queuePresentationTargets("desktop", "player", false, true), { integrated: false, drawer: true });
});
