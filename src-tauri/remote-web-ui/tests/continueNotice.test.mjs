import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { createRequire } from "node:module";
import ts from "typescript";

const require = createRequire(import.meta.url);
const source = await readFile(new URL("../src/RemoteNotice.tsx", import.meta.url), "utf8");
const compiled = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX } }).outputText;
const module = { exports: {} };
new Function("require", "module", "exports", compiled)(require, module, module.exports);

test("the phone says which record continued the queue", () => {
  const notice = { id: 1, kind: "continued", album: "Da lata", artist: "Ana" };
  assert.deepEqual(module.exports.noticeLines(notice, "pt-BR"), ["Continuando com “Da lata”, de Ana."]);
  assert.deepEqual(module.exports.noticeLines(notice, "en"), ["Continuing with “Da lata”, by Ana."]);
});
