import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("the computer sends the phone its own decision and nothing else", () => {
  const badge = readFileSync(new URL("./phoneBadge.ts", import.meta.url), "utf8");
  assert.match(badge, /const evidence = bitPerfectEvidence\(route, status, health\);\n  return evidence && \{/);
  const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.ok(app.includes("phoneBadge(configuredSignalRoute(config), presentationPlayback, mpdHealth)"));
  assert.ok(app.includes('invoke("publish_remote_badge", { badge })'));
});
