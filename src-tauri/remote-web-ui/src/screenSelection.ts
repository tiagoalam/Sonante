import type { ScreenLayout, RemoteSnapshot } from "./remoteApi";

type Screen = NonNullable<RemoteSnapshot["screen"]>;
export type ScreenSelection = {
  revision: string;
  intent: string;
  layout: ScreenLayout;
  latest: ScreenLayout;
};

export function reconcileScreen(selection: ScreenSelection, screen: Screen | undefined) {
  if (!screen || screen.revision === selection.revision) return { kind: "waiting" } as const;
  if (screen.confirmation !== selection.intent || screen.layout !== selection.layout) {
    return { kind: "superseded" } as const;
  }
  if (screen.layout === selection.latest) return { kind: "confirmed" } as const;
  return { kind: "next", layout: selection.latest } as const;
}
