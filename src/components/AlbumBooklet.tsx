import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { BookOpen, ChevronLeft, ChevronRight, ExternalLink, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { sqliteLibrary, type BookletFile } from "../services/sqliteLibrary";
import { logError } from "../utils/frontendDiagnostics";

/** Shown only when the record's folder holds pages. The Appliance has no system reader: images only. */
export function AlbumBooklet({ albumId, appliance }: { albumId: string; appliance: boolean }) {
  const { t } = useTranslation();
  const [found, setFound] = useState<{ albumId: string; files: BookletFile[] } | null>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    let active = true;
    setOpen(false);
    sqliteLibrary.albumBooklet(albumId).then(files => { if (active) setFound({ albumId, files: files ?? [] }); })
      .catch(error => logError("sqlite-library.booklet", error));
    return () => { active = false; };
  }, [albumId]);
  const files = (found?.albumId === albumId ? found.files : []).filter(file => !appliance || file.kind === "image");
  if (!files.length) return null;
  return <>
    <button type="button" data-booklet-open onClick={() => setOpen(true)}
      className="flex min-h-10 cursor-pointer items-center gap-2 rounded-xl border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-raised,#1E1E1E)] px-4 py-2.5 text-xs font-bold text-[color:var(--theme-fg-primary,#ffffff)] hover:bg-[var(--theme-surface-hover,#282828)]">
      <BookOpen size={16} aria-hidden="true" /><span>{t("booklet.button")}</span>
    </button>
    {open && createPortal(<BookletViewer albumId={albumId} files={files} onClose={() => setOpen(false)} />, document.body)}
  </>;
}

function BookletViewer({ albumId, files, onClose }: { albumId: string; files: BookletFile[]; onClose: () => void }) {
  const { t } = useTranslation();
  const images = files.filter(file => file.kind === "image");
  const pdfs = files.filter(file => file.kind === "pdf");
  const [index, setIndex] = useState(0);
  const [image, setImage] = useState<{ name: string; url: string | null } | null>(null);
  const [failed, setFailed] = useState(false);
  const dialog = useRef<HTMLDivElement>(null);
  const name = images[index]?.name;
  const step = (by: number) => { if (images.length) setIndex(current => (current + by + images.length) % images.length); };

  useEffect(() => {
    if (!name) return;
    let active = true;
    sqliteLibrary.bookletImage(albumId, name).then(url => { if (active) setImage({ name, url }); })
      .catch(error => { logError("sqlite-library.booklet-image", error); if (active) setImage({ name, url: null }); });
    return () => { active = false; };
  }, [albumId, name]);

  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    dialog.current?.focus();
    return () => previous?.focus();
  }, []);

  const current = image?.name === name ? image : null;
  const action = "flex min-h-11 min-w-11 cursor-pointer items-center justify-center gap-2 rounded-lg border border-[color:var(--theme-border-soft,#444)] px-3 text-xs font-semibold hover:bg-[var(--theme-surface-hover,#333)]";
  return <div className="fixed inset-0 z-[100] flex bg-black p-3">
    <div ref={dialog} role="dialog" aria-modal="true" aria-label={t("booklet.button")} tabIndex={-1} data-booklet
      onKeyDown={event => {
        if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); onClose(); }
        else if (event.key === "ArrowRight") { event.preventDefault(); step(1); }
        else if (event.key === "ArrowLeft") { event.preventDefault(); step(-1); }
        else if (event.key === "Tab") {
          const buttons = [...event.currentTarget.querySelectorAll("button")];
          const edge = event.shiftKey ? buttons[0] : buttons[buttons.length - 1];
          if (document.activeElement === edge || document.activeElement === event.currentTarget) {
            event.preventDefault(); (event.shiftKey ? buttons[buttons.length - 1] : buttons[0])?.focus();
          }
        }
      }}
      className="flex min-h-0 min-w-0 flex-1 flex-col gap-2 text-[color:var(--theme-fg-primary,#eee)] outline-none">
      <div className="flex items-center gap-2">
        <p className="min-w-0 flex-1 truncate text-sm font-semibold">{name ?? t("booklet.button")}
          {images.length > 1 && <span className="ml-2 tabular-nums text-[color:var(--theme-fg-muted,#999)]">{index + 1} / {images.length}</span>}</p>
        <button type="button" onClick={onClose} aria-label={t("booklet.close")} className={action}><X size={18} aria-hidden="true" /></button>
      </div>
      <div className="flex min-h-0 flex-1 items-center gap-2">
        {images.length > 1 && <button type="button" data-booklet-previous onClick={() => step(-1)} aria-label={t("booklet.previous")} className={action}><ChevronLeft size={20} aria-hidden="true" /></button>}
        <div className="flex h-full min-h-0 min-w-0 flex-1 items-center justify-center" aria-live="polite">
          {current?.url ? <img src={current.url} alt={name} onError={() => setImage({ name: current.name, url: null })} className="max-h-full max-w-full object-contain" />
            : name && <p role="status" className="text-sm">{t(current ? "booklet.failed" : "booklet.loading")}</p>}
        </div>
        {images.length > 1 && <button type="button" data-booklet-next onClick={() => step(1)} aria-label={t("booklet.next")} className={action}><ChevronRight size={20} aria-hidden="true" /></button>}
      </div>
      {pdfs.length > 0 && <div className="flex max-h-32 flex-wrap items-center gap-2 overflow-y-auto">
        {pdfs.map(pdf => <button key={pdf.name} type="button" data-booklet-pdf title={t("booklet.openPdf")} className={action}
          onClick={() => { setFailed(false); sqliteLibrary.openBookletPdf(albumId, pdf.name).catch(error => { logError("sqlite-library.booklet-pdf", error); setFailed(true); }); }}>
          <ExternalLink size={14} aria-hidden="true" /><span className="max-w-64 truncate">{pdf.name}</span></button>)}
        {failed && <p role="alert" className="text-xs text-[color:var(--theme-fg-error,#f87171)]">{t("booklet.failed")}</p>}
      </div>}
    </div>
  </div>;
}
