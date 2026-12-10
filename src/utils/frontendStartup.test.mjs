import test from "node:test";
import assert from "node:assert/strict";
import { createFrontendStartup } from "./frontendStartup.ts";

test("frontend startup records monotonic marks once and exposes readiness stages", () => {
  let now = 10;
  const startup = createFrontendStartup(() => now++);
  for (const stage of ["renderer_entry", "shell_committed", "shell_frame_observed",
    "config_committed", "library_accessible", "playback_control_available"]) {
    startup.mark(stage);
    startup.mark(stage);
  }
  startup.mark("unknown_stage");
  assert.deepEqual(startup.snapshot(), {
    renderer_entry: 10,
    shell_committed: 11,
    shell_frame_observed: 12,
    config_committed: 13,
    library_accessible: 14,
    playback_control_available: 15,
  });
});

test("frontend startup ignores invalid clock samples and never adds clock domains", () => {
  const values = [NaN, Infinity, -1, Number.MAX_SAFE_INTEGER + 1, 42];
  const startup = createFrontendStartup(() => values.shift());
  for (let attempt = 0; attempt < 5; attempt += 1) startup.mark("library_accessible");
  assert.deepEqual(startup.snapshot(), { library_accessible: 42 });
  assert.equal(Object.hasOwn(startup.snapshot(), "clock_domain"), false);
});
