import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { reconcileScreen } from "../src/screenSelection.ts";

const selection = { revision: "before", intent: "mine", layout: "vu", latest: "technical" };

test("old snapshots wait, and rapid clicks send only the latest layout after own confirmation", () => {
  assert.deepEqual(reconcileScreen(selection, { revision: "before", layout: "cover" }), { kind: "waiting" });
  assert.deepEqual(reconcileScreen(selection, { revision: "after", layout: "vu", confirmation: "mine" }),
    { kind: "next", layout: "technical" });
  assert.deepEqual(reconcileScreen({ ...selection, revision: "after", intent: "second", layout: "technical" },
    { revision: "final", layout: "technical", confirmation: "second" }), { kind: "confirmed" });
});

test("local changes and other clients never authorize rebasing a queued selection", () => {
  for (const confirmation of [null, "other-client"]) {
    assert.deepEqual(reconcileScreen(selection, { revision: "external", layout: "vu", confirmation }),
      { kind: "superseded" });
  }
  assert.deepEqual(reconcileScreen(selection, undefined), { kind: "waiting" });
});

test("a chosen model is confirmed only when the screen uses it", () => {
  const asked = { revision: "before", intent: "mine", layout: "vu", latest: "vu", latestModel: "vu-blue" };
  const answer = (vu) => reconcileScreen(asked, { revision: "after", layout: "vu", confirmation: "mine", vu });
  assert.deepEqual(answer("vu-blue"), { kind: "confirmed" });
  // A second model picked while the first was on its way goes next.
  assert.deepEqual(answer("vu-amber"), { kind: "next", layout: "vu", model: "vu-blue" });
  // The choice made on the screen itself has no confirmation of this phone and wins.
  assert.deepEqual(reconcileScreen(asked, { revision: "after", layout: "vu", confirmation: null, vu: "vu-radial" }),
    { kind: "superseded" });
});

test("the phone names every Appliance model as the computer does, and offers them only when told", () => {
  const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
  const app = read("../src/App.tsx");
  const models = read("../../../src/utils/instrumentModels.ts");
  const bridge = read("../../src/remote.rs");
  const ids = [...models.matchAll(/"((?:vu|spectrum)-[a-z-]+)":/gu)].map((match) => match[1]);
  assert.equal(ids.length, 9);
  for (const language of ["en", "pt-BR"]) {
    const names = JSON.parse(read(`../../../src/locales/${language}.json`)).nowPlaying.visualizer.modes;
    for (const id of ids) assert.ok(app.includes(`"${id}": "${names[id]}"`), `${language} ${id}`);
  }
  for (const id of ids) {
    const variant = id.split("-").map((part) => part[0].toUpperCase() + part.slice(1)).join("");
    assert.ok(bridge.includes(variant), `the computer accepts ${id}`);
  }
  assert.match(app, /\{view && model \? <>/u);
});
