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
  const empty = () => ({ items: [], status: "ready", retry() {}, tracks: new Map() });
  const shelves = { tabs: ["local"], tab: "local", selectTab(source) { actions.tab = source; },
    recent: empty(), heard: empty(), favorites: empty(), ...options.shelves };
  const dependencies = {
    react: { ...componentHooks, default: componentHooks, __esModule: true },
    "react/jsx-runtime": jsx,
    "lucide-react": icons,
    "react-i18next": { useTranslation: () => ({ t: i18n.t.bind(i18n) }) },
    "../../services/audio": { audioService: { playTracks: async tracks => { actions.played = tracks; } } },
    "../../services/plex": { plexService: { getAlbumTracks: async () => [{ rating_key: "track-1", title: "Plex song", media_locator: { kind: "plex", server_id: "server-1", part_key: "/part/1", rating_key: "track-1" } }] } },
    "../source/RemoteSource": remoteSource(), "../../services/navidrome": { remoteLibraries: { navidrome: { album: async () => ({ songs: [{ id: "song-1", title: "Nav song" }] }), play: async (...args) => { actions.navidromePlay = args; } } } },
    "./useApplianceShelves": { APPLIANCE_HEARD_LIMIT: 6, useApplianceShelves: () => shelves },
    "../ExploreSourceTabs": { ExploreSourceTabs: ({ sources, source }) => React.createElement("div", { "data-tabs": sources.join(), "data-open": source }) },
    "../../utils/plexDiscoverPresentation": { discoverLanguage: () => "en" },
    "../../types/config": {},
    "../../types/local": {},
    "../../types/audio": {},
    "../../utils/usePlaybackAttempt": { usePlaybackAttempt: () => ({ failure: null, run: work => { actions.playback = Promise.resolve(work({})); return actions.playback; } }) },
    "../../utils/applianceHome": applianceHome,
    "../../utils/applianceAlbumCarousel.ts": albumCarousel,
    "../../utils/musicSources": musicSources,
    "../../utils/queueAlbumLoader": {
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

const nodes = node => Array.isArray(node) ? node.flatMap(nodes) : !React.isValidElement(node) ? [] : [node, ...nodes(node.props.children)];
const quiet = { ...React, useState: value => [typeof value === "function" ? value() : value, () => {}], useEffect() {}, useMemo: calculate => calculate() };
const shelf = (items, status = "ready") => ({ items: items.map((album, rank) => ({ album, rank })), status, retry() {}, tracks: new Map() });
const sectionOrder = html => [...html.matchAll(/<section class="appliance-home-(?:section appliance-home-)?(shortcuts|recent|heard|favorites)"/g)].map(match => match[1]);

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
  assert.deepEqual(sectionOrder(html), ["shortcuts", "recent", "heard", "favorites"]);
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

test("the carousel keeps ten albums and knows when there is more to either side", () => {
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

test("View all opens the complete favorites collection", async () => {
  const album = { id: "local-fav", source_id: "1", title: "Favorite Blue", artist: "Artist", folder_path: "Music/Blue", discs: [] };
  const { Home, props, actions, i18n } = await fixture("en", quiet, { shelves: { favorites: shelf([{ kind: "local", album, identity: "f" }]) } });
  const all = nodes(Home({ ...props, localAlbums: [album] }));
  assert.ok(all.some(node => node.type === "strong" && node.props.children === album.title));
  const viewAll = all.find(node => node.type === "button" && node.props.className === "appliance-home-view-all" && node.props.children === i18n.t("appliance.viewAll"));
  viewAll.props.onClick();
  assert.equal(actions.shortcut, "favorites");
});

test("compact recently heard row opens its catalog album and Play queues the full album without a context menu", async () => {
  const album = { id: "sqlite:release-7", source_id: "7", title: "Blue", artist: "Group", folder_path: "Music/Blue",
    track_count: 2, playback_available: true, discs: [] };
  const { Home, props, actions } = await fixture("en", quiet, { shelves: { heard: shelf([{ kind: "local", album, identity: "h" }]) } });
  const opened = [];
  const all = nodes(Home({ ...props, localAlbums: [album], onOpenAlbum: value => opened.push(value) }));
  const card = all.find(node => node.type === "div" && node.props.className === "appliance-heard-item" && node.props.role === "link");
  card.props.onClick();
  assert.deepEqual(opened, [album]);
  all.find(node => node.type === "button" && node.props.className === "appliance-heard-play").props.onClick({ stopPropagation() {} });
  await actions.playback;
  assert.equal(actions.loadedAlbum, album);
  assert.deepEqual(actions.played.map(track => track.title), ["Track 1", "Track 2"]);
  assert.equal(card.props.onContextMenu, undefined);
});

test("compact Plex recent row opens exact identity and plays the full album", async () => {
  const heard = { kind: "plex", identity: "p", album: { server_id: "server-1", library_id: "library-4", rating_key: "album-9", title: "Remote Blue", artist: "Remote Group" } };
  const { Home, props, actions } = await fixture("en", quiet, { shelves: { heard: shelf([heard]) } });
  const opened = [];
  const all = nodes(Home({ ...props, onOpenHeardAlbum: value => opened.push(value) }));
  all.find(node => node.props.className === "appliance-heard-item" && node.props.role === "link").props.onClick();
  assert.deepEqual(opened, [heard]);
  all.find(node => node.type === "button" && node.props.className === "appliance-heard-play").props.onClick({ stopPropagation() {} });
  await actions.playback;
  assert.equal(actions.played[0].title, "Plex song");
});

test("Navidrome recent album uses its resolved account identity for open, play and queue", async () => {
  const heard = { kind: "navidrome", identity: "n", connectionId: "connection-1", accountId: "account-2", album: { id: "album-7", title: "ND Blue", artist: "ND Group", cover_id: "cover-7" } };
  const { Home, props, actions } = await fixture("en", quiet, { shelves: { heard: shelf([heard]) } });
  const opened = [];
  const all = nodes(Home({ ...props, onOpenHeardAlbum: value => opened.push(value) }));
  all.find(node => node.props.className === "appliance-heard-item" && node.props.role === "link").props.onClick();
  assert.deepEqual(opened, [heard]);
  all.find(node => node.type === "button" && node.props.className === "appliance-heard-play").props.onClick({ stopPropagation() {} });
  await actions.playback;
  assert.deepEqual(actions.navidromePlay.slice(0, 3), ["connection-1", "album-7", 0]);
});

test("a kept card waits for its catalog or server before it can be opened or played", async () => {
  const local = { kind: "local", identity: "l", album: { id: "a", source_id: "1", title: "Kept", artist: "A", folder_path: "f", discs: [] } };
  const remote = { kind: "jellyfin", identity: "j", connectionId: "", accountId: "acc", album: { id: "b", title: "Kept too", artist: "B", cover_id: "c" } };
  const { Home, props, actions } = await fixture("en", quiet, { shelves: { heard: shelf([local, remote]) } });
  const opened = [];
  const all = nodes(Home({ ...props, localReady: false, onOpenAlbum: value => opened.push(value), onOpenHeardAlbum: value => opened.push(value) }));
  for (const card of all.filter(node => node.props.className === "appliance-heard-item" && node.props.role === "link")) card.props.onClick();
  const buttons = all.filter(node => node.type === "button" && node.props.className === "appliance-heard-play");
  assert.deepEqual(buttons.map(node => node.props.disabled), [true, true]);
  assert.deepEqual(opened, []);
  assert.equal(actions.played, null);
});

test("source tabs appear only with more than one source, under the recently added heading", async () => {
  const one = await fixture("en");
  assert.doesNotMatch(one.render(), /data-tabs/);
  const two = await fixture("en", React, { shelves: { tabs: ["local", "plex"], tab: "plex" } });
  assert.match(two.render(), /data-tabs="local,plex" data-open="plex"/);
});

test("every shelf keeps its place while loading, empty or failed, and offers to try again on failure", async () => {
  for (const state of ["loading", "ready", "error"]) {
    const { render, i18n } = await fixture("en", React, { shelves: { recent: shelf([], state), heard: shelf([], state), favorites: shelf([], state) } });
    const html = render();
    assert.deepEqual(sectionOrder(html), ["shortcuts", "recent", "heard", "favorites"]);
    for (const name of ["recent", "heard", "favorites"]) assert.ok(html.includes(i18n.t(`appliance.homeShelves.${name}.${state}`)), name + state);
    assert.equal((html.match(/class="appliance-recent-album"/g) ?? []).length, 6, "placeholders hold the height");
    assert.equal((html.match(/class="appliance-heard-item" data-placeholder/g) ?? []).length, 6);
    assert.equal((html.match(/class="appliance-home-retry"/g) ?? []).length, state === "error" ? 3 : 0);
  }
});

test("a shelf that could not be updated keeps its albums and says so", async () => {
  const album = { id: "a", title: "Still here", artist: "A", folder_path: "f", discs: [] };
  const { render, i18n } = await fixture("pt-BR", React, { shelves: { recent: shelf([{ kind: "local", album, identity: "x" }], "error") } });
  const html = render();
  assert.ok(html.includes("Still here"));
  assert.ok(html.includes(i18n.t("appliance.homeShelves.stale")));
});
