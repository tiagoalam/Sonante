import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import ts from "typescript";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const source = await readFile(resolve(root, "src/utils/sacdPlaybackAvailability.ts"), "utf8");
const js = ts.transpile(source, { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 });
const { canPlayLocalAlbum } = await import(`data:text/javascript;base64,${Buffer.from(js).toString("base64")}`);

test("SACD playback is available for stereo only while existing formats keep their policy", () => {
  const stereo = { media_kind: "sacd_iso", area_slot: "stereo", playback_available: false };
  const multichannel = { ...stereo, area_slot: "multichannel" };
  assert.equal(canPlayLocalAlbum(stereo, true), true);
  assert.equal(canPlayLocalAlbum(multichannel, true), false);
  assert.equal(canPlayLocalAlbum(stereo, false), false);
  assert.equal(canPlayLocalAlbum({ media_kind: "sacd_iso", area_slot: "stereo", playback_available: false }, true), true);
  assert.equal(canPlayLocalAlbum({ playback_available: false }, true), false);
  assert.equal(canPlayLocalAlbum({ playback_available: true }, true), true);
});

test("LocalBrowser enables only the dedicated stereo SACD route", async () => {
  const view = await readFile(resolve(root, "src/components/LocalBrowserView.tsx"), "utf8");
  assert.doesNotMatch(view, /experimentalSacdPlaybackEnabled|sacdPlaybackExperimental/);
  assert.match(view, /sacdPlaybackAvailable/);
  assert.match(view, /canPlayLocalAlbum\(album, isPlaybackAvailable\)/);
  assert.match(view, /sacdPlaybackProgress/);
  assert.match(view, /localPlayback\.cancel\(\)/);
  assert.match(view, /sacd-playback-progress/);
  assert.match(view, /selectedAlbumCanPlay\s*&&\s*!selectedAlbumIsSacd/);
  assert.match(view, /disabled=\{albumTracks\.length === 0 \|\| !selectedAlbumCanPlay \|\| selectedAlbumIsSacd\}/);
});
