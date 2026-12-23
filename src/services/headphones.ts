import { invoke } from "@tauri-apps/api/core";
import type { HeadphoneEdit, HeadphoneGraphData, HeadphoneListing, HeadphoneModel, TrialKind, TrialStep, TrialView, TuneSettings } from "../types/headphones";

export const headphonesService = {
  get: () => invoke<HeadphoneListing>("get_headphones"),
  search: (query: string) => invoke<HeadphoneModel[]>("search_headphones", { query }),
  edit: (expectedRevision: string, edit: HeadphoneEdit) => invoke<HeadphoneListing>("edit_headphones", { expectedRevision, edit }),
  fetchMeasurements: (headphone: string) => invoke<number>("fetch_headphone_measurements", { headphone }),
  graph: (headphone: string, tune: string, draft: TuneSettings | null = null) =>
    invoke<HeadphoneGraphData>("headphone_graph", { headphone, tune, draft }),
  startTrial: (headphone: string, tune: string, other: string | null, kind: TrialKind, sound: 1 | 2) =>
    invoke<TrialView>("start_headphone_trial", { headphone, tune, other, kind, sound }),
  trial: (token: string, step: TrialStep) => invoke<TrialView | null>("headphone_trial", { token, step }),
  pickFile: () => invoke<{ document: string; name: string } | null>("pick_headphone_file"),
};
