import test from "node:test";
import assert from "node:assert/strict";
import { createMainSectionPreference } from "../src/utils/appBootstrap.ts";

test("completed legacy profiles restore Equalizer, AutoEQ, editions and sessions", () => {
 for (const section of ["equalizer", "autoeq", "editions", "sessions"]) {
  let published;
  const nav = createMainSectionPreference(value => { published = value; },
    () => ({ getItem: () => section, setItem: () => assert.fail("restore must not persist") }));
  nav.restore({ first_run: false, plex_token: "", usage_mode: "simple", experimental_features: false });
  assert.equal(published, section);
  nav.restore({ first_run: true, plex_token: "", usage_mode: "simple" });
  assert.equal(published, "local");
 }
});
