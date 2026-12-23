import { SOURCE_CAPABILITIES } from "../../../src/utils/sourceCapabilities.ts";
import { sourceAlbumSort } from "../../../src/utils/sourceSort.ts";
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
  assert.equal(defaultAlbumSort("sqlite-1"), "album-asc");
  assert.equal(defaultAlbumSort("plex-abc"), "added_recent");
  assert.equal(validAlbumSort("plex-abc", "year-newest"), "added_recent");
  assert.equal(validAlbumSort("sqlite-1", "year-oldest"), "year-oldest");
  for (const mode of [...local, ...plex]) assert.ok(albumSortLabelKey[mode], mode);
});

test("Local 'all libraries' (no source id) offers the same sorts as one library", () => {
  assert.deepEqual(albumSortModesFor(null), albumSortModesFor("sqlite-1"));
  assert.equal(validAlbumSort(null, "year-oldest"), "year-oldest");
  assert.equal(validAlbumSort(null, "title"), "album-asc");
  assert.deepEqual(albumSortModesFor(undefined), []);
});

test("Subsonic offers the desktop's two server-side sorts, newest first by default", () => {
  const view = readFileSync(new URL("../../../src/components/NavidromeView.tsx", import.meta.url), "utf8");
  assert.deepEqual(albumSortModesFor("navidrome"), ["recent", "name"]);
  assert.deepEqual(albumSortModesFor("navidrome"), [...SOURCE_CAPABILITIES.navidrome.albumSorts]);
  assert.ok(view.includes("SOURCE_CAPABILITIES[favoritesOnly ? 'navidrome' : kind].albumSorts.map("));
  assert.ok(view.includes("sourceAlbumSort(kind, albumSort ?? ownSort)") && sourceAlbumSort("navidrome", undefined) === "recent");
  assert.equal(validAlbumSort("navidrome", "album-asc"), "recent");
  assert.equal(albumSortLabelKey.recent, "sortAddedRecent");
  assert.equal(albumSortLabelKey.name, "sortAlbumAsc");
});
