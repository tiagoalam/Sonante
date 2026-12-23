#!/usr/bin/env python3
"""Measures the headphone level with the real CamillaDSP and synthetic signals.

A private PipeWire with only a null sink: no session manager, no ALSA, no sound card.
Usage: python3 -I headphone_level_probe.py TEST_BINARY SECONDS sine|dense|trial-light|trial-bass
       headphone_level_probe.py TEST_BINARY PORT bridge   (HTTP on 127.0.0.1 for the screens)
The test binary is built with --features homologation-package and sits in a folder that also
holds target/sonante-homologation-runtime, so the same trust checks of the app apply.
"""
import urllib.parse
import threading
import signal
import itertools
import http.server
import array, json, math, os, random, shutil, subprocess, sys, tempfile, time

CONF = """context.properties = { core.daemon = true core.name = sonante-eq-isolated support.dbus = false default.clock.rate = 48000 }
context.spa-libs = { audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }
context.modules = [ { name = libpipewire-module-protocol-native } { name = libpipewire-module-client-node } { name = libpipewire-module-adapter }
 { name = libpipewire-module-link-factory } { name = libpipewire-module-metadata } { name = libpipewire-module-access args = { access.force = unrestricted } } { name = libpipewire-module-spa-node-factory } ]
context.objects = [
 { factory = metadata args = { metadata.name = default } }
 { factory = spa-node-factory args = { factory.name = support.node.driver node.name = Dummy-Driver priority.driver = 20000 } }
 { factory = adapter args = { factory.name = support.null-audio-sink node.name = nullsink media.class = Audio/Sink audio.rate = 48000 audio.position = [ FL FR ]
   object.linger = true adapter.auto-port-config = { mode = dsp monitor = true position = preserve } } } ]
"""
FULL = 2147483647


def band(i, kind="peak", hz=1000.0, gain=0.0, q=1.0):
    return {"id": f"b{i}", "enabled": gain != 0, "filter_type": kind, "frequency_hz": hz, "gain_db": gain, "q": q}


def sine():
    """1 kHz at full scale into a +6 dB filter: +3 dB over at the start, so all four steps."""
    return [int(FULL * 0.9999 * math.sin(2 * math.pi * i / 48)) for i in range(48000)], [band(0, gain=6.0)]


def dense():
    """Loud, compressed music-like noise: pink, driven hard and flattened at full scale."""
    rng, rows, out = random.Random(7), [0.0] * 14, []
    for i in range(48000 * 8):
        rows[min(13, (i & -i).bit_length() - 1 if i else 13)] = rng.gauss(0, 1)
        out.append(math.tanh(0.45 * (sum(rows) + rng.gauss(0, 1))) * (0.75 + 0.25 * math.sin(2 * math.pi * i / 24000)))
    top = max(map(abs, out))
    return [int(FULL * 0.9999 * v / top) for v in out], [band(0, "low_shelf", 105, 5.5, 0.7), band(1, hz=190, gain=-2.5, q=0.9),
        band(2, hz=1300, gain=-2.0, q=1.6), band(3, hz=3200, gain=4.5, q=2.0), band(4, hz=5600, gain=-3.5, q=3.0), band(5, "high_shelf", 10000, 3.0, 0.7)]


def song(bass):
    """Pink noise with less treble, and more or less bass: two very different songs."""
    pcm, bands = dense()
    rng, low, out = random.Random(9), 0.0, []
    smooth = 0.0
    for v in pcm:
        smooth += 0.35 * (v / FULL - smooth)
        low += 0.008 * (rng.gauss(0, 1) - low)
        out.append(0.35 * smooth + bass * low)
    # Records have next to nothing under 35 Hz: two passes of a second-order high-pass.
    w = 2 * math.pi * 35 / 48000
    alpha, c = math.sin(w) / 1.4142, math.cos(w)
    for _ in range(2):
        m0 = m1 = 0.0
        for i, v in enumerate(out):
            y = (1 + c) / 2 / (1 + alpha) * v + m0
            m0, m1 = -(1 + c) / (1 + alpha) * v + 2 * c / (1 + alpha) * y + m1, (1 + c) / 2 / (1 + alpha) * v - (1 - alpha) / (1 + alpha) * y
            out[i] = y
    top = max(map(abs, out))
    return [int(FULL * 0.9 * v / top) for v in out], bands


def loudness(x):
    """ITU-R BS.1770 at 48 kHz, without gating: the signal is steady."""
    for b0, b1, b2, a1, a2 in ((1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585), (1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621)):
        m0 = m1 = 0.0
        out = []
        for v in x:
            y = b0 * v + m0
            m0, m1 = b1 * v - a1 * y + m1, b2 * v - a2 * y
            out.append(y)
        x = out
    x = x[9600:]
    return 10 * math.log10(sum(v * v for v in x) / len(x) * 2) - 0.691


def compare_sides(left, levels, average):
    """Every silence is a change of sound; between them, the loudness of each side."""
    quiet = [max(map(abs, left[i:i + 48])) < 0.004 for i in range(0, len(left) - 48, 48)]
    gaps, start = [], None
    for i, q in enumerate(quiet + [False]):
        if q and start is None: start = i
        if not q and start is not None:
            if i - start > 50 and start > 0: gaps.append((start, i))
            start = None
    print("  silence of each change, ms:", [b - a for a, b in gaps])
    sides = [loudness(left[(gaps[n][1] + 100) * 48:(gaps[n + 1][0] - 100) * 48]) for n in range(4)]
    print("  loudness of 1, 2, 1, 2, LUFS:", [round(v, 2) for v in sides], "peak", round(max(map(abs, left[gaps[0][1] * 48:gaps[4][0] * 48])), 3))
    error = (sides[0] + sides[2] - sides[1] - sides[3]) / 2
    print(f"  difference between the sides {error:+.2f} dB; it would be {error - (levels[0] - levels[1]) + (average[0] - average[1]):+.2f} dB with the average music, {error - (levels[0] - levels[1]):+.2f} dB with no matching")


def main():
    binary, seconds, kind = sys.argv[1:4]
    root = tempfile.mkdtemp(dir="/tmp", prefix="seq-")
    os.chmod(root, 0o700)
    env = {k: v for k, v in os.environ.items() if k not in ("DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER", "PIPEWIRE_REMOTE")}
    env.update(XDG_RUNTIME_DIR=root, PIPEWIRE_RUNTIME_DIR=root)
    with open(f"{root}/pw.conf", "w") as f:
        f.write(CONF)
    server = subprocess.Popen(["pipewire", "-c", f"{root}/pw.conf"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env["PIPEWIRE_REMOTE"] = "sonante-eq-isolated"
    recorder = None
    try:
        time.sleep(1)
        subprocess.run(["pw-metadata", "0", "default.audio.sink", '{"name":"nullsink"}'], env=env, check=True, stdout=subprocess.DEVNULL)
        samples, bands = sine() if kind == "sine" else song(4.0 if kind == "trial-bass" else 0.0) if kind.startswith("trial") else dense()
        pcm = array.array("i")
        for v in samples:
            pcm.append(v); pcm.append(v)
        with open(f"{root}/in.raw", "wb") as f:
            f.write(pcm.tobytes())
        bands += [band(i) for i in range(len(bands), 10)]
        with open(f"{root}/preset.json", "w") as f:
            json.dump({"id": "hp-probe", "name": "Probe", "preamp_db": 0.0, "bands": bands}, f)
        env.update(SONANTE_EQ_TEST_ROOT=root, SONANTE_LEVEL_SECONDS=seconds)
        if kind == "bridge":
            return bridge(binary, env, int(seconds)) or 0
        probe = subprocess.Popen([binary, "isolated_headphone_trial_probe" if kind.startswith("trial") else "isolated_headphone_level_probe", "--ignored", "--nocapture"], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        while probe.poll() is None and not os.path.exists(f"{root}/playing"):
            time.sleep(0.05)
        if probe.poll() is None:
            recorder = subprocess.Popen(["pw-record", "--raw", "--rate", "48000", "--channels", "2", "--format", "f32", "-P", '{ node.name = rec node.autoconnect = false }', f"{root}/out.raw"], env=env, stderr=subprocess.DEVNULL)
            time.sleep(0.4)
            nodes = json.loads(subprocess.run(["pw-dump", "-N"], env=env, capture_output=True).stdout)
            node = next(str(n["id"]) for n in nodes if n.get("info", {}).get("props", {}).get("node.name") == "rec" and n["type"].endswith("Node"))
            # Without a session manager the ports are configured by hand.
            subprocess.run(["pw-cli", "set-param", node, "PortConfig", "{ direction = Input mode = dsp format = { mediaType = audio mediaSubtype = raw format = F32P rate = 48000 channels = 2 position = [ FL FR ] } }"], env=env, stdout=subprocess.DEVNULL)
            time.sleep(0.1)
            for channel in ("FL", "FR"):
                subprocess.run(["pw-link", f"nullsink:monitor_{channel}", f"rec:input_{channel}"], env=env)
        if kind.startswith("trial"):
            while probe.poll() is None and not os.path.exists(f"{root}/unplug"):
                time.sleep(0.05)
            if probe.poll() is None:
                recorder.terminate(); recorder.wait()
                subprocess.run(["pw-cli", "destroy", "nullsink"], env=env, stdout=subprocess.DEVNULL)
        log = probe.communicate(timeout=int(seconds) + 30)[0]
        if not os.path.exists(f"{root}/level.json"):
            print(log[-3000:]); return 1
        with open(f"{root}/level.json") as f:
            result = json.load(f)
        print(kind, json.dumps({k: v for k, v in result.items() if k != "steps"}))
        for step in result.get("steps", []):
            print(f"  {step['at']:6.2f} s  {step['level_db']:.2f} dB")
        if recorder:
            recorder.terminate(); recorder.wait()
            out = array.array("f")
            with open(f"{root}/out.raw", "rb") as f:
                data = f.read()
            out.frombytes(data[:len(data) // 8 * 8])
            left = out[0::2]
            print(f"  captured {len(left) / 48000:.1f} s, peak {max(map(abs, left), default=0):.4f}")
            if kind == "sine":
                analyse(left)
            if kind.startswith("trial"):
                compare_sides(left, result["levels"], result["levels_without_listening"])
        return 0
    finally:
        for p in (recorder, server):
            if p and p.poll() is None:
                p.terminate(); p.wait()
        shutil.rmtree(root, ignore_errors=True)


def bridge(binary, env, port):
    """Forwards requests of a browser to the engine. Null output, loopback only."""
    probe = subprocess.Popen([binary, "isolated_trial_bridge", "--ignored", "--nocapture"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    answers, ready, lock = {}, threading.Condition(), threading.Lock()

    def read():
        for line in probe.stdout:
            if "BRIDGE " in line:
                value = json.loads(line.split("BRIDGE ", 1)[1])
                with ready:
                    answers[value["id"]] = value
                    ready.notify_all()
    threading.Thread(target=read, daemon=True).start()
    ids = itertools.count(1)

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            words = urllib.parse.unquote(self.path[1:])
            key = str(next(ids))
            with lock:
                probe.stdin.write(f"{key} {words}\n")
                probe.stdin.flush()
            with ready:
                ready.wait_for(lambda: key in answers, timeout=30)
                value = answers.pop(key, None)
            self.send_response(200)
            self.send_header("Access-Control-Allow-Origin", "*")
            self.end_headers()
            self.wfile.write(json.dumps(value).encode())

        def log_message(self, *_):
            pass
    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    signal.signal(signal.SIGTERM, lambda *_: threading.Thread(target=server.shutdown).start())
    try:
        print("bridge ready", flush=True)
        server.serve_forever()
    finally:
        probe.stdin.close()
        probe.wait(timeout=10)


def analyse(left):
    """A click breaks x[n+1] + x[n-1] = 2 cos(w) x[n]; a slow fade almost does not."""
    c = 2 * math.cos(2 * math.pi / 48)
    levels, worst = [], []
    for start in range(0, len(left) - 480, 480):
        block = left[start:start + 480]
        levels.append(max(map(abs, block)))
        worst.append(max(abs(block[i + 1] + block[i - 1] - c * block[i]) for i in range(1, 479)))
    changes = [i for i in range(1, len(levels)) if levels[i - 1] > 0.05 and abs(levels[i] / levels[i - 1] - 1) > 0.004]
    groups = []
    for i in changes:
        if groups and i - groups[-1][1] <= 5: groups[-1][1] = i
        else: groups.append([i, i])
    for a, b in groups:
        lo, hi = max(0, a - 3), min(len(levels) - 1, b + 3)
        low = min(levels[lo:hi + 1])
        print(f"  change at {a / 100:6.2f} s: {levels[lo]:.3f} -> {levels[hi]:.3f}, lowest {low:.3f}, {10 * (b - a + 1)} ms, largest break {20 * math.log10(max(worst[lo:hi + 1]) + 1e-12):.1f} dBFS")


if __name__ == "__main__":
    sys.exit(main())
