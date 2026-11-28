import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import ts from "typescript";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const source = await readFile(resolve(root, "src/utils/sacdPreparationPresentation.ts"), "utf8");
const js = ts.transpile(source, { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 });
const { SACD_PREPARATION_INDICATOR_DELAY_MS, scheduleSacdProgressReveal } = await import(`data:text/javascript;base64,${Buffer.from(js).toString("base64")}`);

test("SACD preparation indicator stays hidden briefly and can be cancelled", () => {
  let callback;
  let cancelled;
  let shown = false;
  const cancel = scheduleSacdProgressReveal(() => { shown = true; }, (next, delay) => {
    assert.equal(delay, SACD_PREPARATION_INDICATOR_DELAY_MS);
    callback = next;
    return 17;
  }, id => { cancelled = id; });

  assert.equal(shown, false);
  assert.equal(typeof callback, "function");
  callback();
  assert.equal(shown, true);
  cancel();
  assert.equal(cancelled, 17);
});

test("SACD progress UI uses only the generic preparation message", async () => {
  const view = await readFile(resolve(root, "src/components/LocalBrowserView.tsx"), "utf8");
  assert.match(view, /sacdProgressVisible/);
  assert.match(view, /sacdPreparingAudio/);
  assert.doesNotMatch(view, /sacdPreparingIndex|sacdOpeningReader|sacdIndexProgress|sacdIndexBytes|sacdIndexRestored/);
});
