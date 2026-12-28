// The real play button over a cover, for the harnesses that compile screens by hand.
import { readFileSync } from "node:fs";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import ts from "typescript";

export const coverPlay = {};
new Function("require", "exports", ts.transpileModule(readFileSync(new URL("../../src/components/source/CoverPlay.tsx", import.meta.url), "utf8"),
  { fileName: "CoverPlay.tsx", compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022 } }).outputText)(
  name => ({ "react/jsx-runtime": jsx, "lucide-react": icons })[name], coverPlay);
