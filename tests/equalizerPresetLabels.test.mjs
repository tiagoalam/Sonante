import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const visibleIds = [
  "flat", "style_rock_v2", "style_metal_v1", "style_jazz_v2", "style_acoustic_v2",
  "style_pop_v2", "tone_classic_v3", "style_electronic_v2", "tone_hip_hop_v3",
  "style_bass_v1", "style_deep_bass_v1", "voices_v2", "style_clear_v1", "smooth_v2", "style_movie_v1",
  "mood_balanced_v2", "mood_relaxing_v2", "mood_energetic_v2", "mood_cozy_v2",
];
const locales = Object.fromEntries(["en", "pt-BR"].map(locale => [
  locale,
  JSON.parse(readFileSync(new URL(`../src/locales/${locale}.json`, import.meta.url), "utf8")).equalizer,
]));

test("the visible EQ catalog has 19 unique translated identities", () => {
  for (const [locale, equalizer] of Object.entries(locales)) {
    const labels = visibleIds.map(id => {
      assert.equal(typeof equalizer.builtin[id], "string", `${locale} label for ${id}`);
      assert.equal(typeof equalizer.descriptions[id], "string", `${locale} description for ${id}`);
      return equalizer.builtin[id].toLocaleLowerCase(locale);
    });
    assert.equal(labels.length, 19);
    assert.equal(new Set(labels).size, 19, `${locale} has no duplicate visible preset name`);
    assert.ok(equalizer.groups.reference && equalizer.groups.styles && equalizer.groups.moods && equalizer.groups.tonal);
    assert.equal(equalizer.groups.legacy, undefined);
    assert.equal(equalizer.groups.tones, undefined);
  }
});

test("retired persisted IDs map to a visible canonical preset without a legacy card", () => {
  const rust = readFileSync(new URL("../src-tauri/src/equalizer.rs", import.meta.url), "utf8");
  const start = rust.indexOf("const BUILTIN_ALIAS_PAIRS");
  const end = rust.indexOf("];", start);
  assert.ok(start >= 0 && end > start);
  const pairs = [...rust.slice(start, end).matchAll(/\("([^\"]+)",\s*"([^\"]+)"\)/g)].map(match => [match[1], match[2]]);
  const aliases = new Map(pairs);
  assert.equal(aliases.size, pairs.length, "alias keys are unique");
  for (const [oldId, targetId] of pairs) {
    assert.ok(!visibleIds.includes(oldId), `${oldId} is not a second visible option`);
    assert.ok(visibleIds.includes(targetId), `${oldId} resolves to a visible canonical preset`);
  }
  for (const retired of [
    "gentle_bass_v2", "style_reggae_v2", "light_loudness_v2", "style_dubstep_v1",
    "style_hardstyle_v1", "style_beats_v1", "mood_balanced", "mood_relaxing",
    "mood_energetic", "mood_cozy", "tone_dance_v3", "tone_rnb_v3",
    "tone_pop_v3", "tone_rock_v3", "tone_jazz_v3", "k17_dance_ref_v1",
  ]) assert.ok(aliases.has(retired), `${retired} keeps a canonical destination`);
  for (const mood of visibleIds.filter(id => id.startsWith("mood_") && id.endsWith("_v2"))) {
    assert.ok(!aliases.has(mood), `${mood} is resolved directly as a canonical built-in`);
  }

  for (const source of [
    readFileSync(new URL("../src/components/EqualizerView.tsx", import.meta.url), "utf8"),
    readFileSync(new URL("../src/components/AutoEqView.tsx", import.meta.url), "utf8"),
    readFileSync(new URL("../src/components/EqLibrary.tsx", import.meta.url), "utf8"),
  ]) assert.match(source, /canonicalBuiltinId|canonicalPresetRef/);
});
