import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import React from "react";
import * as jsxRuntime from "react/jsx-runtime";
import ts from "typescript";

const source = readFileSync(new URL("../components/VirtualAlbumGrid.tsx", import.meta.url), "utf8");
const diagnosticCalls = [];
const diagnostics = Object.fromEntries([
  "recordGridLayoutMeasurement", "recordGridRender", "recordGridResize", "recordGridScroll",
  "recordGridWindowStable", "recordGridWindowUpdate",
].map(name => [name, (...args) => diagnosticCalls.push([name, ...args])]));
const VirtuosoGridMock = () => React.createElement("div", { "data-virtuoso-grid": true });
const VirtuosoMock = () => React.createElement("div", { "data-virtuoso-list": true });
let hookSlots = [];
let hookCursor = 0;
const ReactHarness = {
  ...React,
  useCallback: fn => fn,
  useImperativeHandle(ref, create) { if (ref && typeof ref === "object") ref.current = create(); },
  useLayoutEffect() {},
  useRef(initialValue) { const index = hookCursor++; return hookSlots[index] ??= { current: initialValue }; },
  useState(initialValue) { const index = hookCursor++; return [hookSlots[index] ??= (typeof initialValue === "function" ? initialValue() : initialValue), () => {}]; },
};
ReactHarness.default = ReactHarness;
ReactHarness.__esModule = true;

const output = ts.transpileModule(source, {
  compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText;
const componentModule = { exports: {} };
new Function("exports", "require", "module", output)(componentModule.exports, name => {
  if (name === "react") return ReactHarness;
  if (name === "react/jsx-runtime") return jsxRuntime;
  if (name === "react-virtuoso") return { Virtuoso: VirtuosoMock, VirtuosoGrid: VirtuosoGridMock };
  if (name === "../utils/gridDiagnostics") return diagnostics;
  if (name === "./discotheque.css") return {};
  throw new Error(`Unexpected module: ${name}`);
}, componentModule);
const { VirtualAlbumGrid } = componentModule.exports;

function renderGrid(items, overrides = {}) {
  hookSlots = [];
  hookCursor = 0;
  const props = {
    items,
    getItemKey: item => item.id,
    renderItem: item => React.createElement("span", null, item.id),
    scrollContainer: {},
    diagnosticMode: "normal",
    ...overrides,
  };
  const parentRef = { current: null };
  const tree = VirtualAlbumGrid.render(props, parentRef);
  return { tree, props, parentRef, libraryProps: tree.props.children.props };
}

for (const count of [200, 1_000, 10_000, 50_000, 100_000]) {
  test(`${count.toLocaleString()} albums: the virtualizer receives the complete collection with stable album keys`, () => {
    const albums = Array.from({ length: count }, (_, index) => ({ id: `sqlite-album:${index}`, title: `Album ${index}` }));
    const result = renderGrid(albums);
    assert.equal(result.libraryProps.data, albums, "the adapter passes the catalog array without cloning or slicing");
    assert.equal(result.libraryProps.data.length, count, "continuous scrolling keeps every album reachable");
    assert.equal(result.libraryProps.computeItemKey(0, albums[0]), albums[0].id);
    assert.equal(result.libraryProps.computeItemKey(count - 1, albums[count - 1]), albums.at(-1).id);
    assert.deepEqual(result.libraryProps.increaseViewportBy, { top: 702, bottom: 702 });
    assert.equal(result.tree.props.children.type, VirtuosoGridMock);
  });
}

test("scrollToIndex delegates to React Virtuoso and diagnostic mode does not paginate the normal grid", () => {
  const albums = Array.from({ length: 100_000 }, (_, index) => ({ id: `album-${index}` }));
  const { tree, parentRef } = renderGrid(albums);
  const itemRequests = [];
  const virtualizerRef = tree.props.children.props.ref ?? tree.props.children.ref;
  virtualizerRef.current = { scrollToIndex: location => itemRequests.push(location) };
  parentRef.current.scrollToIndex(99_999);
  assert.deepEqual(itemRequests, [{ index: 99_999, align: "start" }]);
  assert.equal(tree.props.children.props.endReached, undefined);
  assert.doesNotMatch(source, /virtualized\??:/);
  assert.match(readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8"), /items=\{sortedAlbums\}/);
});

test("shelf presentation virtualizes rows and keeps all album keys inside the continuous row sequence", () => {
  const albums = Array.from({ length: 1_000 }, (_, index) => ({ id: `album-${index}` }));
  const result = renderGrid(albums, { shelf: true });
  assert.equal(result.tree.props.children.type, VirtuosoMock);
  assert.equal(result.libraryProps.totalCount, 1_000, "initial one-column layout keeps every row addressable");
  assert.equal(result.libraryProps.computeItemKey(999), "album-999");
  assert.equal(result.libraryProps.endReached, undefined);
});

test("responsive geometry changes only from width measurements and range callbacks do not update parent React state", () => {
  const albums = [{ id: "a" }, { id: "b" }];
  const { libraryProps } = renderGrid(albums);
  diagnosticCalls.length = 0;
  assert.equal(typeof libraryProps.rangeChanged, "function");
  assert.equal(typeof libraryProps.increaseViewportBy.bottom, "number");
  libraryProps.rangeChanged({ startIndex: 0, endIndex: 12 });
  libraryProps.rangeChanged({ startIndex: 0, endIndex: 12 });
  libraryProps.rangeChanged({ startIndex: 8, endIndex: 20 });
  assert.deepEqual(diagnosticCalls.map(([name]) => name), [
    "recordGridWindowUpdate", "recordGridWindowStable", "recordGridWindowUpdate",
  ]);
  assert.doesNotMatch(source, /addEventListener\("scroll"[^\n]*setState|setState\([^\n]*scroll/);
  assert.match(source, /new ResizeObserver/);
  assert.match(source, /previousWidth = root\.clientWidth/);
});
