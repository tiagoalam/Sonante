import React, { useEffect, useRef, useState } from "react";
import { ListMusic, Maximize2, Minimize2, Search, Settings, Sparkles } from "lucide-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useTranslation } from "react-i18next";
import { logError } from "../../utils/frontendDiagnostics";
import { createApplianceFullscreenController, type ApplianceFullscreenController } from "../../utils/applianceWindow";
import "./appliance.css";

export type AppliancePage = "home" | "player" | "equalizer" | "library" | "explore" | "search";

interface Props {
  page: AppliancePage;
  onPageChange: (page: AppliancePage) => void;
  onOpenSearch: () => void;
  queueOpen?: boolean;
  onOpenQueue: () => void;
  onOpenSettings: () => void;
  children?: React.ReactNode;
}

export function ApplianceShell({ page, onPageChange, onOpenSearch, queueOpen = false, onOpenQueue, onOpenSettings, children }: Props) {
  const { t } = useTranslation();
  const [fullscreen, setFullscreen] = useState(false);
  const fullscreenController = useRef<ApplianceFullscreenController | null>(null);

  useEffect(() => {
    const window = getCurrentWindow();
    const controller = createApplianceFullscreenController({
      isFullscreen: () => window.isFullscreen(),
      setFullscreen: value => window.setFullscreen(value),
    }, setFullscreen, error => logError("now-playing.fullscreen-toggle", error));
    fullscreenController.current = controller;
    void controller.enter();
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void window.onResized(() => { void controller.sync(); }).then(stop => {
      if (disposed) stop();
      else unlisten = stop;
    }).catch(error => logError("now-playing.fullscreen-status", error));
    return () => {
      disposed = true;
      fullscreenController.current = null;
      unlisten?.();
      void controller.leave();
    };
  }, []);

  useEffect(() => {
    const leaveFullscreenOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || queueOpen || !fullscreen) return;
      const target = event.target instanceof HTMLElement ? event.target : null;
      const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      const editor = (element: HTMLElement | null) => Boolean(element?.isContentEditable
        || element?.matches("input, select, textarea")
        || element?.closest('[data-unified-search], [data-now-playing-queue-content]'));
      if (editor(target) || editor(active)
        || document.querySelector('dialog[open], [role="dialog"], [role="alertdialog"], [data-local-tag-dialog-open]')) return;
      event.preventDefault();
      void fullscreenController.current?.exit();
    };
    window.addEventListener("keydown", leaveFullscreenOnEscape);
    return () => window.removeEventListener("keydown", leaveFullscreenOnEscape);
  }, [fullscreen, queueOpen]);

  const toggleFullscreen = () => { void fullscreenController.current?.toggle(); };

  const nav = [
    { page: "home" as const, label: t("appliance.home") },
    { page: "player" as const, label: t("appliance.player") },
    { page: "library" as const, label: t("appliance.library") },
    { page: "explore" as const, label: t("appliance.explore") },
  ];
  const hasFeatureContent = page === "home" || page === "player";

  return <section className={"appliance-shell " + (hasFeatureContent ? "appliance-shell-feature" : "appliance-shell-nav-only")} aria-label={t("appliance.title")}>
    <header className="appliance-header">
      <div className="appliance-brand" aria-label={t("appliance.title")}>
        <Sparkles aria-hidden="true" />
        <span>{t("appliance.brand")}</span>
        <small>{t("appliance.edition")}</small>
      </div>
      <nav className="appliance-navigation" aria-label={t("appliance.navigation")}>
        {nav.map(item => <button key={item.page} type="button" aria-current={page === item.page ? "page" : undefined}
          className={page === item.page ? "appliance-nav-button is-active" : "appliance-nav-button"}
          onClick={() => onPageChange(item.page)}>{item.label}</button>)}
        <button type="button" aria-current={page === "search" ? "page" : undefined}
          className={page === "search" ? "appliance-nav-button appliance-nav-search is-active" : "appliance-nav-button appliance-nav-search"}
          onClick={onOpenSearch}><Search aria-hidden="true" />{t("unifiedSearch.menu")}</button>
      </nav>
      <div className="appliance-header-actions">
        <button type="button" className={queueOpen ? "appliance-icon-action is-active" : "appliance-icon-action"} aria-label={t("appliance.queue")} aria-pressed={queueOpen} title={t("appliance.queue")} onClick={onOpenQueue}><ListMusic aria-hidden="true" /></button>
        <button type="button" className="appliance-icon-action" aria-label={t("appliance.settings")} title={t("appliance.settings")} onClick={onOpenSettings}><Settings aria-hidden="true" /></button>
        <button type="button" className="appliance-icon-action appliance-fullscreen-action" aria-label={fullscreen ? t("appliance.exitFullscreen") : t("appliance.fullscreen")}
          title={fullscreen ? t("appliance.exitFullscreen") : t("appliance.fullscreen")} onClick={() => void toggleFullscreen()}>
          {fullscreen ? <Minimize2 aria-hidden="true" /> : <Maximize2 aria-hidden="true" />}
        </button>
      </div>
    </header>
    {hasFeatureContent && <div className="appliance-feature">{children}</div>}
  </section>;
}
