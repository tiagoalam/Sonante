import assert from "node:assert/strict";
import { test } from "node:test";
import { reconcileScreen } from "../src/screenSelection.ts";

const selection = { revision: "before", intent: "mine", layout: "vu", latest: "technical" };

test("old snapshots wait, and rapid clicks send only the latest layout after own confirmation", () => {
  assert.deepEqual(reconcileScreen(selection, { revision: "before", layout: "cover" }), { kind: "waiting" });
  assert.deepEqual(reconcileScreen(selection, { revision: "after", layout: "vu", confirmation: "mine" }),
    { kind: "next", layout: "technical" });
  assert.deepEqual(reconcileScreen({ ...selection, revision: "after", intent: "second", layout: "technical" },
    { revision: "final", layout: "technical", confirmation: "second" }), { kind: "confirmed" });
});

test("local changes and other clients never authorize rebasing a queued selection", () => {
  for (const confirmation of [null, "other-client"]) {
    assert.deepEqual(reconcileScreen(selection, { revision: "external", layout: "vu", confirmation }),
      { kind: "superseded" });
  }
  assert.deepEqual(reconcileScreen(selection, undefined), { kind: "waiting" });
});
