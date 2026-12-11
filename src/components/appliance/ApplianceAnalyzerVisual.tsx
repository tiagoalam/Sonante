import { useTranslation } from "react-i18next";
import type { MpdHealth, PlaybackStatus, ConfiguredSignalRoute } from "../../types/audio";
import { useApplianceAnalyzer } from "../../utils/applianceAnalyzer";
import { AnalogVu } from "../visualizer/AnalogVu";
import { SpectrumNeon } from "../visualizer/SpectrumNeon";
import { AnalyzerUnavailableNotice } from "../visualizer/AnalyzerUnavailableNotice";

export type ApplianceAnalyzerView = "vu" | "spectrum";

export function ApplianceAnalyzerVisual({ view, active, status, health, route }: {
  view: ApplianceAnalyzerView;
  active: boolean;
  status: PlaybackStatus;
  health: MpdHealth;
  route: ConfiguredSignalRoute | null;
}) {
  const { t } = useTranslation();
  const analyzer = useApplianceAnalyzer(active);
  const playing = health.state === "available" && status.state === "play";
  const running = active && playing && analyzer.status.available;
  const failed = health.state === "unavailable"
    || (playing && !analyzer.status.available && !!analyzer.status.reason && analyzer.status.reason !== "stopped");
  const reason = health.state === "unavailable" ? "mpd_unavailable" : analyzer.status.reason;
  const dsdUnavailable = reason === "current_audio_format_is_dsd" || reason === "current_file_is_dsd";
  const label = t(`nowPlaying.analyzerReason.${reason}`, { defaultValue: t("nowPlaying.vuUnavailable") });
  const help = dsdUnavailable
    ? route?.mode === "shared" ? t("nowPlaying.visualizer.helpDsdShared") : t("nowPlaying.visualizer.helpDsdDirect")
    : reason === "mpd_unavailable" ? t("nowPlaying.visualizer.helpUnavailable") : t("nowPlaying.visualizer.helpRetry");

  return <div className="appliance-analyzer-stage relative" data-appliance-analyzer={view}>
    {view === "vu"
      ? <AnalogVu levels={analyzer.levels} active={running} variant="amber"
        leftLabel={t("nowPlaying.visualizer.left")} rightLabel={t("nowPlaying.visualizer.right")}
        relativeLabel={t("nowPlaying.visualizer.relativeLevel")} fullscreen />
      : <SpectrumNeon spectrum={analyzer.levels.spectrum} active={running}
        label={t("nowPlaying.visualizer.modes.spectrum-neon")} fullscreen />}
    {failed && <div className="absolute inset-0 grid place-items-center">
      <AnalyzerUnavailableNotice label={label} help={help} artworkTrack={status} className="appliance-analyzer-unavailable" />
    </div>}
  </div>;
}
