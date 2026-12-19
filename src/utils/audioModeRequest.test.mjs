import test from "node:test";
import assert from "node:assert/strict";
import { finishAudioModeRequest } from "./audioModeRequest.ts";

test("audio mode controls unlock before a hanging status refresh", async () => {
  const busy = { current: true };
  let cleared = false;
  let refreshStarted = false;
  finishAudioModeRequest(busy, () => { cleared = true; }, [() => {
    refreshStarted = true;
    return new Promise(() => {});
  }]);

  assert.equal(busy.current, false);
  assert.equal(cleared, true);
  await Promise.resolve();
  assert.equal(refreshStarted, true);
});
