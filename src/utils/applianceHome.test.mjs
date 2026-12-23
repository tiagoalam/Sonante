import { remoteSource } from "../../tests/support/remoteSource.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import i18next from "i18next";
import * as applianceHome from "./applianceHome.ts";
import * as musicSources from "./musicSources.ts";
import * as audioExperience from "./audioExperience.ts";
import * as appBootstrap from "./appBootstrap.ts";
import * as favoriteArtwork from "./favoriteArtwork.ts";
import * as albumCarousel from "./applianceAlbumCarousel.ts";

const resource = language => JSON.parse(readFileSync(new URL("../locales/" + language + ".json", import.meta.url), "utf8"));
const source = readFileSync(new URL("../components/appliance/ApplianceHome.tsx", import.meta.url), "utf8");

async function fixture(language = "pt-BR", hooks = React, options = {}) {
  const i18n = i18next.createInstance();
  await i18n.init({ lng: language, resources: { [language]: { translation: resource(language) } }, interpolation: { escapeValue: false } });
  const exports = {};
  const compiled = ts.transpileModule(source, { fileName: "ApplianceHome.tsx", compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
  const actions = { opened: null, played: null, loadedAlbum: null, menu: null, playback: null, shortcutPreference: null, shortcut: null };
  const componentHooks = { ...hooks, useRef: current => ({ current }) };
  const dependencies = {
    react: { ...componentHooks, default: componentHooks, __esModule: true },
    "react/jsx-runtime": jsx,
    "lucide-react": icons,
    "react-i18next": { useTranslation: () => ({ t: i18n.t.bind(i18n) }) },
    "../../services/audio": { audioService: { playTracks: async tracks => { actions.played = tracks; } } },
    "../../services/favorites": { favoritesService: options.favorites ?? { getFavorites: async () => [] } },
    "../../services/history": { historyService: { list: async () => null, subscribe: async () => () => {} } },
    "../../services/plex": { plexService: { getAlbumTracks: async () => [{ rating_key: "track-1", title: "Plex song", media_locator: { kind: "plex", server_id: "server-1", part_key: "/part/1", rating_key: "track-1" } }] } },
    "../source/RemoteSource": remoteSource(), "../../services/navidrome": { remoteLibraries: { jellyfin: options.jellyfin, navidrome: options.navidrome ?? { album: async () => ({ songs: [{ id: "song-1", title: "Nav song" }] }), play: async (...args) => { actions.navidromePlay = args; }, songNavigation: async () => ({ account_id: "a", album_id: "b" }), status: async () => ({ connection_id: "connection-1", account_id: "a" }), favorites: async () => [] } } },
    "../../types/config": {},
    "../../types/local": {},
    "../../types/audio": {},
    "../../utils/frontendDiagnostics": { logError: () => {} },
    "../../utils/usePlaybackAttempt": { usePlaybackAttempt: () => ({ failure: null, run: work => { actions.playback = Promise.resolve(work({})); return actions.playback; } }) },
    "../../utils/applianceHome": applianceHome,
    "../../utils/favoriteArtwork": favoriteArtwork,
    "../../utils/applianceAlbumCarousel.ts": albumCarousel,
    "../../utils/musicSources": musicSources,
    "../../utils/playerNavigation": { localAlbumForMedia: (_media, albums) => albums.find(album => album.discs.some(disc => disc.folder_path === _media.uri.split("/").slice(0, -1).join("/"))) ?? null },
    "../../utils/queueAlbumLoader": {
      resolveSqliteAlbumForTrack: async () => { throw new Error("unexpected SQLite lookup"); },
      loadLocalAlbumQueue: async album => { actions.loadedAlbum = album; return [{ title: "Track 1" }, { title: "Track 2" }]; },
    },
    "../../utils/navidromeTracks": { navidromeQueueTrack: (status, song) => ({ ...song, media_locator: { kind: "navidrome", connection_id: status.connection_id, account_id: status.account_id, song_id: song.id } }) },
    "../../utils/queueActions": { plexQueueTrack: track => track },
    "../../utils/audioExperience": audioExperience,
    "../../utils/appBootstrap": {
      ...appBootstrap,
      readApplianceShortcutPreference: () => [...appBootstrap.DEFAULT_APPLIANCE_SHORTCUTS],
      saveApplianceShortcutPreference: shortcuts => { actions.shortcutPreference = [...shortcuts]; },
    },
    "../SearchAlbumArtwork": { LocalSearchAlbumArtwork: () => null },
    "../TrackArtwork": { TrackArtwork: () => null },
    "../PlexImage": { PlexImage: () => null },
    "../NavidromeArtwork": { Artwork: () => null },
    "../PlaybackRequestNotice": { PlaybackRequestNotice: () => null },
    "../QueueInsertionMenu": { useQueueInsertion: () => ({
      open: (_event, request) => { actions.menu = request; },
      trigger: request => React.createElement("button", { type: "button", "data-queue-trigger": true, onClick: () => { actions.menu = request; } }, "menu"),
      menu: null, notice: null,
    }) },
  };
  new Function("require", "exports", compiled)(id => {
    assert.ok(id in dependencies, `ApplianceHome: ${id}`);
    return dependencies[id];
  }, exports);
  const Home = exports.ApplianceHome;
  const route = (access, processing = "off") => ({
    destination: access === "exclusive" ? { kind: "device", deviceId: "hw:CARD=USB,DEV=0" } : { kind: "system_default" },
    access, processing,
  });
  const props = {
    config: { first_run: false, audio_output_type: "pipewire", alsa_device: "hw:CARD=USB,DEV=0", sources: { local: true, plex: true, navidrome: true }, local_folders: [], online_artwork_enabled: false },
    localAlbums: [], localReady: true, localCatalogError: false, sqliteBacked: false, onlineArtworkEnabled: false,
    isLibraryUpdating: false, isPlaybackAvailable: true, selectedOutputName: "FIIO K17 — DAC (hw:CARD=USB,DEV=0)",
    playback: { state: "pause", current_media: null, audio_route: null, shared_dsp: null },
    onOpenAlbum() {}, onOpenHeardAlbum() {}, onOpenShortcut(id) { actions.shortcut = id; },
    availableShortcuts: ["direct", "equalizer", "albums", "artists", "favorites", "playlists", "radio", "genres", "decades", "explore", "history", "sessions", "compare", "sources", "audio-output", "remote", "settings", "player"],
  };
  const render = changes => renderToStaticMarkup(React.createElement(Home, { ...props, ...changes }));
  const confirmedPlayback = (confirmed, operation = "stable", state = "confirmed") => ({
    ...props.playback,
    audio_route: { generation: 1, operationId: null, operation, route: { state, requested: confirmed, confirmed }, applied: confirmed, evidence: [], diagnostic: null, pcmAcquired: null, exclusiveAccessConfirmed: null, legacyIssues: [] },
  });
  return { i18n, render, route, confirmedPlayback, props, Home, actions };
}

async function loadFavoriteAlbums({ favoriteList = [], navidromeFavorites = [], navidromeStatus,
  favoriteLoad, includeStatus = false, sources = { local: true, plex: true, navidrome: true }, albums = [], sqliteBacked = true } = {}) {
  const effects = [];
  const state = [];
  let cursor = 0;
  const hooks = { ...React,
    useState(initial) {
      const index = cursor++;
      if (!(index in state)) state[index] = index === 0 ? null : index === 1 || index === 2 ? []
        : typeof initial === "function" ? initial() : initial;
      return [state[index], next => { state[index] = typeof next === "function" ? next(state[index]) : next; }];
    },
    useEffect(effect) { effects.push(effect); }, useMemo: calculate => calculate(),
  };
  const navidrome = {
    status: navidromeStatus ?? (async () => ({ connection_id: "connection-1", account_id: "account-1" })),
    favorites: async () => navidromeFavorites,
    album: async () => ({ songs: [] }), play: async () => {}, songNavigation: async () => null,
  };
  const { Home, props } = await fixture("en", hooks, {
    favorites: { getFavorites: favoriteLoad ?? (async () => favoriteList) }, navidrome,
  });
  Home({ ...props, localAlbums: albums, sqliteBacked,
    config: { ...props.config, sources } });
  const stop = effects[2]();
  for (let index = 0; index < 8; index++) await new Promise(resolve => setTimeout(resolve, 0));
  stop?.();
  return includeStatus ? { items: state[2], status: state[6] } : state[2];
}

test("Home prioritizes the collection and renders the six default appliance shortcuts without claiming an unconfirmed route", async () => {
  const { i18n, render } = await fixture();
  const html = render();
  assert.ok(html.includes(i18n.t("appliance.yourMusic")));
  assert.ok(html.includes(i18n.t("appliance.shortcutSettings.customize")));
  const shortcuts = [...html.matchAll(/data-appliance-shortcut="([^"]+)"/g)].map(match => match[1]);
  assert.deepEqual(shortcuts, ["direct", "equalizer", "favorites", "playlists", "radio", "history"]);
  assert.doesNotMatch(html, /appliance-source-card|data-appliance-shortcut="visualizations"/);
  assert.ok(html.includes(i18n.t("appliance.audioModeUnavailable")));
  assert.ok(!html.includes("FIIO K17"), "a configured DAC name is not reported as active without confirmed route evidence");
  assert.ok(source.indexOf('className="appliance-home-shortcuts"') < source.indexOf('className="appliance-home-section appliance-home-heard"'));
  assert.ok(source.indexOf('className="appliance-home-section appliance-home-heard"') < source.indexOf('className="appliance-home-section appliance-home-recent"'));
});

test("shortcut highlighting and DAC name follow the confirmed runtime route, not the saved preference", async () => {
  const { render, route, confirmedPlayback } = await fixture();
  const direct = render({ playback: confirmedPlayback(route("exclusive")) });
  assert.match(direct, /data-appliance-shortcut="direct" data-active="true" aria-current="true"/);
  assert.ok(direct.includes("FIIO K17 — DAC"));
  assert.ok(direct.includes("ALSA Direct"));
  assert.doesNotMatch(direct, /data-appliance-shortcut="equalizer" data-active="true"/);

  const eq = render({ playback: confirmedPlayback(route("shared", "equalizer")) });
  assert.match(eq, /data-appliance-shortcut="equalizer" data-active="true" aria-current="true"/);
  assert.doesNotMatch(eq, /data-appliance-shortcut="direct" data-active="true"/);
  assert.doesNotMatch(eq, /FIIO K17/);

  const uncertain = render({ playback: confirmedPlayback(route("exclusive"), "uncertain", "uncertain") });
  assert.ok(uncertain.includes("Audio mode unconfirmed") || uncertain.includes("Modo de áudio não confirmado"));
  assert.doesNotMatch(uncertain, /data-appliance-shortcut="direct" data-active="true"/);
});

test("audio shortcuts reflect the confirmed route, dispatch their destination, and lock during a transition", async () => {
  const hooks = { ...React, useState: value => [typeof value === "function" ? value() : value], useEffect: () => {}, useMemo: calculate => calculate() };
  const { Home, confirmedPlayback, props, route } = await fixture("en", hooks);
  const actions = [];
  const buttons = (node, id) => Array.isArray(node) ? node.flatMap(child => buttons(child, id))
    : !node?.props ? [] : [
      ...(node.props["data-appliance-shortcut"] === id ? [node] : []),
      ...buttons(node.props.children, id),
    ];
  const render = (confirmed, busy, operation = "stable") => {
    const result = confirmedPlayback(route(confirmed === "equalizer" || confirmed === "shared" ? "shared" : "exclusive",
      confirmed === "equalizer" ? "equalizer" : "off"), operation, operation === "stable" ? "confirmed" : "uncertain");
    result.audio_route.coordinatedMode = { confirmed };
    return Home({ ...props, playback: result, audioModeBusy: busy,
      onOpenShortcut: id => actions.push(id) });
  };
  const direct = render("direct", false);
  buttons(direct, "equalizer")[0].props.onClick();
  assert.deepEqual(actions, ["equalizer"]);
  assert.equal(buttons(direct, "direct")[0].props["data-active"], "true");
  const pending = render(null, true, "transitioning");
  for (const mode of ["direct", "equalizer"]) {
    assert.equal(buttons(pending, mode)[0].props.disabled, true);
    assert.equal(buttons(pending, mode)[0].props["data-active"], undefined);
  }
  const confirmed = render("equalizer", false);
  buttons(confirmed, "equalizer")[0].props.onClick();
  buttons(confirmed, "direct")[0].props.onClick();
  assert.deepEqual(actions, ["equalizer", "equalizer", "direct"]);
  const restored = render("direct", false, "failed");
  assert.equal(buttons(restored, "direct")[0].props["data-active"], "true");
  assert.equal(buttons(restored, "equalizer")[0].props["data-active"], undefined);
  const restoredShared = render("shared", false, "failed");
  assert.equal(buttons(restoredShared, "direct")[0].props["data-active"], undefined);
  assert.equal(buttons(restoredShared, "equalizer")[0].props["data-active"], undefined);
  assert.ok(JSON.stringify(restoredShared).includes("Shared"));
});

test("shortcut editor selects, reorders, persists, and dispatches only supported destinations", async () => {
  let state = [];
  let cursor = 0;
  const hooks = { ...React,
    useState(initial) {
      const index = cursor++;
      if (!(index in state)) state[index] = typeof initial === "function" ? initial() : initial;
      return [state[index], next => { state[index] = typeof next === "function" ? next(state[index]) : next; }];
    },
    useEffect() {}, useMemo: calculate => calculate(),
  };
  const { Home, props, actions } = await fixture("en", hooks);
  const render = () => { cursor = 0; return Home(props); };
  const nodes = node => Array.isArray(node) ? node.flatMap(nodes) : !React.isValidElement(node) ? [] : [node, ...nodes(node.props.children)];
  const find = (tree, predicate) => nodes(tree).find(predicate);
  let tree = render();
  find(tree, node => node.type === "button" && node.props.className === "appliance-shortcut-customize").props.onClick();
  tree = render();
  const options = nodes(tree).filter(node => node.props?.["data-shortcut-option"]);
  assert.equal(options.filter(node => node.props["data-selected"] === "true").length, 6);
  assert.equal(options.some(node => node.props["data-shortcut-option"] === "visualizations"), false);
  find(tree, node => node.type === "button" && node.props["aria-label"] === "Move Recent up").props.onClick();
  const inputFor = id => {
    const option = find(tree, node => node.type === "div" && node.props["data-shortcut-option"] === id);
    return nodes(option).find(node => node.type === "input");
  };
  inputFor("direct").props.onChange();
  inputFor("albums").props.onChange();
  tree = render();
  find(tree, node => node.type === "button" && node.props.className === "appliance-shortcut-save").props.onClick();
  assert.deepEqual(actions.shortcutPreference, ["equalizer", "favorites", "playlists", "history", "radio", "albums"]);
  tree = render();
  find(tree, node => node.type === "button" && node.props["data-appliance-shortcut"] === "favorites").props.onClick();
  assert.equal(actions.shortcut, "favorites");
});

test("Home places favorite albums before heard history and opens all favorites through the existing destination", async () => {
  const album = { id: "local-fav", source_id: "source-1", title: "Favorite Blue", artist: "Artist", folder_path: "Music/Favorite Blue",
    track_count: 1, playback_available: true, discs: [{ number: 1, label: "Disc 1", folder_path: "Music/Favorite Blue", track_count: 1 }] };
  const favorite = { kind: "local", album, identity: JSON.stringify(["local", album.source_id, album.id]) };
  const entry = { id: "fav-history", played_at: 100, track: { title: "Song", album: album.title, artist: album.artist,
    media_locator: { kind: "local", uri: "/Music/Favorite Blue/01.flac" } } };
  let cursor = 0;
  const hooks = { ...React,
    useState(initial) {
      const index = cursor++;
      const value = index === 0 ? { enabled: true, entries: [entry] } : index === 1 ? [{ entry, album: favorite }]
        : index === 2 ? [favorite] : typeof initial === "function" ? initial() : initial;
      return [value, () => {}];
    }, useEffect() {}, useMemo: calculate => calculate(),
  };
  const { Home, props, actions, i18n } = await fixture("en", hooks);
  const tree = Home({ ...props, localAlbums: [album] });
  const nodes = node => Array.isArray(node) ? node.flatMap(nodes) : !React.isValidElement(node) ? [] : [node, ...nodes(node.props.children)];
  const all = nodes(tree);
  const sections = all.filter(node => node.type === "section" && node.props.className?.includes("appliance-home-section"));
  assert.ok(sections[0].props.className.includes("favorites"));
  assert.ok(sections[1].props.className.includes("heard"));
  assert.ok(all.some(node => node.type === "strong" && node.props.children === album.title));
  const viewAll = all.find(node => node.type === "button" && node.props.className === "appliance-home-view-all");
  assert.equal(viewAll.props.children, i18n.t("appliance.viewAll"));
  viewAll.props.onClick();
  assert.equal(actions.shortcut, "favorites");
});

test("Appliance Home resolves exclusively Local SQLite album favorites", async () => {
  const album = { id: "sqlite:local:42", folder_path: "sqlite-album://local/42", title: "Local Blue", artist: "Artist" };
  const favorites = await loadFavoriteAlbums({
    favoriteList: [{ id: album.id, source: "local", title: album.title, artist: album.artist, path_or_key: album.folder_path }],
    albums: [album], sources: { local: true, plex: false, navidrome: false },
  });
  assert.equal(favorites.length, 1);
  assert.equal(favorites[0].kind, "local");
  assert.equal(favorites[0].album, album);
  assert.equal(favorites[0].identity, JSON.stringify(["local", undefined, album.id]));
});

test("remote favorites load without selecting Local and retain Plex and Navidrome source identities", async () => {
  const plexFavorite = { id: "plex-9", source: "plex", title: "Plex Blue", artist: "Plex Artist", path_or_key: "plex-9",
    plex_image: { server_id: "server-1", path: "/thumb/9" } };
  const navAlbum = { id: "nav-7", title: "Nav Blue", artist: "Nav Artist", cover_id: "cover-7" };
  const favorites = await loadFavoriteAlbums({ favoriteList: [plexFavorite], navidromeFavorites: [navAlbum],
    sources: { local: false, plex: true, navidrome: true } });
  assert.deepEqual(favorites.map(item => item.kind), ["plex", "navidrome"]);
  assert.equal(favorites[0].identity, JSON.stringify(["plex", "server-1", "plex-9"]));
  assert.equal(favorites[1].identity, JSON.stringify(["navidrome", "account-1", "nav-7"]));
});

test("home favorite carousel keeps ten items while View all still opens the complete collection", async () => {
  const favorites = Array.from({ length: 14 }, (_, index) => ({
    id: `plex-${index}`, source: "plex", title: `Album ${index}`, artist: "Artist", path_or_key: `plex-${index}`,
    plex_image: { server_id: "server-1", path: `/thumb/${index}` },
  }));
  assert.equal((await loadFavoriteAlbums({ favoriteList: favorites, sources: { local: false, plex: true, navidrome: false } })).length, 10);
  assert.equal(albumCarousel.APPLIANCE_HOME_ALBUM_LIMIT, 10);
  assert.deepEqual(albumCarousel.carouselNavigation(0, 400, 400), { overflow: false, start: true, end: true });
  assert.deepEqual(albumCarousel.carouselNavigation(0, 400, 700), { overflow: true, start: true, end: false });
  assert.deepEqual(albumCarousel.carouselNavigation(300, 400, 700), { overflow: true, start: false, end: true });
  assert.equal(albumCarousel.carouselStep(180, 18), 198);
});

test("recently added home selection keeps the existing order and exposes at most ten albums", () => {
  const albums = Array.from({ length: 14 }, (_, index) => ({
    id: String(index), title: `Album ${index}`, added_at: `2026-01-${String(index + 1).padStart(2, "0")}`,
  }));
  assert.deepEqual(applianceHome.recentlyAddedLocalAlbums(albums, albumCarousel.APPLIANCE_HOME_ALBUM_LIMIT)
    .map(album => album.id), ["13", "12", "11", "10", "9", "8", "7", "6", "5", "4"]);
});

test("Home combines Local, Plex and Navidrome favorites instead of only the selected source", async () => {
  const local = { id: "sqlite:local:1", folder_path: "sqlite-album://local/1", title: "Local", artist: "Artist" };
  const plex = { id: "plex-1", source: "plex", title: "Plex", artist: "Artist", path_or_key: "plex-1",
    plex_image: { server_id: "server-1", path: "/thumb/1" } };
  const nav = { id: "nav-1", title: "Navidrome", artist: "Artist", cover_id: "cover-1" };
  const favorites = await loadFavoriteAlbums({
    favoriteList: [
      { id: local.id, source: "local", title: local.title, artist: local.artist, path_or_key: local.folder_path }, plex,
    ], navidromeFavorites: [nav], albums: [local],
  });
  assert.deepEqual(favorites.map(item => item.kind), ["local", "plex", "navidrome"]);
});

test("an unavailable Navidrome favorites source does not hide Local or Plex favorites", async () => {
  const local = { id: "sqlite:local:2", folder_path: "sqlite-album://local/2", title: "Local", artist: "Artist" };
  const plex = { id: "plex-2", source: "plex", title: "Plex", artist: "Artist", path_or_key: "plex-2",
    plex_image: { server_id: "server-1", path: "/thumb/2" } };
  const favorites = await loadFavoriteAlbums({
    favoriteList: [
      { id: local.id, source: "local", title: local.title, artist: local.artist, path_or_key: local.folder_path }, plex,
    ], albums: [local], navidromeStatus: async () => { throw new Error("NAVIDROME_UNAVAILABLE"); },
  });
  assert.deepEqual(favorites.map(item => item.kind), ["local", "plex"]);
});

test("compact recently heard row opens its catalog album and Play queues the full album without a context menu", async () => {
  const album = { id: "sqlite:release-7", source_id: "7", title: "Blue", artist: "Group", folder_path: "Music/Blue",
    track_count: 2, playback_available: true, discs: [{ number: 1, label: "Disc 1", folder_path: "Music/Blue", track_count: 2 }] };
  const entry = { id: "history-1", played_at: 100, track: { title: "Track 1", album: "Blue", artist: "Group", media_locator: { kind: "local", uri: "sqlite-track://7/opaque" } } };
  let stateIndex = 0;
  const hooks = { ...React,
    useState(initial) { const index = stateIndex++; return [index === 0 ? { enabled: true, entries: [entry] } : index === 1 ? [{ entry, album: { kind: "local", album, identity: JSON.stringify(["local", album.source_id, album.id]) } }] : typeof initial === "function" ? initial() : initial, () => {}]; },
    useEffect() {}, useMemo: calculate => calculate(),
  };
  const { Home, props, actions } = await fixture("en", hooks);
  const opened = [];
  const tree = Home({ ...props, localAlbums: [album], onOpenAlbum: value => opened.push(value), onOpenHeardAlbum() {} });
  const nodes = node => Array.isArray(node) ? node.flatMap(nodes) : !React.isValidElement(node) ? [] : [node, ...nodes(node.props.children)];
  const all = nodes(tree);
  const card = all.find(node => node.type === "div" && node.props.className === "appliance-heard-item");
  card.props.onClick();
  assert.deepEqual(opened, [album]);
  all.find(node => node.type === "button" && node.props.className === "appliance-heard-play").props.onClick({ stopPropagation() {} });
  await actions.playback;
  assert.equal(actions.loadedAlbum, album);
  assert.deepEqual(actions.played.map(track => track.title), ["Track 1", "Track 2"]);
  assert.equal(card.props.onContextMenu, undefined);
});

test("compact Plex recent row opens exact identity and plays the full album without a context menu", async () => {
  const heard = { kind: "plex", identity: JSON.stringify(["plex", "server-1", "library-4", "album-9"]), album: {
    server_id: "server-1", library_id: "library-4", rating_key: "album-9", title: "Remote Blue", artist: "Remote Group",
  } };
  const entry = { id: "plex-history", played_at: 100, track: { title: "Track", artist: "Remote Group", album: "Remote Blue",
    media_locator: { kind: "plex", server_id: "server-1", part_key: "/part/1", rating_key: "track-1" } } };
  let stateIndex = 0;
  const hooks = { ...React,
    useState(initial) { const index = stateIndex++; return [index === 0 ? { enabled: true, entries: [entry] } : index === 1 ? [{ entry, album: heard }] : typeof initial === "function" ? initial() : initial, () => {}]; },
    useEffect() {}, useMemo: calculate => calculate(),
  };
  const { Home, props, actions } = await fixture("en", hooks);
  const opened = [];
  const tree = Home({ ...props, onOpenHeardAlbum: value => opened.push(value) });
  const nodes = node => Array.isArray(node) ? node.flatMap(nodes) : !React.isValidElement(node) ? [] : [node, ...nodes(node.props.children)];
  const all = nodes(tree);
  const card = all.find(node => node.type === "div" && node.props.className === "appliance-heard-item");
  card.props.onClick();
  assert.deepEqual(opened, [heard]);
  all.find(node => node.type === "button" && node.props.className === "appliance-heard-play").props.onClick({ stopPropagation() {} });
  await actions.playback;
  assert.equal(actions.played[0].title, "Plex song");
  assert.equal(card.props.onContextMenu, undefined);
});

test("Navidrome recent album uses its resolved account identity for open, play and queue", async () => {
  const heard = { kind: "navidrome", identity: JSON.stringify(["navidrome", "connection-1", "account-2", "album-7"]),
    connectionId: "connection-1", accountId: "account-2", album: { id: "album-7", title: "ND Blue", artist: "ND Group", cover_id: "cover-7" } };
  const entry = { id: "nd-history", played_at: 80, track: { title: "Song", artist: "ND Group", album: "ND Blue",
    media_locator: { kind: "navidrome", connection_id: "connection-1", song_id: "song-2", account_id: "account-2" } } };
  let stateIndex = 0;
  const hooks = { ...React,
    useState(initial) { const index = stateIndex++; return [index === 0 ? { enabled: true, entries: [entry] } : index === 1 ? [{ entry, album: heard }] : typeof initial === "function" ? initial() : initial, () => {}]; },
    useEffect() {}, useMemo: calculate => calculate(),
  };
  const { Home, props, actions } = await fixture("en", hooks);
  const opened = [];
  const tree = Home({ ...props, onOpenHeardAlbum: value => opened.push(value) });
  const nodes = node => Array.isArray(node) ? node.flatMap(nodes) : !React.isValidElement(node) ? [] : [node, ...nodes(node.props.children)];
  const all = nodes(tree);
  const card = all.find(node => node.type === "div" && node.props.className === "appliance-heard-item");
  card.props.onClick();
  assert.deepEqual(opened, [heard]);
  all.find(node => node.type === "button" && node.props.className === "appliance-heard-play").props.onClick({ stopPropagation() {} });
  await actions.playback;
  assert.deepEqual(actions.navidromePlay.slice(0, 3), ["connection-1", "album-7", 0]);
  assert.equal(card.props.onContextMenu, undefined);
});

test("Navidrome history resolves its portable account/song locator through the active connection", async () => {
  const history = { enabled: true, entries: [{ id: "nd-history", played_at: 80,
    track: { title: "Song", artist: "ND Group", album: "ND Blue",
      media_locator: { kind: "navidrome", connection_id: "", account_id: "account-2", song_id: "song-2" } } }] };
  const calls = [];
  const navidrome = {
    status: async () => ({ connection_id: "connection-current", account_id: "account-2" }),
    songNavigation: async locator => { calls.push(["navigation", locator]); return { account_id: "account-2", album_id: "album-7" }; },
    album: async (connection, album) => { calls.push(["album", connection, album]); return { album: { id: album, title: "ND Blue", artist: "ND Group", cover_id: "cover" } }; },
    favorites: async () => [],
  };
  let cursor = 0;
  const effects = [];
  let resolved = [];
  const hooks = { ...React,
    useState(initial) {
      const index = cursor++;
      if (index === 0) return [history, () => {}];
      if (index === 1) return [[], value => { resolved = value; }];
      return [typeof initial === "function" ? initial() : initial, () => {}];
    },
    useEffect(effect) { effects.push(effect); }, useMemo: calculate => calculate(),
  };
  const { Home, props } = await fixture("en", hooks, { navidrome });
  Home(props);
  const stop = effects[1]();
  for (let index = 0; index < 8; index++) await new Promise(resolve => setTimeout(resolve, 0));
  stop?.();
  assert.deepEqual(calls.map(call => call[0]), ["navigation", "album"]);
  assert.equal(calls[1][1], "connection-current", "the persisted locator has no session connection id");
  assert.equal(calls[1][2], "album-7");
  assert.equal(resolved.length, 1);
  assert.equal(resolved[0].album.kind, "navidrome");
  assert.equal(resolved[0].album.identity, JSON.stringify(["navidrome", "account-2", "album-7"]));
});

test("Home compacts sparse shelves and distinguishes empty, loading and failure without reordering albums", async () => {
  const album = index => ({ id: "fixture-" + index, title: "Album " + index, artist: "Synthetic artist",
    added_at: `2026-01-${String(index + 1).padStart(2, "0")}`, discs: [] });
  const shelf = (html, name) => html.match(new RegExp(`<section class="appliance-home-section appliance-home-${name}"[\\s\\S]*?</section>`))?.[0];
  for (const [favorites, recent, status, localReady, localCatalogError] of [
    [0, 0, "ready", true, false], [2, 0, "ready", true, false], [0, 2, "ready", true, false],
    [2, 2, "ready", true, false], [6, 7, "ready", true, false],
    [0, 0, "loading", false, false], [0, 0, "error", false, true],
    [2, 2, "error", true, false],
  ]) {
    let state = 0;
    const hooks = { ...React, useState(initial) {
      const index = state++;
      const value = index === 2 ? Array.from({length:favorites}, (_, i) => ({
        kind:"local", album:album(i), identity:"favorite-" + i,
      })) : index === 6 ? status : typeof initial === "function" ? initial() : initial;
      return [value, () => {}];
    }, useEffect() {} };
    const { render, i18n } = await fixture("en", hooks);
    const html = render({ localReady, localCatalogError, localAlbums:Array.from({length:recent}, (_, i)=>album(i)) });
    const fav = shelf(html,"favorites"), latest = shelf(html,"recent");
    assert.ok(fav && latest);
    assert.equal(fav.includes('data-home-compact="true"'), favorites === 0);
    assert.equal(latest.includes('data-home-compact="true"'), recent === 0);
    assert.equal(fav.includes('data-home-sparse="true"'), favorites > 0 && favorites <= 2);
    assert.equal(latest.includes('data-home-sparse="true"'), recent > 0 && recent <= 2);
    if (status !== "ready" || !favorites) assert.ok(fav.includes(i18n.t(`appliance.homeShelves.favorites.${status}`)));
    if (!recent) assert.ok(latest.includes(i18n.t(`appliance.homeShelves.recent.${status}`)));
    if (recent) {
      assert.equal((latest.match(/class="appliance-recent-album"/g) ?? []).length, Math.min(recent,10));
      assert.ok(latest.indexOf(`Album ${recent - 1}`) < latest.indexOf(`Album ${recent - 2}`));
    }
  }
  const failed = await loadFavoriteAlbums({ includeStatus:true, favoriteLoad:async()=>{throw new Error("fixture");} });
  assert.deepEqual(failed,{items:[],status:"error"});
});
