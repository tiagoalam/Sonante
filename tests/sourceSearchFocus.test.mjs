import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { focusSourceSearch } from "../src/utils/sourceSearchFocus.ts";

const field = ({ visible = true, panel = null } = {}) => {
  const calls = [];
  return { calls, closest: () => panel, getClientRects: () => (visible && (!panel || panel.open) ? [{}] : []),
    focus: () => calls.push("focus"), select: () => calls.push("select") };
};
const root = fields => ({ querySelectorAll: selector => { assert.equal(selector, "input[data-source-search]"); return fields; } });

test("Ctrl+F focuses the search field on screen, not one hidden by the other mode", () => {
  const hidden = field({ visible: false }), shown = field();
  assert.equal(focusSourceSearch(root([hidden, shown])), true);
  assert.deepEqual(hidden.calls, []);
  assert.deepEqual(shown.calls, ["focus", "select"]);
  assert.equal(focusSourceSearch(root([])), false);
});

test("Ctrl+F opens the Appliance panel that holds the field and leaves a hidden one closed", () => {
  const panel = { open: false }, inside = field({ panel });
  assert.equal(focusSourceSearch(root([inside])), true);
  assert.equal(panel.open, true);
  const closed = { open: false };
  assert.equal(focusSourceSearch(root([field({ visible: false, panel: closed })])), false);
  assert.equal(closed.open, false);
});

test("every search field of the three sources answers Ctrl+F", () => {
  const read = file => readFileSync(new URL(`../src/${file}`, import.meta.url), "utf8");
  assert.match(read("App.tsx"), /key\.toLowerCase\(\) === "f"[\s\S]{0,300}?focusSourceSearch\(\)/);
  const shared = read("components/source/SourceBrowser.tsx");
  assert.match(shared, /<input \{\.\.\.SOURCE_SEARCH\}/);
  for (const [file, placeholder] of [["App.tsx", /plex\.searchPlaceholder/], ["components/LocalBrowserView.tsx", /localBrowser\.filterPlaceholder/],
    ["components/LocalBrowserView.tsx", /localBrowser\.artistSearchPlaceholder/], ["components/NavidromeView.tsx", /navidrome\.search'/]]) {
    const fields = [...read(file).matchAll(/<SourceSearch\b[\s\S]*?\/>/g)].map(match => match[0]);
    assert.ok(fields.some(field => placeholder.test(field)), `${file} ${placeholder}`);
    assert.doesNotMatch(read(file), /<input[^>]*(?:searchPlaceholder|filterPlaceholder|artistSearchPlaceholder|navidrome\.search)/, file);
  }
});
