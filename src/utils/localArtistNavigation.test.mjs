import assert from "node:assert/strict";
import test from "node:test";
import { filterLocalAlbumsByScope } from "./localLibraryScope.ts";
import {
  albumsForLocalArtist,
  deriveLocalArtists,
  filterAndSortLocalArtists,
  localArtistBucketFirstIndices,
} from "./localArtistNavigation.ts";

const album = (id, artist, source_id = "Main") => ({
  id,
  title: `Album ${id}`,
  artist,
  source_id,
  folder_path: `${source_id}/${id}`,
  track_count: 1,
  discs: [],
});

test("derives artist album counts from the already scoped albums", () => {
  const all = [album("1", "Air", "Jazz"), album("2", "Air", "Jazz"), album("3", "Air", "Rock")];
  const scoped = filterLocalAlbumsByScope(all, "Jazz", "");
  assert.deepEqual(deriveLocalArtists(scoped), [{ id: "air", name: "Air", albumCount: 2 }]);
});

test("deduplicates case and accents with a deterministic display name", () => {
  const variants = [album("1", "João Gilberto"), album("2", "JOAO GILBERTO")];
  const forward = deriveLocalArtists(variants);
  const reverse = deriveLocalArtists([...variants].reverse());
  assert.equal(forward.length, 1);
  assert.deepEqual(forward, reverse);
  assert.equal(forward[0].albumCount, 2);
});

test("search is case and accent insensitive and sorting supports both directions", () => {
  const artists = deriveLocalArtists([
    album("1", "É Tudo"),
    album("2", "Air"),
    album("3", "B.B. King"),
  ]);
  assert.deepEqual(filterAndSortLocalArtists(artists, "e tu", "artist-asc").map((item) => item.name), ["É Tudo"]);
  assert.deepEqual(filterAndSortLocalArtists(artists, "", "artist-asc").map((item) => item.name), ["Air", "B.B. King", "É Tudo"]);
  assert.deepEqual(filterAndSortLocalArtists(artists, "", "artist-desc").map((item) => item.name), ["É Tudo", "B.B. King", "Air"]);
});

test("artist buckets expose first indices including #", () => {
  const artists = filterAndSortLocalArtists(deriveLocalArtists([
    album("1", "123"), album("2", "África"), album("3", "Air"), album("4", "Çava"),
  ]), "", "artist-asc");
  const buckets = localArtistBucketFirstIndices(artists);
  assert.equal(buckets.get("#"), artists.findIndex((item) => item.name === "123"));
  assert.equal(buckets.get("A"), artists.findIndex((item) => item.name === "África"));
  assert.equal(buckets.get("C"), artists.findIndex((item) => item.name === "Çava"));
  assert.equal(buckets.has("Z"), false);
});

test("artist discography uses the same normalized identity", () => {
  const albums = [album("1", "João Gilberto"), album("2", "JOAO GILBERTO"), album("3", "Air")];
  assert.deepEqual(albumsForLocalArtist(albums, "joao gilberto").map((item) => item.id), ["1", "2"]);
});

test("SQLite albums retain each represented track artist without double-counting an album", () => {
  const compilation = { ...album("sqlite:1:one", "Album Artist"), artist_names: ["Track Artist A", "Track Artist B", "Album Artist"] };
  const artists = deriveLocalArtists([compilation]);
  assert.deepEqual(artists.map(item => item.name).sort(), ["Album Artist", "Track Artist A", "Track Artist B"]);
  assert.ok(artists.every(item => item.albumCount === 1));
  assert.deepEqual(albumsForLocalArtist([compilation], "Track Artist B").map(item => item.id), [compilation.id]);
});

test("five thousand artists remain a data-only collection", () => {
  const albums = Array.from({ length: 10_000 }, (_, index) => album(String(index), `Artist ${index % 5_000}`));
  const artists = deriveLocalArtists(albums);
  const sorted = filterAndSortLocalArtists(artists, "", "artist-asc");
  assert.equal(sorted.length, 5_000);
  assert.equal(localArtistBucketFirstIndices(sorted).get("A"), 0);
});

test("a joined credit is listed under each artist, and its old name still opens", async () => {
  const { localArtistToOpen, displayedLocalArtists } = await import("./localArtistNavigation.ts");
  const split = [{ credit: "Amaro Freitas/Shabaka", artists: ["Amaro Freitas", "Shabaka"] }];
  const joined = { ...album("2", "Amaro Freitas/Shabaka"), artist_names: ["Amaro Freitas/Shabaka", "Amaro Freitas"], split_credits: split };
  const albums = [album("1", "Amaro Freitas"), joined, album("3", "AC/DC")];
  const artists = filterAndSortLocalArtists(deriveLocalArtists(albums), "", "artist-asc");
  assert.deepEqual(artists.map(({ name, albumCount }) => [name, albumCount]), [["AC/DC", 1], ["Amaro Freitas", 2], ["Shabaka", 1]]);
  assert.deepEqual(albumsForLocalArtist(albums, "Shabaka").map(({ id }) => id), ["2"]);
  assert.deepEqual(albumsForLocalArtist(albums, "Amaro Freitas").map(({ id }) => id), ["1", "2"]);
  assert.deepEqual(albumsForLocalArtist(albums, "amaro freitas/shabaka").map(({ id }) => id), ["2"]);
  // From an album or the player, the first of the artists opens; the credit shown does not change.
  assert.equal(localArtistToOpen(joined, "Amaro Freitas/Shabaka"), "Amaro Freitas");
  assert.equal(localArtistToOpen(albums[2], "AC/DC"), "AC/DC");
  assert.deepEqual(displayedLocalArtists(joined), ["Amaro Freitas", "Shabaka"]);
  assert.equal(joined.artist, "Amaro Freitas/Shabaka");
});
