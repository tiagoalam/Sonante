import { useTranslation } from "react-i18next";
import type { Headphones } from "./useHeadphones";

/** What is really in use, a headphone adjustment or the manual preset, and the quick choice between them. */
export function HeadphoneSelect({ headphones, manual, sounding, disabled }: { headphones: Headphones; manual: string; sounding: "headphone" | "manual" | null; disabled: boolean }) {
  const { t } = useTranslation();
  const { listing, edit, busy } = headphones;
  const label = t(sounding ? "headphones.playingWith" : "headphones.chosen");
  const preset = t("headphones.manualPreset", { name: manual });
  if (!listing?.headphones.length) return <p className="hp-quick">{label} <strong>{preset}</strong></p>;
  // What sounds wins over what was chosen.
  const used = sounding === "manual" ? null : listing.in_use;
  return <label className="hp-quick">{label}
    <select value={used ? `${used.headphone}/${used.tune}` : ""} disabled={disabled || busy} onChange={event => {
      const [headphone, tune] = event.target.value.split("/");
      void edit(tune ? { action: "use", headphone, tune } : { action: "release" });
    }}>
      <option value="">{preset}</option>
      {listing.headphones.map(h => <optgroup key={h.id} label={h.name}>
        {h.tunes.map(tune => <option key={tune.id} value={`${h.id}/${tune.id}`}>{`${h.name} · ${tune.name}`}</option>)}
      </optgroup>)}
    </select>
  </label>;
}
