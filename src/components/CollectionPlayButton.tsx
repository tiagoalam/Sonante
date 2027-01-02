import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { LoaderCircle, Play } from "lucide-react";
import { playPersonalCollection } from "../services/collectionPlay";
import { beginPlaybackIntent, isPlaybackSuperseded, playbackFailure, type PlaybackIntent } from "../utils/playbackIntent";
import { logError } from "../utils/frontendDiagnostics";

/** Plays every record of the collection; says what had to be left out. */
export function CollectionPlayButton({ collection, disabled }: { collection: number; disabled: boolean }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [notices, setNotices] = useState<string[]>([]);
  const playing = useRef<PlaybackIntent | null>(null);
  useEffect(() => { setNotices([]); setBusy(false); return () => { playing.current?.cancel(); }; }, [collection]);
  const play = async () => {
    const intent = beginPlaybackIntent(); playing.current = intent;
    setBusy(true); setNotices([]);
    try {
      const result = await playPersonalCollection(collection, intent);
      if (intent.current()) setNotices([
        result.unavailable_albums > 0 ? t("collections.play.albumsSkipped", { count: result.unavailable_albums }) : "",
        result.skipped_count > 0 ? t("playlists.skippedCount", { count: result.skipped_count }) : "",
      ].filter(Boolean));
    } catch (error) {
      if (isPlaybackSuperseded(error) || !await intent.confirmCurrent()) return;
      logError("playlists.play", error);
      const message = String(error);
      setNotices([message.includes("playlist_no_playable_items") ? t("collections.play.nothing")
        : message === "COLLECTION_TOO_LONG" ? t("collections.play.tooLong")
          : t(playbackFailure(error) === "failed" ? "collections.play.failed" : `player.requestError.${playbackFailure(error)}`)]);
    } finally { if (playing.current === intent) setBusy(false); }
  };
  return <>
    <button type="button" disabled={disabled || busy} onClick={() => void play()} className="inline-flex items-center gap-2 rounded-lg bg-[var(--theme-control-accent,#E5A00D)] px-4 py-2 text-xs font-bold text-[color:var(--theme-control-on-accent,#000)] disabled:opacity-40">
      {busy ? <LoaderCircle size={14} className="animate-spin" /> : <Play size={14} fill="currentColor" />}{t("collections.play.button")}
    </button>
    {notices.length > 0 && <p role="status" className="order-last w-full basis-full text-xs text-[color:var(--theme-fg-secondary,#aaa)]">{notices.join(" ")}</p>}
  </>;
}
