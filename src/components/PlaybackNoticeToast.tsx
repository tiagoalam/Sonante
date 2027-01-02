import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { PlaybackNotice } from "../types/audio";

const SHOWN_MS = 8000;

/** One quiet notice over whatever screen is open; it goes away by itself. */
export function PlaybackNoticeToast({ notice }: { notice?: PlaybackNotice | null }) {
  const { t } = useTranslation();
  const [shown, setShown] = useState<PlaybackNotice | null>(null);
  const id = notice?.id;
  useEffect(() => {
    if (!notice) return;
    setShown(notice);
    const timer = window.setTimeout(() => setShown(null), SHOWN_MS);
    return () => window.clearTimeout(timer);
    // Each notice is shown once: the status repeats it for a few seconds.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);
  return <div role="status" aria-live="polite" className="pointer-events-none fixed inset-x-0 bottom-28 z-[200] flex justify-center px-4">
    {shown && <div data-playback-notice className="max-w-lg rounded-xl border border-[color:var(--theme-border-soft,#333333)] bg-[var(--theme-surface-raised,#202020)] px-4 py-2 text-center text-sm text-[color:var(--theme-fg-primary,#ffffff)] shadow-lg">
      {shown.kind === "continued"
        ? <p>{t("playbackNotice.continued", { album: shown.album, artist: shown.artist, interpolation: { escapeValue: false } })}</p>
        : shown.kind === "tracks_failed"
        ? <p>{shown.count === 1 ? t("playbackNotice.trackFailed", { title: shown.title }) : t("playbackNotice.tracksFailed", { count: shown.count })}</p>
        : shown.servers.map(({ server, sign_in, count }) => <p key={server + sign_in}>{shown.kind === "queue_refused"
          ? sign_in ? t("playbackNotice.queueSignIn", { server }) : t("playbackNotice.queueUnreachable", { server })
          : shown.kind === "server_skipped"
          ? sign_in ? t("playbackNotice.skippedSignIn", { server, count }) : t("playbackNotice.skippedUnreachable", { server, count })
          : sign_in ? t("playbackNotice.signIn", { server }) : t("playbackNotice.unreachable", { server })}</p>)}
    </div>}
  </div>;
}
