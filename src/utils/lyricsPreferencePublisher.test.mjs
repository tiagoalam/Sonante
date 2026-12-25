import test from "node:test";
import assert from "node:assert/strict";
import { publishLyricsPreference } from "./lyricsPreferencePublisher.ts";
import { LYRICS_ENABLED_KEY, LYRICS_PREFERENCE_EVENT } from "./trackLyrics.ts";

test("the program learns the online lyrics switch at start and at each change, and nothing from a broken storage", async () => {
  const values = new Map(), sent = [], target = new EventTarget();
  target.localStorage = { getItem: key => values.get(key) ?? null };
  const stop = publishLyricsPreference(async value => { sent.push(value); }, target);
  values.set(LYRICS_ENABLED_KEY, "false");
  target.dispatchEvent(new Event(LYRICS_PREFERENCE_EVENT));
  stop();
  target.dispatchEvent(new Event(LYRICS_PREFERENCE_EVENT));
  assert.deepEqual(sent, [true, false]);
  target.localStorage = { getItem: () => { throw new Error("blocked"); } };
  publishLyricsPreference(async value => { sent.push(value); }, target)();
  assert.deepEqual(sent, [true, false]);
});
