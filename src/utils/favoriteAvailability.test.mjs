import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { guardFavoritePlayback, isFavoriteFilesMissing, isFavoriteFilesMissingError, resetFavoriteFilesMissingForTests } from "./favoriteAvailability.ts";

const fav = () => ({ id: "sqlite:4:album", source: "local", path_or_key: "sqlite-album://4/album", title: "Moved" });

test("the exact missing-files code is classified, only for Local, and nothing else is", () => {
  assert.equal(isFavoriteFilesMissingError({ source: "local" }, "PLAYBACK_FILES_MISSING"), true);
  assert.equal(isFavoriteFilesMissingError({ source: "local" }, new Error("PLAYBACK_FILES_MISSING")), true);
  for (const other of ["playlist_no_playable_items", "PLAYBACK_SELECTED_TRACK_UNAVAILABLE", "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED",
    "MPD_OUTPUT_UNAVAILABLE", "PLAYBACK_FILES_MISSING_X", "", undefined, null, 5]) {
    assert.equal(isFavoriteFilesMissingError({ source: "local" }, other), false, String(other));
  }
  assert.equal(isFavoriteFilesMissingError({ source: "plex" }, "PLAYBACK_FILES_MISSING"), false);
});

test("missing files mark the favorite for the session without touching its reference; playing again clears the mark", async () => {
  resetFavoriteFilesMissingForTests();
  const favorite = fav();
  const before = JSON.stringify(favorite);
  assert.equal(await guardFavoritePlayback(favorite, async () => { throw "PLAYBACK_FILES_MISSING"; }), "missing");
  assert.equal(isFavoriteFilesMissing(favorite), true);
  assert.equal(JSON.stringify(favorite), before, "the favorite reference stays byte for byte identical");
  assert.equal(await guardFavoritePlayback(favorite, async () => true), "played");
  assert.equal(isFavoriteFilesMissing(favorite), false);
});

test("any other failure is rethrown unchanged and leaves no mark; an empty selection changes nothing", async () => {
  resetFavoriteFilesMissingForTests();
  const favorite = fav();
  for (const error of ["playlist_no_playable_items", "PLAYBACK_SELECTED_TRACK_UNAVAILABLE", "MPD_OUTPUT_UNAVAILABLE", "PLAYBACK_SUPERSEDED"]) {
    await assert.rejects(guardFavoritePlayback(favorite, async () => { throw error; }), e => e === error);
    assert.equal(isFavoriteFilesMissing(favorite), false);
  }
  assert.equal(await guardFavoritePlayback(favorite, async () => false), "skipped");
  const plex = { ...fav(), source: "plex" };
  await assert.rejects(guardFavoritePlayback(plex, async () => { throw "PLAYBACK_FILES_MISSING"; }), e => e === "PLAYBACK_FILES_MISSING");
  assert.equal(isFavoriteFilesMissing(plex), false);
});

test("a mark does not block the next attempt: the file comes back and the same favorite plays", async () => {
  resetFavoriteFilesMissingForTests();
  const favorite = fav();
  let present = false;
  const start = async () => { if (!present) throw "PLAYBACK_FILES_MISSING"; return true; };
  assert.equal(await guardFavoritePlayback(favorite, start), "missing");
  present = true;
  assert.equal(await guardFavoritePlayback(favorite, start), "played");
  assert.equal(isFavoriteFilesMissing(favorite), false);
});

test("FavoritesView routes both play paths through the guard, shows movedAlert, and blocks only on the catalog rule", () => {
  const source = readFileSync(new URL("../components/FavoritesView.tsx", import.meta.url), "utf8");
  assert.equal((source.match(/runFavoritePlayback\(/g) ?? []).length, 2, "play all + quick play");
  assert.match(source, /outcome === "missing"[^\n]*alert\(t\("favorites\.movedAlert"\)\)/);
  assert.match(source, /moved\(fav\) \|\| isFavoriteFilesMissing\(fav\);/, "the mark only affects the card state");
  assert.match(source, /\(fav\.source === "local" && fav\.exists === false\) \|\| moved\(fav\)\) \{\n\s+alert\(unavailableMessage\(fav\)\)/, "the catalog rule still decides blocking");
});

test("a disconnected source gets its own outcome, marks nothing, and says nothing was deleted in both languages", async () => {
  resetFavoriteFilesMissingForTests();
  const favorite = fav();
  assert.equal(await guardFavoritePlayback(favorite, async () => { throw "PLAYBACK_SOURCE_UNAVAILABLE"; }), "source-unavailable");
  assert.equal(await guardFavoritePlayback(favorite, async () => { throw new Error("PLAYBACK_SOURCE_UNAVAILABLE"); }), "source-unavailable");
  assert.equal(isFavoriteFilesMissing(favorite), false, "the favorite is not marked as moved");
  await assert.rejects(guardFavoritePlayback({ ...favorite, source: "plex" }, async () => { throw "PLAYBACK_SOURCE_UNAVAILABLE"; }));
  const view = readFileSync(new URL("../components/FavoritesView.tsx", import.meta.url), "utf8");
  assert.match(view, /outcome === "source-unavailable"[^\n]*alert\(t\("favorites\.sourceUnavailableAlert"\)\)/);
  for (const file of ["en", "pt-BR"]) {
    const text = JSON.parse(readFileSync(new URL(`../locales/${file}.json`, import.meta.url), "utf8")).favorites.sourceUnavailableAlert;
    assert.ok(text && !/mov|renam|removed|removido/i.test(text), `${file}: ${text}`);
    assert.match(text, file === "en" ? /disconnected.*Nothing was deleted/ : /desconectada.*Nada foi apagado/);
  }
});
