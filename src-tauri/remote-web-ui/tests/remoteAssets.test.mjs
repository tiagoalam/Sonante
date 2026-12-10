import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, statSync } from "node:fs";

const webRoot = new URL("../../remote-web/", import.meta.url);
const rustSource = readFileSync(new URL("../../src/remote_http.rs", import.meta.url), "utf8");
const html = readFileSync(new URL("../../remote-web/index.html", import.meta.url), "utf8");

test("remote build output matches the Desktop embedded asset routes", () => {
  assert.match(rustSource, /include_str!\("\.\.\/remote-web\/index\.html"\)/u);
  assert.match(rustSource, /include_str!\("\.\.\/remote-web\/app\.js"\)/u);
  assert.match(rustSource, /include_str!\("\.\.\/remote-web\/style\.css"\)/u);
  assert.match(rustSource, /"\/app\.js"/u);
  assert.match(rustSource, /"\/style\.css"/u);
  assert.match(html, /src="\/app\.js"/u);
  assert.match(html, /href="\/style\.css"/u);

  for (const asset of ["index.html", "app.js", "style.css"]) {
    assert.ok(statSync(new URL(asset, webRoot)).size > 0, `${asset} should be generated`);
  }
});
