// Jellyfin on the shared screens: which service, texts and links it uses. Synthetic data only.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import * as React from "react";
import * as jsx from "react/jsx-runtime";
import { renderToStaticMarkup } from "react-dom/server";
import i18next from "i18next";
import { enabledSources, sourceEnabled, sourceLocatorEnabled, withSourceEnabled, availableMusicSources } from "../src/utils/musicSources.ts";
import { configuredExploreSources } from "../src/utils/exploreNavigation.ts";
import { createMainSectionPreference, initialMediaSource } from "../src/utils/appBootstrap.ts";
import { applianceLibraryNavigationFor } from "../src/utils/applianceNavigation.ts";
import { navidromeQueueTrack } from "../src/utils/navidromeTracks.ts";
import { navidromeSearchPreview, rowText, searchTrackMetadata } from "../src/utils/unifiedSearch.ts";
import { queueItemArtwork, queueItemIsCurrent } from "../src/utils/nowPlayingPresentation.ts";
import { playbackNoticePresentation } from "../src/utils/playbackNoticePresentation.ts";
import { sourceAlbumSort } from "../src/utils/sourceSort.ts";
import { navidromeQueueArtworkKey, VisibleNavidromeQueueArtwork } from "../src/utils/visibleNavidromeQueueArtwork.ts";
import { recentlyHeardAlbums } from "../src/utils/applianceHome.ts";

const read = path => readFileSync(new URL(`../src/${path}`, import.meta.url), "utf8");
function compile(path, deps) {
  const exports = {};
  new Function("require", "exports", ts.transpileModule(read(path), { fileName: path, compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022 } }).outputText)(
    name => { assert.ok(name in deps, name); return deps[name]; }, exports);
  return exports;
}
const account = "a".repeat(64), status = { connection_id: "session", account_id: account, server: null, username: null };
const song = { id: "0".repeat(32), title: "Faixa", artist: "Ana", album: "Álbum", duration: 60, disc: 1, track: 1 };
const old = { first_run: false, local_folders: ["/m"], plex_token: "", sources: { local: true, plex: false, navidrome: false } };
const on = withSourceEnabled(old, "jellyfin", true);

test("Jellyfin starts off everywhere and never appears in a configuration that does not use it", () => {
  assert.equal(sourceEnabled({}, "jellyfin"), false); assert.equal(sourceEnabled({}, "navidrome"), true);
  assert.deepEqual(enabledSources(old), old.sources);
  assert.deepEqual(withSourceEnabled(old, "plex", true).sources, { local: true, plex: true, navidrome: false });
  assert.deepEqual(on.sources, { ...old.sources, jellyfin: true });
  assert.deepEqual(withSourceEnabled(on, "jellyfin", false).sources, old.sources);
  assert.equal(sourceLocatorEnabled(old, { kind: "jellyfin" }), false); assert.equal(sourceLocatorEnabled(on, { kind: "jellyfin" }), true);
  assert.deepEqual(availableMusicSources(true), ["local", "plex", "navidrome"]); assert.equal(availableMusicSources(false).length, 4);
});

test("Explore, the start screen and the Appliance library reach Jellyfin only when it is on", () => {
  assert.deepEqual(configuredExploreSources(old, false, true), ["local"]);
  assert.deepEqual(configuredExploreSources(on, false, true), ["local", "jellyfin"]); assert.deepEqual(configuredExploreSources(on, false, false), ["local"]);
  const only = withSourceEnabled(on, "local", false); assert.equal(initialMediaSource(only), "jellyfin");
  for (const [config, expected] of [[on, "jellyfin"], [old, "local"]]) {
    const seen = []; createMainSectionPreference(value => seen.push(value), () => ({ getItem: () => "jellyfin", setItem() {} })).restore(config);
    assert.deepEqual(seen, [expected]);
  }
  assert.deepEqual(applianceLibraryNavigationFor("jellyfin", "library", ["local", "jellyfin"]), { source: "jellyfin", resetNavigation: false });
});

test("queue, search and player keep the Jellyfin identity apart from a Subsonic one with the same ids", () => {
  const track = navidromeQueueTrack(status, song, "jellyfin");
  assert.deepEqual(track.media_locator, { kind: "jellyfin", connection_id: "session", account_id: account, song_id: song.id });
  assert.equal(navidromeQueueTrack(status, song).media_locator.kind, "navidrome");
  const playing = { kind: "jellyfin", connection_id: "session", song_id: song.id, queue_index: 0 };
  assert.equal(queueItemIsCurrent(track, 0, playing), true);
  assert.equal(queueItemIsCurrent(navidromeQueueTrack(status, song), 0, playing), false);
  assert.equal(queueItemArtwork(track, 0, { current_media: playing, thumb: "cover" }).thumb, "cover");
  const results = { connection_id: "session", account_id: account, albums: [{ id: "b", title: "Álbum", artist: "Ana" }], artists: [], songs: [{ ...song, album_id: "b" }] };
  const { rows } = navidromeSearchPreview(results, status, "jellyfin");
  assert.deepEqual(rows.map(row => [row.source, row.key.split(":")[0]]), [["jellyfin", "jellyfin"], ["jellyfin", "jellyfin"]]);
  assert.equal(rowText(rows[1]).subtitle, "Ana · Álbum"); assert.equal(searchTrackMetadata(rows[1]).media_locator.kind, "jellyfin");
  assert.equal(playbackNoticePresentation({ code: "format_unsupported" }, "direct", "jellyfin").key, "jellyfin.streamError");
});

test("album orders of Jellyfin are its own and an unknown one goes back to recently added", () => {
  assert.equal(sourceAlbumSort("jellyfin", "year"), "year"); assert.equal(sourceAlbumSort("navidrome", "year"), "recent"); assert.equal(sourceAlbumSort("jellyfin", "album-asc"), "recent");
});

test("queue covers of each kind are read from its own server", async () => {
  const calls = [], covers = new VisibleNavidromeQueueArtwork(async (connection, id, _current, kind) => { calls.push(kind); return kind; }, () => {});
  const session = {}, items = [navidromeQueueTrack(status, song, "jellyfin"), navidromeQueueTrack({ ...status, connection_id: "other" }, song)];
  covers.begin(session); covers.show(items); await new Promise(done => setImmediate(done));
  assert.deepEqual(calls, ["jellyfin", "navidrome"]); assert.equal(covers.get(session, items[0]), "jellyfin"); assert.ok(navidromeQueueArtworkKey(items[0]));
});

test("the Appliance home includes albums heard on Jellyfin", async () => {
  const entry = { id: "1", played_at: 2, track: navidromeQueueTrack(status, song, "jellyfin") };
  const resolve = async () => ({ album: { kind: "jellyfin", album: { id: "b" }, identity: "x" } });
  assert.equal((await recentlyHeardAlbums({ enabled: true, entries: [entry] }, on, [], resolve)).length, 1);
  assert.equal((await recentlyHeardAlbums({ enabled: true, entries: [entry] }, old, [], resolve)).length, 0);
});

test("the service sends the same commands with the Jellyfin prefix and no authentication method", async () => {
  const calls = [], service = compile("services/navidrome.ts", { "@tauri-apps/api/core": { invoke: async (...args) => { calls.push(args); return []; } }, "./config": {}, "../utils/localSourceReadQueue": {}, "../utils/playbackIntent": {} });
  await service.jellyfinService.connect("http://h/", "u", "p"); await service.jellyfinService.albums("c", "", "year", 0, 36, { genre: "Samba" });
  await service.navidromeService.connect("http://h/", "u", "p");
  assert.deepEqual(calls, [["jellyfin_connect", { server: "http://h/", username: "u", password: "p" }],
    ["jellyfin_albums", { connectionId: "c", query: "", sort: "year", offset: 0, pageSize: 36, filter: { genre: "Samba" } }],
    ["navidrome_connect", { server: "http://h/", username: "u", password: "p", authMethod: "password" }]]);
  const rust = readFileSync(new URL("../src-tauri/src/lib.rs", import.meta.url), "utf8");
  for (const [, command] of read("services/navidrome.ts").matchAll(/\$\{kind\}_(\w+)`/g)) assert.match(rust, new RegExp(`jellyfin::(?:\\w+::)?jellyfin_${command}\\b`), command);
});

test("inside its provider every text says Jellyfin, never Subsonic, and outside it nothing changes", async () => {
  for (const language of ["pt-BR", "en"]) {
    const texts = JSON.parse(read(`locales/${language}.json`)), i18n = i18next.createInstance();
    await i18n.init({ lng: language, resources: { [language]: { translation: texts } }, interpolation: { escapeValue: false } });
    const { RemoteSource, useRemoteSource } = compile("components/source/RemoteSource.tsx", { react: React, "react/jsx-runtime": jsx, "react-i18next": { useTranslation: () => ({ t: i18n.t.bind(i18n), i18n }) },
      "../../services/navidrome": { remoteLibraries: { navidrome: "subsonic-service", jellyfin: "jellyfin-service" } }, "../../utils/frontendDiagnostics": { logError() {} } });
    let seen; const Probe = () => { seen = useRemoteSource(); return null; };
    renderToStaticMarkup(jsx.jsx(RemoteSource, { kind: "jellyfin", children: jsx.jsx(Probe, {}) }));
    assert.deepEqual([seen.kind, seen.service], ["jellyfin", "jellyfin-service"]);
    // Every key the shared screens really use.
    const used = new Set();
    for (const file of ["NavidromeView", "NavidromeArtistView", "NavidromeExploreView", "NavidromeArtistLink", "NavidromeDiscoveryCard", "NavidromeConnectionSetting", "SubsonicFileInfoModal", "source/NavidromeCategories"])
      for (const [, key] of read(`components/${file}.tsx`).matchAll(/['"`]((?:navidrome|sources|sourceHeaders|fileInfo|explore)\.[A-Za-z.]+)['"`]/g)) if (key !== "navidrome.catalog") used.add(key);
    for (const key of Object.keys(texts.navidrome.errors)) used.add(`navidrome.errors.${key}`);
    // Texts of the Subsonic form that the Jellyfin form does not draw.
    for (const key of ["authMethod", "passwordAuth", "apiKeyAuth", "accountLabel", "apiKey", "apiVersion", "openSubsonic", "detectedExtensions", "errors.apiKeyUnsupported", "errors.authMethodUnsupported"]) used.delete(`navidrome.${key}`);
    assert.ok(used.size > 50);
    for (const key of used) { const text = seen.t(key, { count: 2, name: "x", version: "" }); assert.notEqual(text, key); assert.doesNotMatch(text, /subsonic/i, `${language} ${key}`); }
    assert.match(seen.t("navidrome.tracks", { count: 2 }), /^2 /);
    renderToStaticMarkup(jsx.jsx(Probe, {}));
    assert.deepEqual([seen.kind, seen.service, seen.t("navidrome.title")], ["navidrome", "subsonic-service", "Subsonic"]);
  }
});
