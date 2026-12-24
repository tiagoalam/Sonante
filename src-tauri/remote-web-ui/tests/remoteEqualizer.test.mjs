import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { flatPreset } from "../../../src/utils/equalizer.ts";
import {
  buildRemoteEqApplyDraftCommand,
  buildRemoteEqCompareCommand,
  buildRemoteEqEquipmentPresetCommand,
  buildRemoteEqSaveCommand,
  reconcileRemotePresetApply,
  remoteBuiltInPresetGroups,
  remoteEqApplyDraftConfirmed,
  remoteEqAppliedPreset,
  remoteEqAppliedPresetReference,
  remoteEqSaveConfirmed,
  remoteEqCompareConfirmed,
  remoteEqEquipmentPresetConfirmed,
  remoteEqSaveFailureDisposition,
  remoteEqBandPage,
} from "../src/remoteEqualizer.ts";

const revision = "a".repeat(64);
const changedRevision = "b".repeat(64);

function catalog(overrides = {}) {
  return {
    presetRevision: revision,
    selectedPreset: { kind: "built_in", id: "flat" },
    presets: [],
    builtIns: [flatPreset()],
    userPresets: [],
    equipmentProfiles: [],
    runtime: { applied: null, verified: false, inPath: false, protection: null },
    ...overrides,
  };
}

test("preset editor validates drafts and produces persistence-only save commands", () => {
  const draft = { ...flatPreset(), id: "new", name: "Room" };
  const create = buildRemoteEqSaveCommand(revision, { kind: "create", source: null }, " Room ", draft);
  assert.equal(create.action, "audio_preset_create");
  assert.equal(create.name, "Room");
  assert.equal(create.preset.name, "Room");
  assert.equal("apply" in create, false);

  const updateDraft = { ...draft, id: "room" };
  const update = buildRemoteEqSaveCommand(revision, { kind: "update", id: "room" }, "Room", updateDraft);
  assert.equal(update.action, "audio_preset_update");
  assert.equal("apply" in update, false);
  assert.equal(buildRemoteEqSaveCommand(revision, { kind: "create", source: null }, "  ", draft), null);
  assert.equal(buildRemoteEqSaveCommand("bad", { kind: "create", source: null }, "Room", draft), null);
  assert.equal(buildRemoteEqSaveCommand(revision, { kind: "update", id: "room" }, "Room", { ...updateDraft, bands: [] }), null);
});


test("save is confirmed only by a refreshed catalog matching persisted settings", () => {
  const draft = { ...flatPreset(), id: "room", name: "Room" };
  const command = buildRemoteEqSaveCommand(revision, { kind: "create", source: null }, "Room", draft);
  assert.equal(remoteEqSaveConfirmed(command, catalog({ presetRevision: revision })), false);
  assert.equal(remoteEqSaveConfirmed(command, catalog({
    presetRevision: changedRevision,
    userPresets: [{ ...draft }],
  }), ["room"]), false);
  assert.equal(remoteEqSaveConfirmed(command, catalog({
    presetRevision: changedRevision,
    selectedPreset: { kind: "user", id: "room" },
    userPresets: [{ ...draft, id: "room-2" }],
  }), []), true);
  assert.equal(remoteEqSaveConfirmed(command, catalog({
    presetRevision: changedRevision,
    selectedPreset: { kind: "user", id: "other" },
    userPresets: [{ ...draft, id: "room-2" }],
  }), ["room"]), true);
});

test("DSP-applied preset is shown only when verified and in the signal path", () => {
  const applied = { ...flatPreset(), id: "applied", name: "Applied" };
  assert.equal(remoteEqAppliedPreset(catalog({ runtime: { applied, verified: true, inPath: true, protection: null } })), applied);
  assert.equal(remoteEqAppliedPreset(catalog({ runtime: { applied, verified: false, inPath: true, protection: null } })), null);
  assert.equal(remoteEqAppliedPreset(catalog({ runtime: { applied, verified: true, inPath: false, protection: null } })), null);
  assert.equal(remoteEqAppliedPreset(catalog({ runtime: { applied, verified: true, inPath: null, protection: null } })), null);
});

test("only a confirmed saved match is named as applied; custom DSP settings remain custom", () => {
  const saved = { ...flatPreset(), id: "room", name: "Living room" };
  const reference = { kind: "user", id: saved.id };
  const controls = catalog({
    selectedPreset: reference,
    presets: [{ reference, name: saved.name }],
    userPresets: [saved],
  });
  assert.deepEqual(remoteEqAppliedPresetReference(controls, saved), reference);
  const custom = { ...saved, preamp_db: -3 };
  assert.equal(remoteEqAppliedPresetReference(controls, custom), null);
  assert.equal(remoteEqAppliedPresetReference(controls, null), null);
});


test("preset save errors distinguish conflicts, rejection, and uncertain transport", () => {
  assert.equal(remoteEqSaveFailureDisposition("audio_changed"), "conflict");
  assert.equal(remoteEqSaveFailureDisposition("invalid"), "rejected");
  assert.equal(remoteEqSaveFailureDisposition("unauthorized"), "rejected");
  assert.equal(remoteEqSaveFailureDisposition("unavailable"), "uncertain");
  assert.equal(remoteEqSaveFailureDisposition("cancelled"), "uncertain");
});

test("draft application requires a valid protected draft and an in-path DSP confirmation", () => {
  const draft = { ...flatPreset(), id: "draft", name: "Room draft", preamp_db: -3 };
  const command = buildRemoteEqApplyDraftCommand(revision, draft);
  assert.equal(command.action, "audio_apply_draft");
  assert.equal(remoteEqApplyDraftConfirmed(command, catalog({
    runtime: { applied: { ...draft }, verified: true, inPath: true, protection: null },
  })), true);
  assert.equal(remoteEqApplyDraftConfirmed(command, catalog({
    runtime: { applied: { ...draft }, verified: false, inPath: true, protection: null },
  })), false);
  assert.equal(remoteEqApplyDraftConfirmed(command, catalog({
    runtime: { applied: { ...draft }, verified: true, inPath: false, protection: null },
  })), false);
  assert.equal(buildRemoteEqApplyDraftCommand("stale", draft), null);
  assert.equal(buildRemoteEqApplyDraftCommand(revision, { ...draft, preamp_db: 30 }), null);
});

test("A/B state is reconciled by the DSP snapshot, including explicit finish", () => {
  const source = { ...flatPreset(), id: "source", name: "Room" };
  const start = buildRemoteEqCompareCommand(revision, "reference", null);
  const token = "cmp_123_456";
  assert.equal(start.action, "audio_compare");
  const reference = { token, side: "reference", source, effective_gain_db: -1, interrupted: false };
  assert.equal(remoteEqCompareConfirmed(start, catalog({
    runtime: { applied: null, verified: true, inPath: true, protection: null, comparison: reference },
  }), source), true);
  const equalized = buildRemoteEqCompareCommand(changedRevision, "equalized", token);
  assert.equal(buildRemoteEqCompareCommand(changedRevision, "equalized", "cmp_not_a_server_token"), null);
  assert.equal(remoteEqCompareConfirmed(equalized, catalog({
    runtime: { applied: source, verified: true, inPath: true, protection: null,
      comparison: { ...reference, side: "equalized" } },
  }), source), true);
  const finish = buildRemoteEqCompareCommand(changedRevision, "finish", token);
  assert.equal(remoteEqCompareConfirmed(finish, catalog({
    runtime: { applied: source, verified: true, inPath: true, protection: null, comparison: null },
  }), source), true);
  assert.equal(buildRemoteEqCompareCommand(revision, "equalized", null), null);
});

test("equipment preset edits are confirmed by the refreshed profile catalog", () => {
  const reference = { kind: "user", id: "room" };
  const add = buildRemoteEqEquipmentPresetCommand(revision, "phones", "add", reference);
  assert.equal(add.action, "audio_equipment_preset");
  const profile = { id: "phones", name: "Headphones", category: "headphones", manufacturer: null,
    opra_vendor_id: null, opra_product_id: null, presets: [reference], preferred_preset: reference };
  const refreshed = catalog({ presetRevision: changedRevision, equipmentProfiles: [profile] });
  assert.equal(remoteEqEquipmentPresetConfirmed(add, refreshed), true);
  const prefer = buildRemoteEqEquipmentPresetCommand(changedRevision, "phones", "prefer", null);
  assert.equal(remoteEqEquipmentPresetConfirmed(prefer, catalog({ presetRevision: "c".repeat(64),
    equipmentProfiles: [{ ...profile, preferred_preset: null }] })), true);
  assert.equal(buildRemoteEqEquipmentPresetCommand(revision, "phones", "add", null), null);
});

test("factory presets retain Sonante groups and every catalog entry appears exactly once", () => {
  const presets = [
    flatPreset(),
    { ...flatPreset(), id: "style_rock_v2", name: "Rock" },
    { ...flatPreset(), id: "mood_balanced_v2", name: "Balanced" },
    { ...flatPreset(), id: "smooth_v2", name: "Smooth" },
    { ...flatPreset(), id: "future_factory", name: "Future" },
  ];
  const groups = remoteBuiltInPresetGroups(presets);
  assert.deepEqual(groups.map(({ id, presets: entries }) => [id, entries.map(({ id: presetId }) => presetId)]), [
    ["reference", ["flat"]],
    ["styles", ["style_rock_v2"]],
    ["moods", ["mood_balanced_v2"]],
    ["tonal", ["smooth_v2"]],
    ["other", ["future_factory"]],
  ]);
  assert.equal(groups.flatMap(({ presets: entries }) => entries).length, presets.length);
});

test("mobile editor pages five real parametric bands without changing their identities", () => {
  const bands = flatPreset().bands;
  const first = remoteEqBandPage(bands, 0);
  const second = remoteEqBandPage(bands, 1);
  assert.equal(first.items.length, 5);
  assert.equal(first.start, 0);
  assert.equal(second.items.length, 5);
  assert.equal(second.start, 5);
  assert.equal(second.items[0].id, bands[5].id);
  assert.deepEqual(remoteEqBandPage(bands, 99), second, "stale page state clamps to the last available group");
});

test("preset-first page applies by tapping a catalog row and keeps the full editor behind Advanced", () => {
  const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
  const chooseStart = app.indexOf("const choosePreset = async");
  const chooseEnd = app.indexOf("\n  const media = snapshot?.media;", chooseStart);
  const choosePreset = app.slice(chooseStart, chooseEnd);
  assert.ok(chooseStart >= 0 && chooseEnd > chooseStart);
  // The conditions for applying (mode, verified, in the path) are checked by behaviour in the headphone test.
  assert.match(choosePreset, /remoteEqPresetChoice\(info\?\.mode, controls, reference\)/u);
  assert.match(choosePreset, /if \(choice === "blocked"\) return false;/u);
  assert.match(choosePreset, /action: "audio_preset"/u);
  assert.match(choosePreset, /action: "audio_apply_preset"/u);
  assert.doesNotMatch(choosePreset, /action: "audio_equalizer"/u, "preset selection never activates the DSP");
  const mainPage = app.indexOf('if (!advancedOpen) return <div className="remote-eq-preset-page">');
  const advancedPage = app.indexOf('<div className="remote-eq-advanced-nav">', mainPage);
  const legacyPresetSelect = app.indexOf('<select value={JSON.stringify(controls.selectedPreset)}', advancedPage);
  assert.ok(mainPage >= 0 && advancedPage > mainPage && legacyPresetSelect > advancedPage);
  assert.match(app.slice(0, mainPage), /onClick=\{\(\) => void onChoosePreset\(reference\)\}/u);
  assert.match(app, /className="remote-eq-mobile-editor"/u);
  assert.match(app, /remoteEqBandPage\(draft\.bands/u);
  assert.match(app, /remote-eq-band-slider/u);
  assert.match(app.slice(advancedPage), /className="remote-eq-comparison-actions"/u);
  assert.match(app.slice(advancedPage), /className="remote-eq-profiles"/u);
});

test("preset tap applies only after the updated selection and a confirmed active Equalizer snapshot", () => {
  const reference = { kind: "built_in", id: "flat" };
  const intent = { reference, selectionRevision: revision, phase: "selecting" };
  assert.equal(reconcileRemotePresetApply(intent, "equalizer", catalog({
    presetRevision: revision,
    selectedPreset: { kind: "built_in", id: "style_rock_v2" },
    runtime: { applied: flatPreset(), verified: true, inPath: true, protection: null },
  })).state, "wait", "an active route waits until the requested selection is confirmed");
  assert.equal(reconcileRemotePresetApply(intent, "equalizer", catalog({ presetRevision: revision })).state, "cancelled",
    "an unverified or inactive runtime cannot be used to initiate an apply");
  assert.equal(reconcileRemotePresetApply(intent, "direct", catalog({
    presetRevision: changedRevision, selectedPreset: reference,
  })).state, "cancelled", "a route change during selection never activates or applies implicitly");
  const selectedControls = catalog({
    presetRevision: changedRevision,
    selectedPreset: reference,
    applyRevision: "c".repeat(64),
    runtime: { applied: null, verified: true, inPath: true, protection: null },
  });
  const apply = reconcileRemotePresetApply(intent, "equalizer", selectedControls);
  assert.equal(apply.state, "apply");
  assert.deepEqual(apply.command, { action: "audio_apply_preset", revision: "c".repeat(64) });
  assert.equal(reconcileRemotePresetApply(apply.intent, "equalizer", catalog({
    presetRevision: changedRevision, selectedPreset: reference, appliedSelected: true,
    applyRevision: "d".repeat(64), runtime: { applied: flatPreset(), verified: true, inPath: true, protection: null },
  })).state, "confirmed");
  assert.equal(reconcileRemotePresetApply(apply.intent, "equalizer", catalog({
    presetRevision: changedRevision, selectedPreset: reference, appliedSelected: true,
    applyRevision: "d".repeat(64), runtime: { applied: flatPreset(), verified: true, inPath: true, protection: null },
  })).state, "confirmed", "a state already confirmed by the equipment is not applied a second time");
  assert.equal(reconcileRemotePresetApply(apply.intent, "equalizer", catalog({
    presetRevision: changedRevision, selectedPreset: reference, appliedSelected: false,
    applyRevision: "e".repeat(64), runtime: { applied: flatPreset(), verified: true, inPath: true, protection: null },
  })).state, "cancelled", "a changed apply revision cancels instead of reusing an obsolete command");
  assert.equal(reconcileRemotePresetApply(intent, "equalizer", catalog({
    presetRevision: changedRevision, selectedPreset: { kind: "built_in", id: "style_rock_v2" },
  })).state, "cancelled", "a competing selection cancels the stale intent");
});

test("a headphone in use is shown, and leaves use only for a preset the person confirms", async () => {
  const eq = await import("../src/remoteEqualizer.ts");
  const flat = { kind: "built_in", id: "flat" };
  const headphone = { headphone: "HD 650", tune: "Referência", preset: "hp-1a" };
  const controls = (over = {}) => ({ modeRevision: null, applyRevision: "a".repeat(64), appliedSelected: false, presetRevision: "b".repeat(64),
    selectedPreset: flat, presets: [], headphone, runtime: { applied: null, verified: true, inPath: true, protection: null, comparison: null }, ...over });
  for (const action of ["audio_preset", "audio_apply_preset", "audio_apply_draft"]) assert.equal(eq.remoteEqHeadphoneToRelease(controls(), action), headphone);
  for (const action of ["audio_equalizer", "audio_headphone", "audio_preset_create", "audio_compare"]) assert.equal(eq.remoteEqHeadphoneToRelease(controls(), action), null);
  assert.equal(eq.remoteEqHeadphoneToRelease(controls({ headphone: undefined }), "audio_preset"), null);
  // Off: even the preset already selected is a choice, because the headphone is what would play.
  assert.equal(eq.remoteEqPresetChoice("shared", controls(), flat), "select");
  assert.equal(eq.remoteEqPresetChoice("shared", controls({ headphone: null }), flat), "done");
  assert.equal(eq.remoteEqPresetChoice("equalizer", controls(), flat), "apply");
  assert.equal(eq.remoteEqPresetChoice("equalizer", controls(), { kind: "user", id: "mine" }), "select_and_apply");
  for (const over of [{ applyRevision: null }, ...[{ verified: false }, { inPath: false }, { inPath: null }, { comparison: {} }]
    .map((change) => ({ runtime: { ...controls().runtime, ...change } }))]) {
    assert.equal(eq.remoteEqPresetChoice("equalizer", controls(over), flat), "blocked");
  }
  assert.equal(eq.remoteEqSoundingHeadphone(controls(), { id: "hp-1a" }), "HD 650 · Referência");
  assert.equal(eq.remoteEqSoundingHeadphone(controls(), { id: "flat" }), null);
});
