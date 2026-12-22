import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { sortLocalAlbums } from "../src/utils/localAlbumNavigation.ts";
import { LOCAL_ALBUM_SORT_MODES } from "../src/utils/albumSortOptions.ts";

// The Remote server orders pages in Rust; src-tauri/src/remote_bridge/album_sort.rs asserts the same
// fixture. This test pins the fixture to the main app's TypeScript ordering (the reference).
const path = new URL("./fixtures/album-sort-parity.json", import.meta.url);
test("the shared album-sort fixture equals the main app ordering for every local mode", () => {
  const fixture = JSON.parse(readFileSync(path, "utf8"));
  const computed = Object.fromEntries(LOCAL_ALBUM_SORT_MODES.map(mode =>
    [mode, sortLocalAlbums(fixture.albums, mode, 2026).map(album => album.id)]));
  if (process.env.UPDATE_ALBUM_SORT_FIXTURE) writeFileSync(path, JSON.stringify({ ...fixture, expected: computed }, null, 1) + "\n");
  else assert.deepEqual(fixture.expected, computed);
});
