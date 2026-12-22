import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { albumSortModesFor, albumSortLabelKey, defaultAlbumSort, validAlbumSort } from "../src/remoteSort.ts";

// Simulated layer: pure option logic plus the main app's source text; no browser or server.
test("Remote offers the main app's full sort lists for Local and Plex, with the same defaults", () => {
  const main = readFileSync(new URL("../../../src/components/LocalBrowserView.tsx", import.meta.url), "utf8");
  const app = readFileSync(new URL("../../../src/App.tsx", import.meta.url), "utf8");
  const local = albumSortModesFor("sqlite-1"), plex = albumSortModesFor("plex-abc");
  assert.equal(local.length, 8);
  assert.equal(plex.length, 7);
  for (const mode of local) assert.ok(main.includes(`value: "${mode}"`), `main app Local option ${mode}`);
  for (const mode of plex) assert.ok(app.includes(`value: "${mode}"`), `main app Plex option ${mode}`);
  assert.deepEqual(albumSortModesFor("navidrome"), []);
  assert.equal(defaultAlbumSort("sqlite-1"), "album-asc");
  assert.equal(defaultAlbumSort("plex-abc"), "added_recent");
  assert.equal(validAlbumSort("plex-abc", "year-newest"), "added_recent");
  assert.equal(validAlbumSort("sqlite-1", "year-oldest"), "year-oldest");
  for (const mode of [...local, ...plex]) assert.ok(albumSortLabelKey[mode], mode);
});
