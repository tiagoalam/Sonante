import test from "node:test";
import assert from "node:assert/strict";
import { parseLrc } from "./lrcParser.ts";
import { activeLrcEventIndex, lyricsPosition } from "./lrcPlayback.ts";

test("playback position selects no line before the first timestamp and the latest line thereafter", () => {
  const parsed = parseLrc("[00:01.00]one\n[00:02.50]two\n[00:04.00]three");
  assert.deepEqual([0, 999, 1_000, 2_499, 2_500, 9_000].map(position => activeLrcEventIndex(parsed, position)),
    [null, null, 0, 0, 1, 2]);
});

test("a file's offset is respected: a positive one shows the lines sooner", () => {
  const sooner = parseLrc("[offset:250]\n[00:01.00]one\n[00:02.50]two");
  assert.deepEqual([749, 750, 2_249, 2_250].map(position => activeLrcEventIndex(sooner, position)), [null, 0, 0, 1]);
  const later = parseLrc("[offset:-375]\n[00:01.00]one\n[00:02.00]two");
  assert.deepEqual([1_374, 1_375, 2_375].map(position => activeLrcEventIndex(later, position)), [null, 0, 1]);
});

test("the line waits for the sound: the output delay comes off the player's clock", () => {
  // Observed at 1 s with 10 s elapsed, 1090 ms still in the buffers.
  assert.equal(lyricsPosition(10, 1_000, 1_000, true, 1_090), 8_910);
  assert.equal(lyricsPosition(10, 1_000, 1_500, true, 1_090), 9_410, "the clock goes on between two readings");
  assert.equal(lyricsPosition(10, 1_000, 9_000, false, 595), 9_405, "paused, it does not move");
  assert.equal(lyricsPosition(0.4, 1_000, 1_000, true, 1_090), 0, "nothing has been heard yet");
  assert.equal(lyricsPosition(10, 1_000, 1_000, true), 10_000, "without a delay, the clock as it is");
});

test("seeks in both directions use the supplied snapshot", () => {
  const parsed = parseLrc("[00:01.00]one\n[00:02.00]two\n[00:03.00]three");
  assert.equal(activeLrcEventIndex(parsed, 2_250), 1);
  assert.equal(activeLrcEventIndex(parsed, 500), null, "backward seek returns before the first line");
  assert.equal(activeLrcEventIndex(parsed, 3_000), 2, "forward seek immediately selects the current line");
  assert.equal(activeLrcEventIndex(parsed, 1_500), 0, "a later backward seek selects the earlier line");
});

test("pause and resume at the same player position keep the same line; progress changes only with a newer snapshot", () => {
  const parsed = parseLrc("[00:01.00]one\n[00:02.00]two");
  const pausedPosition = 1_600;
  assert.equal(activeLrcEventIndex(parsed, pausedPosition), 0);
  assert.equal(activeLrcEventIndex(parsed, pausedPosition), 0, "no independent clock advances while paused");
  const resumedPosition = 2_100;
  assert.equal(activeLrcEventIndex(parsed, resumedPosition), 1, "resume follows the next confirmed player snapshot");
});

test("stable duplicate timestamps select the last event at that time; plain text has no active line", () => {
  const synced = parseLrc("[00:01.00]first\n[00:01.00]second");
  assert.equal(activeLrcEventIndex(synced, 1_000), 1);
  assert.equal(activeLrcEventIndex(parseLrc("unsynchronized\ntext"), 10_000), null);
  assert.equal(activeLrcEventIndex(synced, -1), null);
  assert.equal(activeLrcEventIndex(synced, 0.5), null);
});
