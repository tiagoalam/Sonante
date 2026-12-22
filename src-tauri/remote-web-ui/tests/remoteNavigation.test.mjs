import { readFileSync } from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import { artistNavigationDetail } from "../src/remoteNavigation.ts";

test("album artist navigation preserves native identity and source context", () => {
  const references = [
    { id: "local-artist-ref", name: "Artist" },
    { id: "plex-artist-ref", name: "Artist" },
    { id: "subsonic-artist-ref", name: "Artist" },
  ];
  const sources = [
    ["sqlite-4", "Local · Music"],
    ["plex-" + "a".repeat(64), "Plex · Collection"],
    ["navidrome", "Subsonic"],
  ];

  references.forEach((artist, index) => {
    const [sourceId, sourceName] = sources[index];
    const detail = artistNavigationDetail(artist, sourceId, sourceName);
    assert.equal(detail.artist, artist, "keep the server-issued artist reference intact");
    assert.equal(detail.artist.id, artist.id, "do not resolve navigation from display text");
    assert.equal(detail.sourceId, sourceId);
    assert.equal(detail.sourceName, sourceName);
  });
});

test("a failed artist page load stops and waits for the retry button", async () => {
  // Simulated layer: the auto-load condition and a fake failing request; no browser.
  const { mayAutoLoadMore } = await import("../src/remoteModel.ts");
  let requests = 0, loading = false, error = null;
  for (let sighting = 0; sighting < 50; sighting++) {
    // The sentinel stays on screen after a failure, so it is seen again on every render.
    if (!mayAutoLoadMore(loading, error, 0, 4)) continue;
    requests++; error = "changed";
  }
  assert.equal(requests, 0 + 1);
  assert.equal(mayAutoLoadMore(false, null, 36, 40), true);
  const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
  assert.ok(app.includes("mayAutoLoadMore(loading, error, albums.length, total)"), "the artist page uses it");
});
