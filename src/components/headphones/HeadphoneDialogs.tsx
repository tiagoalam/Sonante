import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

function Dialog({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const element = dialog.current;
    const before = document.activeElement;
    element?.showModal();
    return () => {
      if (element?.open) element.close();
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  return <dialog ref={dialog} aria-modal="true" aria-labelledby={id} className="hp-dialog" onCancel={event => { event.preventDefault(); onClose(); }}>
    <h2 id={id}>{title}</h2>
    {children}
  </dialog>;
}

export function ConfirmDialog({ title, text, action, onConfirm, onClose }: { title: string; text: string; action: string; onConfirm: () => void; onClose: () => void }) {
  const { t } = useTranslation();
  return <Dialog title={title} onClose={onClose}>
    <p>{text}</p>
    <div className="hp-dialog-actions">
      <button type="button" className="hp-button" onClick={onClose}>{t("equalizer.cancel")}</button>
      <button type="button" className="hp-primary" onClick={() => { onClose(); onConfirm(); }}>{action}</button>
    </div>
  </Dialog>;
}

export function NameDialog({ title, value, action, onConfirm, onClose }: { title: string; value: string; action: string; onConfirm: (name: string) => void; onClose: () => void }) {
  const { t } = useTranslation();
  const [name, setName] = useState(value);
  return <Dialog title={title} onClose={onClose}>
    <form onSubmit={event => { event.preventDefault(); if (name.trim()) { onClose(); onConfirm(name.trim()); } }}>
      <label className="hp-field">{t("headphones.name")}
        <input autoFocus maxLength={80} value={name} onChange={event => setName(event.target.value)} />
      </label>
      <div className="hp-dialog-actions">
        <button type="button" className="hp-button" onClick={onClose}>{t("equalizer.cancel")}</button>
        <button type="submit" className="hp-primary" disabled={!name.trim()}>{action}</button>
      </div>
    </form>
  </Dialog>;
}
