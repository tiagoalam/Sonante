import assert from "node:assert/strict";
import test from "node:test";
import { initialSqliteIndexActivity, observeInitialSqliteIndex } from "./sqliteInitialIndex.ts";

const root = (status, extra = {}) => ({ operationId: "initial-1", sourceName: "Synthetic library", status, ...extra });

test("initial indexing snapshot cannot replace newer activity events or update after unmount", async () => {
  let listener, resolveSnapshot;
  let stops = 0;
  const received = [];
  const dispose = observeInitialSqliteIndex(async receive => {
    listener = receive;
    return () => { stops++; };
  }, () => new Promise(resolve => { resolveSnapshot = resolve; }), snapshot => received.push(snapshot.sequence), assert.fail);
  await new Promise(resolve => setImmediate(resolve));
  listener({ sequence: 3, roots: [root("indexing")] });
  resolveSnapshot({ sequence: 2, roots: [root("pending")] });
  await new Promise(resolve => setImmediate(resolve));
  listener({ sequence: 4, roots: [root("complete")] });
  dispose();
  listener({ sequence: 5, roots: [] });
  assert.deepEqual(received, [3, 4]);
  assert.equal(stops, 1);
});

test("initial Local activity distinguishes pending, live measurement, recoverable failure and empty", () => {
  const project = (...roots) => initialSqliteIndexActivity({ sequence: 0, roots }, "Connect the source and retry.", "Local Library");
  assert.equal(project(), null);
  assert.equal(project(root("pending")).phase, "pending");
  const live = project(root("indexing", { progress: { phase: "metadata", metadataProcessed: 5, metadataTotal: 8 } }));
  assert.equal(live.phase, "metadata");
  assert.equal(live.metadataProcessed, 5);
  assert.equal(project(root("indexing", { progress: { phase: "completed" } })).phase, "persisting");
  assert.deepEqual([project(root("failed")).phase, project(root("failed")).errorMessage], ["failed", "Connect the source and retry."]);
  assert.equal(project(root("complete")), null);
  assert.equal(project(root("complete", { progress: { phase: "completed" } })).phase, "completed");
});

test("a retryable batch failure is displayed even before source names are available", () => {
  const activity = initialSqliteIndexActivity(
    { sequence: 2, retryRequired: true, roots: [] }, "Try indexing again.", "Local Library",
  );
  assert.equal(activity.phase, "failed");
  assert.equal(activity.errorMessage, "Try indexing again.");
  assert.equal(activity.sourceName, "Local Library");
});
