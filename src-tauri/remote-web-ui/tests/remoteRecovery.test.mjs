import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { retryDelay, retryUntilRead, StatePoller } from "../src/remoteAsync.ts";
import { RemoteApiClient } from "../src/remoteApi.ts";
import { actionErrorStep, remoteConnectionProblem } from "../src/remoteModel.ts";

const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");

test("a failed first read of the menu and sources is repeated with a growing, limited interval", async () => {
  assert.deepEqual([1, 2, 3, 4, 5, 6, 60].map((failures) => retryDelay(failures)), [1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000]);
  const waits = [];
  const values = [];
  let reads = 0, failures = 0;
  await retryUntilRead(async () => {
    reads += 1;
    if (reads < 4) throw new Error("unavailable");
    return "sources";
  }, {
    signal: new AbortController().signal,
    onValue: (value) => values.push(value),
    onFailure: () => { failures += 1; return true; },
    wait: async (milliseconds) => { waits.push(milliseconds); },
  });
  assert.deepEqual([reads, failures, waits, values], [4, 3, [1_000, 2_000, 4_000], ["sources"]]);
});

test("the repeated read stops when the access ended or the page moved on", async () => {
  let reads = 0;
  const read = async () => { reads += 1; throw new Error("refused"); };
  await retryUntilRead(read, { signal: new AbortController().signal, onValue() {}, onFailure: () => false });
  assert.equal(reads, 1);
  const controller = new AbortController();
  await retryUntilRead(read, { signal: controller.signal, onValue() {}, onFailure: () => true,
    wait: async () => controller.abort() });
  assert.equal(reads, 2);
});

test("loading and errors of an album never belong to the list behind it", () => {
  // Read from the source; the behaviour itself was observed with the simulated server.
  const panel = app.slice(app.indexOf("function CollectionPanel("), app.indexOf("function ArtistPage("));
  const albumEffect = panel.slice(panel.indexOf("client.getLibraryAlbum(selected") - 400, panel.indexOf("client.getLibraryAlbum(selected") + 500);
  assert.doesNotMatch(albumEffect, /\bset(?:Loading|Error)\(/u);
  assert.match(albumEffect, /setDetailError\(code\)/u);
});

test("every list that can fail offers to try again", () => {
  for (const [name, next] of [["CollectionPanel", "ArtistPage"], ["ArtistPage", "AlbumCard"], ["FavoritesPanel", "ExplorePanel"],
    ["ExplorePanel", "RemoteDialog"], ["PersonalCollectionsPanel", "PlaylistsPanel"], ["PlaylistsPanel", "RadioPanel"],
    ["RadioPanel", "AudioPanel"], ["QueuePanel", "CollectionPanel"]]) {
    const source = app.slice(app.indexOf(`function ${name}(`), app.indexOf(`function ${next}(`));
    assert.match(source, /\{t\.retry\}|<ListError/u, name);
  }
});

test("the message names the cause: no network on the device, or Sonante closed", () => {
  assert.equal(remoteConnectionProblem("connected", true), null, "a received state proves the network");
  assert.equal(remoteConnectionProblem("reconnecting", true), "network");
  assert.equal(remoteConnectionProblem("disconnected", true), "network");
  assert.equal(remoteConnectionProblem("disconnected", false), "closed");
  assert.equal(remoteConnectionProblem("reconnecting", false), null, "a short interruption is only shown as reconnecting");
});

test("a changed network gives up the stuck request and asks at once", async () => {
  const timers = [];
  const signals = [];
  const poller = new StatePoller(
    (signal) => { signals.push(signal); return new Promise((_, reject) => signal.addEventListener("abort", () => reject(new Error("aborted")))); },
    () => true, () => {}, () => assert.fail("a request given up on purpose is not a failure"),
    (callback, delay) => { timers.push({ callback, delay }); return callback; }, () => {},
  );
  poller.start();
  timers.shift().callback();
  assert.equal(signals.length, 1);
  poller.restart();
  assert.equal(signals[0].aborted, true);
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
  assert.equal(timers.at(-1).delay, 0);
  timers.at(-1).callback();
  assert.equal(signals.length, 2);
  poller.pause();
  poller.restart();
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
  assert.equal(signals.length, 2, "nothing is asked while the phone is suspended");
  poller.stop();
});

test("a source that does not answer is named, also with a Sonante that does not send it", async () => {
  const bodies = [
    { items: [], offset: 0, limit: 36, total: 0, unavailable: ["Subsonic", 7] },
    { items: [], offset: 0, limit: 36, total: 0 },
  ];
  const client = new RemoteApiClient(async () => Response.json(bodies.shift()));
  client.setToken("c".repeat(64));
  assert.deepEqual((await client.getLibraryFavorites(0)).unavailable, ["Subsonic"]);
  assert.deepEqual((await client.getLibraryFavorites(0)).unavailable, []);
  client.close();
});

test("texts name the real screen and actions in both languages", () => {
  assert.equal(app.match(/Preferences → Network & Services → Sonante Remote/gu)?.length, 1);
  assert.equal(app.match(/Preferências → Rede e serviços → Sonante Remote/gu)?.length, 1);
  for (const key of ["errorListChanged", "refreshList", "viewAll", "closeDialog", "sourcesOffline", "menuUnavailable", "connectionNoNetwork", "connectionClosed"]) {
    assert.equal(app.match(new RegExp(`^    ${key}: "`, "gmu"))?.length, 2, key);
  }
});

test("the message of a failed action leaves when its cause is over, and only then", () => {
  const snapshot = (code) => ({ available: true, state: "stop", playback_error: code ? { code } : null });
  // A server that was away is asked, also while MPD still reports the track that failed.
  for (const code of ["source_offline", "source_session", "unavailable"]) {
    assert.equal(actionErrorStep(code, true, snapshot(null)), "ask");
    for (const failure of ["playback_error", "persistence_failed"]) assert.equal(actionErrorStep(code, false, snapshot(failure)), "ask");
  }
  for (const code of ["busy", "invalid", "track_unavailable", "nothing_playable"]) assert.equal(actionErrorStep(code, false, snapshot(null)), "clear");
  assert.equal(actionErrorStep("changed", false, snapshot(null)), "clear");
  assert.equal(actionErrorStep("changed", true, snapshot(null)), "keep", "its button refreshes the list");
  assert.equal(actionErrorStep("desktop_required", false, snapshot(null)), "keep");
  for (const code of ["output_unavailable", "format_unsupported", "output_busy"]) assert.equal(actionErrorStep("unavailable", false, snapshot(code)), "keep");
  assert.equal(actionErrorStep("busy", false, null), "keep");
});

test("the message of a failed action can be closed and does not follow to another screen", () => {
  // Read from the source; the behaviour itself was observed with the simulated server.
  assert.match(app, /<ActionError locale=\{locale\} message=\{displayedError\} onClose=\{\(\) => setRemoteError\(null\)\}>/u);
  assert.match(app, /if \(tokenRef\.current\) setRemoteError\(null\);\n  \}, \[view, selectedAlbum, selectedArtist, selectedPlaylist, selectedPersonalCollection\]\)/u);
  assert.doesNotMatch(app, /<p className="error-message action-error" role="alert">/u);
});
