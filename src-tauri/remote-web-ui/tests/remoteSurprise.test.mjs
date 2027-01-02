import test from "node:test";
import assert from "node:assert/strict";
import { drawRemoteAlbum } from "../src/remoteSurprise.ts";

const album = n => ({ id: `a${n}` });

test("the phone draws from the whole source and only reads", async () => {
  const calls = [];
  const client = {
    getLibraryAlbums: async (source, offset) => { calls.push([source, offset]); return { items: [album(offset), album(offset + 1)], total: 80 }; },
    getLibraryExplore: async (_signal, source) => { calls.push([source, "shelf"]); return { suggested: [album(1), album(2)] }; },
  };
  assert.equal((await drawRemoteAlbum(client, "sqlite-1", null, () => 0.5)).id, "a40");
  assert.equal((await drawRemoteAlbum(client, "jellyfin", "a1", () => 0)).id, "a2");
  assert.deepEqual(calls, [["sqlite-1", 0], ["sqlite-1", 40], ["jellyfin", "shelf"]]);
});
