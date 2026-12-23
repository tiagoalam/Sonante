import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createLibrarySortSaver, sourceAlbumSort } from "../src/utils/sourceSort.ts";
import { SOURCE_CAPABILITIES } from "../src/utils/sourceCapabilities.ts";
import { MUSIC_SOURCES } from "../src/utils/musicSources.ts";
import { isTextLocalAlbumSort, sortLocalAlbums } from "../src/utils/localAlbumNavigation.ts";

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const settle = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };

test("every source opens in recently added, and a missing or invalid order goes back to it", () => {
  const texts = JSON.parse(read("src/locales/pt-BR.json"));
  const labels = { local: texts.localBrowser.sortAddedNewest, plex: texts.plex.sortAddedRecent, navidrome: texts.navidrome.recent, jellyfin: texts.navidrome.recent };
  const first = { local: "added-newest", plex: "added_recent", navidrome: "recent", jellyfin: "recent" };
  for (const source of MUSIC_SOURCES) {
    assert.equal(labels[source], "Adicionados recentemente");
    for (const value of [undefined, null, "", "by-size", 3, {}, ["name"]]) assert.equal(sourceAlbumSort(source, value), first[source]);
    for (const order of SOURCE_CAPABILITIES[source].albumSorts) assert.equal(sourceAlbumSort(source, order), order);
  }
  assert.equal(isTextLocalAlbumSort("added-newest"), false, "no letter bar out of alphabetical order");
  const album = (id, added_at) => ({ id, title: id, artist: "", folder_path: id, track_count: 1, discs: [], ...(added_at ? { added_at } : {}) });
  assert.deepEqual(sortLocalAlbums([album("a"), album("b", "2024-01-01T00:00:00Z"), album("c", "2025-01-01T00:00:00Z")], "added-newest").map(item => item.id), ["c", "b", "a"]);
});

test("frontend and backend accept exactly the same orders", () => {
  const rust = read("src-tauri/src/config.rs");
  for (const source of MUSIC_SOURCES) {
    const list = rust.match(new RegExp(`"${source}" => &\\[([^\\]]+)\\]`))[1];
    assert.deepEqual([...list.matchAll(/"([^"]+)"/g)].map(match => match[1]), [...SOURCE_CAPABILITIES[source].albumSorts]);
  }
});

test("quick changes save one at a time and only the last order of each source", async () => {
  const calls = [], gates = [];
  const save = createLibrarySortSaver((source, order) => { calls.push([source, order]); return new Promise(done => gates.push(done)); }, assert.fail);
  save("local", "album-asc"); save("local", "album-desc"); save("local", "year-newest"); save("plex", "album_asc");
  assert.equal(calls.length, 1);
  for (let i = 0; i < 3; i++) { gates[i]?.(); await settle(); }
  assert.deepEqual(calls, [["local", "album-asc"], ["local", "year-newest"], ["plex", "album_asc"]]);
  save("plex", "album_desc"); await settle(); assert.equal(calls.length, 4, "works again after going idle");
});

test("a refused save is tried again, gives up after a few times and does not block the others", async () => {
  const calls = [], errors = [], waits = [];
  const save = createLibrarySortSaver(async (source, order) => { calls.push(source); if (source === "local" || calls.length < 3) throw `refused ${order}`; },
    error => errors.push(error), async attempt => { waits.push(attempt); });
  save("plex", "album_asc"); await settle();
  assert.deepEqual(calls, ["plex", "plex", "plex"]); assert.deepEqual(errors, []);
  save("local", "album-asc"); save("plex", "year_asc"); await settle(); await settle();
  assert.deepEqual(errors, ["refused album-asc"]); assert.equal(calls.filter(source => source === "local").length, 4);
  assert.equal(calls.at(-1), "plex"); assert.deepEqual(waits, [1, 2, 1, 2, 3]);
});

test("each main screen receives its remembered order and saves the choice through the command", () => {
  const app = read("src/App.tsx");
  assert.match(app, /sourceAlbumSort\(source, librarySortChoice\[source\] \?\? config\?\.library_sort\?\.\[source\]\)/);
  assert.match(app, /invoke\("set_library_sort", \{ source, order \}\)/);
  for (const source of ['"local"', "remoteSection"]) assert.match(app, new RegExp(`albumSort=\\{librarySort\\(${source}\\)\\} onAlbumSortChange=\\{order => chooseLibrarySort\\(${source}, order\\)\\}`));
  assert.match(app, /const remoteSection = centralSection === "navidrome" \|\| centralSection === "jellyfin" \? centralSection : null;/);
  assert.match(app, /onChange=\{order => chooseLibrarySort\("plex", order\)\}/);
  assert.match(read("src-tauri/src/lib.rs"), /new_config\.keep_library_sort_from\(&observed_cfg\);/);
});
