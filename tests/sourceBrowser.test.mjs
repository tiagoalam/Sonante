import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import i18next from "i18next";
import { expandSource, loadSourceBrowser } from "./support/sourceBrowser.mjs";
import { SOURCE_CAPABILITIES, SOURCE_VIEWS, sourceViews } from "../src/utils/sourceCapabilities.ts";
import { LOCAL_ALBUM_SORT_MODES, PLEX_ALBUM_SORT_MODES } from "../src/utils/albumSortOptions.ts";
import { MUSIC_SOURCES } from "../src/utils/musicSources.ts";

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const nodes = (tree, pick) => Array.isArray(tree) ? tree.flatMap(node => nodes(node, pick))
  : !tree || typeof tree !== "object" ? [] : [...(pick(tree) ? [tree] : []), ...nodes(tree.props?.children, pick)];
const browser = async (language = "pt-BR") => {
  const i18n = i18next.createInstance();
  await i18n.init({ lng: language, resources: { [language]: { translation: JSON.parse(read(`src/locales/${language}.json`)) } } });
  const t = i18n.t.bind(i18n), module = loadSourceBrowser({ t });
  return { t, module, draw: (name, props) => expandSource(module[name](props), module) };
};

test("every source declares its capabilities and only sort orders the app knows", () => {
  assert.deepEqual(Object.keys(SOURCE_CAPABILITIES).sort(), [...MUSIC_SOURCES].sort());
  assert.deepEqual([...SOURCE_CAPABILITIES.local.albumSorts].sort(), [...LOCAL_ALBUM_SORT_MODES].sort());
  assert.deepEqual([...SOURCE_CAPABILITIES.plex.albumSorts].sort(), [...PLEX_ALBUM_SORT_MODES].sort());
  for (const source of MUSIC_SOURCES) {
    const shown = sourceViews(source);
    assert.deepEqual(shown, SOURCE_VIEWS.filter(view => shown.includes(view)), `${source} follows the fixed order`);
    assert.equal(shown[0], "albums");
  }
  assert.deepEqual(sourceViews("local", ["folders"]), ["albums", "artists", "years", "genres"]);
  assert.deepEqual(sourceViews("plex", ["collections"]), ["albums", "artists", "years", "genres"]);
});

test("tabs have the same names and order in both modes, and a source without totals shows no number", async () => {
  for (const [language, names] of [["pt-BR", ["Álbuns", "Artistas", "Anos", "Gêneros", "Coleções"]], ["en", ["Albums", "Artists", "Years", "Genres", "Collections"]]]) {
    const { draw } = await browser(language), chosen = [];
    for (const appliance of [false, true]) {
      const tree = draw("SourceTabs", { appliance, views: sourceViews("plex"), value: "years", counts: { albums: 7, artists: null }, onChange: view => chosen.push(view) });
      const tabs = nodes(tree, node => node.type === "button");
      assert.deepEqual(tabs.map(tab => renderToStaticMarkup(tab).replace(/<[^>]+>/g, "").replace(/\(?7\)?/, "")), names);
      assert.deepEqual(tabs.map(tab => tab.props["aria-pressed"]), [false, false, true, false, false]);
      assert.equal(renderToStaticMarkup(tabs[0]).includes("7"), true);
      assert.doesNotMatch(renderToStaticMarkup(draw("SourceTabs", { appliance, views: ["albums"], value: "albums", onChange() {} })), /tabular-nums/);
      tabs[3].props.onClick();
    }
    assert.deepEqual(chosen, ["genres", "genres"]);
  }
});

test("loading, empty, error, offline and setup share one block; failures are announced and offer the action", async () => {
  const { draw } = await browser();
  for (const [kind, role] of [["loading", "status"], ["empty", "status"], ["setup", "status"], ["error", "alert"], ["offline", "alert"]]) {
    let clicks = 0;
    const tree = draw("SourceState", { kind, message: "Texto", action: { label: "Agir", onClick: () => clicks++ } });
    assert.equal(tree.props.role, role); assert.equal(tree.props["aria-busy"], kind === "loading");
    nodes(tree, node => node.type === "button")[0].props.onClick(); assert.equal(clicks, 1);
    assert.match(renderToStaticMarkup(tree), /Texto/);
  }
});

test("search sends what is typed, clears with one button and only a server source needs Enter", async () => {
  const { draw, t } = await browser(), typed = [];
  let submitted = 0;
  const tree = draw("SourceSearch", { value: "abc", onChange: value => typed.push(value), placeholder: "Buscar", onSubmit: () => submitted++ });
  nodes(tree, node => node.type === "input")[0].props.onChange({ target: { value: "abcd" } });
  nodes(tree, node => node.props?.["aria-label"] === t("sourceBrowser.clearSearch"))[0].props.onClick();
  let prevented = false; tree.props.onSubmit({ preventDefault: () => { prevented = true; } });
  assert.deepEqual(typed, ["abcd", ""]); assert.equal(submitted, 1); assert.equal(prevented, true);
  assert.doesNotThrow(() => draw("SourceSearch", { value: "", onChange() {}, placeholder: "Buscar" }).props.onSubmit({ preventDefault() {} }));
});

test("the letter index jumps only to letters that exist", async () => {
  const { draw } = await browser(), jumps = [];
  const letters = nodes(draw("SourceLetterIndex", { label: "Índice", indices: new Map([["B", 4]]), onJump: index => jumps.push(index) }), node => node.type === "button");
  assert.equal(letters.length, 27); assert.equal(letters.filter(letter => !letter.props.disabled).length, 1);
  letters.forEach(letter => letter.props.onClick()); assert.deepEqual(jumps, [4]);
});

test("the album card draws only what the source can do, and no action opens the album by accident", async () => {
  const { draw } = await browser(), calls = [];
  const event = () => ({ stopPropagation() { calls.push("stop"); } });
  const base = { title: "Álbum", artist: "Artista", artwork: null, favorite: false, playable: true, onOpen: () => calls.push("open"), onPlay: () => calls.push("play"), onFavorite: () => calls.push("favorite") };
  const plain = draw("SourceAlbumCard", base);
  assert.doesNotMatch(renderToStaticMarkup(plain), /album-queue-trigger|album-card-detail/);
  assert.equal(nodes(plain, node => node.type === "button").length, 3, "favorite, play and the title");
  const full = draw("SourceAlbumCard", { ...base, detail: "2020", queueAction: React.createElement("i"), collection: { selected: false, toggle: () => calls.push("collect") } });
  assert.match(renderToStaticMarkup(full), /album-queue-trigger[\s\S]*album-card-detail/);
  nodes(full, node => node.type === "button").forEach(button => button.props.onClick(event()));
  assert.deepEqual(calls, ["stop", "collect", "stop", "favorite", "stop", "play", "stop", "open"]);
  const preview = draw("SourceAlbumCard", { ...base, readable: false });
  assert.equal(preview.props.onClick, undefined);
  assert.ok(nodes(preview, node => node.type === "button").every(button => button.props.disabled));
});

test("Local, Plex and Subsonic draw the same shared pieces", () => {
  const screens = { local: read("src/components/LocalBrowserView.tsx"), plex: read("src/App.tsx"), navidrome: read("src/components/NavidromeView.tsx") };
  for (const [source, code] of Object.entries(screens)) {
    for (const piece of ["SourceTabs", "SourceToolbar", "SourceSearch", "SourceSort", "SourceRefresh", "SourceState", "SourceAlbumCard"]) {
      assert.match(code, new RegExp(`<${piece}\\b`), `${source}: ${piece}`);
    }
    assert.match(code, source === "navidrome" ? /sourceViews\(kind,/ : new RegExp(`sourceViews\\(["']${source}["']`));
    assert.doesNotMatch(code, /<select\b/, `${source} has no native select`);
  }
  assert.match(read("src/components/AlbumViewControls.tsx"), /<ToolbarSelect value=\{value\.coverSize\}/);
});
