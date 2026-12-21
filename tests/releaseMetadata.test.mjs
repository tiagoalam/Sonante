import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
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

  assert.match(read("src/components/AboutModal.tsx"), /updateCheckerService\.getAppVersion\(\)/);
  assert.doesNotMatch(read("src/components/AboutModal.tsx"), /version: "0\.7\.2"/);
});

test("published 0.8.3 provenance identifies all official packages and canonical runtime manifests", () => {
  const provenance = json("docs/releases/0.8.3/BUILD-PROVENANCE.json");
  const publicDocument = read("docs/releases/0.8.3/BUILD-PROVENANCE.md");
  const profiles = {
    "deb-amd64": { manifest: "x86_64.runtime.json", filename: "sonante_0.8.3-1_amd64.deb" },
    "deb-arm64": { manifest: "aarch64.runtime.json", filename: "sonante_0.8.3-1_arm64.deb" },
    "arch-x86_64": { manifest: "x86_64-arch.runtime.json", filename: "sonante-0.8.3-1-x86_64.pkg.tar.zst" },
    "rpm-x86_64": { manifest: "x86_64-fedora.runtime.json", filename: "sonante-0.8.3-1.x86_64.rpm" },
  };
  assert.equal(provenance.release, "0.8.3");
  assert.deepEqual(Object.keys(provenance.targets).sort(), Object.keys(profiles).sort());
  for (const [target, profile] of Object.entries(profiles)) {
    const record = provenance.targets[target];
    const manifestPath = `packaging/distribution-0.8.3/${profile.manifest}`;
    const manifestBytes = Buffer.from(read(manifestPath));
    assert.equal(record.package.filename, profile.filename, `${target} package filename`);
    assert.match(record.package.sha256, /^[a-f0-9]{64}$/, `${target} package digest`);
    assert.match(record.receipt_sha256, /^[a-f0-9]{64}$/, `${target} receipt digest`);
    assert.equal(createHash("sha256").update(manifestBytes).digest("hex"), record.manifest_sha256,
      `${target} canonical runtime manifest digest`);
    assert.ok(publicDocument.includes(profile.filename), `${target} is listed in public provenance`);
  }
});

test("public CI retains canonical packaging and distribution-manifest checks", () => {
  const ci = read(".github/workflows/ci.yml");
  assert.ok(ci.includes("node scripts/verify-packaging.mjs"));
  assert.ok(ci.includes("require('./package.json').version"));
  assert.ok(ci.includes("sonante-arch/PKGBUILD"));
  assert.ok(ci.includes("-p distribution_packages_test.py -k manifest_contract"));
});

test("public release documentation describes published 0.8.7 without private preparation files", () => {
  const readme = read("README.md");
  const changelog = read("CHANGELOG.md");
  const releaseNotes = read("docs/releases/0.8.7/README.md");
  assert.match(readme, /Sonante 0\.8\.7 is available/);
  assert.ok(readme.includes("https://github.com/tiagoalam/Sonante/releases/latest"));
  assert.match(changelog, /^## 0\.8\.7\b/m);
  assert.match(releaseNotes, /^# Sonante 0\.8\.7$/m);
  assert.match(read("docs/releases/0.8.7/BUILD-PROVENANCE.md"), /^# Sonante 0\.8\.7 build and package provenance$/m);
  assert.doesNotMatch(readme + changelog + releaseNotes, /release-preparation\/|private-test-packages\.yml|ci-private-release\.py/);
  assert.match(changelog, /^## 0\.8\.2$/m);
  assert.match(changelog, /^## 0\.7\.4$/m);
  assert.match(changelog, /## 0\.7\.2 — validation candidate \(not published\)/);
  assert.match(changelog, /## 0\.7\.0 — homologation candidate \(not published\)/);
  assert.match(changelog, /subsequently published as v0\.7\.4/i);
  assert.doesNotMatch(releaseNotes, /Archived notes/);
});
