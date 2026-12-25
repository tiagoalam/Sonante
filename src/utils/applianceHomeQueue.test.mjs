import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import ts from "typescript";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import * as notices from "./queueNotice.ts";

const source = readFileSync(new URL("../components/QueueInsertionMenu.tsx", import.meta.url), "utf8");
const compiled = ts.transpileModule(source, { fileName: "QueueInsertionMenu.tsx", compilerOptions: {
  jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020,
} }).outputText;
const realRequire = createRequire(import.meta.url);
const settle = () => new Promise(resolve => setTimeout(resolve, 0));

function fixture() {
  const cells = [], refs = [], memos = [], calls = [];
  let cursor = 0;
  let errors = [];
  const hooks = {
    useMemo(create) { const index = cursor++; if (!(index in memos)) memos[index] = create(); return memos[index]; },
    useRef(initial) { const index = cursor++; if (!(index in refs)) refs[index] = { current: initial }; return refs[index]; },
    useState(initial) { const index = cursor++; if (!(index in cells)) cells[index] = typeof initial === "function" ? initial() : initial;
      return [cells[index], value => { cells[index] = typeof value === "function" ? value(cells[index]) : value; }]; },
    useEffect() {},
  };
  const dependencies = {
    react: { ...hooks, __esModule: true, default: hooks },
    "react/jsx-runtime": jsx,
    "react-dom": { createPortal: element => element },
    "lucide-react": icons,
    "react-i18next": { useTranslation: () => ({ t: key => key }) },
    "../services/audio": { audioService: { enqueueTracks: async (...args) => { calls.push(args); return args[0].length; } } },
    "../utils/playbackIntent": {
      beginPlaybackIntent: () => ({ current: () => true, cancel() {}, confirmCurrent: async () => true }),
      isPlaybackSuperseded: () => false,
      playbackIntentToken: async () => "playback-token",
    },
    "../utils/frontendDiagnostics": { logError: (_where, error) => errors.push(error) },
    "../utils/queueNotice": notices,
  };
  const exports = {};
  new Function("require", "exports", compiled)(id => {
    if (id === "react") return dependencies.react;
    if (id === "react/jsx-runtime") return dependencies["react/jsx-runtime"];
    if (id === "react-dom") return dependencies["react-dom"];
    if (id in dependencies) return dependencies[id];
    return realRequire(id);
  }, exports);
  const useQueueInsertion = (...args) => { cursor = 0; return exports.useQueueInsertion(...args); };
  return { useQueueInsertion, calls, errors };
}

test("album card Next and End forward loaded Local, Plex and Navidrome locators to enqueueTracks", async () => {
  const cases = [
    { kind: "local", locator: { kind: "local", uri: "sqlite-track://4/abc" } },
    { kind: "plex", locator: { kind: "plex", server_id: "server-1", part_key: "/part/9", rating_key: "track-9" } },
    { kind: "navidrome", locator: { kind: "navidrome", connection_id: "connection-2", account_id: "account-2", song_id: "song-9" } },
  ];
  for (const sourceCase of cases) for (const placement of ["next", "end"]) {
    const f = fixture();
    const track = { title: `${sourceCase.kind} track`, media_locator: sourceCase.locator };
    const request = { track: { title: "Album", artist: "Artist", album: "Album" }, scope: "album",
      current: () => true, load: async () => [track] };
    let view = f.useQueueInsertion({}, true);
    view.open({ preventDefault() {}, stopPropagation() {}, currentTarget: { querySelector: () => null,
      getBoundingClientRect: () => ({ left: 10, bottom: 20 }) }, clientX: 10, clientY: 20 }, request);
    view = f.useQueueInsertion({}, true);
    assert.ok(view.menu, `${sourceCase.kind}: menu opened`);
    view.menu.props.choose(placement);
    await settle();
    assert.equal(f.calls.length, 1, `${sourceCase.kind}/${placement}: exactly one enqueueTracks call`);
    assert.deepEqual(f.calls[0][0], [track], `${sourceCase.kind}/${placement}: full album tracks are forwarded`);
    assert.equal(f.calls[0][1], placement);
    assert.equal(f.errors.length, 0);
  }
});

test("album card loader failures preserve the original error for diagnostics and do not call enqueueTracks", async () => {
  const f = fixture();
  const failure = "QUEUE_INSERT_INVALID";
  const request = { track: { title: "Album", artist: "Artist", album: "Album" }, scope: "album",
    current: () => true, load: async () => { throw failure; } };
  let view = f.useQueueInsertion({}, true);
  view.open({ preventDefault() {}, stopPropagation() {}, currentTarget: { querySelector: () => null,
    getBoundingClientRect: () => ({ left: 1, bottom: 1 }) }, clientX: 1, clientY: 1 }, request);
  view = f.useQueueInsertion({}, true);
  view.menu.props.choose("end");
  await settle();
  assert.deepEqual(f.calls, []);
  assert.deepEqual(f.errors, [failure]);
});
