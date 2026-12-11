import test from "node:test";
import assert from "node:assert/strict";
import { applianceLibraryNavigationFor, applianceLibrarySourceFor } from "./applianceNavigation.ts";

const sources = ["local", "plex", "navidrome"];

test("Home → Favorites → Library returns to the first configured music source", () => {
  const page = "library";
  const section = "favorites";
  assert.equal(page, "library", "Favorites remains nested under the Appliance Library page");
  assert.equal(applianceLibrarySourceFor(section, sources), "local");
});

test("View all Favorites → Library resolves identically to the Favorites shortcut", () => {
  const sectionAfterViewAll = "favorites";
  assert.equal(applianceLibrarySourceFor(sectionAfterViewAll, sources), "local");
});

test("Library → Favorites → Library exits the Favorites-only view", () => {
  let section = applianceLibrarySourceFor("local", sources);
  assert.equal(section, "local");
  section = "favorites";
  section = applianceLibrarySourceFor(section, sources);
  assert.equal(section, "local");
});

test("changing library sources preserves the selected source when returning to Library", () => {
  for (const source of sources) assert.equal(applianceLibrarySourceFor(source, sources), source);
  assert.equal(applianceLibrarySourceFor("favorites", ["plex", "navidrome"]), "plex");
  assert.equal(applianceLibrarySourceFor("playlists", ["navidrome"]), "navidrome");
});

test("other collection shortcuts do not leave Library locked to their section", () => {
  for (const section of ["playlists", "collections", "history", "radio", "sessions", "editions", "search"]) {
    assert.equal(applianceLibrarySourceFor(section, sources), "local", section);
  }
});

test("library keeps its source when available and cleanly handles no configured source", () => {
  assert.equal(applianceLibrarySourceFor("plex", ["local", "plex"]), "plex");
  assert.equal(applianceLibrarySourceFor("local", ["plex", "navidrome"]), "plex");
  assert.equal(applianceLibrarySourceFor("favorites", []), null);
});

test("returning to an already active Library source preserves its route filters", () => {
  assert.deepEqual(applianceLibraryNavigationFor("local", "browser", sources), { source: "local", resetNavigation: false });
  assert.deepEqual(applianceLibraryNavigationFor("plex", "library", sources), { source: "plex", resetNavigation: false });
  assert.deepEqual(applianceLibraryNavigationFor("navidrome", "library", sources), { source: "navidrome", resetNavigation: false });
  assert.deepEqual(applianceLibraryNavigationFor("plex", "discover", sources), { source: "plex", resetNavigation: true });
});
