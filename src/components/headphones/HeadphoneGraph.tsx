import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { HeadphoneGraphData } from "../../types/headphones";
import { bandPath, graphSummary, GRAPH_RANGE_DB } from "../../utils/headphones";
import { equalizerGraphFrequencyLabels, equalizerGraphPath, equalizerGraphY } from "../../utils/equalizerGraph";
import { frequencyX } from "../../utils/equalizer";
import { formatEqNumber } from "../eqNumbers";

const FREQUENCIES = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];

/** Difference to the target curve: zero is the target itself. */
export function HeadphoneGraph({ data, mini = false, other = null }: { data: HeadphoneGraphData | null; mini?: boolean; other?: number[] | null }) {
  const { t, i18n } = useTranslation();
  const language = i18n?.resolvedLanguage ?? i18n?.language ?? "en";
  const svg = useRef<SVGSVGElement>(null);
  const height = mini ? 96 : 320;
  const [width, setWidth] = useState(mini ? 340 : 900);
  useEffect(() => {
    const element = svg.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => { if (entry.contentRect.width > 0) setWidth(Math.max(240, entry.contentRect.width)); });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const left = mini ? 0 : 44, top = mini ? 4 : 28, plotWidth = width - left - (mini ? 0 : 12), plotHeight = height - top - (mini ? 4 : 28);
  const y = (db: number) => equalizerGraphY(db, top, plotHeight, GRAPH_RANGE_DB);
  const x = (hz: number) => left + Math.min(1, frequencyX(hz)) * plotWidth;
  const last = data ? data.hz.length - 1 : 1;
  const end = data ? x(data.hz[last]) : left + plotWidth;
  const path = (values: number[]) => equalizerGraphPath(values, left, end - left, top, plotHeight, GRAPH_RANGE_DB);
  const labels = equalizerGraphFrequencyLabels(plotWidth);
  const number = (value: number) => formatEqNumber(value, 1, language);
  const summary = data && graphSummary(data);
  const label = !summary ? t("headphones.graph.loading")
    : summary.before === null ? t("headphones.graph.tasteLabel", { after: number(summary.after) })
      : t("headphones.graph.label", { before: number(summary.before), after: number(summary.after) });
  return <svg ref={svg} role="img" aria-label={label} data-headphone-graph={mini ? "mini" : "full"} data-theme-surface="instrument"
    viewBox={`0 0 ${width} ${height}`} className="hp-graph" style={{ height }}>
    {!mini && data?.without && <g>
      <rect x={x(data.treble_from_hz)} y={top} width={left + plotWidth - x(data.treble_from_hz)} height={plotHeight} fill="#ffffff" opacity=".045" />
      <text x={left + plotWidth - 8} y={18} textAnchor="end" fontSize="12" fill="#c0c5cd">{t("headphones.graph.reduced")}</text>
    </g>}
    {!mini && [-12, -6, 0, 6, 12].map(db => <g key={db}>
      <line x1={left} x2={left + plotWidth} y1={y(db)} y2={y(db)} stroke="#3a3f47" />
      <text x={left - 7} y={y(db) + 4} textAnchor="end" fontSize="12" fill="#c0c5cd">{db > 0 ? `+${db}` : db}</text>
    </g>)}
    {!mini && FREQUENCIES.map(hz => <g key={hz}>
      <line x1={x(hz)} x2={x(hz)} y1={top} y2={top + plotHeight} stroke="#30353d" />
      {labels.includes(hz) && <text x={x(hz)} y={height - 8} textAnchor={hz === 20 ? "start" : hz === 20000 ? "end" : "middle"} fontSize="12" fill="#c0c5cd">{hz >= 1000 ? `${hz / 1000}k` : hz}</text>}
    </g>)}
    <svg x={left} y={top} width={plotWidth} height={plotHeight} viewBox={`${left} ${top} ${plotWidth} ${plotHeight}`}>
      {!mini && data?.low && data.high && <path data-curve="band" d={bandPath(data.low, data.high, i => left + (end - left) * i / last, y)} fill="#5b9bd5" opacity=".3" />}
      <line x1={left} x2={left + plotWidth} y1={y(0)} y2={y(0)} stroke="#d5dae2" strokeWidth="1.5" strokeDasharray="6 5" />
      {data?.without && <path data-curve="without" d={path(data.without)} fill="none" stroke="#9aa3ae" strokeWidth={mini ? 1.6 : 2.2} strokeLinejoin="round" />}
      {data && other && <path data-curve="other" d={path(other)} fill="none" stroke="#ff9fb8" strokeWidth="2.6" strokeDasharray="8 5" strokeLinejoin="round" />}
      {data && <path data-curve="with" d={path(data.with)} fill="none" stroke="#f0b429" strokeWidth={mini ? 2 : 3} strokeLinejoin="round" />}
    </svg>
  </svg>;
}
