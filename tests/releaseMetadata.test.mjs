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

test("development CI validates canonical package metadata without producing installers", () => {
  const ci = read(".github/workflows/ci.yml");
  assert.ok(ci.includes("node scripts/verify-packaging.mjs"));
  assert.ok(ci.includes("require('./package.json').version"));
  assert.ok(ci.includes("sonante-arch/PKGBUILD"));
  assert.doesNotMatch(ci, /actions\/upload-artifact|workflow_call:/);
});

test("private package candidates retain version-scoped historical and 0.8.1 contracts", () => {
  const helper = read("scripts/ci-private-release.py");
  const privateWorkflow = read(".github/workflows/private-test-packages.yml");
  const rpmAssembler = read("scripts/complete-packages.py");
  assert.ok(helper.includes("VERSION = '0.7.2'"));
  assert.match(helper, /'0\.7\.2': 'test\/linux-0\.7\.2-packages'/);
  assert.match(helper, /'0\.8\.1': 'test\/linux-0\.8\.1-packages'/);
  assert.ok(privateWorkflow.includes("test/linux-0.7.2-packages"), "historical package branch remains supported");
  assert.ok(privateWorkflow.includes("test/linux-0.7.2-arch-only"), "historical Arch-only branch remains supported");
  assert.ok(privateWorkflow.includes("test/linux-0.8.1-packages"), "current package branch is supported");
  assert.ok(privateWorkflow.includes('sonante_${version}-${revision}_amd64.deb'));
  assert.ok(privateWorkflow.includes('sonante-${version}-${revision}.x86_64.rpm'));
  assert.ok(privateWorkflow.includes('sonante-${version}-${revision}-x86_64.pkg.tar.zst'));
  assert.match(privateWorkflow, /dpkg-deb -f "\$deb" Version\)" = "\$version-\$revision"/);
  assert.match(privateWorkflow, /rpm -q --qf '[^']*' sonante\)" = "\$\{version\}-\$\{revision\}\.x86_64"/);
  assert.match(privateWorkflow, /pacman -Q sonante\)" = "sonante \$\{version\}-\$\{revision\}"/);
  assert.match(read("src-tauri/tauri.conf.json"), /Local, Plex and Subsonic\/OpenSubsonic libraries/);
  assert.match(read("sonante-arch/PKGBUILD"), /Local, Plex, and Subsonic libraries/);
  assert.match(rpmAssembler, /Summary: Sonante music player for Local, Plex and Subsonic libraries/);
  assert.match(rpmAssembler, /compatible Subsonic\/OpenSubsonic servers/);
  assert.ok(read("packaging/COMPLETE_PACKAGES.md").includes("test/linux-0.7.2-packages"));
});

test("distribution preparation stays distinct from published installers and historical notes", () => {
  const readme = read("README.md");
  const changelog = read("CHANGELOG.md");
  const releaseNotes = read("release-preparation/RELEASE-NOTES-0.8.2.md");
  const archivedNotes = read("RELEASE-NOTES.md");
  assert.ok(readme.includes(`Sonante ${productVersion} is being prepared for distribution`));
  assert.ok(readme.includes("https://github.com/tiagoalam/Sonante/releases/latest"));
  assert.match(changelog, new RegExp(`^## ${escapedVersion} — distribution preparation$`, "m"));
  assert.match(changelog, /^## 0\.8\.2$/m);
  assert.match(changelog, /^## 0\.7\.4$/m);
  assert.match(changelog, /## 0\.7\.2 — validation candidate \(not published\)/);
  assert.match(changelog, /## 0\.7\.0 — homologation candidate \(not published\)/);
  assert.match(changelog, /subsequently published as v0\.7\.4/i);
  assert.match(releaseNotes, /^# Sonante 0\.8\.2 — release notes$/m);
  assert.match(releaseNotes, /brings the Desktop player and its Appliance interface forward/);
  assert.doesNotMatch(releaseNotes, /Archived notes/);
  assert.match(archivedNotes, /## Archived notes — 0\.7\.0 homologation candidate/);
  for (const document of [readme, releaseNotes]) {
    assert.match(document, /manual(?:ly)? import/i);
    assert.match(document, /queue is not automatically|old queue is not automatically/i);
    assert.match(document, /favorites?.{0,100}(exact|safe)|exact safe match/i);
  }
  assert.match(archivedNotes, /DSD64 mono\/stereo/i);
  assert.match(archivedNotes, /(?:converted to PCM|conversion to PCM)/i);
  assert.match(releaseNotes, /bit-perfect/i);
});
