import { useEffect, useState } from "react";
import type { RemoteNotice } from "./remoteApi";

const copy = {
  en: {
    continued: (album: string, artist: string) => `Continuing with “${album}”, by ${artist}.`,
    trackFailed: (title: string) => `“${title}” could not be played.`,
    tracksFailed: (count: number) => `${count} tracks could not be played.`,
    noticeSkipped: (server: string, count: number) => count === 1 ? `1 track was left out: ${server} did not answer.` : `${count} tracks were left out: ${server} did not answer.`,
    noticeSkippedSignIn: (server: string, count: number) => count === 1 ? `1 track was left out: sign in to ${server} again on the computer.` : `${count} tracks were left out: sign in to ${server} again on the computer.`,
    noticeRefused: (server: string) => `Nothing was played: ${server} did not answer.`,
    noticeRefusedSignIn: (server: string) => `Nothing was played: sign in to ${server} again on the computer.`,
    noticeQueue: (server: string) => `Nothing was added to the queue: ${server} did not answer.`,
    noticeQueueSignIn: (server: string) => `Nothing was added to the queue: sign in to ${server} again on the computer.`,
  },
  "pt-BR": {
    continued: (album: string, artist: string) => `Continuando com “${album}”, de ${artist}.`,
    trackFailed: (title: string) => `Não foi possível tocar “${title}”.`,
    tracksFailed: (count: number) => `${count} faixas não puderam ser tocadas.`,
    noticeSkipped: (server: string, count: number) => count === 1 ? `1 faixa ficou de fora: o ${server} não respondeu.` : `${count} faixas ficaram de fora: o ${server} não respondeu.`,
    noticeSkippedSignIn: (server: string, count: number) => count === 1 ? `1 faixa ficou de fora: é preciso entrar de novo no ${server}, no computador.` : `${count} faixas ficaram de fora: é preciso entrar de novo no ${server}, no computador.`,
    noticeRefused: (server: string) => `Nada foi tocado: o ${server} não respondeu.`,
    noticeRefusedSignIn: (server: string) => `Nada foi tocado: é preciso entrar de novo no ${server}, no computador.`,
    noticeQueue: (server: string) => `Nada entrou na fila: o ${server} não respondeu.`,
    noticeQueueSignIn: (server: string) => `Nada entrou na fila: é preciso entrar de novo no ${server}, no computador.`,
  },
};
export type NoticeLocale = keyof typeof copy;

export function noticeLines(notice: RemoteNotice, locale: NoticeLocale): string[] {
  const t = copy[locale] ?? copy.en;
  if (notice.kind === "continued") return [t.continued(notice.album, notice.artist)];
  if (notice.kind === "tracks_failed") return [notice.count === 1 ? t.trackFailed(notice.title) : t.tracksFailed(notice.count)];
  return notice.servers.map(({ server, sign_in, count }) => notice.kind === "queue_refused"
    ? (sign_in ? t.noticeQueueSignIn : t.noticeQueue)(server)
    : notice.kind === "server_skipped"
    ? (sign_in ? t.noticeSkippedSignIn : t.noticeSkipped)(server, count)
    : (sign_in ? t.noticeRefusedSignIn : t.noticeRefused)(server));
}

/** One quiet notice over the page; it goes away by itself. */
export function RemoteNoticeToast({ notice, locale }: { notice?: RemoteNotice | null; locale: NoticeLocale }) {
  const [shown, setShown] = useState<RemoteNotice | null>(null);
  const id = notice?.id;
  useEffect(() => {
    if (!notice || (notice.kind !== "tracks_failed" && notice.kind !== "continued" && !Array.isArray(notice.servers))) return;
    setShown(notice);
    const timer = window.setTimeout(() => setShown(null), 8000);
    return () => window.clearTimeout(timer);
    // Each notice is shown once: the snapshot repeats it for a few seconds.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);
  return <div className="remote-notice" role="status" aria-live="polite">
    {shown ? <div>{noticeLines(shown, locale).map(line => <p key={line}>{line}</p>)}</div> : null}
  </div>;
}
