// Covers that the network kept away: they come back by themselves while on screen, and only they.
import assert from "node:assert/strict";
import test, { mock } from "node:test";
import { readFileSync } from "node:fs";
import * as jsx from "react/jsx-runtime";
import ts from "typescript";
import * as connectionRetry from "../src/utils/connectionRetry.ts";
import * as plexCache from "../src/services/plexArtworkCache.ts";
import { navidromeCovers } from "../src/utils/navidromeCovers.ts";
import * as visibleQueue from "../src/utils/visibleQueueArtwork.ts";
import * as visibleNavidromeQueue from "../src/utils/visibleNavidromeQueueArtwork.ts";
import * as collectionFallback from "../src/utils/collectionArtworkFallback.mjs";
import * as collectionArtwork from "../src/utils/personalCollectionArtwork.mjs";
import * as remoteAsync from "../src-tauri/remote-web-ui/src/remoteAsync.ts";
import { RemoteApiError } from "../src-tauri/remote-web-ui/src/remoteApi.ts";
import { hookRunner } from "./support/hookRunner.mjs";
import { remoteSource } from "./support/remoteSource.mjs";

const { CONNECTION_RETRY_DELAYS, ConnectionRetry, isConnectionFailure } = connectionRetry;
const flush = async () => { for (let turn = 0; turn < 40; turn++) await Promise.resolve(); };
const nodes = (tree, wanted) => Array.isArray(tree) ? tree.flatMap(value => nodes(value, wanted))
  : !tree || typeof tree !== "object" ? [] : [...(wanted(tree) ? [tree] : []), ...nodes(tree.props?.children, wanted)];
const pass = async ms => { mock.timers.tick(ms); await flush(); };

const read = path => readFileSync(new URL(`../src/${path}`, import.meta.url), "utf8");
function evaluate(path, deps, source = read(path)) {
  const code = ts.transpileModule(source,
    { compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
  const exports = {};
  new Function("require", "exports", code)(name => { assert.ok(name in deps, name); return deps[name]; }, exports);
  return exports;
}

/** Mounts one real component over a screen whose edges the test moves. */
function mount(load, props) {
  const observers = new Set();
  globalThis.window = globalThis;
  globalThis.IntersectionObserver = class {
    constructor(seen) { this.seen = seen; }
    observe() { observers.add(this); this.seen([{ isIntersecting: screen.on }]); }
    disconnect() { observers.delete(this); }
  };
  const runner = hookRunner(tree => nodes(tree, node => node.props?.ref).forEach(node => { node.props.ref.current ??= { getBoundingClientRect: () => ({ top: 0, bottom: 1 }) }; }));
  const react = { ...runner.react, default: runner.react, __esModule: true };
  const retry = evaluate("utils/useConnectionRetry.ts", { react, "./connectionRetry": connectionRetry });
  const component = load(react, retry);
  const screen = { on: true, observers,
    show(on) { screen.on = on; for (const observer of [...observers]) observer.seen([{ isIntersecting: on }]); },
    image: () => nodes(runner.result, node => node.type === "img")[0]?.props.src ?? null,
    close: () => runner.close() };
  runner.render(() => component(props));
  screen.set = next => { props = { ...props, ...next }; runner.render(() => component(props)); };
  return screen;
}

const cover = "data:image/jpeg;base64,AAAA";
/** Each scene: the real component, its real queue or cache, and a source that `ask` stands for. */
const scenes = {
  PlexImage: ask => mount((react, retry) => {
    URL.createObjectURL = () => cover; URL.revokeObjectURL = () => {};
    return evaluate("components/PlexImage.tsx", { react, "react/jsx-runtime": jsx, "../services/plex": { plexService: { getImage: async () => { await ask(); return new ArrayBuffer(4); } } },
      "../services/plexArtworkCache": plexCache, "../utils/useConnectionRetry": retry }).PlexImage;
  }, { image: { server_id: "srv", path: "/library/metadata/1/thumb/1" }, alt: "" }),
  NavidromeArtwork: ask => mount((react, retry) => {
    const covers = navidromeCovers(async () => { await ask(); return cover; });
    return evaluate("components/NavidromeArtwork.tsx", { react, "react/jsx-runtime": jsx, "lucide-react": { Disc3: "disc" },
      "../utils/navidromeArtwork": { remoteAlbumCover: { navidrome: covers, jellyfin: covers } }, "./source/RemoteSource": remoteSource(), "../utils/useConnectionRetry": retry }).Artwork;
  }, { connection: "c", id: "art" }),
  SearchAlbumArtwork: ask => mount((react, retry) => evaluate("components/SearchAlbumArtwork.tsx", { react, "react/jsx-runtime": jsx, "lucide-react": { Disc3: "disc" },
    "./PlexImage": {}, "./NavidromeArtwork": {}, "./source/RemoteSource": remoteSource(), "../utils/frontendDiagnostics": { logError() {} }, "../utils/useConnectionRetry": retry,
    "../utils/localArtworkSession": { localAlbumThumbnails: { get: () => null },
      localArtworkResolver: { get: () => null, subscribe: () => () => {}, resolve: async () => { await ask(); return cover; } } } }).LocalSearchAlbumArtwork,
  { album: { id: "sqlite:1:YQ" }, active: true, localReady: true, sqliteBacked: true, onlineArtworkEnabled: false, isLibraryUpdating: false }),
};
// Covers outside the grids: the player, the two queues, a listening session and a personal collection.
const shown = (jsxModule, thumb) => jsxModule.jsx("img", { src: thumb ?? undefined });
const song = { kind: "navidrome", connection_id: "c", song_id: "s" };
const localAlbum = { id: "sqlite:1:YQ", title: "Album", artist: "Artist", folder_path: "sqlite-album://sqlite:1:YQ", discs: [] };
const quiet = { "./frontendDiagnostics": { logError() {} } };
const snapshot = { albums: [localAlbum], loaded: true, loading: false, saveBlocked: false, mpdBusy: false, error: null };
const catalogSession = { localAlbumCatalog: { getSnapshot: () => snapshot, subscribe: () => () => {}, ensureLoaded() {}, setUpdating() {}, requestRefresh() {} } };
const resolverOf = ask => ({ localArtworkResolver: { get: () => null, subscribe: () => () => {}, setContext() {}, resolve: async () => { await ask(); return cover; }, resolveLocalOnly: async () => { await ask(); return cover; } },
  localAlbumThumbnails: { get: () => null } });
scenes["the player, Subsonic or Jellyfin"] = ask => mount((react, retry) => {
  const { useNavidromePlaybackArtwork } = evaluate("utils/useNavidromePlaybackArtwork.ts", { react, ...quiet, "./playerNavigation": { currentMediaKey: JSON.stringify },
    "./navidromeArtwork": { remoteSongCover: { navidrome: async () => { await ask(); return cover; } } }, "./useConnectionRetry": retry });
  return ({ active }) => shown(jsx, useNavidromePlaybackArtwork({ current_media: song, title: "Song" }, true, active).thumb);
}, { active: true });
scenes["the player, Local"] = ask => mount((react, retry) => {
  const { useLocalPlaybackArtwork } = evaluate("utils/useLocalPlaybackArtwork.ts", { react, ...quiet, "./playerNavigation": { currentMediaKey: JSON.stringify, localAlbumForMedia: () => localAlbum },
    "./localArtworkSession": resolverOf(ask), "./localPlaybackThumbnail": { localPlaybackThumbnail: { get: () => null } }, "../services/audio": { audioService: {} },
    "../services/sqliteLibrary": { sqliteLibrary: {} }, "./useConnectionRetry": retry });
  const status = { current_media: { kind: "local", uri: "sqlite-track://1/YQ", queue_index: 0 } }, ensure = () => {};
  return ({ active }) => shown(jsx, useLocalPlaybackArtwork(status, snapshot, true, active, false, ensure).thumb);
}, { active: true });
scenes["the queue, Subsonic or Jellyfin"] = ask => mount(react => {
  const { useNavidromeQueueArtwork } = evaluate("utils/useNavidromeQueueArtwork.ts", { react, ...quiet, "./nowPlayingPresentation": { queueItemArtwork: item => item },
    "./visibleNavidromeQueueArtwork": visibleNavidromeQueue, "./navidromeArtwork": { remoteSongCover: { navidrome: async () => { await ask(); return cover; } } } });
  const items = [{ title: "Song", media_locator: song }];
  return ({ active }) => shown(jsx, useNavidromeQueueArtwork(items, active ? [0] : [], true)(items[0]).thumb);
}, { active: true });
scenes["the queue, Local"] = ask => mount(react => {
  const { useLocalQueueArtwork } = evaluate("utils/useLocalQueueArtwork.ts", { react: { ...react, useSyncExternalStore: (_, get) => get() }, ...quiet, "./localAlbumCatalogSession": catalogSession,
    "./localArtworkSession": resolverOf(ask), "./localArtwork": { artworkReadBlocked: () => false }, "./nowPlayingPresentation": { queueItemArtwork: item => item }, "./playerNavigation": { localAlbumForMedia: () => localAlbum },
    "./visibleQueueArtwork": visibleQueue, "./visibleSqliteQueueAlbums": { VisibleSqliteQueueAlbums: class { begin() {} show() {} get() { return null; } } }, "../services/sqliteLibrary": { sqliteLibrary: {} }, "../services/audio": { audioService: {} } });
  const items = [{ title: "Song", uri: "Folder/one.flac" }], context = { blocked: false, onlineEnabled: false, generation: 0 };
  return ({ active }) => shown(jsx, useLocalQueueArtwork(items, 0, 1, true, true, undefined, context, false, active ? [0] : [])(items[0]).thumb);
}, { active: true });
const sessions = read("components/ListeningSessionsView.tsx");
const sessionCover = `import { useEffect, useRef, useState } from "react"; import * as all from "all"; import { useConnectionRetry } from "../utils/useConnectionRetry";
const { checkSessionSource, sessionLocalAlbum, localAlbumCatalog, localArtworkResolver, remoteLibraries, remoteAlbumCover, TrackArtwork } = all;
${sessions.slice(sessions.indexOf("function SessionCover"), sessions.indexOf("export function ListeningSessionsView"))} export { SessionCover };`;
const session = source => ask => mount((react, retry) => {
  const { SessionCover } = evaluate("", { react, "react/jsx-runtime": jsx, "../utils/useConnectionRetry": retry, all: { checkSessionSource: async () => {}, sessionLocalAlbum: () => localAlbum, ...catalogSession, ...resolverOf(ask),
    remoteLibraries: { navidrome: { status: async () => ({ connection_id: "c", account_id: "a" }), album: async () => ({ album: { cover_id: "art" } }) } }, remoteAlbumCover: { navidrome: async () => { await ask(); return cover; } },
    TrackArtwork: "track" } }, sessionCover);
  return props => { const tree = SessionCover(props), track = nodes(tree, node => node.type === "track")[0]; return jsx.jsxs("div", { children: [tree, shown(jsx, track.props.track.thumb)] }); };
}, { album: localAlbum, source, localEnabled: true });
scenes["a listening session, Local"] = session({ kind: "local" });
scenes["a listening session, Subsonic"] = session({ kind: "navidrome", account_id: "a" });
scenes["a personal collection, Local"] = ask => mount((react, retry) => evaluate("components/PersonalCollectionArtwork.tsx", { react, "react/jsx-runtime": jsx, "lucide-react": { Database: "i", Folder: "i", Server: "i" },
  "../services/sqliteLibrary": { sqliteLibrary: { albumCover: async () => null } }, "../utils/localAlbumCatalogSession": catalogSession, "../utils/localArtworkSession": resolverOf(ask),
  "../utils/collectionArtworkFallback.mjs": collectionFallback, "../utils/personalCollectionArtwork.mjs": collectionArtwork, "./PlexImage": {}, "./NavidromeArtwork": {}, "./source/RemoteSource": remoteSource(), "../utils/useConnectionRetry": retry }).PersonalCollectionArtwork,
  { target: { source: "local", album_id: localAlbum.id }, artwork: null, source: "local" });
/** These have no element of their own: whoever shows them says when they are not seen. */
const told = new Set(["the player, Subsonic or Jellyfin", "the player, Local", "the queue, Subsonic or Jellyfin", "the queue, Local"]);
// The cover of the phone page lives inside its App: only that part of the file is run here.
const phone = read("../src-tauri/remote-web-ui/src/App.tsx");
const phoneCover = `import { useEffect, useRef, useState } from "react"; import { Disc3 } from "lucide-react"; import * as remote from "./remoteAsync.ts";
import { ConnectionRetry, watchOnScreen } from "./connectionRetry"; const { LibraryArtworkPool, connectionLost } = remote;
${phone.slice(phone.indexOf("const libraryArtworkPools"), phone.indexOf("type CatalogSection"))} export { AlbumArtwork };`;
scenes["the phone's AlbumArtwork"] = ask => mount(react => {
  URL.createObjectURL = () => cover; URL.revokeObjectURL = () => {};
  return evaluate("", { react, "react/jsx-runtime": jsx, "lucide-react": { Disc3: "disc" }, "./connectionRetry": connectionRetry, "./remoteAsync.ts": remoteAsync }, phoneCover).AlbumArtwork;
}, { client: { getLibraryArtwork: async () => { await ask(); return new Blob(["x"], { type: "image/png" }); } }, artwork: "a", source: "plex", alt: "" });
const phoneError = code => new RemoteApiError(code);
const offline = { "the phone's AlbumArtwork": phoneError("source_offline"), PlexImage: "PLEX_ARTWORK_OFFLINE", NavidromeArtwork: "JELLYFIN_OFFLINE", SearchAlbumArtwork: "LOCAL_ARTWORK_OFFLINE" };
const refused = { "the phone's AlbumArtwork": ["artwork_missing", "source_session", "unauthorized"].map(phoneError), PlexImage: ["PLEX_ARTWORK_MISSING", "PLEX_ARTWORK_DENIED", "PLEX_ARTWORK_UNAVAILABLE"],
  NavidromeArtwork: ["JELLYFIN_DATA_NOT_FOUND", "JELLYFIN_SESSION", "NAVIDROME_AUTH", "NAVIDROME_UNAVAILABLE"],
  SearchAlbumArtwork: ["LOCAL_COVER_SOURCE_UNAVAILABLE", "cover entry is a symlink"] };
/** This one always watched itself, to load only near the screen; the repetition adds no other. */
const ownObservers = name => name === "a personal collection, Local" ? 1 : 0;
for (const name of Object.keys(scenes)) {
  const source = name.includes("Subsonic") ? "NavidromeArtwork" : "SearchAlbumArtwork";
  offline[name] ??= offline[source]; refused[name] ??= refused[source];
}

for (const [name, scene] of Object.entries(scenes)) {
  test(`${name}: the network comes back and the cover appears without mounting it again`, async t => {
    mock.timers.enable({ apis: ["setTimeout"] }); t.after(() => mock.timers.reset());
    let asked = 0, network = false;
    const screen = scene(async () => { asked++; if (!network) throw offline[name]; });
    await flush();
    assert.deepEqual([asked, screen.image()], [1, null]);
    await pass(1_999); assert.equal(asked, 1);
    await pass(1); assert.deepEqual([asked, screen.image()], [2, null]);
    network = true;
    await pass(5_000);
    assert.deepEqual([asked, screen.image()], [3, cover]);
    assert.equal(screen.observers.size, ownObservers(name), "nothing keeps watching a cover that arrived");
    await pass(120_000); assert.equal(asked, 3);
    screen.close();
  });

  test(`${name}: it gives up after 2, 5, 10 and 30 seconds`, async t => {
    mock.timers.enable({ apis: ["setTimeout"] }); t.after(() => mock.timers.reset());
    let asked = 0;
    const screen = scene(async () => { asked++; throw offline[name]; });
    await flush();
    for (const [index, delay] of CONNECTION_RETRY_DELAYS.entries()) { await pass(delay); assert.equal(asked, index + 2); }
    await pass(600_000);
    assert.equal(asked, 5);
    assert.equal(screen.observers.size, ownObservers(name));
    screen.close();
  });

  test(`${name}: a cover that does not exist or was refused is asked for once`, async t => {
    mock.timers.enable({ apis: ["setTimeout"] }); t.after(() => mock.timers.reset());
    for (const code of refused[name]) {
      let asked = 0;
      const screen = scene(async () => { asked++; throw code; });
      await flush(); await pass(120_000);
      assert.equal(asked, 1, String(code));
      screen.close();
    }
  });

  test(`${name}: off the screen it stops asking, and goes on when it returns or not at all when it left`, async t => {
    mock.timers.enable({ apis: ["setTimeout"] }); t.after(() => mock.timers.reset());
    let asked = 0;
    const screen = scene(async () => { asked++; throw offline[name]; });
    await flush();
    const show = on => told.has(name) ? screen.set({ active: on }) : screen.show(on);
    show(false);
    await pass(300_000); assert.equal(asked, 1);
    show(true); await flush(); assert.equal(asked, 2);
    screen.close();
    await pass(300_000); assert.equal(asked, 2);
  });
}

test("only a connection failure is worth another try", () => {
  for (const error of ["PLEX_ARTWORK_OFFLINE", new Error("NAVIDROME_OFFLINE"), "HOME_DEADLINE", "PLEX_DISCOVER_UNAVAILABLE",
    "Tempo limite ao listar as bibliotecas no Plex.", "Não foi possível listar as bibliotecas no Plex por erro de conexão."]) assert.equal(isConnectionFailure(error), true, String(error));
  for (const error of [undefined, null, {}, "", "PLEX_DISCOVER_AUTH", "HOME_NOT_CONNECTED", "JELLYFIN_SESSION", "O Plex recusou a autenticação ao listar (HTTP 401)."])
    assert.equal(isConnectionFailure(error), false, String(error));
});

test("a second failure while one repetition waits does not add another", async t => {
  mock.timers.enable({ apis: ["setTimeout"] }); t.after(() => mock.timers.reset());
  let asked = 0;
  const retry = new ConnectionRetry(() => { asked++; });
  assert.equal(retry.failed("A_OFFLINE"), true);
  assert.equal(retry.failed("B_OFFLINE"), true);
  await pass(2_000); assert.equal(asked, 1);
  retry.failed("A_OFFLINE"); retry.stop();
  await pass(60_000); assert.equal(asked, 1);
});
