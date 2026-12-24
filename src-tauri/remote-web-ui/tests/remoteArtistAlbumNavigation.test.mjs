import test from "node:test";
import assert from "node:assert/strict";
import { RemoteApiClient } from "../src/remoteApi.ts";
import {
  albumCardOpenHandler,
  beginAlbumNavigation,
  libraryDetailSurface,
  returnFromAlbum,
} from "../src/remoteNavigation.ts";

const token = "a".repeat(64);
const sources = [
  { id: "sqlite-7", name: "Local · Música", artistId: "1".repeat(64), albumId: "4".repeat(64) },
  { id: `plex-${"b".repeat(64)}`, name: "Plex · Brasilidades", artistId: "2".repeat(64), albumId: "5".repeat(64) },
  { id: "navidrome", name: "Subsonic", artistId: "3".repeat(64), albumId: "6".repeat(64) },
  { id: "jellyfin", name: "Jellyfin", artistId: "7".repeat(64), albumId: "8".repeat(64) },
];

for (const source of sources) {
  test(`artist card opens album detail, tracks, and mock playback for ${source.id.startsWith("plex-") ? "Plex" : source.id.startsWith("sqlite-") ? "Local" : source.name}`, async () => {
    const artist = { id: source.artistId, name: "Same display name" };
    const album = {
      id: source.albumId,
      artwork: source.albumId,
      title: "Fixture album",
      artist: artist.name,
      artists: [artist.name],
      artistRefs: [{ ...artist }],
      year: null,
      genres: [],
      sourceId: source.id,
      sourceName: source.name,
      trackCount: 1,
      playable: true,
      queueable: true,
      playlistable: true,
    };
    const tracks = [{ index: 0, disc: 1, title: "Fixture track", artist: artist.name, album: album.title, duration: 120 }];
    const calls = [];
    const client = new RemoteApiClient(async (path, init) => {
      const url = new URL(path, "http://remote.fixture");
      calls.push({ path, method: init?.method ?? "GET", body: init?.body ? JSON.parse(init.body) : null });
      if (url.pathname === "/api/v1/library/albums") {
        assert.equal(url.searchParams.get("source"), source.id);
        assert.equal(url.searchParams.get("artist"), artist.id);
        assert.equal(url.searchParams.get("sort"), "title");
        return Response.json({ items: [album], offset: 0, limit: 36, total: 1 });
      }
      if (url.pathname === `/api/v1/library/albums/${album.id}`) return Response.json({ album, tracks });
      if (url.pathname === "/api/v1/library/play") return Response.json({ accepted: true, media: "e".repeat(64) });
      return Response.json({ error: "unavailable" }, { status: 404 });
    });
    client.setToken(token);

    // ArtistPage uses this exact request, then AlbumCard's onOpen callback
    // forwards the opaque album ID into App's openAlbum transition.
    let surface = libraryDetailSurface(null, true);
    assert.equal(surface, "artist");
    const page = await client.getLibraryAlbums(source.id, 0, undefined, { artist: artist.id, sort: "title" });
    assert.equal(page.items[0].sourceId, source.id);
    let navigation = null;
    albumCardOpenHandler(page.items[0].id, (id) => {
      navigation = beginAlbumNavigation("library", 384, id);
    })();
    assert.equal(navigation.selectedAlbum, album.id);
    surface = libraryDetailSurface(navigation.selectedAlbum, true);
    assert.equal(surface, "album", "the selected album must render ahead of the still-selected artist");

    const detail = await client.getLibraryAlbum(navigation.selectedAlbum);
    assert.equal(detail.album.sourceId, source.id);
    assert.deepEqual(detail.album.artistRefs[0], artist);
    assert.equal(detail.tracks[0].title, "Fixture track");
    const acceptedMedia = await client.playLibraryAlbum(detail.album.id, detail.tracks[0].index);
    assert.equal(acceptedMedia, "e".repeat(64));
    assert.deepEqual(calls.at(-1).body, { album: album.id, index: 0 });

    const back = returnFromAlbum(navigation.returnTo);
    assert.equal(back.selectedAlbum, null);
    assert.equal(back.view, "library");
    assert.equal(back.scroll, 384);
    assert.equal(libraryDetailSurface(back.selectedAlbum, true), "artist");
    assert.equal(detail.album.sourceId, source.id, "source context remains bound to the opened album");
    client.close();
  });
}
