import type { LocalAlbum } from "../types/local";

export interface AlbumAudioFilter { format: string; rate: string; depth: string }
export const NO_AUDIO_FILTER: AlbumAudioFilter = { format: "", rate: "", depth: "" };
export const audioFilterActive = (filter: AlbumAudioFilter): boolean => filter.format !== "" || filter.rate !== "" || filter.depth !== "";

const NAMES: Record<string, string> = {
  flac: "FLAC", mp3: "MP3", ogg_vorbis: "Vorbis", ogg_opus: "Opus", mp4_aac: "AAC", mp4_alac: "ALAC",
  wav_pcm: "WAV", aiff_pcm: "AIFF", dsf: "DSF", dsdiff: "DFF", sacd: "SACD",
};
export const audioFormatName = (format: string): string => NAMES[format] ?? format.toUpperCase();

export function audioRateName(rate: number, language: string | undefined): string {
  const [value, unit] = rate >= 1_000_000 ? [rate / 1_000_000, "MHz"] : [rate / 1_000, "kHz"];
  return `${value.toLocaleString(language, { maximumFractionDigits: 4 })} ${unit}`;
}

/** The formats, rates and bit depths present in these albums. */
export function albumAudioOptions(albums: readonly LocalAlbum[]): { formats: string[]; rates: number[]; depths: number[] } {
  const formats = new Set<string>(), rates = new Set<number>(), depths = new Set<number>();
  for (const album of albums) for (const fact of album.formats ?? []) {
    formats.add(fact.format);
    if (fact.sample_rate) rates.add(fact.sample_rate);
    if (fact.bit_depth) depths.add(fact.bit_depth);
  }
  return {
    formats: [...formats].sort((a, b) => audioFormatName(a).localeCompare(audioFormatName(b))),
    rates: [...rates].sort((a, b) => a - b),
    depths: [...depths].sort((a, b) => a - b),
  };
}

/** An album stays when one and the same track has the chosen format, rate and bit depth. */
export function filterAlbumsByAudio<T extends LocalAlbum>(albums: T[], filter: AlbumAudioFilter): T[] {
  if (!audioFilterActive(filter)) return albums;
  const rate = Number(filter.rate), depth = Number(filter.depth);
  return albums.filter(album => album.formats?.some(fact =>
    (filter.format === "" || fact.format === filter.format) && (filter.rate === "" || fact.sample_rate === rate)
    && (filter.depth === "" || fact.bit_depth === depth)));
}
