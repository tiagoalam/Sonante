import type { ScreenLayout, RemoteSnapshot } from "./remoteApi";

type Screen = NonNullable<RemoteSnapshot["screen"]>;
export type ScreenSelection = {
  revision: string;
  intent: string;
  layout: ScreenLayout;
  latest: ScreenLayout;
  /** The drawing asked together with the layout, when the choice was of a model. */
  latestModel?: string;
};

export function reconcileScreen(selection: ScreenSelection, screen: Screen | undefined) {
  if (!screen || screen.revision === selection.revision) return { kind: "waiting" } as const;
  if (screen.confirmation !== selection.intent || screen.layout !== selection.layout) {
    return { kind: "superseded" } as const;
  }
  const { latest, latestModel } = selection;
  if (screen.layout === latest && (!latestModel || screen[latest as "vu" | "spectrum"] === latestModel)) {
    return { kind: "confirmed" } as const;
  }
  return { kind: "next", layout: latest, ...(latestModel ? { model: latestModel } : {}) } as const;
}
