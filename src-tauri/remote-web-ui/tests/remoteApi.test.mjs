import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { flatPreset } from "../../../src/utils/equalizer.ts";
import {
  parseQueuePage,
  parseRemoteSnapshot,
  RemoteApiClient,
  RemoteApiError,
} from "../src/remoteApi.ts";
import {
  formatAudioFormat,
  formatNowPlayingArtist,
  formatTime,
  makePlaybackCommand,
  makeQueuePlayCommand,
  makeSeekCommand,
  makeVolumeCommand,
  playbackEnabled,
  queuePresentation,
  remoteConnectionFailureState,
  startSacdPlaybackFeedback,
  transitionSacdPlaybackFeedback,
  volumeEnabled,
} from "../src/remoteModel.ts";

const media = "a".repeat(64);
const revision = "q1:" + "b".repeat(64);
const token = "c".repeat(64);
const desktopVersion = JSON.parse(readFileSync(new URL("../../../package.json", import.meta.url), "utf8")).version;

test("audio formats and missing artists are presented from confirmed metadata only", () => {
  assert.equal(formatAudioFormat("44100:16:2", "pt-BR"), "44,1 kHz · 16 bit · 2 canais");
  assert.equal(formatAudioFormat("48000:24:2", "en"), "48 kHz · 24 bit · 2 channels");
  assert.equal(formatAudioFormat("2822400:dsd:2", "en"), null, "unrecognized MPD DSD reports stay raw and are never converted into inferred PCM facts");
  assert.equal(formatAudioFormat("unknown", "pt-BR"), null);
  assert.equal(formatNowPlayingArtist("Artista", "Faixa", "Escolha uma faixa"), "Artista");
  assert.equal(formatNowPlayingArtist("", "Faixa", "Escolha uma faixa"), null);
  assert.equal(formatNowPlayingArtist("", "", "Escolha uma faixa"), "Escolha uma faixa");
  assert.equal(remoteConnectionFailureState(1), "reconnecting");
  assert.equal(remoteConnectionFailureState(2), "reconnecting");
  assert.equal(remoteConnectionFailureState(3), "disconnected");
});

test("SACD feedback is tied to delayed visibility, playback confirmation, failure and cancellation", () => {
  const requestId = "request-1";
  const expectedMedia = "d".repeat(64);
  const initial = startSacdPlaybackFeedback(requestId, "album-1", 3, "a".repeat(64));
  assert.equal(initial.visible, false, "the preparation label is withheld until the requested threshold");

  const visible = transitionSacdPlaybackFeedback(initial, { type: "reveal", requestId });
  assert.equal(visible.visible, true);
  const confirming = transitionSacdPlaybackFeedback(visible, { type: "accepted", requestId, expectedMedia });
  assert.equal(confirming.phase, "confirming");
  assert.equal(transitionSacdPlaybackFeedback(confirming, {
    type: "snapshot", requestId, media: expectedMedia, state: "play", available: true,
  }), null, "only a real state snapshot for the requested media clears feedback as success");

  const failed = transitionSacdPlaybackFeedback(visible, { type: "failed", requestId });
  assert.equal(failed.phase, "failed");
  assert.equal(failed.visible, true);
  const cancelled = transitionSacdPlaybackFeedback(visible, { type: "cancelled", requestId });
  assert.equal(cancelled.phase, "cancelled");
  assert.equal(transitionSacdPlaybackFeedback(confirming, {
    type: "snapshot", requestId, media: "e".repeat(64), state: "play", available: true,
  }).phase, "cancelled", "a different active media makes the request obsolete");
  assert.equal(transitionSacdPlaybackFeedback(confirming, { type: "failed", requestId: "older-request" }), confirming,
    "an obsolete callback cannot replace a newer request's feedback");
});

test("bounded library and artwork traffic leaves worker slots for state and controls", async () => {
  const started = [];
  const pending = [];
  let active = 0;
  let peak = 0;
  const client = new RemoteApiClient((path, init) => new Promise((resolve, reject) => {
    const name = String(path);
    started.push(name);
    active += 1;
    peak = Math.max(peak, active);
    pending.push({ path: name, resolve(response) { active -= 1; resolve(response); } });
    init?.signal?.addEventListener("abort", () => { active -= 1; reject(new Error("aborted")); }, { once: true });
  }), 30_000);
  client.setToken(token);
  const jobs = [
    client.getLibraryArtwork("a".repeat(64), undefined, "local"),
    client.getLibraryAlbums("sqlite-1"),
    client.getLibraryArtists("sqlite-1"),
    client.getLibraryExplore(undefined, "navidrome"),
  ];
  for (let i = 0; i < 6; i += 1) await Promise.resolve();
  assert.equal(started.length, 2, "background requests are capped at two");
  const stateJob = client.getState();
  for (let i = 0; i < 4; i += 1) await Promise.resolve();
  assert.ok(started.includes("/api/v1/state"));
  const controlJob = client.sendControl({ action: "next", media }, "f".repeat(32));
  for (let i = 0; i < 4; i += 1) await Promise.resolve();
  assert.ok(started.includes("/api/v1/control"));
  assert.equal(started.length, 4, "essential state and control requests use the reserved slots");

  const responseFor = (path) => {
    if (path.includes("artwork")) return new Response(new Blob(["png"], { type: "image/png" }), { headers: { "content-type": "image/png" } });
    if (path === "/api/v1/state") return Response.json(state());
    if (path === "/api/v1/control") return Response.json({ accepted: true });
    if (path.includes("/explore?")) return Response.json({ suggested: [], added: [] });
    return Response.json({ items: [], offset: 0, limit: 36, total: 0 });
  };
  let cursor = 0;
  while (cursor < pending.length) {
    const item = pending[cursor++];
    item.resolve(responseFor(item.path));
    for (let i = 0; i < 6; i += 1) await Promise.resolve();
  }
  await Promise.all([...jobs, stateJob, controlJob]);
  assert.equal(peak, 4);
  client.close();
});

test("a request timeout is reported as transient unavailability rather than cancellation", async () => {
  const client = new RemoteApiClient((_path, init) => new Promise((_resolve, reject) => {
    init?.signal?.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
  }), 5);
  client.setToken(token);
  await assert.rejects(client.getState(), (error) => error.code === "unavailable");
  client.close();
});

function state(overrides = {}) {
  return {
    schema: 1,
    available: true,
    state: "play",
    elapsed: 12,
    duration: 180,
    media,
    title: "Track",
    artist: "Artist",
    album: "Album",
    source: "Local",
    audio_format: "48000:24:2",
    index: 2,
    volume: 35,
    muted: false,
    volume_writable: true,
    ...overrides,
  };
}

function page(overrides = {}) {
  return {
    revision,
    total: 2,
    offset: 0,
    tracks: [
      { index: 0, title: "One", artist: "A", album: "X", duration: 90, artwork: media },
      { index: 1, title: "Two", artist: "B", album: "Y", duration: null, artwork: null },
    ],
    ...overrides,
  };
}

test("state contract validates fields, media identity, and bounds", () => {
  assert.equal(parseRemoteSnapshot(state()).media, media);
  assert.throws(() => parseRemoteSnapshot(state({ media: "/private/path" })), RemoteApiError);
  assert.throws(() => parseRemoteSnapshot(state({ volume: 101 })), RemoteApiError);
  assert.throws(() => parseRemoteSnapshot(state({ index: -1 })), RemoteApiError);
});

test("queue contract validates page offsets, opaque revision, and artwork keys", () => {
  assert.equal(parseQueuePage(page()).tracks.length, 2);
  assert.throws(() => parseQueuePage(page({ revision: "old" })), RemoteApiError);
  assert.throws(
    () => parseQueuePage(page({ tracks: [{ ...page().tracks[0], artwork: "file:///secret" }] })),
    RemoteApiError,
  );
  assert.throws(
    () => parseQueuePage(page({ offset: 1, tracks: [{ ...page().tracks[0], index: 0 }] })),
    RemoteApiError,
  );
});

test("playback commands preserve current media, seek bounds, queue revision, and volume policy", () => {
  const snapshot = parseRemoteSnapshot(state());
  assert.deepEqual(makePlaybackCommand("pause", snapshot), { action: "pause", media });
  assert.deepEqual(makeSeekCommand(media, 42), { action: "seek", media, seconds: 42 });
  assert.equal(makeSeekCommand(media, Number.NaN), null);
  assert.deepEqual(makeQueuePlayCommand(1, revision), { action: "queue_play", index: 1, revision });
  assert.equal(makeQueuePlayCommand(1, "stale"), null);
  assert.deepEqual(makeVolumeCommand(snapshot, 60, true, false), { action: "volume", value: 60 });
  assert.equal(makeVolumeCommand(state({ volume_writable: false }), 60, true, false), null);
  assert.equal(playbackEnabled(snapshot, true, false), true);
  assert.equal(playbackEnabled(snapshot, false, false), false);
  assert.equal(volumeEnabled(state({ volume_writable: false }), true, false), false);
  assert.equal(formatTime(61.9), "1:01");
  assert.equal(queuePresentation("ready", null, 0), "empty");
  assert.equal(queuePresentation("ready", "changed", 2), "error");
});

test("API pairing, bearer requests, artwork MIME, and command ACK use the existing contract", async () => {
  const calls = [];
  const fetcher = async (path, init) => {
    calls.push({ path, init });
    if (path === "/api/v1/pair") {
      return new Response(JSON.stringify({ schema: 1, token, expires_in: 1 }), {
        headers: { "content-type": "application/json" },
      });
    }
    if (path === "/api/v1/control") {
      return new Response(JSON.stringify({ accepted: true }), {
        headers: { "content-type": "application/json" },
      });
    }
    if (path.includes("artwork/")) {
      return new Response(new Blob(["png"], { type: "image/png" }), {
        headers: { "content-type": "image/png" },
      });
    }
    return new Response(JSON.stringify(state()), {
      headers: { "content-type": "application/json" },
    });
  };

  const client = new RemoteApiClient(fetcher);
  assert.equal(await client.pair("123456", "Android test"), token);
  client.setToken(token);
  assert.equal((await client.getState()).title, "Track");
  assert.equal((await client.getArtwork(media)).type, "image/png");
  assert.equal((await client.getQueueArtwork(media)).type, "image/png");
  await client.sendControl({ action: "next", media }, "request_123456");

  const imageCalls = calls.filter((call) => call.path.includes("artwork"));
  assert.equal(imageCalls.length, 2);
  for (const call of calls.slice(1)) {
    assert.equal(call.init.credentials, "omit");
    assert.equal(call.init.redirect, "error");
    assert.equal(call.init.referrerPolicy, "no-referrer");
    assert.equal(call.init.headers.Authorization, "Bearer " + token);
  }
  assert.equal(calls[2].init.headers.Accept, "image/png,image/jpeg,image/webp,image/gif");
  assert.equal(calls[4].init.headers["Content-Type"], "application/json");
  assert.deepEqual(JSON.parse(calls[4].init.body).command, { action: "next", media });
  client.close();
});

test("library artwork accepts Plex GIF thumbnails through the bounded image contract", async () => {
  const client = new RemoteApiClient(async () =>
    new Response(new Blob(["GIF89a"], { type: "image/gif" }), {
      headers: { "content-type": "image/gif" },
    }),
  );
  client.setToken("test-token");
  const artwork = await client.getLibraryArtwork("a".repeat(64), undefined, "plex");
  assert.equal(artwork.type, "image/gif");
  client.close();
});

test("API rejects unsafe paths, missing authentication, and invalid image responses", async () => {
  let calls = 0;
  const client = new RemoteApiClient(async () => {
    calls += 1;
    return new Response("{}", { status: 401, headers: { "content-type": "application/json" } });
  });
  await assert.rejects(client.getState(), (error) => error.code === "unauthorized");
  await assert.rejects(
    client.getArtwork("../private"),
    (error) => error.code === "invalid",
  );
  assert.equal(calls, 1);

  const badImage = new RemoteApiClient(async () =>
    new Response("<svg/>", { headers: { "content-type": "image/svg+xml" } }),
  );
  badImage.setToken(token);
  await assert.rejects(
    badImage.getArtwork(media),
    (error) => error.code === "artwork_missing",
  );
  badImage.close();

  const oversized = new RemoteApiClient(async () =>
    new Response(new Blob([new Uint8Array(2 * 1024 * 1024 + 1)], { type: "image/png" }), {
      headers: { "content-type": "image/png" },
    }),
  );
  oversized.setToken(token);
  await assert.rejects(
    oversized.getArtwork(media),
    (error) => error.code === "artwork_missing",
  );
  oversized.close();
  client.close();
});

test("API maps server error codes without exposing response text", async () => {
  const client = new RemoteApiClient(async () =>
    new Response(JSON.stringify({ error: "changed", secret: token }), {
      status: 409,
      headers: { "content-type": "application/json" },
    }),
  );
  client.setToken(token);
  await assert.rejects(client.getState(), (error) => {
    assert.equal(error.code, "changed");
    assert.equal(error.message, "changed");
    assert.equal(error.message.includes(token), false);
    return true;
  });
  client.close();
});

test("collection API uses authenticated same-origin paths and only sends opaque selection ids", async () => {
  const key = "d".repeat(64);
  const calls = [];
  const album = {
    id: key, title: "Wave", artist: "Antonio Carlos Jobim", artists: ["Antonio Carlos Jobim"],
    year: "1967", genres: ["Bossa nova"], sourceId: "sqlite-4", sourceName: "Local", trackCount: 1,
    artwork: key, playable: true, queueable: true, playlistable: true,
    artistRefs: [{ id: "e".repeat(64), name: "Antonio Carlos Jobim" }],
  };
  const fetcher = async (path, init) => {
    calls.push({ path: String(path), init });
    if (String(path).endsWith("/sources")) return Response.json({ items: [{ id: "sqlite-4", name: "Local", trackCount: 80 }, { id: "navidrome", name: "Subsonic", trackCount: null }, { id: `plex-${"c".repeat(64)}`, name: "Plex · Music", trackCount: null }] });
    if (String(path).includes("/artists?")) return Response.json({ items: [{ id: "e".repeat(64), name: "Antonio Carlos Jobim", trackCount: 1, albumCount: 1 }], offset: 0, limit: 36, total: 1 });
    if (String(path).includes("/genres?")) return Response.json({ items: ["Bossa nova"], offset: 0, limit: 36, total: 1 });
    if (String(path).includes("/search?")) return Response.json({ artists: [{ id: "e".repeat(64), name: "Antonio Carlos Jobim", albumCount: 1 }], albums: [album], tracks: [], limited: false });
    if (String(path).includes("/favorites?")) return Response.json({ items: [album], offset: 0, limit: 36, total: 1 });
    if (String(path).includes("/explore?")) return Response.json({ suggested: [album], added: [album] });
    if (String(path).includes("/album-artwork/")) return new Response(new Blob(["png"], { type: "image/png" }), { headers: { "content-type": "image/png" } });
    if (String(path) === "/api/v1/library/play") return Response.json({ accepted: true, media: "d".repeat(64) });
    if (String(path).includes("/albums/")) return Response.json({ album, tracks: [{ index: 0, disc: 1, title: "Wave", artist: "Jobim", album: "Wave", duration: 180 }] });
    return Response.json({ items: [album], offset: 0, limit: 36, total: 1 });
  };
  const client = new RemoteApiClient(fetcher);
  client.setToken(token);
  assert.equal((await client.getLibrarySources())[0].id, "sqlite-4");
  assert.equal((await client.getLibrarySources())[1].trackCount, null);
  assert.ok((await client.getLibrarySources())[2].id.startsWith("plex-"));
  assert.equal((await client.getLibraryAlbums("sqlite-4" )).items[0].title, "Wave");
  await client.getLibraryAlbums(`plex-${"c".repeat(64)}`);
  assert.ok(calls.some((call) => call.path.includes("source=sqlite-4") && call.path.includes("limit=36")));
  assert.equal((await client.getLibraryArtists("sqlite-4")).items[0].albumCount, 1);
  assert.equal((await client.getLibraryGenres("sqlite-4")).items[0], "Bossa nova");
  assert.equal((await client.searchLibrary("Tom Jobim", "sqlite-4")).albums[0].id, key);
  assert.equal((await client.searchLibrary("Tom Jobim", "navidrome")).artists[0].name, "Antonio Carlos Jobim");
  assert.equal((await client.getLibraryFavorites()).items[0].id, key);
  assert.equal((await client.getLibraryExplore()).suggested[0].id, key);
  assert.equal((await client.getLibraryAlbum(key)).tracks[0].title, "Wave");
  assert.equal((await client.getLibraryArtwork(key)).type, "image/png");
  assert.equal(await client.playLibraryAlbum(key, 0), "d".repeat(64));
  const playCall = calls.find((call) => call.path === "/api/v1/library/play");
  assert.deepEqual(JSON.parse(playCall.init.body), { album: key, index: 0 });
  assert.ok(calls.every((call) => call.init.credentials === "omit" && call.init.redirect === "error"));
  assert.ok(calls.every((call) => call.init.headers.Authorization === "Bearer " + token));
  await assert.rejects(client.playLibraryAlbum("../local", 0), (error) => error.code === "invalid");
  client.close();
});

test("Remote album parsing accepts only the SACD preparation capability", async () => {
  const id = "a".repeat(64);
  const album = {
    id, artwork: id, title: "Stereo SACD", artist: "Artist", artists: ["Artist"], year: null,
    genres: [], sourceId: "sqlite-4", sourceName: "Local", trackCount: 2, playable: true,
    preparation: "sacd", queueable: false, playlistable: false,
  };
  const client = new RemoteApiClient(async () => Response.json({ items: [album], offset: 0, limit: 36, total: 1 }));
  client.setToken(token);
  assert.equal((await client.getLibraryAlbums("sqlite-4")).items[0].preparation, "sacd");
  album.preparation = "arbitrary";
  await assert.rejects(client.getLibraryAlbums("sqlite-4"), (error) => error.code === "unavailable");
  client.close();
});

test("Local folders use opaque folder identities and never accept client paths", async () => {
  const calls = [];
  const client = new RemoteApiClient(async (path) => {
    calls.push(String(path));
    return Response.json({ items: [{ id: media, name: "Jazz" }], offset: 0, limit: 50, total: 1 });
  });
  client.setToken(token);
  const page = await client.getLocalFolders();
  assert.equal(page.items[0].id, media);
  assert.ok(calls[0].includes("/library/folders?source=local"));
  await client.getLocalFolders(media);
  assert.ok(calls[1].includes(`parent=${media}`));
  await client.getLocalFolders(undefined, 0, undefined, "sqlite-4");
  assert.ok(calls[2].includes("source=sqlite-4"), "a selected catalog library scopes its folder page");
  await assert.rejects(() => client.getLocalFolders("/home/remote-test/Music"), RemoteApiError);
  await assert.rejects(() => client.getLocalFolders(undefined, 0, undefined, "/home/remote-test/Music"), RemoteApiError);
});

test("a selected Local library scopes each paged collection query", async () => {
  const paths = [];
  const client = new RemoteApiClient(async (path) => {
    paths.push(String(path));
    return Response.json({ items: [], offset: 0, limit: String(path).includes("/folders?") ? 50 : 36, total: 0 });
  });
  client.setToken(token);
  await client.getLibraryAlbums("sqlite-7");
  await client.getLibraryArtists("sqlite-7");
  await client.getLibraryGenres("sqlite-7");
  await client.getLibraryYears("sqlite-7");
  await client.getLocalFolders(undefined, 0, undefined, "sqlite-7");
  assert.deepEqual(paths.map((path) => new URLSearchParams(path.split("?", 2)[1]).get("source")),
    ["sqlite-7", "sqlite-7", "sqlite-7", "sqlite-7", "sqlite-7"]);
  client.close();
});

test("home, favorites, playlists, radio, and audio use bounded authenticated contracts", async () => {
  const album = "d".repeat(64);
  const playlist = "e".repeat(64);
  const revision = "f".repeat(64);
  const station = "a".repeat(64);
  const item = "b".repeat(64);
  const albumDto = {
    id: album, title: "Fixture", artist: "Artist", artists: ["Artist"], year: "2024", genres: [],
    sourceId: "sqlite-2", sourceName: "Local", trackCount: 1, artwork: album, playable: true, favorite: true,
  };
  const playlistDto = { id: playlist, name: "Favorites", trackCount: 1, playableCount: 1, updatedAt: 5 };
  const stationDto = { id: station, name: "Fixture Radio", countryCode: "BR", tags: ["jazz"], codec: "MP3", bitrate: 128, manual: false, favorite: false };
  const calls = [];
  const fetcher = async (path, init) => {
    const url = String(path);
    calls.push({ path: url, init });
    if (url === "/api/v1/library/capabilities") return Response.json({
      serverName: "Sonante Desktop", desktopVersion, protocolVersion: "1",
      features: { collection: true, favorites: true, playlists: true, radio: true, audio: true, queue: true },
      sources: [{ id: "sqlite-2", name: "Local", trackCount: 12, capabilities: ["albums", "artists", "genres", "search", "favorites", "playlists"] }],
    });
    if (url.startsWith("/api/v1/library/favorites?")) return Response.json({ items: [albumDto], offset: 0, limit: 36, total: 1 });
    if (url === "/api/v1/library/favorites/toggle") return Response.json({ accepted: true, favorite: JSON.parse(init.body).enabled });
    if (url.startsWith("/api/v1/library/playlists?")) return Response.json({ items: [playlistDto], offset: 0, limit: 36, total: 1 });
    if (url.startsWith(`/api/v1/library/playlists/${playlist}?`)) return Response.json({
      id: playlist, name: "Favorites", revision, updatedAt: 5, offset: 0, limit: 36, total: 1,
      items: [{ id: item, index: 0, title: "Track", artist: "Artist", album: "Fixture", duration: 60, source: "Local", playable: true }],
    });
    if (url === "/api/v1/library/playlists/play") return Response.json({ accepted: true, skippedCount: 0 });
    if (url === "/api/v1/library/radio/filters") return Response.json({ countries: [{ name: "BR", stationcount: 5 }], genres: [{ name: "jazz", stationcount: 8 }] });
    if (url.startsWith("/api/v1/library/radio/favorites?")) return Response.json({ items: [stationDto], offset: 0, limit: 36, total: 1 });
    if (url.startsWith("/api/v1/library/radio/search?")) return Response.json({ items: [stationDto], offset: 0, limit: 40, hasMore: false });
    if (url === "/api/v1/library/radio/favorite") return Response.json({ accepted: true, favorite: JSON.parse(init.body).enabled });
    if (url === "/api/v1/library/radio/play") return Response.json({ accepted: true });
    if (url === "/api/v1/library/audio") return Response.json({
      health: "ok", playbackConsistent: true, inputFormat: "48000:24:2", playbackOptions: { repeat: false, single: "off", random: true },
      route: null, dsp: null, signalPath: null,
    });
    throw new Error(`unexpected request: ${url}`);
  };
  const client = new RemoteApiClient(fetcher);
  client.setToken(token);
  assert.equal((await client.getCapabilities()).sources[0].capabilities.includes("artists"), true);
  assert.equal((await client.getLibraryFavorites(0, undefined, "all")).items[0].favorite, true);
  assert.equal(await client.toggleFavorite(album, false), false);
  assert.equal((await client.getPlaylists()).items[0].playableCount, 1);
  assert.equal((await client.getPlaylist(playlist)).items[0].title, "Track");
  await client.playPlaylist(playlist, revision, 0);
  assert.equal((await client.getRadioFilters()).countries[0].name, "BR");
  assert.equal((await client.getRadioFavorites()).items[0].name, "Fixture Radio");
  assert.equal((await client.searchRadio({ name: "Jazz", country: "BR", genre: "jazz" })).items.length, 1);
  await client.toggleRadioFavorite(station, true);
  await client.playRadio(station);
  assert.equal((await client.getAudioInfo()).playbackOptions.random, true);
  for (const call of calls) {
    assert.equal(call.init.credentials, "omit");
    assert.equal(call.init.redirect, "error");
    assert.equal(call.init.headers.Authorization, "Bearer " + token);
    assert.equal(call.path.startsWith("http"), false);
  }
  const playlistPlay = calls.find((call) => call.path === "/api/v1/library/playlists/play");
  assert.deepEqual(JSON.parse(playlistPlay.init.body), { playlist, revision, index: 0 });
  const radioPlay = calls.find((call) => call.path === "/api/v1/library/radio/play");
  assert.deepEqual(JSON.parse(radioPlay.init.body), { station });
  assert.equal(calls.some((call) => call.path.includes("stream_url") || call.path.includes("token=")), false);
  client.close();
});

test("queue and playlist edits transmit the displayed revision and opaque selections", async () => {
  const album = "d".repeat(64);
  const track = "e".repeat(64);
  const playlist = "f".repeat(64);
  const playlistRevision = "1".repeat(64);
  const item = "2".repeat(64);
  const target = "3".repeat(64);
  const calls = [];
  const client = new RemoteApiClient(async (path, init) => {
    calls.push({ path, body: JSON.parse(init.body), auth: init.headers.Authorization });
    return Response.json({ accepted: true, id: playlist });
  });
  client.setToken(token);

  const queuePage = page();
  queuePage.tracks[0].occurrence = item;
  assert.equal(parseQueuePage(queuePage).tracks[0].occurrence, item);
  queuePage.tracks[0].occurrence = "/untrusted/path";
  assert.throws(() => parseQueuePage(queuePage), RemoteApiError);

  const queue = { action: "queue_add", album, index: 2, track, placement: "next", revision };
  await client.sendControl(queue, "request_123456");
  assert.deepEqual(calls[0], {
    path: "/api/v1/control",
    body: { request_id: "request_123456", command: queue },
    auth: `Bearer ${token}`,
  });

  const move = { action: "move", playlist, revision: playlistRevision, item, target };
  assert.equal(await client.editPlaylist(move), playlist);
  assert.deepEqual(calls[1], {
    path: "/api/v1/library/playlists/edit",
    body: move,
    auth: `Bearer ${token}`,
  });
  await assert.rejects(client.editPlaylist({ ...move, target: "2" }), (error) => error.code === "invalid");
  assert.equal(calls.length, 2);
  client.close();
});

test("Navidrome favorite tracks and confirmed signal path are additive contracts", async () => {
  const album = "d".repeat(64);
  const track = "e".repeat(64);
  let transportRate = 192000;
  const client = new RemoteApiClient(async (path, init) => {
    assert.equal(init.headers.Authorization, `Bearer ${token}`);
    if (path === "/api/v1/library/favorites/tracks?source=navidrome&offset=0&limit=8") {
      return Response.json({
        offset: 0, limit: 8, total: 1,
        items: [{ album, index: 2, title: "Fixture", artist: "Artist", albumTitle: "Album", duration: 100, favorite: true, favoriteId: track }],
      });
    }
    if (path === "/api/v1/library/favorites/track") {
      assert.deepEqual(JSON.parse(init.body), { album, track, enabled: false });
      return Response.json({ accepted: true, favorite: false });
    }
    assert.equal(path, "/api/v1/library/audio");
    return Response.json({
      health: "available", playbackConsistent: true, inputFormat: null, playbackOptions: null,
      route: null, dsp: null, signalPath: null,
      signalPathDetails: {
        inputFormat: "96000:24:2",
        confirmedAccess: "exclusive",
        confirmedDestination: "device",
        transport: { kind: "pcm", source_rate: 96000, output_rate: transportRate, channels: 2, epoch: 1 },
        output: { format: "S24_LE", rate: 192000, channels: 2 },
      },
    });
  });
  client.setToken(token);
  assert.equal((await client.getTrackFavorites()).items[0].favoriteId, track);
  await client.toggleTrackFavorite(album, track, false);
  assert.equal((await client.getAudioInfo()).signalPathDetails.output.format, "S24_LE");
  transportRate = -1;
  await assert.rejects(client.getAudioInfo(), (error) => error.code === "unavailable");
  client.close();
});

test("year navigation, current Subsonic favorite, and listening history remain bounded contracts", async () => {
  const album = "d".repeat(64);
  const track = "e".repeat(64);
  const calls = [];
  const client = new RemoteApiClient(async (path, init) => {
    const url = String(path);
    calls.push({ url, init });
    if (url.startsWith("/api/v1/library/years?")) return Response.json({
      items: [{ year: "2024", count: 12 }], offset: 0, limit: 36, total: 1,
    });
    if (url.startsWith("/api/v1/library/albums?")) return Response.json({
      items: [], offset: 0, limit: 36, total: 0,
    });
    if (url === "/api/v1/library/current-track?media=" + media) return Response.json({
      supported: true, album, track, favorite: true,
    });
    if (url === "/api/v1/library/favorites/track") {
      assert.deepEqual(JSON.parse(init.body), { album, track, enabled: false });
      return Response.json({ accepted: true, favorite: false });
    }
    if (url === "/api/v1/library/history?limit=2") return Response.json({
      items: [{ title: "Track", artist: "Artist", album: "Record", source: "Subsonic", playedAt: 1_700_000_000_000,
        media_locator: "private-song", file_path: "/private/music/track.flac" }],
    });
    throw new Error("unexpected request: " + url);
  });
  client.setToken(token);
  assert.equal((await client.getLibraryYears("sqlite-2")).items[0].year, "2024");
  await client.getLibraryAlbums("sqlite-2", 0, undefined, { year: "2024", sort: "artist" });
  assert.deepEqual(await client.getCurrentTrackFavorite(media), { supported: true, album, track, favorite: true });
  await client.toggleTrackFavorite(album, track, false);
  const history = await client.getRecentListening(2);
  assert.deepEqual(history, [{ title: "Track", artist: "Artist", album: "Record", source: "Subsonic", playedAt: 1_700_000_000_000 }]);
  assert.ok(calls.some(({ url }) => url.includes("source=sqlite-2") && url.includes("year=2024") && url.includes("sort=artist")));
  assert.ok(calls.every(({ init }) => init.credentials === "omit" && init.redirect === "error"));
  await assert.rejects(client.getCurrentTrackFavorite("../private"), (error) => error.code === "invalid");
  await assert.rejects(client.getRecentListening(9), (error) => error.code === "invalid");
  client.close();
});

test("current navigation resolves exact opaque artist and album identities", async () => {
  const media = "a".repeat(64);
  const albumId = "b".repeat(64);
  const artistId = "c".repeat(64);
  let requested = "";
  const album = { id: albumId, artwork: albumId, title: "Wave", artist: "Jobim", artists: ["Jobim"],
    year: "1967", genres: [], sourceId: "sqlite-2", sourceName: "Local", trackCount: 9, playable: true,
    queueable: true, playlistable: true, artistRefs: [{ id: artistId, name: "Jobim" }] };
  const client = new RemoteApiClient(async (path) => {
    requested = String(path);
    return Response.json({ album });
  });
  client.setToken(token);
  assert.deepEqual(await client.getCurrentNavigation(media), { album });
  assert.ok(requested.endsWith(`/current-navigation?media=${media}`));
  await assert.rejects(client.getCurrentNavigation("../private"), (error) => error.code === "invalid");
  client.close();
});


test("screen confirmation is optional and independent of playback readiness", () => {
  const previous = state();
  const revision = "d".repeat(32);
  const current = parseRemoteSnapshot({ ...previous, available: false, screen: { layout: "vu", revision } });
  assert.deepEqual(current.screen, { layout: "vu", revision });
  assert.equal(current.media, previous.media);
  assert.equal(parseRemoteSnapshot(previous).screen, undefined);
  assert.deepEqual(parseRemoteSnapshot({ ...previous, screen: { layout: "lyrics", revision } }).screen,
    { layout: "lyrics", revision });
  assert.throws(() => parseRemoteSnapshot({ ...previous, screen: { layout: "unknown", revision } }));
});

test("Remote accepts only sanitized playback diagnostic codes for actionable DSD consent guidance", () => {
  const snapshot = parseRemoteSnapshot(state({ available: false, playback_error: { code: "dsd_conversion_requires_authorization" } }));
  assert.equal(snapshot.playback_error.code, "dsd_conversion_requires_authorization");
  assert.throws(() => parseRemoteSnapshot(state({ playback_error: { code: "SONANTE_EQ_DSD_CONVERSION_NOT_AUTHORIZED" } })), RemoteApiError);
  assert.throws(() => parseRemoteSnapshot(state({ playback_error: { code: "dsd_conversion_requires_authorization", raw: "private path" } })), RemoteApiError);
});

test("audio controls expose confirmed route and saved presets with bounded commands", async () => {
  const reference = { kind: "built_in", id: "flat" };
  const preset = flatPreset();
  const headers = [];
  const commands = [];
  const client = new RemoteApiClient(async (url, init) => {
    headers.push(new Headers(init.headers).get("Authorization"));
    if (url === "/api/v1/library/audio") return Response.json({
      health: "available", playbackConsistent: true, inputFormat: null, playbackOptions: null,
      route: null, dsp: null, signalPath: null, mode: "equalizer", outputDevice: null,
      controls: { modeRevision: null, applyRevision: media, compareRevision: media, appliedSelected: false,
        presetRevision: token, selectedPreset: reference, presets: [{reference, name: "Flat"}],
        runtime: { applied: null, verified: true, inPath: true, protection: null,
          comparison: { token: "cmp_1_1", side: "reference", source: preset,
            effective_gain_db: -1, interrupted: false } } },
    });
    assert.equal(url, "/api/v1/control");
    commands.push(JSON.parse(init.body).command);
    return Response.json({ accepted: true });
  });
  client.setToken(token);
  const info = await client.getAudioInfo();
  assert.equal(info.mode, "equalizer");
  assert.deepEqual(info.controls.selectedPreset, reference);
  assert.equal(info.controls.runtime.comparison.token, "cmp_1_1");
  const selection = {action: "audio_preset", revision: info.controls.presetRevision, reference};
  const apply = {action: "audio_apply_preset", revision: info.controls.applyRevision};
  await client.sendControl(selection, "request-audio-1");
  await client.sendControl(apply, "request-audio-2");
  assert.deepEqual(commands, [selection, apply]);
  assert.ok(headers.every(value => value === `Bearer ${token}`));
});
