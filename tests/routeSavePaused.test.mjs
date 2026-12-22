import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = path => readFileSync(new URL(`../src-tauri/src/${path}`, import.meta.url), "utf8");

test("saving a DAC or output mode does not use playback to prove acquisition", () => {
  const source = read("lib.rs");
  const start = source.indexOf("let switch_queue = if output_change_expected");
  const end = source.indexOf("fn uncertain_config_save_message", start);
  assert.ok(start >= 0 && end > start);
  const save = source.slice(start, end);
  assert.match(save, /restore_destination_paused/);
  assert.doesNotMatch(save, /confirm_playing_direct_route_before_commit|\.resume_saved_route\(/);
});

test("the legacy EQ switch publishes its restored position without starting playback", () => {
  const source = read("equalizer_commands.rs");
  const start = source.indexOf("fn switch_output(");
  const end = source.indexOf("#[cfg(test)]", start);
  assert.ok(start >= 0 && end > start);
  const transition = source.slice(start, end);
  assert.match(transition, /restore_transition_destination_paused/);
  assert.doesNotMatch(transition, /\.resume_eq\(/);
});
