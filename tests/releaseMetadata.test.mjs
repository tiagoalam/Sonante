import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const json = path => JSON.parse(read(path));

test("active product manifests and package recipe agree on Sonante 0.7.4", () => {
  assert.equal(json("package.json").version, "0.7.4");
  const npmLock = json("package-lock.json");
  assert.equal(npmLock.version, "0.7.4");
  assert.equal(npmLock.packages[""].version, "0.7.4");

  assert.match(read("src-tauri/Cargo.toml"), /^version = "0\.7\.4"$/m);
  assert.match(read("src-tauri/Cargo.lock"), /\[\[package\]\]\nname = "sonante"\nversion = "0\.7\.4"/);
  assert.equal(json("src-tauri/tauri.conf.json").version, "0.7.4");
  assert.match(read("sonante-arch/PKGBUILD"), /^pkgver=0\.7\.4$/m);
  assert.match(read("sonante-arch/PKGBUILD"), /^pkgrel=1$/m);
  assert.match(read("sonante-arch/PKGBUILD"), /_source_tag="v\$\{pkgver\}"/);
  for (const filename of [
    "sonante_0.7.4-1_amd64.deb",
    "sonante-0.7.4-1.x86_64.rpm",
    "sonante-0.7.4-1-x86_64.pkg.tar.zst",
  ]) assert.ok(read("packaging/COMPLETE_PACKAGES.md").includes(filename));
  assert.match(read("src/components/AboutModal.tsx"), /updateCheckerService\.getAppVersion\(\)/);
  assert.doesNotMatch(read("src/components/AboutModal.tsx"), /version: "0\.7\.2"/);
});

test("public candidate artifact names derive from the canonical package version", () => {
  const sourceGate = read("scripts/verify-candidate-source.py");
  const ci = read(".github/workflows/ci.yml");
  assert.ok(sourceGate.includes('re.fullmatch(r"\\d+\\.\\d+\\.\\d+", version)'));
  assert.doesNotMatch(sourceGate, /0\.7\.2/);
  assert.ok(ci.includes("version: ${{ steps.product.outputs.version }}"));
  assert.ok(ci.includes("sonante-${{ needs.linux.outputs.version }}-candidate-${{ inputs.candidate_sha || github.sha }}"));
  assert.ok(ci.includes("sonante-${{ needs.complete.outputs.version }}-candidate-${{ inputs.candidate_sha || github.sha }}"));
  assert.ok(ci.includes('sonante_${SONANTE_VERSION}-${SONANTE_REVISION}_amd64.deb'));
  assert.ok(ci.includes('sonante-${SONANTE_VERSION}-${SONANTE_REVISION}.x86_64.rpm'));
  assert.ok(ci.includes('sonante-${SONANTE_VERSION}-${SONANTE_REVISION}-x86_64.pkg.tar.zst'));
  assert.ok(ci.includes('"${SONANTE_VERSION}-${SONANTE_REVISION}"'));
});

test("public package metadata retains supported source compatibility", () => {
  const rpmAssembler = read("scripts/complete-packages.py");
  assert.match(read("src-tauri/tauri.conf.json"), /Local, Plex and Subsonic\/OpenSubsonic libraries/);
  assert.match(read("sonante-arch/PKGBUILD"), /Local, Plex, and Subsonic libraries/);
  assert.match(rpmAssembler, /Summary: Sonante music player for Local, Plex and Subsonic libraries/);
  assert.match(rpmAssembler, /compatible Subsonic\/OpenSubsonic servers/);
});

test("current 0.7.4 candidate is distinct from retained historical notes", () => {
  const readme = read("README.md");
  const changelog = read("CHANGELOG.md");
  const releaseNotes = read("RELEASE-NOTES.md");
  assert.match(readme, /0\.7\.4 validation candidate — not published/i);
  assert.match(readme, /latest public release remains \[v0\.7\.1\]\(https:\/\/github\.com\/tiagoalam\/Sonante\/releases\/tag\/v0\.7\.1\)/i);
  assert.match(changelog, /## 0\.7\.4 — validation candidate \(not published\)/);
  assert.match(changelog, /## 0\.7\.2 — validation candidate \(not published\)/);
  assert.match(changelog, /## 0\.7\.0 — homologation candidate \(not published\)/);
  assert.match(releaseNotes, /## Archived notes — 0\.7\.0 homologation candidate/);
  for (const document of [readme, changelog, releaseNotes]) {
    assert.match(document, /not published|not a public release|not yet published/i);
  }
  for (const document of [readme, releaseNotes]) {
    assert.match(document, /manual(?:ly)? import/i);
    assert.match(document, /queue is not automatically|old queue is not automatically/i);
    assert.match(document, /favorites?.{0,100}(exact|safe)|exact safe match/i);
  }
  assert.match(releaseNotes, /DSD64 mono\/stereo/i);
  assert.match(releaseNotes, /(?:converted to PCM|conversion to PCM)/i);
  assert.match(releaseNotes, /bit-perfect/i);
});
