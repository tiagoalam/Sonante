import type { PsychoScene } from "./psychoScene.ts";
import type { PsychoPalette } from "./psychoPalette.ts";

const BANDS = 64;
const TAU = Math.PI * 2;
/** At most one fast rise of the light in this time: fewer than three pulses a second. */
export const PSYCHO_PULSE_SECONDS = .34;
const PULSE_LENGTH = .1;
const MAX_SPEED = 1.45;
const SHAPE_RATE = 1.2;
// The thin lines cross a point twice per ring, so the rings themselves go slower.
const TUNNEL_SPEED = .75;

export interface PsychoDrive {
  /** Light: may rise fast once per pulse. */
  bass: number; mid: number; treble: number; level: number; beat: number;
  /** Shape: follows the music slowly, because a pattern that jumps also flickers. */
  slowBass: number; slowMid: number; push: number;
}

/** Turns the 48 analyzer bands into the slow values the scenes move by. */
export class PsychoListener {
  readonly spectrum = new Float32Array(BANDS);
  /** The same bands for sizes, which move more slowly than the light. */
  readonly shape = new Float32Array(BANDS);
  readonly drive: PsychoDrive = { bass: 0, mid: 0, treble: 0, level: 0, beat: 0, slowBass: 0, slowMid: 0, push: 0 };
  phase = 3;
  private average = 0;
  private clock = 0;
  private lastPulse = -1;
  private bands = new Float32Array(BANDS);

  listen(spectrum: ArrayLike<number>, seconds: number, intensity: number) {
    const dt = Number.isFinite(seconds) ? Math.max(0, Math.min(.1, seconds)) : 0;
    this.clock += dt;
    const bands = this.bands, last = spectrum.length - 1;
    for (let i = 0; i < BANDS; i++) {
      const at = last > 0 ? i / (BANDS - 1) * last : 0, low = Math.floor(at);
      const value = last > 0 ? spectrum[low] + ((spectrum[Math.min(last, low + 1)]) - spectrum[low]) * (at - low) : 0;
      // The analyzer measures -90 to 0 dBFS; the scenes use the 70 dB where music lives.
      bands[i] = Number.isFinite(value) ? Math.max(0, Math.min(1, (value * 90 - 10) / 70)) : 0;
    }
    const mean = (from: number, to: number) => { let sum = 0; for (let i = from; i < to; i++) sum += bands[i]; return sum / (to - from); };
    const bass = mean(0, 14), mid = mean(20, 44), treble = mean(46, 64), drive = this.drive;
    this.average += (bass - this.average) * Math.min(1, dt * 2.5);
    if (this.clock - this.lastPulse > PSYCHO_PULSE_SECONDS && bass > .25 && bass > this.average * 1.12) { drive.beat = 1; this.lastPulse = this.clock; }
    // Outside a pulse the light rises slowly, so a fast rhythm cannot make it flicker.
    const rise = this.lastPulse >= 0 && this.clock - this.lastPulse < PULSE_LENGTH ? 22 : 2.5;
    const ease = (value: number, target: number) => value + (target - value) * Math.min(1, dt * (target > value ? rise : 4));
    drive.bass = ease(drive.bass, bass); drive.mid = ease(drive.mid, mid); drive.treble = ease(drive.treble, treble);
    drive.level = ease(drive.level, (bass + mid + treble) / 3);
    drive.beat *= Math.exp(-dt * 5);
    const follow = (value: number, target: number, rate: number) => value + (target - value) * Math.min(1, dt * rate);
    drive.slowBass = follow(drive.slowBass, drive.bass, SHAPE_RATE); drive.slowMid = follow(drive.slowMid, drive.mid, SHAPE_RATE);
    drive.push = follow(drive.push, drive.beat, 9);
    for (let i = 0; i < BANDS; i++) {
      this.spectrum[i] = ease(this.spectrum[i], bands[i]); this.shape[i] = follow(this.shape[i], bands[i], 1.6);
    }
    this.phase += dt * Math.min(MAX_SPEED, .45 + drive.level * 1.6 * intensity + drive.beat * .9 * intensity);
  }
}

const NOISE = new Float32Array(65536);
{ let seed = 0x2f6e2b1; for (let i = 0; i < NOISE.length; i++) { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; NOISE[i] = (seed >>> 0) / 4294967296; } }
function noise(x: number, y: number): number {
  const xi = Math.floor(x), yi = Math.floor(y);
  let fx = x - xi, fy = y - yi; fx = fx * fx * (3 - 2 * fx); fy = fy * fy * (3 - 2 * fy);
  const x0 = xi & 255, x1 = (xi + 1) & 255, y0 = (yi & 255) << 8, y1 = ((yi + 1) & 255) << 8;
  const a = NOISE[y0 | x0], b = NOISE[y0 | x1], c = NOISE[y1 | x0], d = NOISE[y1 | x1];
  return a + (b - a) * fx + (c - a + (a - b + d - c) * fx) * fy;
}
const fbm = (x: number, y: number) =>
  .5 * noise(x, y) + .25 * noise(1.6 * x - 1.2 * y + 17, 1.2 * x + 1.6 * y + 5) + .19 * noise(x * 3.9 + 41, y * 3.9 + 11);

// A table is several times cheaper than Math.sin on a small board.
const SIN_SIZE = 4096, SIN_SCALE = SIN_SIZE / TAU, SIN = new Float32Array(SIN_SIZE + 1);
for (let i = 0; i <= SIN_SIZE; i++) SIN[i] = Math.sin(i / SIN_SCALE);
function sin(x: number): number {
  const at = x * SIN_SCALE, low = Math.floor(at), i = low & (SIN_SIZE - 1);
  return SIN[i] + (SIN[i + 1] - SIN[i]) * (at - low);
}
const cos = (x: number) => sin(x + Math.PI / 2);

const COLOURS = 1024;
/** The four approved scenes, computed point by point without a graphics card. */
export class PsychoEngine {
  width = 0;
  height = 0;
  private radius = new Float32Array(0);
  private angle = new Float32Array(0);
  private vignette = new Float32Array(0);
  private front = new Float32Array(0);
  private back = new Float32Array(0);
  private colours = new Float32Array(COLOURS * 3);
  private palette: PsychoPalette = [[0, 0, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0]];

  resize(width: number, height: number) {
    if (width === this.width && height === this.height) return;
    const before = this.front, oldWidth = this.width, oldHeight = this.height;
    this.width = width; this.height = height;
    const size = width * height, short = Math.min(width, height);
    this.radius = new Float32Array(size); this.angle = new Float32Array(size); this.vignette = new Float32Array(size);
    this.front = new Float32Array(size * 3); this.back = new Float32Array(size * 3);
    for (let y = 0, i = 0; y < height; y++) for (let x = 0; x < width; x++, i++) {
      const px = (x + .5 - width / 2) / short, py = (height / 2 - y - .5) / short;
      const vx = (x + .5) / width - .5, vy = (y + .5) / height - .5;
      this.radius[i] = Math.hypot(px, py); this.angle[i] = Math.atan2(py, px); this.vignette[i] = 255 * (1 - (vx * vx + vy * vy) * .55);
      if (oldWidth) { // Keep the trail, so a change of detail is not a flash.
        const from = (Math.floor(y / height * oldHeight) * oldWidth + Math.floor(x / width * oldWidth)) * 3;
        this.front[i * 3] = before[from]; this.front[i * 3 + 1] = before[from + 1]; this.front[i * 3 + 2] = before[from + 2];
      }
    }
  }
  paint(palette: PsychoPalette) {
    this.palette = palette;
    for (let i = 0; i < COLOURS; i++) {
      const x = i / COLOURS * 4, k = Math.floor(x); let f = x - k; f = f * f * (3 - 2 * f);
      for (let j = 0; j < 3; j++) this.colours[i * 3 + j] = palette[k][j] + (palette[(k + 1) % 4][j] - palette[k][j]) * f;
    }
  }
  render(out: Uint8ClampedArray, scene: PsychoScene, listener: PsychoListener, intensity: number) {
    const { width, height, radius, angle, vignette } = this;
    const swap = this.back; this.back = this.front; this.front = swap;
    const back = this.back, front = this.front;
    const phase = listener.phase, spectrum = listener.spectrum, shape = listener.shape, amount = intensity;
    const { bass, treble, slowBass, slowMid, push: beat } = listener.drive;
    const [dark, first, , bright] = this.palette;
    const tone = (x: number) => spectrum[x <= 0 ? 0 : x >= 1 ? BANDS - 1 : x * (BANDS - 1) | 0];
    const oil = scene === "oil", rings = scene === "mandala", short = Math.min(width, height);
    const turn = scene === "kaleidoscope" ? .012 : scene === "tunnel" ? .02 + slowMid * .03 * amount : rings ? .006 + slowMid * .02 * amount : 0;
    const zoom = scene === "kaleidoscope" ? .985 - beat * .02 * amount : scene === "tunnel" ? .965 - slowBass * .03 * amount
      : rings ? 1.018 + slowBass * .025 * amount : .995;
    const turnX = Math.cos(turn) * zoom, turnY = Math.sin(turn) * zoom;
    const keep = scene === "kaleidoscope" ? .55 : scene === "tunnel" ? .68 : .45, hold = Math.min(keep + .24, .9);
    const fold = TAU / (6 + 2 * Math.floor(phase * .04 % 3)), warp = 2.2 + slowMid * 3 * amount, spread = 3.2 - beat * .2 * amount;
    const petal = TAU / 12, colours = this.colours, widthLimit = width - 1.001, heightLimit = height - 1.001, row = width * 3;
    let red = 0, green = 0, blue = 0, at = 0, amountHere = 0;
    for (let y = 0, i = 0; y < height; y++) {
      const v = (y + .5) / height - .5;
      for (let x = 0; x < width; x++, i++) {
        const r = radius[i], a = angle[i], u = (x + .5) / width - .5;
        red = green = blue = 0;
        let fromU: number, fromV: number;
        if (scene === "kaleidoscope") {
          let m = (a + phase * .11) % fold; if (m < 0) m += fold;
          const slice = Math.abs(m - fold * .5), qx = r * cos(slice) * spread, qy = r * sin(slice) * spread;
          const wx = fbm(qx + phase * .15, qy + phase * .15), wy = fbm(qy - phase * .12, qx - phase * .12);
          const f = fbm(qx * 1.5 + wx * warp + phase * .2, qy * 1.5 + wy * warp);
          let ridge = 1 - Math.abs(sin(f * 11 + r * 6 - phase * 1.4)); ridge = ridge * ridge * ridge;
          at = f * 1.7 + r * .6 - phase * .05; at = ((at - Math.floor(at)) * COLOURS | 0) * 3; amountHere = .3 + .7 * ridge;
          red += colours[at] * amountHere; green += colours[at + 1] * amountHere; blue += colours[at + 2] * amountHere;
          at = f + .5; at = ((at - Math.floor(at)) * COLOURS | 0) * 3; amountHere = tone(r * .9) * ridge * .8 * amount;
          red += colours[at] * amountHere; green += colours[at + 1] * amountHere; blue += colours[at + 2] * amountHere;
        } else if (scene === "tunnel") {
          const twist = a + sin(r * 3 - phase * .7) * .6 * (1 + slowMid * amount) + phase * .1, depth = .35 / (r + .04), z = depth + phase * TUNNEL_SPEED, w = depth + phase * .25;
          const petals = sin(twist * 6 + sin(w * 2) * 1.5);
          const ring = sin(z * 5 + petals * 1.6 + fbm(cos(twist) * 2 + w, sin(twist) * 2 + w * .6) * 3);
          let edge = (ring + .2) / 1.1; edge = edge < 0 ? 0 : edge > 1 ? 1 : edge; edge = edge * edge * (3 - 2 * edge);
          at = z * .18 + petals * .12 + twist / TAU; at = ((at - Math.floor(at)) * COLOURS | 0) * 3; amountHere = edge * (.45 + tone(z * .11 % 1) * 1.1 * amount);
          red += colours[at] * amountHere; green += colours[at + 1] * amountHere; blue += colours[at + 2] * amountHere;
          const line = 1 - Math.abs(ring), line4 = line * line * line * line;
          at = z * .1 + .5; at = ((at - Math.floor(at)) * COLOURS | 0) * 3; amountHere = line4 * line4 * (.3 + treble * 2 * amount);
          red += colours[at] * amountHere; green += colours[at + 1] * amountHere; blue += colours[at + 2] * amountHere;
          let fade = (r - .02) / .28; fade = fade < 0 ? 0 : fade > 1 ? 1 : fade; fade = fade * fade * (3 - 2 * fade) * 1.25;
          const glow = r < .9 ? bass * amount * .45 * Math.exp(-r * 7) : 0;
          red = red * fade + bright[0] * glow; green = green * fade + bright[1] * glow; blue = blue * fade + bright[2] * glow;
        } else if (oil) {
          let qx = (x + .5 - width / 2) / short * 1.7, qy = (height / 2 - y - .5) / short * 1.7;
          for (let n = 1; n < 5; n++) {
            const push = (.42 + slowBass * .35 * amount) / n, next = qx + sin(qy * 1.3 * n + phase * .5 + n) * push;
            qy += cos(qx * 1.1 * n - phase * .42 + n * 2) * push; qx = next;
          }
          const f = sin(qx + qy) * .5 + fbm(qx * .8 + phase * .1, qy * .8 + phase * .1);
          let m = f * (2.2 + slowMid * amount); m = Math.abs(m - Math.floor(m) - .5);
          let cell = (m - .32) / .18; cell = cell < 0 ? 0 : cell > 1 ? 1 : cell; cell = cell * cell * (3 - 2 * cell);
          at = f * .75 + phase * .03; at = ((at - Math.floor(at)) * COLOURS | 0) * 3; amountHere = 1 - cell * .65;
          red += colours[at] * amountHere; green += colours[at + 1] * amountHere; blue += colours[at + 2] * amountHere;
          at = f + .55; at = ((at - Math.floor(at)) * COLOURS | 0) * 3; amountHere = cell * (.25 + tone(f * .5 - Math.floor(f * .5)) * amount);
          red += colours[at] * amountHere; green += colours[at + 1] * amountHere; blue += colours[at + 2] * amountHere;
          let bubble = (noise(qx * 5 + phase, qy * 5 + phase) - .78) / .15;
          if (bubble > 0) {
            bubble = (bubble > 1 ? 1 : bubble) * treble * 1.8 * amount;
            red += bright[0] * bubble; green += bright[1] * bubble; blue += bright[2] * bubble;
          }
        } else {
          let m = (a + Math.PI * .5) % petal; if (m < 0) m += petal;
          const slice = Math.abs(m - petal / 2) * 12 / Math.PI, centre = r < 2.5 ? .12 * Math.exp(-r * 2) * (1 + bass * amount) : 0;
          red = dark[0] * .5 + first[0] * centre; green = dark[1] * .5 + first[1] * centre; blue = dark[2] * .5 + first[2] * centre;
          for (let n = 0; n < 6; n++) {
            const place = n / 6 + slice * .13, level = tone(place), size = .07 + n * .075 + shape[place >= 1 ? BANDS - 1 : place * (BANDS - 1) | 0] * .13 * amount + beat * .01 * amount;
            const away = Math.abs(r - size * (1 + .22 * sin(a * (4 + n * 2) + phase * (n % 2 ? -.6 : .8))));
            let body = 1 - away / .04; body = body < 0 ? 0 : body * body * (3 - 2 * body);
            at = n * .17 + phase * .06; at = ((at - Math.floor(at)) * COLOURS | 0) * 3; amountHere = .009 / (away + .009) * (.7 + level * amount) + .14 * body;
            red += colours[at] * amountHere; green += colours[at + 1] * amountHere; blue += colours[at + 2] * amountHere;
          }
        }
        // The trail: the previous picture, turned and enlarged. Oil only drifts.
        if (oil) { fromU = u * .995 + sin((.5 - v) * 9 + phase) * .003 * amount; fromV = v * .995 - cos((u + .5) * 9 - phase) * .003 * amount; }
        else { fromU = turnX * u - turnY * v; fromV = turnY * u + turnX * v; }
        let px = (fromU + .5) * width - .5, py = (fromV + .5) * height - .5;
        px = px < 0 ? 0 : px > widthLimit ? widthLimit : px; py = py < 0 ? 0 : py > heightLimit ? heightLimit : py;
        const xi = px | 0, yi = py | 0, fx = px - xi, fy = py - yi, p = (yi * width + xi) * 3, q = p + row;
        const wd = fx * fy, wb = fx - wd, wc = fy - wd, wa = 1 - fx - wc, shade = vignette[i], to = i * 3, pixel = i * 4;
        const oldRed = back[p] * wa + back[p + 3] * wb + back[q] * wc + back[q + 3] * wd;
        const oldGreen = back[p + 1] * wa + back[p + 4] * wb + back[q + 1] * wc + back[q + 4] * wd;
        const oldBlue = back[p + 2] * wa + back[p + 5] * wb + back[q + 2] * wc + back[q + 5] * wd;
        if (rings) {
          if (red < oldRed * .9) red = oldRed * .9;
          if (green < oldGreen * .9) green = oldGreen * .9;
          if (blue < oldBlue * .9) blue = oldBlue * .9;
        } else if (oil) {
          red += (oldRed - red) * keep; green += (oldGreen - green) * keep; blue += (oldBlue - blue) * keep;
        } else {
          if (oldRed * hold > red) red += (oldRed * hold - red) * keep;
          if (oldGreen * hold > green) green += (oldGreen * hold - green) * keep;
          if (oldBlue * hold > blue) blue += (oldBlue * hold - blue) * keep;
        }
        red = red > 1 ? 1 : red; green = green > 1 ? 1 : green; blue = blue > 1 ? 1 : blue;
        front[to] = red; front[to + 1] = green; front[to + 2] = blue;
        out[pixel] = red * shade; out[pixel + 1] = green * shade; out[pixel + 2] = blue * shade; out[pixel + 3] = 255;
      }
    }
  }
}

export interface PsychoRequest {
  /** Pictures to compute before answering; more than one only for a still image. */
  steps: number;
  /** Music time of each step. */
  seconds: number;
  spectrum: number[];
  scene: PsychoScene;
  intensity: number;
  width: number;
  height: number;
  palette: PsychoPalette;
  /** A buffer the screen has finished with. */
  pixels?: ArrayBuffer;
}
export interface PsychoPicture { width: number; height: number; pixels: ArrayBuffer; ms: number; }

/** Everything one visualizer remembers between pictures. */
export class PsychoSession {
  private engine = new PsychoEngine();
  private listener = new PsychoListener();
  private shown: PsychoPalette | null = null;
  private wanted = "";

  compute(request: PsychoRequest): PsychoPicture {
    const started = performance.now(), { width, height } = request, size = width * height * 4;
    const pixels = request.pixels?.byteLength === size ? request.pixels : new ArrayBuffer(size);
    this.engine.resize(width, height);
    const out = new Uint8ClampedArray(pixels), steps = Math.max(1, Math.min(24, request.steps));
    for (let step = 0; step < steps; step++) {
      this.recolour(request.palette, steps > 1 ? 1 : request.seconds);
      this.listener.listen(request.spectrum, request.seconds, request.intensity);
      this.engine.render(out, request.scene, this.listener, request.intensity);
    }
    return { width, height, pixels, ms: (performance.now() - started) / steps };
  }
  /** The next cover arrives over about a second instead of cutting. */
  private recolour(palette: PsychoPalette, seconds: number) {
    const key = JSON.stringify(palette);
    if (this.shown && this.wanted === key) return;
    let far = 0;
    const share = this.shown ? Math.min(1, seconds * 3) : 1, shown = this.shown ?? palette;
    const next = palette.map((colour, i) => colour.map((value, j) => {
      far = Math.max(far, Math.abs(value - shown[i][j])); return shown[i][j] + (value - shown[i][j]) * share;
    })) as PsychoPalette;
    if (share >= 1 || far < .01) { this.shown = palette; this.wanted = key; } else this.shown = next;
    this.engine.paint(this.shown);
  }
}
