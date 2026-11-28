import test from "node:test";
import assert from "node:assert/strict";
import {
  chooseCollectionMosaicMembers, collectionMosaicSlotClass, collectionMosaicSlotRect,
  collectionMosaicCacheIdentity, collectionMosaicArtworkKey, composeCollectionMosaicThumbnail,
  PersonalCollectionMosaicCache, MAX_COLLECTION_MOSAICS, MAX_COLLECTION_MOSAIC_BYTES,
  MAX_COLLECTION_MOSAICS_STORAGE_BYTES, PERSONAL_COLLECTION_MOSAIC_CACHE_KEY,
  COLLECTION_MOSAIC_REVALIDATE_MS,
} from "./personalCollectionMosaic.ts";

const jpeg = (width = 160, height = 100, padding = 0) => {
  const header = [255,216,255,192,0,11,8,height >> 8,height & 255,width >> 8,width & 255,1,1,17,0];
  return "data:image/jpeg;base64," + Buffer.from([...header, ...new Uint8Array(padding), 255,217]).toString("base64");
};
const members = count => Array.from({ length: count }, (_, index) => ({
  id: index + 1, collection_id: 5, position: index, source: ["local", "plex", "subsonic"][index % 3],
  scope: `${["local1:2", "v1:server:library", "v1:account"][index % 3]}`, reference: `ref-${index + 1}`,
  title: `Album ${index + 1}`, artist: null,
}));
const collection = { id: 5, name: "Fixture", created_ns: 1, updated_ns: 17 };
function storageFixture() {
  let raw = null, writes = 0, fail = false;
  return {
    getItem(key) { assert.equal(key, PERSONAL_COLLECTION_MOSAIC_CACHE_KEY); return raw; },
    setItem(key, value) { assert.equal(key, PERSONAL_COLLECTION_MOSAIC_CACHE_KEY); if (fail) throw Error("quota"); raw = value; writes++; },
    get raw() { return raw; }, get writes() { return writes; }, set fail(value) { fail = value; },
  };
}
const fixedHash = value => value.toString(16).padStart(64, "0");

test("collection mosaic selection and four-slot composition stay deterministic", () => {
  assert.deepEqual(chooseCollectionMosaicMembers(members(0)), []);
  assert.deepEqual(chooseCollectionMosaicMembers(members(5)).map(item => item.id), [1, 2, 3, 4]);
  assert.deepEqual(chooseCollectionMosaicMembers(members(7)), chooseCollectionMosaicMembers(members(7)));
  assert.deepEqual(Array.from({ length: 4 }, (_, index) => collectionMosaicSlotRect(4,index,160,100)), [
    { x:0, y:0, width:79, height:49 }, { x:80, y:0, width:80, height:49 },
    { x:0, y:50, width:79, height:50 }, { x:80, y:50, width:80, height:50 },
  ]);
  assert.deepEqual(Array.from({ length: 4 }, (_, index) => collectionMosaicSlotClass(4,index)), ["", "", "", ""]);
  assert.equal(collectionMosaicSlotClass(1,0), "col-span-2 row-span-2");
  assert.equal(collectionMosaicSlotClass(3,0), "row-span-2");
});

test("cache identity includes profile, collection revision, ordered members and source scope", async () => {
  const selected = members(3);
  const base = await collectionMosaicCacheIdentity("profile-a", collection, selected, 0);
  assert.deepEqual(await collectionMosaicCacheIdentity("profile-a", collection, selected, 0), base);
  assert.notEqual((await collectionMosaicCacheIdentity("profile-b", collection, selected, 0)).baseKey, base.baseKey);
  assert.notEqual((await collectionMosaicCacheIdentity("profile-a", { ...collection, updated_ns: 18 }, selected, 0)).baseKey, base.baseKey);
  assert.notEqual((await collectionMosaicCacheIdentity("profile-a", collection, [...selected].reverse(), 0)).baseKey, base.baseKey);
  assert.notEqual((await collectionMosaicCacheIdentity("profile-a", collection, selected.map((row, i) => i === 1 ? { ...row, scope: "v1:another-server:library" } : row), 0)).baseKey, base.baseKey);
  assert.notEqual((await collectionMosaicCacheIdentity("profile-a", collection, selected, 1)).baseKey, base.baseKey);
});

test("cache paints a cold miss, survives restart, then conservatively expires", async () => {
  const disk = storageFixture();
  let now = 2_000_000;
  const first = new PersonalCollectionMosaicCache(() => disk, () => now);
  const identity = await collectionMosaicCacheIdentity("opaque-profile", collection, members(2), 0);
  assert.equal(first.get(identity.baseKey), null);
  const artKey = fixedHash(1), thumb = jpeg();
  assert.equal(first.put(identity.collectionKey, identity.baseKey, artKey, thumb), true);
  assert.equal(first.get(identity.baseKey)?.fresh, true);
  assert.ok(!disk.raw.includes("opaque-profile") && !disk.raw.includes("server"));
  const reopened = new PersonalCollectionMosaicCache(() => disk, () => now);
  assert.deepEqual(reopened.get(identity.baseKey), { image: thumb, artworkKey: artKey, fresh: true });
  now += COLLECTION_MOSAIC_REVALIDATE_MS + 1;
  assert.deepEqual(reopened.get(identity.baseKey), { image: thumb, artworkKey: artKey, fresh: false });
});

test("composition changes replace the collection entry and source artwork revisions change signatures", async () => {
  const disk = storageFixture();
  const selected = members(1);
  const identity = await collectionMosaicCacheIdentity("profile", collection, selected, 0);
  const available = { 1: { error: false, result: { status: "available", target: { source: "local", album_id: "sqlite:2:one" }, artwork_revision: "gen:2" } } };
  const offline = { 1: { error: false, result: { status: "unavailable", target: null } } };
  const firstSignature = await collectionMosaicArtworkKey(selected, available);
  const secondSignature = await collectionMosaicArtworkKey(selected, offline);
  assert.notEqual(firstSignature, secondSignature);
  const cache = new PersonalCollectionMosaicCache(() => disk, () => 10_000);
  assert.equal(cache.put(identity.collectionKey, identity.baseKey, firstSignature, jpeg()), true);
  assert.equal(cache.get(identity.baseKey, identity.collectionKey)?.artworkKey, firstSignature);
  const changed = await collectionMosaicCacheIdentity("profile", { ...collection, updated_ns: 18 }, selected, 0);
  assert.equal(cache.get(changed.baseKey, identity.collectionKey), null);
  assert.equal(JSON.parse(disk.raw).entries.length, 0, "a changed collection retires its previous cache entry");
  assert.equal(cache.put(identity.collectionKey, changed.baseKey, secondSignature, jpeg(160, 100, 3)), true);
  assert.equal(cache.get(identity.baseKey), null, "changed composition retires the previous collection entry");
  assert.equal(cache.get(changed.baseKey, identity.collectionKey)?.artworkKey, secondSignature);
});

test("Plex artwork signatures omit transient sessions and persist no authentication material", async () => {
  const selected = members(1);
  const resolution = session => ({ 1: { error: false, result: { status: "available",
    target: { source: "plex", server_id: "server-one", library_id: "7", rating_key: "42" },
    artwork: { source: "plex", image: { server_id: "server-one", path: "/library/metadata/42/thumb/9" }, session } } } });
  const first = await collectionMosaicArtworkKey(selected, resolution("secret-session-one"));
  const rotated = await collectionMosaicArtworkKey(selected, resolution("secret-session-two"));
  const changedImage = await collectionMosaicArtworkKey(selected, { 1: { ...resolution("secret-session-three")[1], result: {
    ...resolution("secret-session-three")[1].result,
    artwork: { source: "plex", image: { server_id: "server-one", path: "/library/metadata/42/thumb/10" }, session: "secret-session-three" },
  } } });
  assert.equal(first, rotated, "session rotation does not invalidate artwork identity");
  assert.notEqual(first, changedImage, "a changed Plex artwork path does invalidate the signature");
  const disk = storageFixture();
  const identity = await collectionMosaicCacheIdentity("opaque-profile", collection, selected, "revision");
  const cache = new PersonalCollectionMosaicCache(() => disk, () => 5_000);
  assert.equal(cache.put(identity.collectionKey, identity.baseKey, first, jpeg()), true);
  assert.ok(!disk.raw.includes("secret-session") && !disk.raw.includes("/library/metadata"));
});

test("cache enforces item, entry and total-storage bounds and tolerates quota failures", () => {
  const disk = storageFixture();
  const cache = new PersonalCollectionMosaicCache(() => disk, () => 50_000);
  const image = jpeg();
  for (let index = 0; index < MAX_COLLECTION_MOSAICS + 1; index++) {
    assert.equal(cache.put(fixedHash(index + 1), fixedHash(1000 + index), fixedHash(2000 + index), image), true);
  }
  const record = JSON.parse(disk.raw);
  assert.equal(record.entries.length, MAX_COLLECTION_MOSAICS);
  assert.ok(Buffer.byteLength(disk.raw) <= MAX_COLLECTION_MOSAICS_STORAGE_BYTES);
  assert.equal(cache.put(fixedHash(999), fixedHash(999), fixedHash(999), `data:image/jpeg;base64,${"A".repeat(MAX_COLLECTION_MOSAIC_BYTES)}`), false);
  disk.fail = true;
  assert.equal(cache.put(fixedHash(5000), fixedHash(5001), fixedHash(5002), image), false);
});

test("small mosaics compose only decoded data or same-app blob images", () => {
  let draws = 0;
  const image = { complete: true, naturalWidth: 320, naturalHeight: 200, src: "data:image/png;base64,AAAA" };
  const canvas = { width: 0, height: 0,
    getContext: () => ({ fillRect() {}, drawImage(source, ...args) { assert.equal(source, image); assert.equal(args.length, 8); draws++; } }),
    toDataURL: (mime, quality) => { assert.equal(mime, "image/jpeg"); assert.equal(quality, 0.72); return jpeg(); } };
  assert.equal(composeCollectionMosaicThumbnail([image], () => canvas), jpeg());
  assert.equal(canvas.width, 160); assert.equal(canvas.height, 100); assert.equal(draws, 1);
  assert.equal(composeCollectionMosaicThumbnail([{ ...image, src: "https://private.example/cover?token=secret" }], () => { throw Error("must reject URL"); }), null);
  assert.equal(composeCollectionMosaicThumbnail([{ ...image, complete: false }], () => { throw Error("must reject pending image"); }), null);
});
