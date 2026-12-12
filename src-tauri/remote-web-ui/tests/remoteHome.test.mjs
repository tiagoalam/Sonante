import test from "node:test";
import assert from "node:assert/strict";
import { homeSuggestions, parseRemoteHomeShortcuts, reorderRemoteHomeShortcut, updateRemoteHomeShortcut, defaultRemoteHomeShortcuts } from "../src/remoteHome.ts";

test("home shortcut preferences use defaults and discard invalid or duplicate entries", () => {
  assert.deepEqual(parseRemoteHomeShortcuts(null), defaultRemoteHomeShortcuts);
  assert.deepEqual(parseRemoteHomeShortcuts("not-json"), defaultRemoteHomeShortcuts);
  assert.deepEqual(parseRemoteHomeShortcuts(JSON.stringify(["library", "bogus", "library", "screen", 2])), ["library", "screen"]);
});

test("home shortcuts can be added, removed, capped, and reordered without remote side effects", () => {
  let selected = [...defaultRemoteHomeShortcuts];
  selected = updateRemoteHomeShortcut(selected, "radio", true);
  assert.deepEqual(selected, [...defaultRemoteHomeShortcuts, "radio"]);
  assert.deepEqual(reorderRemoteHomeShortcut(selected, "radio", -1), ["library", "explore", "favorites", "playlists", "radio", "now"]);
  selected = updateRemoteHomeShortcut(selected, "library", false);
  selected = updateRemoteHomeShortcut(selected, "queue", true);
  assert.equal(selected.length, 6);
  assert.equal(updateRemoteHomeShortcut(selected, "equalizer", true).length, 6);
  assert.deepEqual(updateRemoteHomeShortcut(selected, "queue", false), ["explore", "favorites", "playlists", "now", "radio"]);
});

test("home suggestions remain available without history and exclude recently added duplicates", () => {
  const recent = [{ id: "shared" }, { id: "recent-only" }];
  const suggestions = [{ id: "shared" }, { id: "suggested-only" }];
  assert.deepEqual(homeSuggestions(false, recent, suggestions), [{ id: "suggested-only" }]);
  assert.deepEqual(homeSuggestions(true, recent, suggestions), []);
  assert.deepEqual(homeSuggestions(false, recent, [{ id: "shared" }]), []);
});
