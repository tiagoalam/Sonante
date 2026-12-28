import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");
const { bitPerfectCopy, bitPerfectLines } = await import("../src/remoteBitPerfect.ts");

test("the phone explains the badge with the computer's own words", () => {
  for (const locale of ["en", "pt-BR"]) {
    const computer = JSON.parse(read(`../../../src/locales/${locale}.json`));
    const find = value => value && typeof value === "object" ? value.bitPerfect ?? Object.values(value).map(find).find(Boolean) : undefined;
    const theirs = find(computer);
    for (const [key, text] of Object.entries(bitPerfectCopy[locale])) assert.equal(text, theirs[key], `${locale} ${key}`);
  }
});

test("the lines follow the computer's badge for a file and for a server", () => {
  const badge = { server: false, bits: 24, rate: 96000, output_format: "S32_LE", device_model: "DAC", usb_controller: "xhci_hcd", engine: "63b99069" };
  const local = bitPerfectLines(badge, "en");
  assert.equal(local.checks.length, 8);
  assert.ok(local.checks.some(line => line.includes("96 kHz")) && local.checks.every(line => !line.includes("{{")));
  const server = bitPerfectLines({ ...badge, server: true }, "pt-BR");
  assert.equal(server.checks.length, 9);
  assert.equal(server.help, bitPerfectCopy["pt-BR"].helpServer);
});

test("the page shows the badge only as the computer sent it, and only while connected", () => {
  const app = read("../src/App.tsx");
  assert.ok(app.includes("{connected && snapshot?.bit_perfect ? <PhoneBitPerfect badge={snapshot.bit_perfect}"));
  // Nothing on the phone decides: the only source is the field of the state.
  assert.equal((app.match(/<PhoneBitPerfect /g) ?? []).length, 1);
});
