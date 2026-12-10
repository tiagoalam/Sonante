import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import React from "react";
import * as jsxRuntime from "react/jsx-runtime";
import { createExploreSession } from "./explore.ts";

const grid = () => null;
const hooks = Object.fromEntries(["useState", "useRef", "useLayoutEffect"].map(name => [name, (...args) => globalThis.__genreHost[name](...args)]));
const react = { __esModule: true, ...React, ...hooks, default: React };
const source = readFileSync(new URL("../components/ExploreGenreSlice.tsx", import.meta.url), "utf8");
const js = ts.transpileModule(source, { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
const module = { exports: {} };
new Function("exports", "require", "module", js)(module.exports, name => {
  if (name === "react") return react;
  if (name === "react/jsx-runtime") return jsxRuntime;
  if (name === "./VirtualAlbumGrid") return { VirtualAlbumGrid: grid };
  throw new Error(`Unexpected module: ${name}`);
}, module);
const { ExploreGenreSlice } = module.exports;

function host(Component, initial) {
  let cursor = 0, props = initial;
  const slots = [], effects = [];
  const h = {
    useState(value) {
      const index = cursor++;
      if (!(index in slots)) slots[index] = typeof value === "function" ? value() : value;
      return [slots[index], next => { slots[index] = typeof next === "function" ? next(slots[index]) : next; }];
    },
    useRef(value) { return slots[cursor++] ??= { current: value }; },
    useLayoutEffect(fn, deps) {
      const index = cursor++, old = slots[index];
      if (!old || deps.some((value, item) => value !== old.deps[item])) effects.push(() => {
        old?.cleanup?.(); slots[index] = { deps, cleanup: fn() };
      });
    },
    render(next = props) { props = next; cursor = 0; globalThis.__genreHost = h; return Component(props); },
    flushEffects() { effects.splice(0).forEach(fn => fn()); },
    close() { slots.forEach(slot => slot?.cleanup?.()); },
  };
  return h;
}

test("genre viewport preserves continuous collection data and scroll position through navigation and additions", () => {
  const oldObserver = globalThis.ResizeObserver;
  const observers = new Set();
  globalThis.ResizeObserver = class {
    constructor(callback) { this.callback = callback; observers.add(this); }
    observe() {}
    disconnect() { observers.delete(this); }
  };
  try {
    const albums = Array.from({ length: 5_000 }, (_, index) => ({
      id: `fixture-${index}`, title: `Album ${index}`, artist: "Fixture artist", genres: ["Reggae"],
      folder_path: "Synthetic", discs: [], track_count: 1,
    }));
    const last = { ...albums[0], id: "last", title: "Local last" };
    const session = createExploreSession(() => 0.4);
    session.syncContext({ local: { albums: [...albums, last], state: "ready" } }, true);
    session.openSlice(session.getSnapshot().genres[0], session.getSnapshot().revision);
    const entries = session.getSnapshot().slice.entries;
    const id = session.getSnapshot().slice.group.key;
    const positions = { [id]: 1_200 };
    const opened = [];
    let offset = 0, height = 100_000, clientHeight = 700;
    const listeners = new Set();
    const viewport = {
      get clientHeight() { return clientHeight; },
      get scrollTop() { return offset; },
      set scrollTop(value) { offset = Math.max(0, Math.min(value, Math.max(0, height - clientHeight))); },
      addEventListener(_name, listener) { listeners.add(listener); },
      removeEventListener(_name, listener) { listeners.delete(listener); },
    };
    const content = { get scrollHeight() { return height; } };
    const renderItem = entry => React.createElement("button", {
      onClick: () => { assert.equal(session.canUseSlice(entry, session.getSnapshot().revision), true); opened.push(entry); },
    }, entry.album.title);
    const props = { id, label: "Reggae", entries, active: true, positions, renderItem };
    const view = host(ExploreGenreSlice, props);
    const paint = next => {
      let root = view.render(next);
      root.props.ref(viewport);
      root.props.children.props.ref(content);
      root = view.render(next);
      root.props.ref(viewport);
      root.props.children.props.ref(content);
      view.flushEffects();
      return root.props.children.props.children;
    };

    let albumGrid = paint(props);
    assert.equal(offset, 1_200);
    assert.equal(albumGrid.props.items.length, 5_001, "the view passes all entries; no visible pages or load-more control");
    assert.equal(albumGrid.props.getItemKey(entries.at(-1)), entries.at(-1).key);
    assert.equal(albumGrid.props.scrollContainer, viewport);
    offset = 2_400; for (const listener of listeners) listener();
    assert.equal(positions[id], 2_400);

    const lastCard = albumGrid.props.renderItem(entries.at(-1));
    lastCard.props.onClick();
    assert.equal(opened[0], entries.at(-1));
    assert.equal(opened[0].source, "local");

    view.render({ ...props, active: false }); view.flushEffects();
    clientHeight = 0; offset = 0;
    albumGrid = paint({ ...props, active: false });
    clientHeight = 700;
    albumGrid = paint(props);
    assert.equal(offset, 2_400, "returning from detail restores the saved viewport position");

    const extra = Array.from({ length: 20 }, (_, index) => ({ ...albums[0], id: `more-${index}`, title: `More ${index}` }));
    session.syncContext({ local: { albums: [...albums, last, ...extra], state: "ready" } }, true);
    albumGrid = paint({ ...props, entries: session.getSnapshot().slice.entries });
    assert.equal(albumGrid.props.items.length, 5_021);
    assert.equal(offset, 2_400, "adding entries does not reset the current position");
    assert.equal(session.getSnapshot().slice.entries.at(-1).album.title, "More 19");

    const before = session.getSnapshot();
    session.setPage(1, before.revision);
    assert.equal(session.getSnapshot(), before, "genre navigation does not introduce visible pagination state");
    view.close();
  } finally {
    if (oldObserver === undefined) delete globalThis.ResizeObserver;
    else globalThis.ResizeObserver = oldObserver;
  }
});
