import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createPlexFavoriteLoader } from "./plexFavoriteIds.ts";

const favorite = (id, source = "plex") => ({
  id,
  source,
  title: `Album ${id}`,
  artist: "Fixture Artist",
  path_or_key: id,
});

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

test("loads persisted Plex favorite IDs and excludes other sources or blank IDs", async () => {
  const loader = createPlexFavoriteLoader();
  const identity = {};
  loader.setIdentity(identity);
  const read = async () => [favorite("saved-album"), favorite("local-album", "local"), favorite("  ")];

  const result = await loader.load(true, read);

  assert.deepEqual([...result], ["saved-album"]);
});

test("disabled Plex source clears favorite IDs without reading persistence", async () => {
  const loader = createPlexFavoriteLoader();
  loader.setIdentity({ enabled: false });
  let reads = 0;

  const result = await loader.load(false, async () => { reads++; return [favorite("saved-album")]; });

  assert.deepEqual([...result], []);
  assert.equal(reads, 0);
});

test("older favorite reads cannot replace a newer request or Plex identity", async () => {
  const loader = createPlexFavoriteLoader();
  const identityA = {};
  loader.setIdentity(identityA);
  const oldRead = deferred();
  const oldRequest = loader.load(true, () => oldRead.promise);
  const currentRead = deferred();
  const currentRequest = loader.load(true, () => currentRead.promise);

  currentRead.resolve([favorite("current-album")]);
  assert.deepEqual([...(await currentRequest)], ["current-album"]);
  oldRead.resolve([favorite("stale-album")]);
  assert.equal(await oldRequest, null);

  const otherSessionRead = deferred();
  const otherSessionRequest = loader.load(true, () => otherSessionRead.promise);
  loader.setIdentity({});
  otherSessionRead.resolve([favorite("old-session-album")]);
  assert.equal(await otherSessionRequest, null);
});

test("a successful favorite toggle can invalidate an earlier read", async () => {
  const loader = createPlexFavoriteLoader();
  loader.setIdentity({});
  const read = deferred();
  const request = loader.load(true, () => read.promise);

  loader.invalidate();
  read.resolve([favorite("before-toggle")]);

  assert.equal(await request, null);
});

test("App refreshes persisted Plex favorite state in SQLite mode without enabling Settings discovery", () => {
  const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const callbackStart = app.indexOf("const refreshPlexFavorites = useCallback(");
  const callbackEnd = app.indexOf("  }, [config, plexConnectionIdentity, plexFavoriteLoader]);", callbackStart);
  assert.ok(callbackStart >= 0 && callbackEnd > callbackStart);
  const callback = app.slice(callbackStart, callbackEnd);
  assert.match(callback, /favoritesService\.getFavorites\(\)/);
  assert.match(callback, /sourceEnabled\(config, "plex"\)/);
  assert.doesNotMatch(callback, /sqliteMode/);

  const effectStart = app.indexOf("// Atualiza favoritos Plex ao alternar a fonte de mídia");
  const effectEnd = app.indexOf("// Fonte única de saúde", effectStart);
  assert.ok(effectStart >= 0 && effectEnd > effectStart);
  const refreshEffect = app.slice(effectStart, effectEnd);
  assert.match(refreshEffect, /refreshPlexFavorites\(\)/);
  assert.doesNotMatch(refreshEffect, /sqliteMode/);

  const settings = readFileSync(new URL("./settingsPreferences.test.mjs", import.meta.url), "utf8");
  assert.match(settings, /SQLite experimental settings expose writable audio without triggering provider discovery/);
});
