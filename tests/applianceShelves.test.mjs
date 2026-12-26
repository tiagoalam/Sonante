// The Appliance Home's data hook against slow, failing and dead sources.
import test, { mock } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import * as applianceHome from "../src/utils/applianceHome.ts";
import * as homeShelves from "../src/utils/homeShelves.ts";
import * as homeCache from "../src/utils/homeCache.ts";
import * as musicSources from "../src/utils/musicSources.ts";
import * as connectionRetry from "../src/utils/connectionRetry.ts";
import * as carousel from "../src/utils/applianceAlbumCarousel.ts";
import { hookRunner, wait } from "./support/hookRunner.mjs";

const map = new Map();
globalThis.localStorage = { getItem: key => map.get(key) ?? null, setItem: (key, value) => map.set(key, value), removeItem: key => map.delete(key) };

const account = "a".repeat(64);
const navAlbum = (id, title) => ({ id, title, artist: "Artist", year: null, cover_id: null, song_count: 1 });

/** One visit of the Home. `behaviour` decides what each command answers. */
function visit(behaviour = {}, props = {}) {
  const runner = hookRunner();
  const calls = [];
  const command = (name, fallback) => (...args) => { calls.push(name); return (behaviour[name] ?? fallback)(...args); };
  const remote = kind => ({
    status: command(`${kind}.status`, async () => ({ connection_id: `${kind}-connection`, account_id: account })),
    albums: command(`${kind}.albums`, async () => ({ albums: [navAlbum(`${kind}-new`, `${kind} new`)], offset: 0, more: false })),
    favorites: command(`${kind}.favorites`, async () => [navAlbum(`${kind}-star`, `${kind} star`)]),
    album: command(`${kind}.album`, async () => ({ album: navAlbum("x", "x"), songs: [] })),
    songNavigation: command(`${kind}.navigation`, async () => ({ account_id: account, album_id: "x" })),
  });
  const deps = {
    react: runner.react,
    "../../services/favorites": { favoritesService: { getFavorites: command("favorites", async () => []) } },
    "../../services/history": { historyService: { list: command("history", async () => ({ enabled: true, entries: [] })), subscribe: async () => () => {}, plexNavigation: command("plex.navigation", async () => ({ album: {} })) } },
    "../../services/plex": { plexService: {
      getLibraries: command("plex.libraries", async () => [{ key: "1" }]),
      getDiscoverRecent: command("plex.recent", async () => ({ items: [{ added_at: 5, album: { rating_key: "9", title: "Plex new", artist: "A", server_id: "srv", library_id: "1" } }] })),
    } },
    "../../services/navidrome": { remoteLibraries: { navidrome: remote("navidrome"), jellyfin: remote("jellyfin") } },
    "../source/RemoteSource": { logRemoteError() {} },
    "../../utils/frontendDiagnostics": { logError() {} },
    "../../services/sqliteLibrary": { sqliteLibrary: { albumForTrack: command("sqlite.albumForTrack", async () => null) } },
    "../../utils/applianceHome": applianceHome, "../../utils/homeShelves": homeShelves, "../../utils/homeCache": homeCache,
    "../../utils/connectionRetry": connectionRetry, "../../utils/musicSources": musicSources, "../../utils/applianceAlbumCarousel.ts": carousel,
  };
  const code = ts.transpileModule(readFileSync(new URL("../src/components/appliance/useApplianceShelves.ts", import.meta.url), "utf8"),
    { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const exports = {};
  new Function("require", "exports", code)(name => { assert.ok(name in deps, name); return deps[name]; }, exports);
  let input = {
    config: { sources: { local: false, plex: true, navidrome: true, jellyfin: true }, local_folders: [], plex_token: "token", plex_server_id: "srv" },
    localAlbums: [], localReady: true, localCatalogError: false, sqliteBacked: true, language: "en",
    remoteConfigured: { navidrome: true, jellyfin: true }, ...props,
  };
  runner.render(() => exports.useApplianceShelves(input));
  return { calls, runner, get home() { return runner.result; }, set(changes) { input = { ...input, ...changes }; runner.render(); }, close: () => runner.close() };
}
const titles = shelf => shelf.items.map(item => item.album.album.title);
const count = (calls, name) => calls.filter(call => call === name).length;
const never = () => new Promise(() => {});

test("only the open tab asks its source, and the choice is remembered", async () => {
  map.clear();
  const first = visit();
  await wait(10);
  assert.deepEqual(first.home.tabs, ["plex", "navidrome", "jellyfin"]);
  assert.deepEqual(titles(first.home.recent), ["Plex new"]);
  assert.equal(count(first.calls, "navidrome.albums") + count(first.calls, "jellyfin.albums"), 0);
  first.home.selectTab("jellyfin");
  await wait(10);
  assert.deepEqual(titles(first.home.recent), ["jellyfin new"]);
  assert.equal(count(first.calls, "plex.recent"), 1);
  first.close();
  const second = visit();
  await wait(10);
  assert.equal(second.home.tab, "jellyfin");
  second.set({ config: { sources: { local: false, plex: true, navidrome: true, jellyfin: false }, local_folders: [], plex_token: "token", plex_server_id: "srv" } });
  await wait(10);
  assert.equal(second.home.tab, "plex", "a source that left gives way to the first one");
  second.close();
});

test("the last answer is on screen at once, also while the sources never answer again", async () => {
  map.clear();
  const first = visit();
  await wait(10);
  assert.deepEqual(titles(first.home.favorites), ["navidrome star", "jellyfin star"]);
  first.close();
  const again = visit({ "plex.libraries": never, "navidrome.status": never, "jellyfin.status": never, favorites: never, history: never });
  assert.deepEqual(titles(again.runner.paints[0].recent), ["Plex new"], "on the very first paint");
  assert.deepEqual(titles(again.runner.paints[0].favorites), ["navidrome star", "jellyfin star"]);
  await wait(10);
  assert.deepEqual(titles(again.home.recent), ["Plex new"]);
  assert.deepEqual(titles(again.home.favorites), ["navidrome star", "jellyfin star"]);
  again.close();
});

test("each source appears as it answers, and one that fails keeps what it had and leaves the rest alone", async () => {
  map.clear();
  let answer;
  const first = visit({ "jellyfin.favorites": () => new Promise(done => { answer = done; }) });
  await wait(10);
  assert.deepEqual(titles(first.home.favorites), ["navidrome star"], "without waiting for every source");
  answer([navAlbum("late", "late star")]);
  await wait(10);
  assert.deepEqual(titles(first.home.favorites), ["navidrome star", "late star"]);
  first.close();
  const down = visit({ "jellyfin.favorites": async () => { throw new Error("JELLYFIN_OFFLINE"); } });
  await wait(10);
  assert.deepEqual(titles(down.home.favorites), ["navidrome star", "late star"]);
  assert.equal(down.home.favorites.status, "error");
  assert.deepEqual(titles(down.home.recent), ["Plex new"]);
  assert.equal(down.home.recent.status, "ready");
  down.close();
});

test("an error in a tab offers another try, and an answer that arrives late does not replace a newer one", async () => {
  map.clear();
  let fail = true;
  const answers = [];
  const home = visit({ "navidrome.albums": async () => { if (fail) throw new Error("NAVIDROME_OFFLINE"); return new Promise(done => answers.push(done)); } });
  home.home.selectTab("navidrome");
  await wait(10);
  assert.equal(home.home.recent.status, "error");
  fail = false;
  home.home.recent.retry();
  await wait(10);
  home.home.recent.retry();
  await wait(10);
  answers[1]({ albums: [navAlbum("2", "newer")] });
  await wait(10);
  answers[0]({ albums: [navAlbum("1", "older")] });
  await wait(10);
  assert.deepEqual(titles(home.home.recent), ["newer"]);
  home.close();
});

test("another account or a disconnection takes its albums off the screen and out of the copy", async () => {
  map.clear();
  const first = visit();
  first.home.selectTab("navidrome");
  await wait(10);
  first.close();
  const other = visit({ "navidrome.status": async () => ({ connection_id: "c", account_id: "b".repeat(64) }), "navidrome.albums": never, "navidrome.favorites": never });
  await wait(10);
  assert.deepEqual(titles(other.home.recent), []);
  assert.ok(!titles(other.home.favorites).includes("navidrome star"));
  assert.doesNotMatch(map.get(homeCache.HOME_CACHE_KEY), /navidrome star|navidrome new/);
  homeCache.purgeHomeSource("jellyfin");
  await wait(10);
  assert.ok(!titles(other.home.favorites).includes("jellyfin star"));
  other.close();
});

test("history: a dead source holds nothing back and keeps what was kept of it", async () => {
  map.clear();
  const entry = (id, played_at, kind) => ({ id, played_at, track: { title: id, artist: "A", album: id, media_locator: kind === "plex" ? { kind, id } : { kind, connection_id: "", account_id: account, song_id: id } } });
  const history = async () => ({ enabled: true, entries: [entry("j", 3, "jellyfin"), entry("p", 2, "plex")] });
  const plexNavigation = async () => ({ album: { server_id: "srv", library_id: "1", rating_key: "p", title: "Plex heard", artist: "A" } });
  const first = visit({ history, "plex.navigation": plexNavigation, "jellyfin.album": async () => ({ album: navAlbum("j", "Jellyfin heard"), songs: [] }) });
  await wait(20);
  assert.deepEqual(titles(first.home.heard), ["Jellyfin heard", "Plex heard"]);
  first.close();
  const down = visit({ history, "plex.navigation": plexNavigation, "jellyfin.navigation": async () => { throw new Error("offline"); } });
  await wait(20);
  assert.deepEqual(titles(down.home.heard), ["Jellyfin heard", "Plex heard"]);
  assert.equal(down.home.heard.status, "error");
  down.close();
});

test("a list that the network kept away comes back by itself, keeps its button and stops after four tries", async t => {
  map.clear();
  const settle = async () => { for (let turn = 0; turn < 60; turn++) await Promise.resolve(); };
  mock.timers.enable({ apis: ["setTimeout"] }); t.after(() => mock.timers.reset());
  let network = false;
  const answer = value => async () => { if (!network) throw "NAVIDROME_OFFLINE"; return value; };
  const page = { albums: [navAlbum("back", "back again")], offset: 0, more: false };
  const home = visit({ "navidrome.albums": answer(page), "navidrome.favorites": answer([navAlbum("star", "star again")]) }, {
    config: { sources: { local: false, plex: false, navidrome: true, jellyfin: false }, local_folders: [] }, remoteConfigured: { navidrome: true, jellyfin: false } });
  await settle();
  assert.deepEqual([home.home.recent.status, home.home.favorites.status], ["error", "error"]);
  mock.timers.tick(2_000); await settle();
  assert.equal(count(home.calls, "navidrome.albums"), 2);
  assert.ok(home.runner.paints.slice(-2).every(paint => paint.recent.status === "error"), "the message does not blink meanwhile");
  network = true;
  mock.timers.tick(5_000); await settle();
  assert.deepEqual([titles(home.home.recent), titles(home.home.favorites)], [["back again"], ["star again"]]);
  assert.deepEqual([home.home.recent.status, home.home.favorites.status], ["ready", "ready"]);
  network = false;
  home.home.recent.retry(); await settle();
  for (const delay of [2_000, 5_000, 10_000, 30_000, 60_000, 60_000]) { mock.timers.tick(delay); await settle(); }
  assert.equal(count(home.calls, "navidrome.albums"), 3 + 5);
  home.home.recent.retry(); await settle();
  assert.equal(count(home.calls, "navidrome.albums"), 9, "the button still asks");
  home.close();
  mock.timers.tick(120_000); await settle();
  assert.equal(count(home.calls, "navidrome.albums"), 9, "nothing goes on after leaving the Home");
});

test("a list that was refused waits for the button", async t => {
  map.clear();
  const settle = async () => { for (let turn = 0; turn < 60; turn++) await Promise.resolve(); };
  mock.timers.enable({ apis: ["setTimeout"] }); t.after(() => mock.timers.reset());
  const home = visit({ "navidrome.albums": async () => { throw "NAVIDROME_AUTH"; } }, {
    config: { sources: { local: false, plex: false, navidrome: true, jellyfin: false }, local_folders: [] }, remoteConfigured: { navidrome: true, jellyfin: false } });
  await settle(); mock.timers.tick(120_000); await settle();
  assert.equal(count(home.calls, "navidrome.albums"), 1);
  assert.equal(home.home.recent.status, "error");
  home.close();
});
