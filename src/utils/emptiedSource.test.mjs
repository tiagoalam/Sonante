import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { askingIfEmptied } from "./emptiedSource.ts";
import { catalogErrorText } from "./catalogErrorText.ts";

test("an emptied source is read again only when the person confirms", async () => {
  const calls = [];
  const run = async confirmed => { calls.push(confirmed); if (!confirmed) throw "SQLITE_SOURCE_NOW_EMPTY: 7"; return "done"; };
  assert.equal(await askingIfEmptied(run, count => count === 7), "done");
  assert.deepEqual(calls.splice(0), [undefined, true]);
  await assert.rejects(askingIfEmptied(run, () => false), /SQLITE_SOURCE_NOW_EMPTY_DECLINED/);
  assert.deepEqual(calls, [undefined]);
  await assert.rejects(askingIfEmptied(async () => { throw new Error("other"); }, () => assert.fail("not asked")), /other/);
  assert.deepEqual(catalogErrorText("SQLITE_SOURCE_NOW_EMPTY_DECLINED"), { key: "sqliteLibrary.errors.nowEmptyKept" });
});

test("both update and full reindex ask before marking an emptied source", () => {
  const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.equal(app.match(/askingIfEmptied\(/g)?.length, 2);
  assert.match(app, /sqliteLibrary\.verify\(Number\(match\[1\]\), operationId, confirmEmpty\)/);
  assert.match(app, /sqliteLibrary\.reindex\(sourceId, operationId, confirmEmpty\)/);
});
