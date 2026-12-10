import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";

const source = readFileSync(new URL("./gridDiagnostics.ts", import.meta.url), "utf8");
const enabledSource = source.replaceAll("import.meta.env?.DEV", "true");
const enabledJs = ts.transpileModule(enabledSource, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 },
}).outputText;
const diagnostics = await import(`data:text/javascript;base64,${Buffer.from(enabledJs).toString("base64")}`);

test("grid diagnostic counters are aggregate, bounded in shape, and reset by test mode", () => {
  diagnostics.setGridDiagnosticMode("placeholders");
  diagnostics.recordGridRender();
  diagnostics.recordGridScroll();
  diagnostics.recordGridResize();
  diagnostics.recordGridMeasurementFrame();
  diagnostics.recordGridLayoutMeasurement();
  diagnostics.recordGridWindowUpdate();
  diagnostics.recordGridWindowStable();
  diagnostics.recordGridIntersection();
  diagnostics.recordArtworkIpcStart();
  diagnostics.recordArtworkIpcEnd(true);
  diagnostics.recordArtworkCancel();
  diagnostics.recordPosterRender();
  const poster = {};
  diagnostics.recordPosterMount(poster);
  diagnostics.recordPosterMount(poster);
  let snapshot = diagnostics.gridDiagnosticSnapshot();
  assert.equal(snapshot.mode, "placeholders");
  assert.equal(snapshot.gridRenderCalls, 1);
  assert.equal(snapshot.scrollEvents, 1);
  assert.equal(snapshot.resizeObserverCallbacks, 1);
  assert.equal(snapshot.measurementFrames, 1);
  assert.equal(snapshot.layoutMeasurements, 1);
  assert.equal(snapshot.gridWindowUpdates, 1);
  assert.equal(snapshot.gridWindowStableFrames, 1);
  assert.equal(snapshot.intersectionCallbacks, 1);
  assert.equal(snapshot.mountedPosters, 1);
  assert.equal(snapshot.posterMounts, 1);
  assert.equal(snapshot.artworkIpcStarted, 1);
  assert.equal(snapshot.artworkIpcCompleted, 1);
  assert.equal(snapshot.artworkIpcFailed, 1);
  assert.equal(snapshot.artworkIpcPending, 0);
  assert.equal(snapshot.artworkCancels, 1);
  assert.equal(snapshot.posterRenderCalls, 1);
  assert.equal(JSON.stringify(snapshot).match(/album|token|path|credential|secret/iu), null);

  diagnostics.recordPosterUnmount(poster);
  diagnostics.setGridDiagnosticMode("persisted");
  snapshot = diagnostics.gridDiagnosticSnapshot();
  assert.equal(snapshot.mode, "persisted");
  assert.equal(snapshot.mountedPosters, 0);
  assert.equal(snapshot.gridRenderCalls, 0);
});

test("grid diagnostics stay development-only and Local retains virtual and persistent artwork paths without controls", () => {
  const localView = readFileSync(new URL("../components/LocalBrowserView.tsx", import.meta.url), "utf8");
  const virtualGrid = readFileSync(new URL("../components/VirtualAlbumGrid.tsx", import.meta.url), "utf8");
  assert.match(localView, /import\.meta\.env\?\.DEV\s*&&\s*sqliteBacked/);
  assert.match(localView, /diagnosticMode !== "placeholders"/);
  assert.match(localView, /sqliteArtworkThumbnails\.peek\(album\.id\)/);
  assert.match(localView, /items=\{sortedAlbums\}/);
  assert.match(localView, /\? "normal" : undefined/);
  assert.doesNotMatch(localView, /GridDiagnosticPanel|setGridDiagnosticMode/);
  assert.match(virtualGrid, /VirtuosoGrid/);
  assert.match(virtualGrid, /data=\{items\}/);
  assert.match(virtualGrid, /customScrollParent=\{scrollContainer\}/);
  assert.doesNotMatch(virtualGrid, /virtualized\??:/);
  assert.doesNotMatch(virtualGrid, /items\.map\(/);
});

test("removed grid diagnostic controls have no leftover Local translations", () => {
  for (const language of ["en", "pt-BR"]) {
    const locale = JSON.parse(readFileSync(new URL(`../locales/${language}.json`, import.meta.url), "utf8"));
    assert.equal(locale.localBrowser.gridDiagnostics, undefined);
  }
});
