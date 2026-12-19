import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { controlFailureKind, reportShortcutFailure, QUEUE_EMPTY_EVENT } from "./playbackControlFailure.ts";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");

test("only the empty-queue code selects the empty-queue message", () => {
  assert.equal(controlFailureKind("PLAYBACK_QUEUE_EMPTY"), "queue-empty");
  for (const other of ["PLAYBACK_RESUME_UNCONFIRMED", "MPD_IO_FAILURE", "", null, undefined, { message: "PLAYBACK_QUEUE_EMPTY" }]) {
    assert.equal(controlFailureKind(other), "failed");
  }
});

test("the space shortcut announces an empty queue instead of logging an error, and logs every other failure", () => {
  const events = [], logs = [];
  const target = { dispatchEvent: event => { events.push(event.type); return true; } };
  reportShortcutFailure("player.toggle", "PLAYBACK_QUEUE_EMPTY", (...args) => logs.push(args), target);
  assert.deepEqual(events, [QUEUE_EMPTY_EVENT]);
  assert.deepEqual(logs, []);
  reportShortcutFailure("player.toggle", "MPD_IO_FAILURE", (...args) => logs.push(args), target);
  assert.deepEqual(events, [QUEUE_EMPTY_EVENT]);
  assert.deepEqual(logs, [["player.toggle", "MPD_IO_FAILURE"]]);
});

test("App, the player bar and the Now Playing host are wired to the same event and message", () => {
  assert.equal(QUEUE_EMPTY_EVENT, "sonante:queue-empty");
  assert.match(read("../App.tsx"), /reportShortcutFailure\("player\.toggle", error, logError\)/);
  assert.ok(read("../components/PlayerBar.tsx").includes(`"${QUEUE_EMPTY_EVENT}"`), "PlayerBar listens to the announcement");
  assert.match(read("../components/NowPlayingHost.tsx"), /err === "PLAYBACK_QUEUE_EMPTY" \? "queue-empty" : "failed"/);
  assert.match(read("../components/NowPlayingPresentation.tsx"), /props\.controlFailureKind === "queue-empty" \? "nowPlaying\.queueEmpty" : "nowPlaying\.controlFailed"/);
});
