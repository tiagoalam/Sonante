import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { pickExploreSuggestions } from "../src/utils/explore.ts";

test("Remote collection fallback shares Explore's initial presentation and diversity criteria", () => {
  const { albums, expected } = JSON.parse(readFileSync(new URL("./fixtures/remoteCollectionSuggestions.json", import.meta.url), "utf8"));
  const entries = albums.map(album => ({ source: "local", album, key: JSON.stringify(["local", album.id]) }));
  const noShuffle = () => 0.999999;
  assert.deepEqual(pickExploreSuggestions(entries, [], noShuffle).map(({ album }) => album.id), expected);
  assert.deepEqual(pickExploreSuggestions([], [], noShuffle), []);
});
