import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const menu = readFileSync(new URL("../components/LocalAudioFilterMenu.tsx", import.meta.url), "utf8");
const browser = readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8");

test("the desktop toolbar keeps one filter button, after sorting and before the view controls", () => {
  const bar = browser.slice(browser.indexOf("<SourceToolbar\n"), browser.indexOf("</SourceToolbar>"));
  assert.match(bar, /localBrowser\.libraryScope/);
  assert.match(bar, /search=\{sourceSearch\(false\)\}\s*sort=\{sourceSort\(false\)\}\s*filters=\{[^\n]*<LocalAudioFilterMenu[^\n]*\s*view=\{albumViewControls\}\s*refresh=\{sourceRefresh\(false\)\}/);
  assert.doesNotMatch(bar, /audioFilterControls/);
  // The order on screen belongs to the shared bar, so it is the same in the three sources.
  const shared = readFileSync(new URL("../components/source/SourceBrowser.tsx", import.meta.url), "utf8");
  const drawn = shared.slice(shared.indexOf("<div data-source-toolbar "), shared.indexOf("export function SourceSearch"));
  const order = ["{library}", "{search}", "{sort}", "{filters}", "data-source-toolbar-view", "{view}", "{refresh}"];
  const places = order.map(text => drawn.indexOf(text));
  assert.ok(places.every(place => place >= 0), order.filter((_, index) => places[index] < 0).join());
  assert.deepEqual([...places].sort((a, b) => a - b), places);
  // The Appliance toolbar keeps its two selects.
  assert.match(browser, /const applianceFilters = <>\s*\{audioFilterControls\}/);
});

test("the filter panel closes by Escape and outside, keeps Escape from the app and counts active choices", () => {
  assert.match(menu, /aria-haspopup="dialog" aria-expanded=\{open\}/);
  assert.match(menu, /Number\(value\.format !== ""\) \+ Number\(value\.rate !== ""\)/);
  assert.match(menu, /addEventListener\("pointerdown", pointer\)/);
  assert.equal(menu.match(/event\.stopPropagation\(\)/g).length, 2);
  assert.match(menu, /if \(event\.defaultPrevented\) return;/);
});
