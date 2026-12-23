// Loads the real shared source components (src/components/source) in the test
// harnesses that compile screens by hand, and opens them inside a rendered tree
// so that assertions keep reaching the actual buttons, fields and texts.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import ts from "typescript";
import * as search from "../../src/utils/sourceSearchFocus.ts";
import * as navigation from "../../src/utils/localAlbumNavigation.ts";

const read = path => readFileSync(new URL(`../../src/components/source/${path}`, import.meta.url), "utf8");

export function loadSourceBrowser({ t, ToolbarSelect = () => null }) {
  const deps = { "react/jsx-runtime": jsx, "lucide-react": icons, "react-i18next": { useTranslation: () => ({ t }) },
    "../../utils/sourceSearchFocus": search, "../../utils/localAlbumNavigation": navigation, "../ToolbarSelect": { ToolbarSelect } };
  const exports = {};
  new Function("require", "exports", ts.transpileModule(read("SourceBrowser.tsx"), { fileName: "SourceBrowser.tsx",
    compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022 } }).outputText)(name => {
    assert.ok(name in deps, name); return deps[name];
  }, exports);
  return exports;
}

/** Replaces every shared component in the tree by what it draws. */
export function expandSource(node, module, extra = []) {
  const known = new Set([...Object.values(module), ...extra]);
  const visit = value => {
    if (Array.isArray(value)) return value.map(visit);
    if (!value || typeof value !== "object" || !("props" in value)) return value;
    if (known.has(value.type)) return visit(value.type(value.props));
    const { children } = value.props;
    return children === undefined ? value : { ...value, props: { ...value.props, children: visit(children) } };
  };
  return visit(node);
}
