import { readFile } from "node:fs/promises";
import { readFileSync } from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import { ListMemory, pushRoute, readPages, ScrollRestorer, localFolderKey } from "../src/remoteListMemory.ts";
import { resolveRemoteBackAction } from "../src/remoteAsync.ts";

test("going back finds the loaded pages, and opening forward starts fresh", () => {
  const memory = new ListMemory();
  const loaded = { items: Array.from({ length: 108 }, (_, id) => ({ album: { id: String(id), favorite: false } })), total: 400 };
  memory.set("library:albums", loaded);
  memory.setScroll("library:albums", 9_000);
  memory.set("favorites", { albums: [] });
  assert.equal(memory.get("library:albums").items.length, 108);
  assert.equal(memory.scroll("library:albums"), 9_000);
  memory.setFavorite("7", true);
  assert.equal(memory.get("library:albums").items[7].album.favorite, true);
  assert.equal(loaded.items[7].album.favorite, false, "the screen's own object is not changed in place");
  memory.forget("library");
  assert.equal(memory.get("library:albums"), undefined);
  assert.equal(memory.scroll("library:albums"), 0);
  assert.ok(memory.get("favorites"));
});

test("the memory is bounded and keeps the most recent lists", () => {
  const memory = new ListMemory(2);
  for (const key of ["a", "b", "a", "c"]) memory.set(key, key);
  assert.deepEqual([memory.get("a"), memory.get("b"), memory.get("c")], ["a", undefined, "c"]);
});

function page(height) {
  return { scrollTop: 0, height, scrollTo(_x, y) { this.scrollTop = Math.min(y, this.height); } };
}

test("the old position waits until the list is tall enough", () => {
  const frames = [];
  let now = 0;
  const restorer = new ScrollRestorer((step) => frames.push(step), () => now);
  const list = page(0);
  const run = (count) => { for (let i = 0; i < count && frames.length; i += 1) { now += 16; frames.shift()(); } };
  restorer.restore(list, 22_161);
  run(5);
  assert.equal(list.scrollTop, 0, "nothing to scroll yet; a single request would be lost here");
  list.height = 40_000;
  run(6);
  assert.equal(list.scrollTop, 22_161);
  run(10);
  assert.equal(frames.length, 0, "it stops by itself");
});

test("the user's own scrolling and the time limit end the restoration", () => {
  const frames = [];
  let now = 0;
  const restorer = new ScrollRestorer((step) => frames.push(step), () => now, 1_000);
  const list = page(50_000);
  restorer.restore(list, 10_000);
  restorer.cancel();
  list.scrollTop = 300;
  frames.shift()();
  assert.deepEqual([list.scrollTop, frames.length], [300, 0]);
  const short = page(100);
  restorer.restore(short, 10_000);
  while (frames.length) { now += 200; frames.shift()(); }
  assert.equal(short.scrollTop, 100);
});

test("a refreshed list keeps the length it had", async () => {
  const offsets = [];
  const read = async (offset) => {
    offsets.push(offset);
    return { items: Array.from({ length: Math.min(36, 100 - offset) }, (_, i) => offset + i), offset, limit: 36, total: 100 };
  };
  assert.equal((await readPages(read, 72)).items.length, 72);
  assert.deepEqual(offsets, [0, 36]);
  assert.equal((await readPages(read, 0)).items.length, 36);
  assert.equal((await readPages(read, 500)).items.length, 100);
});

test("going back always ends at Home, whatever was opened before", () => {
  let stack = [], current = "home";
  for (const next of ["library", "now", "queue", "now", "queue", "favorites", "now"]) {
    stack = pushRoute(stack, current, next);
    current = next;
  }
  assert.ok(!stack.includes(current) && new Set(stack).size === stack.length);
  assert.equal(stack[0], "home");
  assert.deepEqual(pushRoute(stack, current, "home"), []);
});

test("an open album closes before the genre, year or folder behind it", () => {
  const open = { dialogOpen: false, menuOpen: false, collectionLevelOpen: true, albumDetailOpen: true, playlistDetailOpen: false, routeDepth: 1 };
  assert.equal(resolveRemoteBackAction(open), "album-detail");
  assert.equal(resolveRemoteBackAction({ ...open, albumDetailOpen: false }), "collection-level");
});

test("a folder that enters or leaves forgets only the lists it can change", () => {
  const memory = new ListMemory();
  const kept = ['library:["sqlite-2","albums",null,[],null]', 'library:["navidrome","albums",null,[],null]',
    'library:["plex-abc","albums",null,[],null]', "explore:sqlite-2", "explore:jellyfin", "explore:plex-abc"];
  const gone = ['library:["local","albums",null,[],null]', 'library:["sqlite-1","albums",null,[],null]',
    'library:["sqlite-20","albums",null,[],null]', "explore:sqlite-1", "home", "favorites", "playlists", "search:so what"];
  for (const key of [...kept, ...gone]) { memory.set(key, key); memory.setScroll(key, 40); }
  memory.forgetChangedFolders(["sqlite-2"]);
  assert.deepEqual(kept.map((key) => [memory.get(key), memory.scroll(key)]), kept.map((key) => [key, 40]));
  assert.deepEqual(gone.map((key) => [memory.get(key), memory.scroll(key)]), gone.map(() => [undefined, 0]));
});

test("the local folder key follows folders, not their counts, order or the servers", () => {
  const key = localFolderKey([{ id: "sqlite-2" }, { id: "navidrome" }, { id: "sqlite-1" }]);
  assert.equal(localFolderKey([{ id: "sqlite-1" }, { id: "sqlite-2", trackCount: 9 }, { id: "jellyfin" }]), key);
  assert.notEqual(localFolderKey([{ id: "sqlite-1" }]), key);
  assert.equal(localFolderKey(undefined), "");
});

test("the page reads its sources again only when the PC says its folders changed", () => {
  const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
  assert.match(app, /if \(next === undefined\) return;/u);
  assert.match(app, /capabilitiesRevision\.current !== undefined && next !== capabilitiesRevision\.current\) setCapabilitiesAttempt/u);
  assert.match(app, /listMemory\.forgetChangedFolders\(/u);
});

test("leaving the Appliance closes its screen without an error", async () => {
  const app = await readFile(new URL("../src/App.tsx", import.meta.url), "utf8");
  assert.match(app, /equipmentMode === "appliance"\) return;\s*screenSelection\.current = null;\s*setScreenNotice\(null\);\s*setScreenOverlayOpen\(false\);/u);
});
