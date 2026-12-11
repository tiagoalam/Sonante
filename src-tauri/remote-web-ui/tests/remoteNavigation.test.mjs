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
