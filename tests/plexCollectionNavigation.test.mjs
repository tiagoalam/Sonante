import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");

test("Plex collection album entry resolves the exact canonical catalog album before opening details", () => {
  assert.match(app, /plexCatalog\.loadLibrary\(library\)/);
  assert.match(app, /findCanonicalPlexAlbum\(plexAlbums,\s*\{\s*server_id: resolved\.server_id,\s*library_id: resolved\.library_id,\s*rating_key: resolved\.rating_key/);
  assert.match(app, /album,\s*artist: \{[\s\S]*?rating_key: album\.artist_rating_key/);
  assert.doesNotMatch(app, /album: \{ rating_key: resolved\.rating_key, title: member\.title/);
});
