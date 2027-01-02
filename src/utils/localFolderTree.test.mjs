import assert from "node:assert/strict";
import test from "node:test";
import { localFolderLevel, parentFolder, rootFolder } from "./localFolderTree.ts";

const album = (title, path, source = "sqlite-1") => ({ title, source_id: source, folder_segments: path ? path.split("/") : [] });
const name = id => ({ "sqlite-1": "Música", "sqlite-2": "Disco externo" })[id];
const titles = level => [level.folders.map(folder => `${folder.name}(${folder.albumCount})`), level.albums.map(item => item.title)];

test("a level shows its folders, and a folder with a single record shows as the record", () => {
  const albums = [album("Solto", ""), album("Um", "Jazz/Um"), album("Dois", "Jazz/Dois"), album("Ao vivo", "Rock/Banda/Ao vivo"), album("Só", "Só")];
  assert.deepEqual(titles(localFolderLevel(albums, rootFolder, name)), [["Jazz(2)", "Rock(1)"], ["Só", "Solto"]]);
  assert.deepEqual(titles(localFolderLevel(albums, { source: "sqlite-1", segments: ["Jazz"] }, name)), [[], ["Dois", "Um"]]);
  assert.deepEqual(titles(localFolderLevel(albums, { source: "sqlite-1", segments: ["Rock"] }, name)), [["Banda(1)"], []]);
});

test("two records filed in the same folder stay inside it, and two libraries are two folders", () => {
  assert.deepEqual(titles(localFolderLevel([album("A", "Mix"), album("B", "Mix")], rootFolder, name)), [["Mix(2)"], []]);
  const both = [album("A", "X/A"), album("B", "X/B", "sqlite-2")];
  const root = localFolderLevel(both, rootFolder, name);
  assert.deepEqual(titles(root), [["Disco externo(1)", "Música(1)"], []]);
  const other = localFolderLevel(both, root.folders[0].place, name);
  assert.deepEqual(titles(other), [["X(1)"], []]);
  assert.deepEqual(titles(localFolderLevel(both, other.folders[0].place, name)), [[], ["B"]]);
  assert.deepEqual(parentFolder({ source: "sqlite-2", segments: ["X"] }), { source: "sqlite-2", segments: [] });
  assert.deepEqual(parentFolder(root.folders[0].place), rootFolder);
});

test("a large library is read in one pass", () => {
  const albums = Array.from({ length: 100_000 }, (_, i) => album(`Disco ${i}`, `Artista ${i % 4000}/Disco ${i}`));
  const started = performance.now();
  assert.equal(localFolderLevel(albums, rootFolder, name).folders.length, 4000);
  assert.ok(performance.now() - started < 1500);
});
