import { SOURCE_CAPABILITIES } from "../../../src/utils/sourceCapabilities.ts";
import { sourceAlbumSort } from "../../../src/utils/sourceSort.ts";
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as sorts from "../src/remoteSort.ts";
import { albumSortModesFor, albumSortLabelKey, defaultAlbumSort } from "../src/remoteSort.ts";

/** A saved choice counts only when the source offers it. */
const validAlbumSort = (source, sort) => sorts.albumSortFor(sorts.withAlbumSort({}, source, sort), source);

// Simulated layer: pure option logic plus the main app's source text; no browser or server.
test("Remote offers the main app's full sort lists for Local and Plex, newest first by default", () => {
  const main = readFileSync(new URL("../../../src/components/LocalBrowserView.tsx", import.meta.url), "utf8");
  const app = readFileSync(new URL("../../../src/App.tsx", import.meta.url), "utf8");
  const local = albumSortModesFor("sqlite-1"), plex = albumSortModesFor("plex-abc");
  assert.equal(local.length, 8);
  assert.equal(plex.length, 7);
  for (const mode of local) assert.ok(main.includes(`value: "${mode}"`), `main app Local option ${mode}`);
  for (const mode of plex) assert.ok(app.includes(`value: "${mode}"`), `main app Plex option ${mode}`);
  assert.equal(defaultAlbumSort("sqlite-1"), "added-newest");
  assert.equal(defaultAlbumSort("plex-abc"), "added_recent");
  assert.equal(validAlbumSort("plex-abc", "year-newest"), "added_recent");
  assert.equal(validAlbumSort("sqlite-1", "year-oldest"), "year-oldest");
  for (const mode of [...local, ...plex]) assert.ok(albumSortLabelKey[mode], mode);
});

test("Local 'all libraries' (no source id) offers the same sorts as one library", () => {
  assert.deepEqual(albumSortModesFor(null), albumSortModesFor("sqlite-1"));
  assert.equal(validAlbumSort(null, "year-oldest"), "year-oldest");
  assert.equal(validAlbumSort(null, "title"), "added-newest");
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

test("Jellyfin offers the desktop's own four sorts, newest first by default", () => {
  assert.deepEqual(albumSortModesFor("jellyfin"), [...SOURCE_CAPABILITIES.jellyfin.albumSorts]);
  assert.equal(defaultAlbumSort("jellyfin"), sourceAlbumSort("jellyfin", undefined));
  assert.equal(validAlbumSort("jellyfin", "year"), "year");
  assert.equal(validAlbumSort("navidrome", "year"), "recent");
  for (const mode of albumSortModesFor("jellyfin")) assert.ok(albumSortLabelKey[mode], mode);
  // The order of an artist's albums is the server's; a genre follows the chosen one, as on the desktop.
  assert.deepEqual(["artist", "genre", undefined].map((filter) => sorts.albumSortApplies("jellyfin", filter)), [false, true, true]);
  assert.deepEqual(["artist", "genre", undefined].map((filter) => sorts.albumSortApplies("navidrome", filter)), [false, false, true]);
  assert.equal(sorts.albumSortApplies("plex-abc", "artist"), true);
});

test("each phone keeps the last order chosen in each source", () => {
  let saved = sorts.parseAlbumSorts(null);
  assert.deepEqual(saved, {});
  saved = sorts.withAlbumSort(saved, "sqlite-2", "artist-asc");
  saved = sorts.withAlbumSort(saved, "plex-" + "a".repeat(64), "year_desc");
  saved = sorts.withAlbumSort(saved, "jellyfin", "artist");
  saved = sorts.parseAlbumSorts(JSON.stringify(saved));
  // One choice per source, whatever the library; the others keep their own.
  assert.equal(sorts.albumSortFor(saved, null), "artist-asc");
  assert.equal(sorts.albumSortFor(saved, "sqlite-1"), "artist-asc");
  assert.equal(sorts.albumSortFor(saved, "plex-" + "b".repeat(64)), "year_desc");
  assert.equal(sorts.albumSortFor(saved, "jellyfin"), "artist");
  assert.equal(sorts.albumSortFor(saved, "navidrome"), "recent");
  assert.equal(sorts.withAlbumSort(saved, "navidrome", "year"), saved);
  for (const broken of ["", "[", "null", "3", '{"local":"gone","plex":7}']) assert.deepEqual(sorts.parseAlbumSorts(broken), {});
  const page = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
  assert.match(page, /parseAlbumSorts\(storageGet\(ALBUM_SORTS_KEY\)\)/u);
  assert.match(page, /storageSet\(ALBUM_SORTS_KEY, JSON\.stringify\(next\)\)/u);
});
