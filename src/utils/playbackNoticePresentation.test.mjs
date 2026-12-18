import test from "node:test";
import assert from "node:assert/strict";
import { playbackNoticePresentation } from "./playbackNoticePresentation.ts";

const diagnostic = code => ({ code });

test("names an unavailable Direct output and offers audio settings", () => {
  assert.deepEqual(playbackNoticePresentation(diagnostic("output_unavailable"), "direct", null, "USB DAC"), {
    key: "player.directDeviceUnavailableNamed",
    openAudioSettings: true,
    values: { deviceName: "USB DAC" },
  });
  assert.deepEqual(playbackNoticePresentation(diagnostic("output_unavailable"), "direct", null), {
    key: "player.directDeviceUnavailable",
    openAudioSettings: true,
  });
});

test("does not relabel busy, unsupported, generic, or non-Direct failures as a missing DAC", () => {
  for (const code of ["format_unsupported", "playback_error", "queue_uncertain", "persistence_failed"]) {
    const result = playbackNoticePresentation(diagnostic(code), "direct", null, "USB DAC");
    assert.equal(result.key, `player.playbackError.${code}`);
    assert.equal(result.openAudioSettings, false);
  }
  const shared = playbackNoticePresentation(diagnostic("output_unavailable"), "shared", null, "USB DAC");
  assert.equal(shared.key, "player.playbackError.output_unavailable");
  assert.equal(shared.openAudioSettings, false);
});

test("preserves source-specific format error messages", () => {
  assert.equal(playbackNoticePresentation(diagnostic("format_unsupported"), "direct", "navidrome").key, "navidrome.streamError");
  assert.equal(playbackNoticePresentation(diagnostic("format_unsupported"), "direct", "radio").key, "radio.directError");
});

test("DSD conversion rejection is reported without obsolete consent instructions", () => {
  assert.deepEqual(playbackNoticePresentation(diagnostic("dsd_conversion_requires_authorization"), "shared", null), {
    key: "player.playbackError.dsd_conversion_requires_authorization",
    openAudioSettings: false,
  });
});

test("explains Direct exclusivity only for a confirmed busy output on that route", () => {
  const busy = diagnostic("output_busy");
  assert.deepEqual(playbackNoticePresentation(busy, "direct", "local", " USB DAC "), {
    key: "player.directDeviceBusyNamed",
    openAudioSettings: false,
    values: { deviceName: "USB DAC" },
  });
  assert.equal(playbackNoticePresentation(busy, "direct", "local").key, "player.directDeviceBusy");
  assert.equal(playbackNoticePresentation(busy, "shared", "local", "USB DAC").key, "player.playbackError.output_busy");
});
