export type Rgb = [number, number, number];
/** Dark ground, two main colours and a highlight, each channel from 0 to 1. */
export type PsychoPalette = [Rgb, Rgb, Rgb, Rgb];
const HUES = 24;

function toHsl(r: number, g: number, b: number): Rgb {
  const max = Math.max(r, g, b), min = Math.min(r, g, b), light = (max + min) / 2, range = max - min;
  if (range < .0001) return [0, 0, light];
  const saturation = range / (1 - Math.abs(2 * light - 1));
  const hue = max === r ? ((g - b) / range + 6) % 6 : max === g ? (b - r) / range + 2 : (r - g) / range + 4;
  return [hue / 6, Math.min(1, saturation), light];
}
export function fromHsl(hue: number, saturation: number, light: number): Rgb {
  const at = (n: number) => {
    const k = (n + hue * 12) % 12, a = saturation * Math.min(light, 1 - light);
    return light - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  return [at(0), at(8), at(4)];
}
const hueDistance = (a: number, b: number) => { const d = Math.abs(a - b) % 1; return Math.min(d, 1 - d); };
const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(high, value));

/** Colours of a cover from its RGBA pixels. A grey cover stays grey. */
export function paletteFromPixels(pixels: ArrayLike<number>): PsychoPalette | null {
  const bins = Array.from({ length: HUES }, () => ({ weight: 0, x: 0, y: 0, saturation: 0, light: 0 }));
  let opaque = 0, colour = 0, brightest = 0;
  for (let i = 0; i + 3 < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    const [hue, saturation, light] = toHsl(pixels[i] / 255, pixels[i + 1] / 255, pixels[i + 2] / 255);
    opaque++; brightest = Math.max(brightest, light);
    // Vivid and neither black nor white; a small bright detail counts more than a dull area.
    const weight = saturation * saturation * (1 - Math.abs(2 * light - 1));
    colour += weight;
    const bin = bins[Math.min(HUES - 1, Math.floor(hue * HUES))], angle = hue * Math.PI * 2;
    bin.weight += weight; bin.x += Math.cos(angle) * weight; bin.y += Math.sin(angle) * weight;
    bin.saturation += saturation * weight; bin.light += light * weight;
  }
  if (!opaque) return null;
  if (colour / opaque < .012) {
    return [[.03, .03, .04], [.34, .35, .38], [.66, .67, .70], [.95, .95, .97]];
  }
  const found = bins.filter(bin => bin.weight > colour * .02).map(bin => ({
    weight: bin.weight, hue: (Math.atan2(bin.y, bin.x) / (Math.PI * 2) + 1) % 1,
    saturation: bin.saturation / bin.weight, light: bin.light / bin.weight,
  })).sort((a, b) => b.weight - a.weight);
  const first = found[0];
  const others = found.filter(item => hueDistance(item.hue, first.hue) > .09);
  const second = others[0] ?? { ...first, hue: (first.hue + .08) % 1, light: first.light + .12 };
  const third = others.find(item => hueDistance(item.hue, second.hue) > .09) ?? { ...second, hue: (second.hue + .05) % 1 };
  const vivid = (item: typeof first, low: number, high: number) =>
    fromHsl(item.hue, clamp(item.saturation * 1.15, .35, .95), clamp(item.light, low, high));
  return [fromHsl(first.hue, clamp(first.saturation, .3, .7), .07), vivid(first, .42, .56), vivid(second, .48, .62), vivid(third, .7, .8)];
}

/** A stable palette for a track without a readable cover. */
export function paletteFromText(text: string): PsychoPalette {
  let seed = 2166136261;
  for (let i = 0; i < text.length; i++) seed = Math.imul(seed ^ text.charCodeAt(i), 16777619);
  const hue = (seed >>> 0) % 360 / 360;
  return [fromHsl(hue, .6, .08), fromHsl((hue + .08) % 1, .8, .5), fromHsl((hue + .32) % 1, .8, .55), fromHsl((hue + .55) % 1, .85, .75)];
}
