import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { configBootstrapCause } from "./configBootstrapCause.ts";

// Simulated layer: the backend's fixed error phrases (config.rs) and the locale files; no WebView.
test("an unreadable config.json is named as the cause, in both languages", () => {
  assert.equal(configBootstrapCause("config.json contém dados inválidos e foi preservado: missing field `alsa_device`"), "invalid");
  assert.equal(configBootstrapCause("Falha ao ler config.json: permission denied"), "unreadable");
  assert.equal(configBootstrapCause(new Error("CONFIG_PERSISTENCE_UNCERTAIN")), null);
  assert.equal(configBootstrapCause(undefined), null);
  for (const locale of ["en", "pt-BR"]) {
    const app = JSON.parse(readFileSync(new URL(`../locales/${locale}.json`, import.meta.url), "utf8")).app;
    assert.ok(app.bootstrapCauseInvalid && app.bootstrapCauseUnreadable, locale);
    assert.ok(!/missing field|serde/.test(app.bootstrapCauseInvalid), "no raw parser detail in the text");
  }
});
