import type { MouseEvent as ReactMouseEvent } from "react";
import { Play } from "lucide-react";

/**
 * The play button over a cover, the same on every card: centred, with the cover dimmed under the
 * pointer. Only the button takes clicks, so the rest of the cover still opens the record.
 */
export function CoverPlay({ label, title = label, disabled, onPlay, area = "inset-0", touch, overlayProps }: {
  label: string; title?: string; disabled?: boolean;
  onPlay: (event: ReactMouseEvent<HTMLButtonElement>) => unknown;
  /** Where the cover is inside the card. */
  area?: string;
  /** Appliance: the button stays on screen, without dimming, in the centre or in the corner. */
  touch?: "center" | "corner";
  overlayProps?: Record<`data-${string}`, string | undefined>;
}) {
  const rest = touch ? `bg-transparent opacity-100 ${touch === "corner" ? "items-end justify-end p-3" : "items-center justify-center"}`
    : "items-center justify-center bg-[var(--theme-surface-subtle,rgb(0_0_0_/_0.4))] opacity-0 group-hover:opacity-100 group-focus-within:opacity-100";
  return <div data-theme-surface="contrast" data-cover-play {...overlayProps} className={`pointer-events-none absolute ${area} flex transition-opacity ${rest}`}>
    <button type="button" onClick={event => { event.stopPropagation(); return onPlay(event); }} disabled={disabled} aria-label={label} title={title}
      className="pointer-events-auto flex h-12 w-12 cursor-pointer items-center justify-center rounded-full bg-[#E5A00D] text-black shadow-lg transition-transform hover:bg-[#F5B01D] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--theme-border-soft,#ffffff)] disabled:cursor-not-allowed disabled:opacity-50">
      <Play size={20} aria-hidden="true" className="ml-1" fill="black" />
    </button>
  </div>;
}
