#!/usr/bin/env python3
"""The equalizer route with the distributed mpd-eq and CamillaDSP and the application's
configuration, beside the same route as 0.9.6 wrote it: from a file to the equalizer's pipe,
and through CamillaDSP to a file in the place of PipeWire. Opens no audio device.

Needs cargo."""
import json
import math
import os
import random
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time
import wave
from array import array
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import direct  # noqa: E402
import engine  # noqa: E402

RATES = (44100, 48000, 88200, 96000, 176400, 192000)
TONES = (100, 1000, 5000, 10000, 15000, 16000, 17000, 18000, 19000, 20000)
RESAMPLER = re.compile(r'\nresampler \{\n    plugin "soxr"\n    quality "high"\n\}\n')
FULL = (1 << 23) - 1


def engine_of_096(conf):
    """The equalizer's output as 0.9.6 wrote it: 32-bit integers, MPD's default converter."""
    changed = RESAMPLER.sub("", conf).replace('format "48000:f:2"', 'format "48000:32:2"')
    if changed == conf or "48000:f:2" in changed:
        raise RuntimeError("the application's configuration is not the expected one")
    return changed


VARIANTS = (("0.9.6", engine_of_096, "i"), ("0.9.7", None, "f"))


def write(path, rate, left):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(3)
        w.setframerate(rate)
        frames = bytearray()
        for value in left:
            sample = (max(-FULL - 1, min(FULL, value)) & 0xFFFFFF).to_bytes(3, "little")
            frames += sample + sample
        w.writeframes(bytes(frames))


def tones(rate, seconds, frequencies, amplitude):
    steps = [2 * math.pi * f / rate for f in frequencies]
    return [int(FULL * amplitude * sum(math.sin(step * n) for step in steps)) for n in range(int(rate * seconds))]


class Pipe:
    """The consumer of a pipe of stereo 32-bit frames: the equalizer's, or CamillaDSP's
    output. `paced` takes it at 48 kHz, as a sound device would."""

    def __init__(self, path, paced=False):
        self.data, self.first_sound, self.closing = bytearray(), None, False
        self.paced = paced
        self.fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
        self.thread = threading.Thread(target=self.read, daemon=True)
        self.thread.start()

    def read(self):
        began = None
        while not self.closing:
            if began is not None and self.paced:
                time.sleep(max(0, began + len(self.data) / (48000 * 8) - time.monotonic()))
            try:
                chunk = os.read(self.fd, 4096 if self.paced else 1 << 16)
            except BlockingIOError:
                chunk = b""
            if not chunk:
                time.sleep(0.002)
                continue
            if self.first_sound is None and chunk.strip(b"\0"):
                self.first_sound = time.monotonic()
            if began is None:
                began = time.monotonic()
            self.data += chunk

    def close(self):
        self.closing = True
        self.thread.join()
        os.close(self.fd)


def cpu_seconds(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def stereo(data, kind):
    """(left, right) of raw stereo samples, as a fraction of full scale, silence trimmed."""
    got = array(kind, bytes(data[:len(data) // 8 * 8]))
    scale = 1 if kind == "f" else 2**31
    left, right = got[0::2], got[1::2]
    first = next((i for i, v in enumerate(left) if v), None)
    if first is None:
        return [], []
    last = len(left) - next(i for i, v in enumerate(reversed(left)) if v)
    return [v / scale for v in left[first:last]], [v / scale for v in right[first:last]]


def play(work, exporter, music, name, variant, number):
    _, edit, kind = variant
    player = engine.Engine(work / f"e{number}", music, exporter, "mpd-eq", edit=edit, eq=True)
    pipe = Pipe(player.pipe)
    uris = player.library()
    player.command("clear")
    player.command(f'add "{uris[name]}"')
    used = cpu_seconds(player.process.pid)
    started = time.monotonic()
    player.command("play")
    player.wait(lambda: player.status()["state"] == "stop", 60)
    used = cpu_seconds(player.process.pid) - used
    time.sleep(1)
    error = player.status().get("error")
    player.close()
    pipe.close()
    if error:
        raise RuntimeError(error)
    left, right = stereo(pipe.data, kind)
    return left, left == right, used, pipe.first_sound - started


def through_camilla(work, exporter, music, name, variant, number, preset, volume=100, pause=False):
    """File → mpd-eq → pipe → CamillaDSP with the application's configuration → file."""
    label, edit, _ = variant
    player = engine.Engine(work / f"d{number}", music, exporter, "mpd-eq", edit=edit, eq=True, preset=preset)
    config_path = player.root / "camilla.json"
    config = json.loads(config_path.read_text())
    if label == "0.9.6":
        config["devices"]["capture"]["format"] = "S32_LE"
    config_path.write_text(json.dumps(config))
    env = engine.private_env(player.root)
    env["LD_LIBRARY_PATH"] = str(engine.RUNTIME / "lib" / "camilla")
    output = player.root / "dsp-out.raw"
    os.mkfifo(output, 0o600)
    sink = Pipe(output, paced=True)  # holds the engine to real time, as the sound card does
    uris = player.library()
    player.command("clear")
    player.command(f'add "{uris[name]}"')
    player.command(f"setvol {volume}")
    with open(player.root / "camilla.log", "w") as log:
        dsp = subprocess.Popen([str(engine.RUNTIME / "camilladsp"), str(config_path)],
                               env=env, stdout=log, stderr=log)
        try:
            time.sleep(0.3)
            player.command("play")
            if pause:
                time.sleep(1.2)
                player.command("pause 1")
                time.sleep(1.5)
                player.command("pause 0")
            player.wait(lambda: player.status()["state"] == "stop", 60)
            time.sleep(2)
            status = player.status()
            marker = player.pipe.with_name("continuity.state").read_bytes()
        finally:
            player.close()
            try:
                dsp.wait(5)
            except subprocess.TimeoutExpired:
                dsp.send_signal(signal.SIGINT)
                dsp.wait(10)
            time.sleep(0.2)
            sink.close()
    if status.get("error") or marker:
        raise RuntimeError(f"{status.get('error')} {marker}")
    if not sink.data:
        raise RuntimeError("CamillaDSP wrote nothing: " + (player.root / "camilla.log").read_text())
    return stereo(sink.data, "f")[0]


def guarded(work, exporter, music, name, variant, number, stall=False):
    """What the engine reports: its error and the continuity marker."""
    _, edit, _ = variant
    player = engine.Engine(work / f"g{number}", music, exporter, "mpd-eq", edit=edit, eq=True)
    pipe = Pipe(player.pipe, paced=True)
    uris = player.library()
    player.command("clear")
    player.command(f'add "{uris[name]}"')
    player.command("play")
    if stall:  # the consumer stays open and stops reading
        time.sleep(1)
        pipe.closing = True
        pipe.thread.join()
        pipe.thread = threading.Thread(target=lambda: None)
        pipe.thread.start()
    end = time.monotonic() + 30
    marker_file = player.pipe.with_name("continuity.state")
    while time.monotonic() < end:
        status = player.status()
        if status.get("error") or marker_file.read_bytes() or status["state"] == "stop":
            break
        time.sleep(0.1)
    time.sleep(0.5)
    error = player.status().get("error", "")
    refused = re.findall(r"SONANTE_EQ_[A-Z_]+", "".join(f.read_text(errors="replace") for f in player.root.rglob("*.log")) + error)
    marker = marker_file.read_bytes()
    player.close()
    pipe.close()
    heard = any(pipe.data) and name.startswith("dop")
    return refused[-1] if refused else error, bool(marker), heard


def dsd_tone(path, seconds, frequency, amplitude):
    """A DSF of a sine, by a second-order sigma-delta modulator."""
    blocks = int(seconds * direct.DSD64 / 8) // 4096
    step = 2 * math.pi * frequency / direct.DSD64
    first = second = 0.0
    out = 1.0
    data = bytearray()
    byte = 0
    for n in range(blocks * 4096 * 8):
        first += amplitude * math.sin(step * n) - out
        second += first - out
        out = 1.0 if second >= 0 else -1.0
        byte = (byte << 1 | (out > 0)) & 0xFF
        if n & 7 == 7:
            data.append(byte)
    direct.make_dsf(path, [bytes(data), bytes(data)])


def dop_marked(path):
    """24-bit PCM at 176.4 kHz carrying DoP markers."""
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(3)
        w.setframerate(176400)
        w.writeframes(b"".join(bytes((0x69, 0x69, 0x05 if n % 2 == 0 else 0xFA)) * 2 for n in range(176400 * 2)))


def rms(values):
    return math.sqrt(sum(v * v for v in values) / len(values)) if values else 0.0


def fit(samples, frequencies):
    """Amplitude of each tone over a whole second from the middle, and what is left."""
    n = 48000
    start = max(0, (len(samples) - n) // 2)
    window = samples[start:start + n]
    rest = list(window)
    levels = []
    for f in frequencies:
        step = 2 * math.pi * f / 48000
        sine = [math.sin(step * i) for i in range(n)]
        cosine = [math.cos(step * i) for i in range(n)]
        a = 2 / n * sum(v * s for v, s in zip(window, sine))
        b = 2 / n * sum(v * c for v, c in zip(window, cosine))
        levels.append(math.hypot(a, b))
        rest = [r - a * s - b * c for r, s, c in zip(rest, sine, cosine)]
    return levels, math.sqrt(sum(v * v for v in rest) / n)


def db(value):
    return 20 * math.log10(value) if value > 0 else -999.0


def main():
    exporter = engine.exporter_binary()
    failed = []
    number = 0
    with tempfile.TemporaryDirectory(prefix="sa-") as temp:
        work, music = Path(temp), Path(temp) / "music"
        music.mkdir()
        amplitude = 0.08
        for rate in RATES:
            write(music / f"tones-{rate}.wav", rate, tones(rate, 3, TONES, amplitude))
        ultrasonic = {88200: (30000, 40000), 96000: (30000, 40000), 176400: (30000, 60000),
                      192000: (30000, 60000)}
        for rate, frequencies in ultrasonic.items():
            write(music / f"above-{rate}.wav", rate, tones(rate, 3, frequencies, 0.2))
        # The loudest material: full-scale noise clipped hard, as a loud master is, and a
        # sine whose peaks fall between the samples.
        r = random.Random(1)
        write(music / "loud-44100.wav", 44100,
              [max(-FULL, min(FULL, int(r.gauss(0, FULL * 0.7)))) for _ in range(44100 * 3)])
        write(music / "between-44100.wav", 44100,
              [int(FULL * math.sqrt(2) * math.sin(math.pi / 2 * n + math.pi / 4)) for n in range(44100 * 3)])
        # A loud master: pink-ish noise pushed 6 dB into a hard limit.
        state = [0.0] * 3
        pink = []
        for _ in range(44100 * 6):
            white = r.gauss(0, 1)
            for index, (pole, gain) in enumerate(((0.99765, 0.0990460), (0.96300, 0.2965164), (0.57000, 1.0526913))):
                state[index] = pole * state[index] + white * gain
            pink.append(sum(state) + white * 0.1848)
        top = sorted(map(abs, pink))[len(pink) * 98 // 100]
        write(music / "master-44100.wav", 44100, [max(-FULL, min(FULL, int(v / top * 2 * FULL))) for v in pink])
        write(music / "quiet-44100.wav", 44100, [max(-FULL, min(FULL, int(v / top / 4 * FULL))) for v in pink])
        # The same material 6 dB down, where nothing can clip.
        for name in ("loud", "master", "between"):
            with wave.open(str(music / f"{name}-44100.wav")) as w:
                raw = w.readframes(w.getnframes())
            write(music / f"down{name}-44100.wav", 44100,
                  [int.from_bytes(raw[i:i + 3], "little", signed=True) // 2 for i in range(0, len(raw), 6)])
        dsd_tone(music / "dsd.dsf", 3, 1000, 0.4)
        write(music / "tone-44100.wav", 44100, tones(44100, 3, (1000,), 0.25))
        write(music / "long-48000.wav", 48000, tones(48000, 12, (1000,), 0.1))
        dop_marked(music / "dop.wav")

        print("== at CamillaDSP's input: level in dB against the source, at "
              + ", ".join(str(f) for f in TONES) + " Hz")
        for variant in VARIANTS:
            label = variant[0]
            for rate in RATES:
                number += 1
                out, equal, cpu, delay = play(work, exporter, music, f"tones-{rate}.wav", variant, number)
                levels, rest = fit(out, TONES)
                response = [db(level / amplitude) for level in levels]
                print(f"{label} {rate:6} {' '.join(f'{v:6.2f}' for v in response)} | rest {db(rest):7.1f} dBFS | "
                      f"channels {'equal' if equal else 'DIFFERENT'} | cpu {cpu:.2f} s | sound after {delay * 1000:.0f} ms")
                if label == "0.9.7" and (max(abs(v) for v in response) > 0.1 or not equal):
                    failed.append(f"response {rate}")
            for rate in ultrasonic:
                number += 1
                out = play(work, exporter, music, f"above-{rate}.wav", variant, number)[0]
                print(f"{label} {rate:6} tones above 24 kHz come out at {db(rms(out[len(out) // 2 - 24000:len(out) // 2 + 24000])):7.1f} dBFS rms (source -11.0)")

        print("== peaks at CamillaDSP's input")
        for name in ("loud", "master", "between"):
            for variant in VARIANTS:
                number += 1
                out = play(work, exporter, music, f"{name}-44100.wav", variant, number)[0]
                number += 1
                down = play(work, exporter, music, f"down{name}-44100.wav", variant, number)[0]
                peak, whole = db(max(map(abs, out))), db(max(map(abs, down))) + 6.0206
                over = sum(abs(v) > 1 for v in out) * 100 / len(out)
                print(f"{variant[0]} {name:8} peak {peak:+6.2f} dBFS (whole: {whole:+6.2f}); {over:.3f}% above 0 dBFS")
                if variant[0] == "0.9.7" and abs(peak - whole) > 0.01:
                    failed.append(f"peak {name}")

        print("== at CamillaDSP's output (file in the place of PipeWire)")
        cases = [(name, preset, {}) for preset in ("flat", "style_bass_v1")
                 for name in ("tone-44100.wav", "dsd.dsf", "quiet-44100.wav", "tones-44100.wav", "tones-192000.wav",
                              "master-44100.wav", "between-44100.wav")]
        cases += [("quiet-44100.wav", "flat", {"volume": 50}), ("quiet-44100.wav", "flat", {"volume": 0}),
                  ("quiet-44100.wav", "flat", {"pause": True}), ("tone-44100.wav", "flat", {"volume": 50})]
        for name, preset, extra in cases:
            results = []
            for variant in VARIANTS:
                number += 1
                out = through_camilla(work, exporter, music, name, variant, number, preset, **extra)
                middle = out[len(out) // 8:len(out) * 7 // 8]
                sounding = sum(v != 0 for v in out) / 48000
                results.append((db(max(map(abs, out), default=0)), db(rms(middle)), sounding,
                                sum(abs(v) > 1 for v in out) * 100 / max(1, len(out))))
            (p0, l0, s0, o0), (p1, l1, s1, o1) = results
            print(f"{preset:13} {name:18} {extra or ''!s:16} peak {p0:+7.2f} → {p1:+7.2f} | rms {l0:7.2f} → {l1:7.2f} | "
                  f"{s0:.3f} → {s1:.3f} s | above 0 dBFS {o0:.3f} → {o1:.3f}%")
            # A tone far below the converter's limit comes out as loud as before. Pink noise
            # and the tone sets gain what was missing above 17 kHz; hot masters also what
            # was cut before.
            if name in ("tone-44100.wav", "dsd.dsf") and (abs(l1 - l0) > 0.01 or abs(p1 - p0) > 0.1):
                failed.append(f"level {preset} {name} {extra}")
            if abs(s1 - s0) > 0.05:
                failed.append(f"duration {preset} {name} {extra}")
        print("== guards")
        for name, stall, expected in (("dop.wav", False, "SONANTE_EQ_DOP_UNSUPPORTED"),
                                      ("long-48000.wav", True, None)):
            seen = []
            for variant in VARIANTS:
                number += 1
                seen.append(guarded(work, exporter, music, name, variant, number, stall))
                error, marker, heard = seen[-1]
                print(f"{variant[0]} {name:16} {'consumer stops reading' if stall else '':22} error {error or '-'} | "
                      f"continuity warning {'yes' if marker else 'no'}" + (" | SOUND PASSED" if heard else ""))
            if seen[0] != seen[1] or (expected and seen[1][0] != expected) or seen[1][2]:
                failed.append(f"guard {name}")
            if stall and not seen[1][1] and not seen[1][0]:
                failed.append("no continuity warning")
    print(f"failed: {failed}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
