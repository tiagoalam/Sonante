import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { albumsForLocalArtist, albumsForLocalComposer, deriveLocalArtists, deriveLocalComposers } from "../src/utils/localArtistNavigation.ts";
import { localSearchIndex, rowText } from "../src/utils/unifiedSearch.ts";

const album = (id, artist, composers, extra) => ({ id, title: `Obra ${id}`, artist, artist_names: [artist], folder_path: id, track_count: 1, discs: [], composers, ...extra });
const albums = [
  album("a", "Orquestra", ["Heitor Villa-Lobos", "João/Maria"]),
  album("b", "Violonista", ["heitor villa-lobos"]),
  album("c", "Villa-Lobos Trio", undefined),
];

test("composers are listed by themselves and never as artists", () => {
  assert.deepEqual(deriveLocalComposers(albums).map(item => [item.name.toLowerCase(), item.albumCount]), [["heitor villa-lobos", 2], ["joão/maria", 1]], "one value stays one name");
  assert.deepEqual(deriveLocalArtists(albums).map(item => item.name), ["Orquestra", "Violonista", "Villa-Lobos Trio"]);
  assert.deepEqual(albumsForLocalComposer(albums, "HEITOR VILLA-LOBOS").map(item => item.id), ["a", "b"]);
  assert.deepEqual(albumsForLocalArtist(albums, "Heitor Villa-Lobos"), []);
});

test("the general search finds a composer and keeps it apart from the artist of the same name", () => {
  const rows = localSearchIndex(albums)("villa lobos".replace(" ", "-")).rows;
  assert.deepEqual(rows.map(row => [row.kind, rowText(row).title.toLowerCase()]).filter(([kind]) => kind !== "album").sort(),
    [["artist", "villa-lobos trio"], ["composer", "heitor villa-lobos"]]);
  assert.equal(new Set(rows.map(row => row.key)).size, rows.length);
});

test("a composer opens from the search and from the album, on the page that lists its albums", () => {
  const search = readFileSync(new URL("../src/components/UnifiedSearchView.tsx", import.meta.url), "utf8");
  assert.match(search, /initialComposer=\{currentDetail\.kind === "composer" \? currentDetail\.artist\.name : undefined\}/);
  const browser = readFileSync(new URL("../src/components/LocalBrowserView.tsx", import.meta.url), "utf8");
  assert.match(browser, /composerPage \? albumsForLocalComposer : albumsForLocalArtist/);
  assert.match(browser, /openNameFromRecord\(composer, true\)/);
});
