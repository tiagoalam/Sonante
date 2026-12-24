import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const page = read("../src/App.tsx");
const bundle = read("../../remote-web/app.js");
const activity = read("../../../android-remote/app/src/main/java/org/sonante/remote/MainActivity.kt");
const navigation = read("../../../android-remote/app/src/main/java/org/sonante/remote/RemoteNavigation.kt");
const cleanup = read("../../../android-remote/app/src/main/java/org/sonante/remote/LocalPairingCleanup.kt");

// The Android app and the page are updated separately, so these names cannot change on one side only.
test("page and Android app agree on back, device list, state and pairing names", () => {
  for (const name of ["__sonanteRemoteHandleBack", "/remote/select-server", "SonanteRemoteAndroid", "sonante.remote.token.v1"]) {
    assert.ok(page.includes(name) && bundle.includes(name), `page: ${name}`);
    assert.ok([activity, navigation, cleanup].some((source) => source.includes(name)), `app: ${name}`);
  }
  for (const name of ["connection-indicator", "pair-card", "bottom-nav"]) {
    assert.ok(page.includes(name) && bundle.includes(name) && navigation.includes(name), name);
  }
  assert.match(page, /className="bottom-nav"[^]{0,80}\["home",/u, "Home is the first button of the bottom bar");
  for (const state of ["connected", "connecting", "reconnecting", "disconnected"]) {
    assert.match(page, new RegExp(`type Connection = [^;]*"${state}"`, "u"));
  }
  for (const event of ["online", "offline"]) {
    assert.ok(activity.includes(`new Event('${event}')`) && page.includes(`addEventListener("${event}"`), event);
  }
});

test("the test build installs next to the published app and only the test build changes its identity", () => {
  const gradle = read("../../../android-remote/app/build.gradle.kts");
  assert.match(gradle, /applicationId = "org\.sonante\.remote"/u);
  assert.match(gradle, /debug \{\s*applicationIdSuffix = "\.dev"\s*\}/u);
  assert.equal(gradle.match(/applicationIdSuffix/gu).length, 1);
  assert.match(read("../../../android-remote/app/src/main/res/values/strings.xml"), /name="app_name">Sonante Remote</u);
  // Both languages: the Portuguese name of the published app would win over a single one.
  for (const values of ["values", "values-pt-rBR"]) {
    assert.match(read(`../../../android-remote/app/src/debug/res/${values}/strings.xml`), /name="app_name">Sonante Remote \(teste\)</u);
  }
});
