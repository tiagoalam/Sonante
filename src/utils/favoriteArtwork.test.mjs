import test from "node:test";
import assert from "node:assert/strict";
import { localAlbumForFavorite, localAlbumArtworkIdentity, sqliteFavoriteArtworkIdentity } from "./favoriteArtwork.ts";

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
