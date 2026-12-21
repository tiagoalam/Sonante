import test from "node:test";
import assert from "node:assert/strict";
import { sqliteFavoriteUnavailable, localAlbumForFavorite, localAlbumArtworkIdentity, sqliteFavoriteArtworkIdentity } from "./favoriteArtwork.ts";

test("SQLite Local favorite resolves by the same album and opaque locator identity as FavoritesView", () => {
  const album = { id: "sqlite:4:album", folder_path: "sqlite-album://4/album", title: "Updated title" };
  const favorite = { id: album.id, source: "local", path_or_key: album.folder_path };
  assert.equal(sqliteFavoriteArtworkIdentity(favorite, true), localAlbumArtworkIdentity(album));
  assert.equal(localAlbumForFavorite(favorite, [album], true), album);
});

test("legacy Local favorite resolves through exact path identity without requiring stale title metadata", () => {
  const album = { id: "Music/Blue", folder_path: "Music/Blue", title: "Blue (Remastered)" };
  const favorite = { id: "Music/Blue", source: "local", path_or_key: "Music/Blue" };
  assert.equal(localAlbumForFavorite(favorite, [album], false), album);
});

test("unresolved legacy Local favorite in SQLite mode is not guessed from title, artist, or an ID collision", () => {
  const album = { id: "legacy-id", folder_path: "sqlite-album://4/new-release", title: "Same", artist: "Artist" };
  const favorite = { id: "legacy-id", source: "local", path_or_key: "Music/Old", title: "Same", artist: "Artist" };
  assert.equal(localAlbumForFavorite(favorite, [album], true), null);
});

test("ambiguous legacy Local path is omitted instead of choosing a different catalog release", () => {
  const favorites = { id: "Music/Blue", source: "local", path_or_key: "Music/Blue" };
  const albums = [
    { id: "one", folder_path: "Music/Blue", title: "Blue" },
    { id: "two", folder_path: "Music/Blue", title: "Blue" },
  ];
  assert.equal(localAlbumForFavorite(favorites, albums, false), null);
});

test("a SQLite favorite whose album left the loaded catalog is shown unavailable, and returns when the album does", () => {
  const album = { id: "sqlite:4:album", folder_path: "sqlite-album://4/album", title: "A" };
  const favorite = { id: album.id, source: "local", path_or_key: album.folder_path };
  const stored = JSON.stringify(favorite);
  assert.equal(sqliteFavoriteUnavailable(favorite, [album], true, true), false);
  assert.equal(sqliteFavoriteUnavailable(favorite, [], true, true), true);
  assert.equal(sqliteFavoriteUnavailable(favorite, [album], true, true), false);
  assert.equal(JSON.stringify(favorite), stored);
});

test("availability is never inferred before the catalog is ready or for non-SQLite favorites", () => {
  const favorite = { id: "sqlite:4:album", source: "local", path_or_key: "sqlite-album://4/album" };
  assert.equal(sqliteFavoriteUnavailable(favorite, [], true, false), false);
  assert.equal(sqliteFavoriteUnavailable(favorite, [], false, true), false);
  assert.equal(sqliteFavoriteUnavailable({ id: "p", source: "plex", path_or_key: "k" }, [], true, true), false);
  assert.equal(sqliteFavoriteUnavailable({ id: "L", source: "local", path_or_key: "Music/Old" }, [], true, true), false);
});
