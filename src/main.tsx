import { frontendStartup } from './utils/frontendStartup';
import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import {appearance} from "./services/appearance";
import { NowPlayingWindow } from "./components/NowPlayingWindow";
import "./index.css"; // <-- Esta linha é obrigatória para carregar o Tailwind!
import "./i18n";
import { invoke } from "@tauri-apps/api/core";
import { takeRestoredPreferences } from "./utils/backupPreferences";
import { logError } from "./utils/frontendDiagnostics";

const stopAppearance=appearance.start();
window.addEventListener("pagehide",stopAppearance,{once:true});

const isNowPlayingWindow =
  new URLSearchParams(window.location.search).get("window") === "now-playing";

if (!isNowPlayingWindow) frontendStartup.mark("renderer_entry");

const render = () => ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isNowPlayingWindow ? <NowPlayingWindow /> : <App />}
  </React.StrictMode>
);

if (isNowPlayingWindow) render();
else {
  // Before the first screen, so that nothing writes over the restored choices.
  let shown = false;
  const show = () => { if (!shown) { shown = true; render(); } };
  const late = window.setTimeout(show, 3000);
  void takeRestoredPreferences(invoke, localStorage)
    .then(changed => { if (changed) window.location.reload(); else show(); })
    .catch(error => { logError("backup.preferences", error); show(); })
    .finally(() => window.clearTimeout(late));
}
