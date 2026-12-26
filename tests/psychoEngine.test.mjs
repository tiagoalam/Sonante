import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import * as engine from "../src/utils/psychoEngine.ts";
import { paletteFromPixels, paletteFromText } from "../src/utils/psychoPalette.ts";
import { PSYCHO_SCENES, psychoPictureSize } from "../src/utils/psychoScene.ts";

const { PsychoSession, PsychoListener, PSYCHO_PULSE_SECONDS } = engine;
const palette = paletteFromText("Album");
const music = (bass, rest = .45) => Array.from({ length: 48 }, (_, band) => band < 12 ? bass : rest);
const request = (scene, extra = {}) => ({ steps: 1, seconds: 1 / 30, spectrum: music(.7), scene, intensity: 1, width: 64, height: 36, palette, ...extra });

test("the four scenes fill every point, differ from each other and move with the music", () => {
  const pictures = PSYCHO_SCENES.map(scene => {
    const session = new PsychoSession();
    const first = new Uint8ClampedArray(session.compute(request(scene, { steps: 20, seconds: .05 })).pixels).slice();
    assert.ok(first.every((value, i) => i % 4 !== 3 || value === 255));
    const colours = new Set(); for (let i = 0; i < first.length; i += 4) colours.add((first[i] >> 4) << 8 | (first[i + 1] >> 4) << 4 | first[i + 2] >> 4);
    assert.ok(colours.size > 20, `${scene} is a picture, not a flat colour`);
    const next = new Uint8ClampedArray(session.compute(request(scene)).pixels);
    assert.ok(next.some((value, i) => Math.abs(value - first[i]) > 8), `${scene} moves`);
    return first;
  });
  for (let a = 0; a < 4; a++) for (let b = a + 1; b < 4; b++) assert.ok(pictures[a].some((value, i) => Math.abs(value - pictures[b][i]) > 60));
});

test("damaged or missing measurements never reach the picture", () => {
  for (const scene of PSYCHO_SCENES) for (const spectrum of [[], [NaN, Infinity, -4, 9], Array(48).fill(NaN)]) {
    const session = new PsychoSession();
    for (const seconds of [NaN, -1, 60]) session.compute(request(scene, { spectrum, seconds }));
    const out = new Uint8ClampedArray(session.compute(request(scene, { spectrum })).pixels);
    assert.ok(out.some(value => value > 0 && value < 255));
  }
});

test("a change of detail keeps the trail and buffers of another size are not reused", () => {
  const session = new PsychoSession(), sum = pixels => new Uint8Array(pixels).reduce((total, value) => total + value, 0) / pixels.byteLength;
  let picture; for (let i = 0; i < 30; i++) picture = session.compute(request("mandala"));
  const before = sum(picture.pixels), bigger = session.compute(request("mandala", { width: 96, height: 54, pixels: picture.pixels }));
  assert.equal(bigger.pixels.byteLength, 96 * 54 * 4);
  assert.ok(Math.abs(sum(bigger.pixels) - before) < before * .15);
  assert.equal(session.compute(request("mandala", { width: 96, height: 54, pixels: bigger.pixels })).pixels, bigger.pixels);
});

test("no more than three pulses a second, whatever the rhythm", () => {
  for (const beats of [2, 5, 8, 12]) {
    const listener = new PsychoListener(); let pulses = 0, before = 0;
    for (let i = 0; i < 600; i++) {
      listener.listen(music(i / 60 * beats % 1 < .4 ? .95 : .1), 1 / 60, 1.5);
      if (listener.drive.beat > before) pulses++; before = listener.drive.beat;
    }
    assert.ok(pulses <= 30 && pulses > 5, `${beats}/s gave ${pulses} pulses in 10 s`);
    assert.ok(PSYCHO_PULSE_SECONDS > 1 / 3);
  }
});

// WCAG 2.3.1: a flash is a pair of opposite changes of 10% of relative luminance with
// the darker side below 0.8; no quarter of the picture may flash over three times a second.
test("even a strobe at full intensity never flashes a quarter of the picture more than three times a second", () => {
  const width = 48, height = 28, fps = 30, seconds = 6, points = width * height;
  const linear = Float64Array.from({ length: 256 }, (_, i) => i / 255 <= .04045 ? i / 255 / 12.92 : ((i / 255 + .055) / 1.055) ** 2.4);
  const strong = [[.02, .02, .05], [.9, .2, .2], [.9, .9, .3], [1, 1, 1]];
  for (const scene of PSYCHO_SCENES) for (const beats of [0, 4, 7.5]) for (const intensity of [1, 1.5]) {
    const session = new PsychoSession(), low = new Float64Array(points).fill(1), high = new Float64Array(points), way = new Int8Array(points);
    const flashes = Array.from({ length: points }, () => []);
    for (let frame = -60; frame < fps * seconds; frame++) {
      const loud = beats ? (frame + 60) / fps * beats % 1 < .5 ? 1 : 0 : .8;
      const out = new Uint8ClampedArray(session.compute(request(scene, { width, height, palette: strong, intensity, spectrum: Array(48).fill(loud) })).pixels);
      if (frame < 0) continue;
      for (let i = 0; i < points; i++) {
        const light = .2126 * linear[out[i * 4]] + .7152 * linear[out[i * 4 + 1]] + .0722 * linear[out[i * 4 + 2]];
        low[i] = Math.min(low[i], light); high[i] = Math.max(high[i], light);
        if (way[i] <= 0 && light - low[i] >= .1 && low[i] < .8) { way[i] = 1; high[i] = light; flashes[i].push(frame); }
        else if (way[i] >= 0 && high[i] - light >= .1 && light < .8) { way[i] = -1; low[i] = light; }
      }
    }
    for (let from = 0; from <= fps * (seconds - 1); from += 5) {
      const share = flashes.filter(frames => frames.filter(frame => frame >= from && frame < from + fps).length > 3).length / points;
      assert.ok(share < .25, `${scene}, ${beats}/s, ${intensity}: ${Math.round(share * 100)}% of the picture`);
    }
  }
});

test("a new cover changes the colours gradually", () => {
  const session = new PsychoSession(), red = [[.1, 0, 0], [.6, 0, 0], [.7, 0, 0], [.9, 0, 0]], blue = red.map(([value]) => [0, 0, value]);
  const share = extra => { const out = new Uint8ClampedArray(session.compute(request("oil", extra)).pixels); let r = 0, b = 0; for (let i = 0; i < out.length; i += 4) { r += out[i]; b += out[i + 2]; } return b / (r + b); };
  for (let i = 0; i < 20; i++) share({ palette: red });
  const first = share({ palette: blue }); let last = first; for (let i = 0; i < 90; i++) last = share({ palette: blue });
  assert.ok(first < .2 && last > .98, `${first} -> ${last}`);
});

test("cover colours: a dark ground, the two main hues and a highlight; grey stays grey", () => {
  const pixels = groups => groups.flatMap(([count, ...rgb]) => Array.from({ length: count }, () => [...rgb, 255]).flat());
  const light = ([r, g, b]) => .2126 * r + .7152 * g + .0722 * b;
  const [dark, first, second, bright] = paletteFromPixels(pixels([[500, 200, 30, 30], [300, 20, 60, 210], [200, 250, 250, 250]]));
  assert.ok(first[0] > first[2] * 2 && second[2] > second[0] * 1.5, "red cover with blue");
  assert.ok(light(dark) < .06 && light(bright) > light(dark) + .4);
  for (const colour of paletteFromPixels(pixels([[600, 30, 30, 30], [400, 210, 210, 210]]))) assert.ok(Math.max(...colour) - Math.min(...colour) < .05);
  assert.equal(paletteFromPixels([]), null);
  assert.equal(paletteFromPixels([255, 0, 0, 0]), null, "transparent");
  for (const one of [paletteFromText(""), paletteFromText("A"), paletteFromPixels(pixels([[9, 0, 200, 0]]))]) assert.ok(one.flat().every(value => value >= 0 && value <= 1));
  assert.deepEqual(paletteFromText("Album"), palette); assert.notDeepEqual(paletteFromText("Other"), palette);
});

test("the picture keeps the proportions of the stage and a bounded number of points", () => {
  assert.deepEqual(psychoPictureSize(3840, 2160, 512), { width: 512, height: 288 });
  const tall = psychoPictureSize(400, 900, 336); assert.ok(tall.width * tall.height <= 336 * 336 * .76 && Math.abs(tall.width / tall.height - 4 / 9) < .01);
  assert.deepEqual(psychoPictureSize(100, 60, 512), { width: 100, height: 60 });
  assert.deepEqual(psychoPictureSize(NaN, 0, 512), { width: 2, height: 2 });
});

const source = readFileSync(new URL("../src/utils/psychoPainter.ts", import.meta.url), "utf8").replace("import.meta.url", '"file:///"');
const painterModule = {};
new Function("require", "exports", ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText)(() => engine, painterModule);
const { createPsychoPainter } = painterModule;

test("the worker answers one request at a time; without it the picture is still made", async () => {
  const done = [], messages = []; let worker;
  const painter = createPsychoPainter(picture => done.push(picture), () => worker = { postMessage: (message, transfer) => messages.push([message, transfer]), terminate() { this.ended = true; } });
  const pixels = new ArrayBuffer(64 * 36 * 4);
  assert.equal(painter.ask(request("oil", { pixels })), true); assert.equal(painter.busy, true); assert.equal(painter.ask(request("oil")), false);
  assert.equal(messages.length, 1); assert.deepEqual(messages[0][1], [pixels], "the buffer travels instead of being copied");
  worker.onmessage({ data: { width: 64, height: 36, pixels, ms: 1 } }); assert.equal(done.length, 1); assert.equal(painter.busy, false);
  painter.ask(request("oil")); worker.onerror({}); assert.equal(worker.ended, true); assert.equal(painter.separate, false);
  await new Promise(resolve => setTimeout(resolve, 60)); assert.equal(done.length, 2); assert.equal(done[1].pixels.byteLength, 64 * 36 * 4);
  painter.ask(request("oil")); painter.dispose(); await new Promise(resolve => setTimeout(resolve, 60)); assert.equal(done.length, 2, "nothing after leaving the screen");

  const refused = createPsychoPainter(picture => done.push(picture), () => { throw new Error("blocked"); });
  assert.equal(refused.separate, false); refused.ask(request("tunnel")); await new Promise(resolve => setTimeout(resolve, 60)); assert.equal(done.length, 3);
});
