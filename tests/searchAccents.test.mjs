import assert from "node:assert/strict";
import test from "node:test";
import { filterLocalAlbumsByScope } from "../src/utils/localLibraryScope.ts";
import { filterCatalogPresence } from "../src/utils/localMetadataPresence.ts";

const albums = [
  { id: "1", title: "Ac\u00fastico", artist: "Anto\u0302nio", artist_names: ["Jo\u00e3o"], source_id: "a" },
  { id: "2", title: "Other", artist: "Antonio", source_id: "a" },
];

test("search finds names with and without accents, composed or not", () => {
  for (const query of ["antonio", "Ant\u00f4nio", "ANTO\u0302NIO"]) assert.equal(filterLocalAlbumsByScope(albums, null, query).length, 2, query);
  for (const query of ["acustico", "ac\u00fastico", "joao"]) assert.deepEqual(filterLocalAlbumsByScope(albums, null, query).map(a => a.id), ["1"], query);
  assert.equal(filterCatalogPresence(albums, "antonio", "all", []).length, 2);
});
