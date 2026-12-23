import assert from "node:assert/strict";
import test from "node:test";
import { albumAudioOptions, audioFilterActive, audioRateName, filterAlbumsByAudio, NO_AUDIO_FILTER } from "./albumAudioFilter.ts";

const album = (id, ...formats) => ({ id, formats: formats.map(([format, sample_rate]) => ({ format, sample_rate })) });
const albums = [album("a", ["flac", 44100]), album("b", ["flac", 96000], ["mp3", 44100]), album("c", ["sacd", 2822400]), { id: "d" }];
const ids = filter => filterAlbumsByAudio(albums, filter).map(item => item.id);

test("without a filter the same list is returned", () => {
  assert.equal(filterAlbumsByAudio(albums, NO_AUDIO_FILTER), albums);
  assert.equal(audioFilterActive(NO_AUDIO_FILTER), false);
});

test("one matching track is enough, and format and rate must be of the same track", () => {
  assert.deepEqual(ids({ format: "flac", rate: "" }), ["a", "b"]);
  assert.deepEqual(ids({ format: "", rate: "44100" }), ["a", "b"]);
  assert.deepEqual(ids({ format: "flac", rate: "96000" }), ["b"]);
  assert.deepEqual(ids({ format: "mp3", rate: "96000" }), []);
});

test("options come from the albums and rates read naturally", () => {
  assert.deepEqual(albumAudioOptions(albums), { formats: ["flac", "mp3", "sacd"], rates: [44100, 96000, 2822400] });
  assert.equal(audioRateName(44100, "en"), "44.1 kHz");
  assert.equal(audioRateName(44100, "pt-BR"), "44,1 kHz");
  assert.equal(audioRateName(2822400, "en"), "2.8224 MHz");
});

test("a large synthetic collection is filtered quickly", t => {
  const large = Array.from({ length: 100_000 }, (_, index) => album(String(index),
    ["flac", [44100, 48000, 96000][index % 3]], ["mp3", 44100]));
  const started = performance.now();
  const options = albumAudioOptions(large);
  const found = filterAlbumsByAudio(large, { format: "flac", rate: "96000" });
  const elapsed = performance.now() - started;
  t.diagnostic(`100000 albums: options and filter in ${elapsed.toFixed(1)} ms`);
  assert.equal(found.length, 33333);
  assert.equal(options.rates.length, 3);
  assert.ok(elapsed < 2000, `${elapsed} ms`);
});
