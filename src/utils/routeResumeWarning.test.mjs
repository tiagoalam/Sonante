import test from "node:test";
import assert from "node:assert/strict";
import { confirmDirectVolumeConfig } from "./directVolumeChoice.ts";
import { setPlaybackResumeProbe } from "./routeResumeWarning.ts";

// Simulated layer: the consent function with a fake playback probe and a fake dialog; no WebView or audio.
const shared = { audio_output_type: "pipewire", alsa_device: "default", dop_enabled: false };
const directA = { audio_output_type: "alsa", alsa_device: "hw:CARD=A,DEV=0", dop_enabled: false };
const chosenA = { ...directA, direct_volume_choice: { version: 1, endpoint: directA.alsa_device, dop_enabled: false } };

async function ask(confirmed, candidate, playing, answer = true) {
  const asked = [];
  setPlaybackResumeProbe(async () => ({ playing, confirmed }));
  const dialog = async request => { asked.push(request); return answer; };
  const result = await confirmDirectVolumeConfig(candidate, dialog).catch(error => error);
  if (typeof result !== "string") await confirmDirectVolumeConfig(result, dialog); // the second pass on save
  setPlaybackResumeProbe(null);
  return { asked, result };
}

test("playing and going to Direct or another DAC asks once, carrying both messages", async () => {
  assert.deepEqual((await ask(shared, { ...directA }, true)).asked, [{ consent: true, resume: true }]);
  assert.deepEqual((await ask(shared, { ...chosenA }, true)).asked, [{ consent: false, resume: true }]);
  const other = { ...chosenA, alsa_device: "hw:CARD=B,DEV=0", direct_volume_choice: null };
  assert.deepEqual((await ask(chosenA, other, true)).asked, [{ consent: true, resume: true }]);
  assert.equal((await ask(shared, { ...chosenA }, true, false)).result, "DIRECT_CHOICE_CANCELLED");
});

test("paused or unrelated changes keep the previous behaviour", async () => {
  assert.deepEqual((await ask(shared, { ...chosenA }, false)).asked, []);
  assert.deepEqual((await ask(chosenA, { ...chosenA }, true)).asked, []);
  assert.deepEqual((await ask(chosenA, { ...shared }, true)).asked, []);
  assert.deepEqual((await ask(shared, { ...directA }, false)).asked, [{ consent: true, resume: false }]);
});
