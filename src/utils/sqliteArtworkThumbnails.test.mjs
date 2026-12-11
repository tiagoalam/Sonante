import test from "node:test";
import assert from "node:assert/strict";
import { SqliteArtworkThumbnails, SQLITE_ARTWORK_READY_EVENT } from "./sqliteArtworkThumbnails.ts";

test("persistent artwork client validates replies and obeys an aggregate memory-byte budget", async () => {
  const image = "data:image/jpeg;base64," + "A".repeat(40);
  const client = new SqliteArtworkThumbnails(async () => ({ status: "ready", dataUri: image }), async () => () => {}, 250);
  assert.equal((await client.request("sqlite:1:YQ", "request-1")).status, "ready");
  assert.equal(client.get("sqlite:1:YQ"), image);
  await client.request("sqlite:1:Yg", "request-2");
  assert.equal(client.get("sqlite:1:YQ"), null, "least recently used entry is evicted when aggregate UTF-16 bytes exceed budget");
  assert.deepEqual(client.diagnostics(), { entries: 1, estimatedBytes: image.length * 2, byteBudget: 250 });
});

test("completion event subscriptions share one Tauri listener and release it after the last poster unmounts", async () => {
  let handler, unlistens = 0;
  const calls = [];
  const client = new SqliteArtworkThumbnails(async () => ({ status: "pending", dataUri: null }), async (name, callback) => {
    calls.push(name); handler = callback; return () => { unlistens++; };
  });
  let first = 0, second = 0;
  const stopFirst = await client.subscribe("sqlite:1:YQ", () => first++);
  const stopSecond = await client.subscribe("sqlite:1:YQ", () => second++);
  assert.deepEqual(calls, [SQLITE_ARTWORK_READY_EVENT]);
  handler({ payload: "sqlite:1:YQ" });
  assert.deepEqual([first, second], [1, 1]);
  stopFirst();
  assert.equal(unlistens, 0);
  stopSecond();
  assert.equal(unlistens, 1);
});

test("malformed renderer replies are rejected before they enter the image cache", async () => {
  const client = new SqliteArtworkThumbnails(async () => ({ status: "ready", dataUri: "file:///etc/passwd" }), async () => () => {});
  await assert.rejects(client.request("sqlite:1:YQ", "request"), /SQLITE_ARTWORK_REPLY_INVALID/);
  assert.equal(client.get("sqlite:1:YQ"), null);
});

test("diagnostic cache-only lookup reads saved thumbnails without using the enqueueing command", async () => {
  const image = "data:image/jpeg;base64," + "A".repeat(40);
  const calls = [];
  const client = new SqliteArtworkThumbnails(async (command, args) => {
    calls.push([command, args]);
    return command === "sqlite_library_artwork_thumbnail_cached"
      ? { status: "ready", dataUri: image }
      : { status: "pending", dataUri: null };
  }, async () => () => {}, 1024);
  const [first, second] = await Promise.all([client.peek("sqlite:1:YQ"), client.peek("sqlite:1:YQ")]);
  assert.deepEqual(first, { status: "ready", dataUri: image });
  assert.deepEqual(second, first);
  assert.deepEqual(calls, [["sqlite_library_artwork_thumbnail_cached", { albumId: "sqlite:1:YQ" }]],
    "same-album peeks share one read-only IPC and never call the normal enqueueing request");
  assert.equal(client.get("sqlite:1:YQ"), image);
});

test("rapid 200-album poster churn cannot grow the renderer's image cache past its byte budget", async () => {
  const image = "data:image/jpeg;base64," + "A".repeat(40_000);
  const client = new SqliteArtworkThumbnails(async () => ({ status: "ready", dataUri: image }), async () => () => {});
  for (let index = 0; index < 200; index++) await client.request(`sqlite:1:${index}`, `request-${index}`);
  const diagnostics = client.diagnostics();
  assert.equal(diagnostics.byteBudget, 8 * 1024 * 1024);
  assert.ok(diagnostics.estimatedBytes <= diagnostics.byteBudget);
  assert.ok(diagnostics.entries < 200, "older posters are evicted instead of accumulating after repeated scrolls");
});
