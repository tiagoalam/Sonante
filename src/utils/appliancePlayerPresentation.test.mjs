import test from "node:test";
import assert from "node:assert/strict";
import { formatApplianceMpdAudio, formatApplianceObservedOutput, formatApplianceSourceAudio } from "./appliancePlayerPresentation.ts";

const labels = {
  mono: "Mono", stereo: "Stereo", channels: count => `${count} channels`,
  pcm: "PCM", pcmFloat: "PCM float", dsd: "DSD", nativeDsd: "Native DSD", dop: "DoP",
};

test("Appliance formats MPD-reported PCM and floating-point PCM without claiming source or output", () => {
  assert.deepEqual(formatApplianceMpdAudio("44100:16:2", "en", labels), {
    primary: "44.1 kHz / 16 bit", secondary: "PCM · Stereo",
  });
  assert.deepEqual(formatApplianceMpdAudio("44100:16:2", "pt-BR", labels), {
    primary: "44,1 kHz / 16 bit", secondary: "PCM · Stereo",
  });
  assert.deepEqual(formatApplianceMpdAudio("352800:f:2", "en", labels), {
    primary: "352.8 kHz", secondary: "PCM float · Stereo",
  });
  assert.equal(formatApplianceMpdAudio("48000:dop:2", "en", labels), null);
  assert.equal(formatApplianceMpdAudio("unrecognized", "en", labels), null);
});

test("Appliance presents recognized DSD data separately from observed DoP and native DSD output", () => {
  assert.deepEqual(formatApplianceMpdAudio("dsd64:2", "en", labels), {
    primary: "DSD64 · 2.8224 MHz", secondary: "DSD · Stereo",
  });
  const output = { state: "observed", configured_endpoint: "hw:DAC,0", card: 1, device: 0, subdevice: 0, format: "S32_LE", rate: 176400, channels: 2 };
  assert.deepEqual(formatApplianceObservedOutput(output, "dop", "en", labels), {
    primary: "DoP · S32_LE", secondary: "176.4 kHz · Stereo",
  });
  assert.deepEqual(formatApplianceObservedOutput({ ...output, format: "DSD_U32_BE", rate: 352800 }, "native_dsd", "en", labels), {
    primary: "Native DSD · DSD_U32_BE", secondary: "352.8 kHz · Stereo",
  });
});

test("Appliance uses only recognized original source facts and does not invent bit depth", () => {
  assert.equal(formatApplianceSourceAudio({ provenance: "local", codec: "FLAC", compression: "lossless", sample_type: "integer", sample_rate: 44100, bit_depth: 16, dsd_level: null, revision: "fixture" }, "en"), "FLAC · 44.1 kHz / 16 bit");
  assert.equal(formatApplianceSourceAudio({ provenance: "plex", codec: "MP3", compression: "lossy", sample_type: "integer", sample_rate: 48000, bit_depth: null, dsd_level: null, revision: "fixture" }, "en"), "MP3 · 48 kHz");
  assert.equal(formatApplianceSourceAudio({ provenance: "local", codec: "DSD", compression: "lossless", sample_type: "dsd", sample_rate: 2822400, bit_depth: 1, dsd_level: 64, revision: "fixture" }, "en"), "DSD64 · 2.8224 MHz");
  assert.equal(formatApplianceSourceAudio({ provenance: "local", codec: "unrecognized", compression: "unknown", sample_type: "not_applicable", sample_rate: null, bit_depth: null, dsd_level: null, revision: null }, "en"), null);
});
