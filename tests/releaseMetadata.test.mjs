import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const json = path => JSON.parse(read(path));
const productVersion = json("package.json").version;
const escapedVersion = String(productVersion).replaceAll(".", "\\.");

test(`active product manifests and package recipe agree on Sonante ${productVersion}`, () => {
  assert.match(productVersion, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
  const npmLock = json("package-lock.json");
  assert.equal(npmLock.version, productVersion);
  assert.equal(npmLock.packages[""].version, productVersion);

  assert.match(read("src-tauri/Cargo.toml"), new RegExp(`^version = "${escapedVersion}"$`, "m"));
  const cargoLockEntry = read("src-tauri/Cargo.lock")
    .split(/^\[\[package\]\]\s*$/m)
    .find(entry => /^name = "sonante"$/m.test(entry));
  assert.ok(cargoLockEntry, "Cargo.lock must contain the Sonante package entry");
  assert.match(cargoLockEntry, new RegExp(`^version = "${escapedVersion}"$`, "m"));
  assert.equal(json("src-tauri/tauri.conf.json").version, productVersion);

  const archRecipe = read("sonante-arch/PKGBUILD");
  assert.match(archRecipe, new RegExp(`^pkgver=${escapedVersion}$`, "m"));
  const revision = /^pkgrel=([1-9]\d*)$/m.exec(archRecipe)?.[1];
  assert.ok(revision, "PKGBUILD must declare a positive package revision");
  assert.match(read("sonante-arch/PKGBUILD"), /_source_tag="v\$\{pkgver\}"/);
  for (const filename of [
    `sonante_${productVersion}-${revision}_amd64.deb`,
    `sonante-${productVersion}-${revision}.x86_64.rpm`,
    `sonante-${productVersion}-${revision}-x86_64.pkg.tar.zst`,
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

test("current internal candidate and latest public release are distinct from retained historical notes", () => {
  const readme = read("README.md");
  const changelog = read("CHANGELOG.md");
  const releaseNotes = read("RELEASE-NOTES.md");
  const publicVersion = "0.7.4";
  const publicReleaseLink = `https://github.com/tiagoalam/Sonante/releases/tag/v${publicVersion}`;
  assert.match(readme, new RegExp(`${escapedVersion} internal validation candidate — not published`, "i"));
  assert.ok(readme.includes(`latest public release remains [v${publicVersion}](${publicReleaseLink})`));
  assert.ok(readme.includes(`latest Linux release is v${publicVersion}`));
  assert.match(changelog, new RegExp(`^## ${escapedVersion} — internal validation candidate \\(not published\\)$`, "m"));
  assert.match(changelog, /^## 0\.7\.4$/m);
  assert.match(changelog, /## 0\.7\.2 — validation candidate \(not published\)/);
  assert.match(changelog, /## 0\.7\.0 — homologation candidate \(not published\)/);
  assert.match(changelog, /subsequently published as v0\.7\.4/i);
  assert.match(releaseNotes, new RegExp(`^# Sonante ${escapedVersion} — internal validation candidate$`, "m"));
  assert.ok(releaseNotes.includes(`latest published release remains [v${publicVersion}](${publicReleaseLink})`));
  assert.match(releaseNotes, /## Archived notes — 0\.7\.0 homologation candidate/);
  for (const document of [readme, releaseNotes]) {
    assert.match(document, /manual(?:ly)? import/i);
    assert.match(document, /queue is not automatically|old queue is not automatically/i);
    assert.match(document, /favorites?.{0,100}(exact|safe)|exact safe match/i);
  }
  assert.match(releaseNotes, /DSD64 mono\/stereo/i);
  assert.match(releaseNotes, /(?:converted to PCM|conversion to PCM)/i);
  assert.match(releaseNotes, /bit-perfect/i);
});
