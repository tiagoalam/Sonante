#!/usr/bin/env python3
"""MP3 through the distributed engines with the application's configuration, which disables
mpg123 so that libmad reads MP3 ("mad"), beside the same configuration with mpg123 as before
("before"). FFmpeg's decoder is the reference. Fails when the application leaves mpg123 on,
or when a file with a LAME tag does not come out whole. Opens no audio device.

  mp3.py [--engine mpd-direct|mpd-eq]

Needs cargo, ffmpeg and lame."""
import argparse
import http.server
import random
import re
import subprocess
import sys
import tempfile
import threading
import wave
from array import array
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import direct  # noqa: E402
import engine  # noqa: E402

MPG123_OFF = re.compile(r'\ndecoder \{\n    plugin "mpg123"\n    enabled "no"\n\}\n')


def with_mpg123(conf):
    changed = MPG123_OFF.sub("", conf)
    if changed == conf:
        raise RuntimeError("the application did not disable mpg123")
    return changed


def with_gain(edit):
    """ReplayGain by track, which the Direct route itself keeps off."""
    def apply(conf):
        conf = edit(conf) if edit else conf
        conf = conf.replace('replaygain "off"', 'replaygain "track"')
        return conf.replace('replay_gain_handler "none"', 'replay_gain_handler "software"')
    return apply


def run(*args):
    subprocess.run([str(a) for a in args], check=True, capture_output=True)


def signal(rate, channels, seconds, seed):
    r = random.Random(seed)
    samples = array("h", (r.randrange(-9000, 9001) for _ in range(int(rate * seconds) * channels)))
    return samples


def wav(path, rate, channels, samples):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(channels)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(samples.tobytes())


def reference(path, channels):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:a", "-f", "f32le",
                          "-c:a", "pcm_f32le", "-"], check=True, capture_output=True).stdout
    return array("f", raw)[::channels]  # first channel


def left_channel(captured):
    (rate, channels, fmt), raw = direct.only(captured)
    got, width = direct.words(fmt, raw)
    scale = 1.0 / (1 << (width - 1))
    end = len(got)
    while end >= channels and not any(got[end - channels:end]):
        end -= channels  # the silence that fills the virtual device's last period
    return rate, channels, [v * scale for v in got[:end:channels]]


def distance(a, i, b, j, n=600):
    if i < 0 or j < 0 or i + n > len(a) or j + n > len(b):
        return float("inf")
    return sum(abs(a[i + k] - b[j + k]) for k in range(0, n, 3))


def find(probe_from, at, inside, around, reach):
    """Where the stretch of probe_from starting at `at` sits in `inside`, near `around`."""
    best = min(range(around - reach, around + reach), key=lambda j: distance(probe_from, at, inside, j, 120))
    best = min(range(best - 2, best + 3), key=lambda j: distance(probe_from, at, inside, j))
    return best, distance(probe_from, at, inside, best) / 200


def measure(out, ref, rate):
    """Lead and tail in milliseconds relative to the reference, level and worst error."""
    start, error = find(ref, 3000, out, 3000, 2600)
    start -= 3000
    end_at = len(ref) - 1500
    end, end_error = find(ref, end_at, out, end_at + start, 2600)
    reaches = end_error < 0.02
    # Where the output stops, counted in reference samples.
    covered = len(out) - start
    mid = range(3000, min(len(ref), covered) - 3000, 97)
    worst = max(abs(out[start + i] - ref[i]) for i in mid)
    level = (sum(out[start + i] ** 2 for i in mid) / sum(ref[i] ** 2 for i in mid)) ** 0.5
    return {"lead_ms": round(start * 1000 / rate, 1), "tail_ms": round((covered - len(ref)) * 1000 / rate, 1),
            "level": round(level, 4), "worst": round(worst, 4), "end_found": reaches,
            "seconds": round(len(out) / rate, 3), "match": error < 0.02}


class Files(http.server.SimpleHTTPRequestHandler):
    ranges = True
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def do_GET(self):
        data = Path(self.translate_path(self.path)).read_bytes()
        start = 0
        wanted = self.headers.get("Range")
        if self.ranges and wanted:
            start = int(wanted.split("=")[1].split("-")[0])
        self.send_response(206 if start else 200)
        self.send_header("Content-Type", "audio/mpeg")
        self.send_header("Accept-Ranges", "bytes" if self.ranges else "none")
        self.send_header("Content-Length", str(len(data) - start))
        if start:
            self.send_header("Content-Range", f"bytes {start}-{len(data) - 1}/{len(data)}")
        self.end_headers()
        try:
            self.wfile.write(data[start:])
        except OSError:
            pass


def serve(folder, ranges):
    handler = type("H", (Files,), {"ranges": ranges})
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0),
                                             lambda *a: handler(*a, directory=str(folder)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


class Run:
    def __init__(self, work, music, exporter, name):
        self.work, self.music, self.exporter, self.name, self.count = work, music, exporter, name, 0

    def engine(self, edit):
        self.count += 1
        return engine.Engine(self.work / f"e{self.count}", self.music, self.exporter, self.name, edit=edit)

    def play(self, files, edit=None):
        player = self.engine(edit)
        uris = player.library()
        return left_channel(player.play([uris[f] if "://" not in f else f for f in files]))

    def seek(self, file, seconds, edit=None):
        player = self.engine(edit)
        uri = player.library()[file]
        player.command("clear")
        player.command(f'add "{uri}"')
        player.command("setvol 100")
        player.command(f"seek 0 {seconds}")
        player.wait(lambda: player.status()["state"] == "stop")
        error = player.status().get("error")
        player.close()
        if error:
            raise RuntimeError(error)
        result = {tuple(p.stem.split("_", 2)): p.read_bytes() for p in player.capture.glob("*.raw")}
        return left_channel({(int(k[0]), int(k[1]), k[2]): v for k, v in result.items()})


def make(music, work):
    """name -> (channels, rate)"""
    cases = {}
    source = {}
    for key, (rate, channels) in {"44": (44100, 2), "48": (48000, 2), "mono": (44100, 1)}.items():
        source[key] = work / f"{key}.wav"
        wav(source[key], rate, channels, signal(rate, channels, 8, 1))
    lame = [("cbr320", "44", ["-b", "320"]), ("cbr128", "44", ["-b", "128"]), ("vbr-xing", "44", ["-V", "2"]),
            ("vbr-noxing", "44", ["-V", "2", "-t"]), ("cbr-noinfo", "44", ["-b", "192", "-t"]),
            ("cbr48", "48", ["-b", "256"]), ("mono", "mono", ["-b", "160"]), ("vbr48", "48", ["-V", "0"])]
    for name, key, options in lame:
        run("lame", "--quiet", *options, source[key], music / f"{name}.mp3")
        cases[f"{name}.mp3"] = (1 if key == "mono" else 2, 48000 if key == "48" else 44100)
    ff = ["ffmpeg", "-v", "error", "-y", "-i", source["44"]]
    run(*ff, "-c:a", "libmp3lame", "-b:a", "320k", music / "ffmpeg.mp3")
    run(*ff, "-c:a", "libmp3lame", "-q:a", "2", "-write_xing", "0", music / "ffmpeg-noxing.mp3")
    run(*ff, "-c:a", "libmp3lame", "-b:a", "320k", "-metadata", "comment=" + "x" * 100_000, music / "id3-large.mp3")
    cover = work / "cover.png"
    run("ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=1500x1500", "-frames:v", "1", cover)
    run(*ff, "-i", cover, "-map", "0:a", "-map", "1:v", "-c:a", "libmp3lame", "-b:a", "320k",
        "-c:v", "copy", "-disposition:v", "attached_pic", music / "cover.mp3")
    for name in ("ffmpeg", "ffmpeg-noxing", "id3-large", "cover"):
        cases[f"{name}.mp3"] = (2, 44100)
    return cases, source


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--engine", default="mpd-direct")
    args = parser.parse_args()
    exporter = engine.exporter_binary()
    with tempfile.TemporaryDirectory(prefix="sa-") as temp:
        work, music = Path(temp), Path(temp) / "music"
        music.mkdir()
        cases, source = make(music, work)
        both = [("before", with_mpg123), ("mad", None)]
        lame_tagged = {"cbr320.mp3", "cbr128.mp3", "vbr-xing.mp3", "cbr48.mp3", "mono.mp3", "vbr48.mp3"}
        failed = []
        run_ = Run(work, music, exporter, args.engine)

        print("== whole files (ms against FFmpeg: lead, tail)")
        for name, (channels, rate) in cases.items():
            ref = reference(music / name, channels)
            for label, edit in both:
                out_rate, out_channels, out = run_.play([name], edit)
                result = measure(out, ref, rate)
                print(f"{name:20} {label:6} rate={out_rate} ch={out_channels} {result}")
                if label == "mad" and name in lame_tagged and not (result["match"] and result["end_found"]
                        and result["lead_ms"] == 0 and abs(result["tail_ms"]) <= 0.5):
                    failed.append(name)

        for encoder in ("lame", "ffmpeg"):
            print(f"== three tracks of one continuous recording, encoded by {encoder}")
            whole = signal(44100, 2, 9, 7)
            parts = []
            for index in range(3):
                part = work / f"part{index}.wav"
                wav(part, 44100, 2, whole[index * 264600:(index + 1) * 264600])
                out = music / f"{encoder}-part{index}.mp3"
                if encoder == "lame":
                    run("lame", "--quiet", "-b", "320", part, out)
                else:
                    run("ffmpeg", "-v", "error", "-y", "-i", part, "-c:a", "libmp3lame", "-b:a", "320k", out)
                parts.append(out.name)
            for label, edit in both:
                _, _, out = run_.play(parts, edit)
                extra = (len(out) - len(whole) // 2) * 1000 / 44100
                print(f"{label:6} {len(out)} frames for {len(whole) // 2} recorded ({extra:+.1f} ms)")
                if label == "mad" and encoder == "lame" and len(out) != len(whole) // 2:
                    failed.append("gapless")

        print("== seek (where the output starts, seconds; asked -> got)")
        for name in ("cbr320.mp3", "vbr-xing.mp3", "vbr-noxing.mp3", "ffmpeg-noxing.mp3"):
            ref = reference(music / name, 2)
            for label, edit in both:
                row = []
                for asked in (0.5, 2.0, 4.0, 6.0, 7.5):
                    _, _, out = run_.seek(name, asked, edit)
                    # Past the first frames, which decode differently after a jump.
                    probe = 4000
                    centre = int(asked * 44100) + probe
                    at, error = find(out, probe, ref, centre, 30000)
                    got = (at - probe) / 44100 if error < 0.02 else None
                    tail = (len(out) - probe + at - len(ref)) * 1000 / 44100 if got is not None else None
                    row.append(f"{asked}->{None if got is None else round(got, 3)} (tail {None if tail is None else round(tail, 1)} ms, {len(out) / 44100:.3f} s)")
                print(f"{name:20} {label:6} " + "; ".join(row))

        print("== ReplayGain (level against FFmpeg without gain)")
        run(*["ffmpeg", "-v", "error", "-y", "-i", source["44"], "-c:a", "libmp3lame", "-b:a", "320k",
              "-metadata", "REPLAYGAIN_TRACK_GAIN=-6.00 dB", "-metadata", "REPLAYGAIN_TRACK_PEAK=0.5",
              music / "gain-id3.mp3"])
        for name in ("gain-id3.mp3", "cbr320.mp3"):
            ref = reference(music / name, 2)
            for label, edit in both:
                _, _, out = run_.play([name], with_gain(edit))
                print(f"{name:20} {label:6} level={measure(out, ref, 44100)['level']}")

        print("== HTTP")
        for ranges in (True, False):
            server = serve(music, ranges)
            for name in ("cbr320.mp3", "vbr-noxing.mp3", "cover.mp3"):
                ref = reference(music / name, 2)
                url = f"http://127.0.0.1:{server.server_address[1]}/{name}"
                for label, edit in both:
                    _, _, out = run_.play([url], edit)
                    result = measure(out, ref, 44100)
                    print(f"{name:20} {label:6} ranges={ranges} {result}")
            server.shutdown()
    print(f"failed: {failed}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
