import test from "node:test";
import assert from "node:assert/strict";
import { getRememberedAudioDeviceName, rememberAudioDeviceName } from "./audioDeviceNames.ts";

function memoryStorage() {
  const entries = new Map();
  return {
    getItem: key => entries.get(key) ?? null,
    setItem: (key, value) => entries.set(key, value),
  };
}

test("remembers friendly ALSA names per endpoint without requiring backend configuration changes", () => {
  const storage = memoryStorage();
  rememberAudioDeviceName("hw:CARD=USB_DAC,DEV=0", "USB DAC — USB Audio", storage);
  rememberAudioDeviceName("hw:CARD=USB_DAC,DEV=0", "USB DAC (updated)", storage);
  assert.equal(getRememberedAudioDeviceName("hw:CARD=USB_DAC,DEV=0", storage), "USB DAC (updated)");
  assert.equal(getRememberedAudioDeviceName("hw:CARD=OTHER,DEV=0", storage), null);
});

test("ignores malformed storage and overlong or empty device names", () => {
  const storage = memoryStorage();
  storage.setItem("sonante.audioDeviceNames.v1", "not json");
  assert.equal(getRememberedAudioDeviceName("hw:0", storage), null);
  rememberAudioDeviceName("hw:0", "   ", storage);
  assert.equal(getRememberedAudioDeviceName("hw:0", storage), null);
});
