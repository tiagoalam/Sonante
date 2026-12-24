import type { EqPreset, Protection } from "../../../src/types/equalizer";
import type { RemoteHeadphone, AudioPresetRef, RemoteCommand, RemoteAudioControls, RemoteAudioMode, RemoteErrorCode } from "./remoteApi.ts";
import { protection, sameSettings, validDraft } from "../../../src/utils/equalizer.ts";

export type RemoteEqSaveCommand = Extract<RemoteCommand, { action: "audio_preset_create" | "audio_preset_update" }>;
export type RemoteEqApplyDraftCommand = Extract<RemoteCommand, { action: "audio_apply_draft" }>;
export type RemoteEqCompareCommand = Extract<RemoteCommand, { action: "audio_compare" }>;
export type RemoteEqEquipmentPresetCommand = Extract<RemoteCommand, { action: "audio_equipment_preset" }>;
export type RemoteEqEditorTarget = { kind: "create"; source: AudioPresetRef | null } | { kind: "update"; id: string };
export type RemoteEqSaveFailureDisposition = "conflict" | "rejected" | "uncertain" | "ignore";
export type RemoteBuiltInPresetGroup = { id: "reference" | "styles" | "moods" | "tonal" | "other"; presets: EqPreset[] };
export type RemotePresetApplyResult = {
  state: "wait" | "apply" | "confirmed" | "cancelled";
  command?: { action: "audio_apply_preset"; revision: string };
  intent?: RemotePresetApplyIntent;
};
export type RemotePresetApplyIntent = {
  reference: AudioPresetRef;
  selectionRevision: string;
  phase: "selecting" | "applying";
  applyRevision?: string;
};

export function remoteEqBandPage<T>(bands: readonly T[], requestedPage: number, pageSize = 5): {
  page: number; pageCount: number; start: number; items: readonly T[];
} {
  const safeSize = Number.isInteger(pageSize) && pageSize > 0 ? pageSize : 5;
  const pageCount = Math.max(1, Math.ceil(bands.length / safeSize));
  const page = Number.isFinite(requestedPage) ? Math.max(0, Math.min(pageCount - 1, Math.trunc(requestedPage))) : 0;
  const start = page * safeSize;
  return { page, pageCount, start, items: bands.slice(start, start + safeSize) };
}

// These IDs mirror equalizer::builtin_groups in Rust, which is not currently
// exposed by the Remote catalog. Unknown future presets remain visible under
// "other" rather than disappearing from the picker.
const BUILT_IN_GROUP_IDS: ReadonlyArray<readonly [RemoteBuiltInPresetGroup["id"], readonly string[]]> = [
  ["reference", ["flat"]],
  ["styles", ["style_rock_v2", "style_metal_v1", "style_jazz_v2", "style_acoustic_v2", "style_pop_v2",
    "tone_classic_v3", "style_electronic_v2", "tone_hip_hop_v3", "style_bass_v1", "style_deep_bass_v1",
    "voices_v2", "style_clear_v1", "style_movie_v1"]],
  ["moods", ["mood_balanced_v2", "mood_relaxing_v2", "mood_energetic_v2", "mood_cozy_v2"]],
  ["tonal", ["smooth_v2"]],
];

export function remoteBuiltInPresetGroups(presets: readonly EqPreset[]): RemoteBuiltInPresetGroup[] {
  const remaining = new Map(presets.map((preset) => [preset.id, preset]));
  const groups: RemoteBuiltInPresetGroup[] = [];
  for (const [id, ids] of BUILT_IN_GROUP_IDS) {
    const grouped = ids.flatMap((presetId) => {
      const preset = remaining.get(presetId);
      if (!preset) return [];
      remaining.delete(presetId);
      return [preset];
    });
    if (grouped.length) groups.push({ id, presets: grouped });
  }
  if (remaining.size) groups.push({ id: "other", presets: [...remaining.values()] });
  return groups;
}

export function reconcileRemotePresetApply(
  intent: RemotePresetApplyIntent,
  mode: RemoteAudioMode | null | undefined,
  controls: RemoteAudioControls | null | undefined,
): RemotePresetApplyResult {
  if (!controls || !remoteEqPresetReferenceMatches(controls.selectedPreset, intent.reference)) {
    return { state: controls?.presetRevision && controls.presetRevision !== intent.selectionRevision ? "cancelled" : "wait" };
  }
  if (mode !== "equalizer" || controls.runtime?.verified !== true || controls.runtime.inPath !== true || controls.runtime.comparison) {
    return { state: "cancelled" };
  }
  if (controls.appliedSelected) return { state: "confirmed" };
  if (intent.phase === "selecting") {
    if (!controls.applyRevision) return { state: "wait" };
    return {
      state: "apply",
      command: { action: "audio_apply_preset", revision: controls.applyRevision },
      intent: { ...intent, phase: "applying", applyRevision: controls.applyRevision },
    };
  }
  if (controls.applyRevision !== intent.applyRevision) return { state: "cancelled" };
  return { state: "wait" };
}

export function remoteEqSaveFailureDisposition(code: RemoteErrorCode): RemoteEqSaveFailureDisposition {
  if (code === "audio_changed") return "conflict";
  if (["invalid", "busy", "unauthorized", "audio_playing", "desktop_required"].includes(code)) return "rejected";
  if (["unavailable", "cancelled"].includes(code)) return "uncertain";
  return "ignore";
}

export function cloneRemoteEqPreset(preset: EqPreset): EqPreset {
  return { ...preset, bands: preset.bands.map((band) => ({ ...band })) };
}

export function remoteEqDraftProtection(preset: EqPreset): Protection | null {
  return validDraft(preset) ? protection(preset) : null;
}

export function buildRemoteEqSaveCommand(
  revision: string,
  target: RemoteEqEditorTarget,
  name: string,
  preset: EqPreset,
): RemoteEqSaveCommand | null {
  const normalizedName = name.trim();
  if (!/^[a-f0-9]{64}$/u.test(revision) || !validDraft(preset) || !protection(preset)
    || !normalizedName || Array.from(normalizedName).length > 80 || /[\x00-\x1f\x7f-\x9f]/u.test(normalizedName)) return null;
  if (target.kind === "create") {
    const value = { ...cloneRemoteEqPreset(preset), name: normalizedName };
    return { action: "audio_preset_create", revision, name: normalizedName, source: target.source, preset: value };
  }
  if (!/^[a-z0-9_-]{1,96}$/iu.test(target.id) || preset.id !== target.id) return null;
  return { action: "audio_preset_update", revision, id: target.id, preset: cloneRemoteEqPreset(preset) };
}

export function buildRemoteEqApplyDraftCommand(revision: string, preset: EqPreset): RemoteEqApplyDraftCommand | null {
  if (!/^[a-f0-9]{64}$/u.test(revision) || !validDraft(preset) || !protection(preset)) return null;
  return { action: "audio_apply_draft", revision, preset: cloneRemoteEqPreset(preset) };
}

export function buildRemoteEqCompareCommand(
  revision: string,
  side: RemoteEqCompareCommand["side"],
  token: string | null,
): RemoteEqCompareCommand | null {
  const validToken = token !== null && token.length <= 45 && /^cmp_[0-9]+_[0-9]+$/u.test(token);
  if (!/^[a-f0-9]{64}$/u.test(revision) || (side === "reference" ? token !== null && !validToken : !validToken)) return null;
  return { action: "audio_compare", revision, side, token };
}

export function buildRemoteEqEquipmentPresetCommand(
  revision: string,
  id: string,
  edit: RemoteEqEquipmentPresetCommand["edit"],
  reference: AudioPresetRef | null,
): RemoteEqEquipmentPresetCommand | null {
  if (!/^[a-f0-9]{64}$/u.test(revision) || !/^[a-z0-9_-]{1,96}$/iu.test(id)
    || (edit === "prefer" ? reference !== null && !/^[a-z0-9_-]{1,96}$/iu.test(reference.id)
      : !reference || !/^[a-z0-9_-]{1,96}$/iu.test(reference.id))) return null;
  return { action: "audio_equipment_preset", revision, id, edit, reference };
}

export function remoteEqSaveConfirmed(
  command: RemoteEqSaveCommand,
  controls: RemoteAudioControls,
  baselineUserPresetIds: readonly string[] = [],
): boolean {
  if (controls.presetRevision === command.revision) return false;
  if (command.action === "audio_preset_update") {
    const saved = controls.userPresets?.find((preset) => preset.id === command.id);
    return !!saved && sameSettings(saved, command.preset) && saved.name === command.preset.name;
  }
  // A later client may change the selected reference before this client reads
  // back the catalog. Match the persisted item itself so an uncertain create
  // is not retried as a duplicate merely because selection moved meanwhile.
  const baseline = new Set(baselineUserPresetIds);
  return !!controls.userPresets?.some((saved) => !baseline.has(saved.id)
    && saved.name === command.name && sameSettings(saved, command.preset));
}

export function remoteEqAppliedPreset(controls: RemoteAudioControls | null | undefined): EqPreset | null {
  const runtime = controls?.runtime;
  return runtime?.verified === true && runtime.inPath === true && runtime.applied ? runtime.applied : null;
}

export function remoteEqAppliedPresetReference(controls: RemoteAudioControls, applied: EqPreset | null): AudioPresetRef | null {
  if (!applied) return null;
  const references = [controls.selectedPreset, ...controls.presets.map(({ reference }) => reference)];
  const seen = new Set<string>();
  for (const reference of references) {
    const key = `${reference.kind}:${reference.id}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const preset = reference.kind === "built_in"
      ? controls.builtIns?.find(({ id }) => id === reference.id)
      : controls.userPresets?.find(({ id }) => id === reference.id);
    if (preset && sameSettings(applied, preset)) return reference;
  }
  return null;
}

export function remoteEqApplyDraftConfirmed(command: RemoteEqApplyDraftCommand, controls: RemoteAudioControls | null | undefined): boolean {
  const runtime = controls?.runtime;
  return runtime?.verified === true && runtime.inPath === true && sameSettings(runtime.applied, command.preset);
}

export function remoteEqCompareConfirmed(
  command: RemoteEqCompareCommand,
  controls: RemoteAudioControls | null | undefined,
  baselineSource: EqPreset | null,
): boolean {
  const runtime = controls?.runtime;
  if (runtime?.verified !== true || runtime.inPath !== true) return false;
  if (command.side === "finish") return !runtime.comparison && !!baselineSource
    && sameSettings(runtime.applied, baselineSource);
  const comparison = runtime.comparison;
  if (!comparison || comparison.side !== command.side) return false;
  if (command.token) return comparison.token === command.token;
  return !!baselineSource && sameSettings(comparison.source, baselineSource);
}

export function remoteEqEquipmentPresetConfirmed(
  command: RemoteEqEquipmentPresetCommand,
  controls: RemoteAudioControls | null | undefined,
): boolean {
  if (!controls || controls.presetRevision === command.revision) return false;
  const profile = controls.equipmentProfiles?.find(({ id }) => id === command.id);
  if (!profile) return false;
  const includes = !!command.reference && profile.presets.some((item) => remoteEqPresetReferenceMatches(item, command.reference!));
  if (command.edit === "add") return includes;
  if (command.edit === "remove") return !includes;
  return command.reference === null ? profile.preferred_preset === null
    : profile.preferred_preset !== null && remoteEqPresetReferenceMatches(profile.preferred_preset, command.reference);
}

export function remoteEqPresetReferenceMatches(a: AudioPresetRef, b: AudioPresetRef): boolean {
  return a.kind === b.kind && a.id === b.id;
}

/** The headphone that this action would take out of use; the phone asks first. */
export function remoteEqHeadphoneToRelease(controls: RemoteAudioControls | null | undefined, action: string): RemoteHeadphone | null {
  return ["audio_preset", "audio_apply_preset", "audio_apply_draft"].includes(action) ? controls?.headphone ?? null : null;
}

/**
 * What choosing a preset does. With the equalizer off the preset is only selected, and it is the one
 * that plays when the equalizer is turned on, so a headphone in use makes the selected one a choice too.
 */
export function remoteEqPresetChoice(mode: RemoteAudioMode | null | undefined, controls: RemoteAudioControls, reference: AudioPresetRef): "blocked" | "done" | "apply" | "select" | "select_and_apply" {
  const selected = remoteEqPresetReferenceMatches(controls.selectedPreset, reference);
  if (mode !== "equalizer") return selected && !controls.headphone ? "done" : "select";
  if (controls.runtime?.verified !== true || controls.runtime.inPath !== true || controls.runtime.comparison || !controls.applyRevision) return "blocked";
  return !selected ? "select_and_apply" : controls.appliedSelected ? "done" : "apply";
}

/** The headphone whose filters are the ones confirmed in the sound. */
export function remoteEqSoundingHeadphone(controls: RemoteAudioControls, applied: EqPreset | null): string | null {
  return controls.headphone && applied?.id === controls.headphone.preset ? remoteHeadphoneName(controls.headphone) : null;
}

export function remoteHeadphoneName(value: RemoteHeadphone): string {
  return `${value.headphone} · ${value.tune}`;
}
