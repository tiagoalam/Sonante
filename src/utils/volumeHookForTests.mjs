// The harnesses compile a player against stand-ins; the volume hook it uses gets the same ones.
import { readFileSync } from "node:fs";
import ts from "typescript";
import * as signalPath from "./signalPath.ts";

const code = ts.transpileModule(readFileSync(new URL("./useVolumeControl.ts", import.meta.url), "utf8"),
  { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;

export function volumeHook({ react, i18n, audioService, diagnostics, helpers = signalPath }) {
  const dependencies = { react, "react-i18next": i18n, "../services/audio": { audioService }, "./frontendDiagnostics": diagnostics, "./signalPath": helpers };
  const exports = {};
  new Function("require", "exports", code)(id => {
    if (!(id in dependencies)) throw new Error(`useVolumeControl: ${id}`);
    return dependencies[id];
  }, exports);
  return exports;
}

/** For a harness with one table of stand-ins: the hook takes its own from that table. */
export function volumeHookFrom(deps) {
  return volumeHook({ react: deps.react, i18n: deps["react-i18next"], audioService: deps["../services/audio"]?.audioService,
    diagnostics: deps["../utils/frontendDiagnostics"], helpers: { ...signalPath, ...deps["../utils/signalPath"] } });
}
