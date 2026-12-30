#!/usr/bin/env python3
"""A server connection that drops in the middle of a track: a fake server with faults, the
application's loopback bridge and the distributed mpd-direct in front of it. The output is
compared sample by sample with the original. Opens no audio device.

  drop.py [SCENARIO...]

Needs cargo and flac."""
import argparse
import http.server
import os
import random
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import engine  # noqa: E402
import sacd  # noqa: E402  (the pacer)

PACE = 4  # times real time, where an output has to be paced


class Source:
    """24-bit stereo noise, as FLAC on the server and as S32 samples to compare."""

    def __init__(self, work, name, rate, seconds):
        frames = rate * seconds
        pcm = random.Random(name).randbytes(frames * 6)
        raw = work / f"{name}.raw"
        raw.write_bytes(pcm)
        path = work / f"{name}.flac"
        subprocess.run(["flac", "-s", "-f", "-0", "--force-raw-format", "--endian=little", "--sign=signed",
                        "--channels=2", "--bps=24", f"--sample-rate={rate}", "-o", str(path), str(raw)], check=True)
        raw.unlink()
        self.flac, self.rate, self.seconds = path.read_bytes(), rate, seconds
        wide = bytearray(frames * 8)
        for byte in range(3):
            wide[byte + 1::4] = pcm[byte::3]
        self.samples = bytes(wide)


def widen(fmt, raw):
    """Captured samples as S32 with the value in the upper bits."""
    if fmt == "S32_LE":
        return raw
    step = {"S24_LE": 4, "S24_3LE": 3}[fmt]
    wide = bytearray(len(raw) // step * 4)
    for byte in range(3):
        wide[byte + 1::4] = raw[byte::step]
    return bytes(wide)


class Server:
    """`cuts` holds, per GET in order, after how many body bytes to drop the connection."""

    def __init__(self, data, cuts=(), ranges=True, change_etag=False, gone=False, idle=None, delay=0):
        self.data, self.cuts, self.requests = data, list(cuts), []
        server = self

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def do_GET(self):
                number = len(server.requests)
                wanted = self.headers.get("Range")
                server.requests.append((time.monotonic(), wanted))
                time.sleep(delay)  # a server that takes its time to open a file
                self.close_connection = True
                if gone and number:
                    self.send_response(503)
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                start, end = 0, len(data) - 1
                if wanted and ranges:
                    first, last = wanted.split("=")[1].split("-")
                    start, end = int(first), int(last) if last else end
                body = memoryview(data)[start:end + 1]
                self.send_response(206 if wanted and ranges else 200)
                self.send_header("Content-Type", "audio/flac")
                if ranges:
                    self.send_header("Accept-Ranges", "bytes")
                self.send_header("Content-Length", str(len(body)))
                self.send_header("ETag", '"two"' if change_etag and number else '"one"')
                if wanted and ranges:
                    self.send_header("Content-Range", f"bytes {start}-{end}/{len(data)}")
                self.end_headers()
                if number < len(server.cuts) and server.cuts[number] is not None:
                    body = body[:server.cuts[number]]
                try:
                    if idle:  # give up on a client that stops reading, as servers do
                        self.connection.settimeout(idle)
                    for at in range(0, len(body), 65536):
                        self.connection.sendall(body[at:at + 65536])
                    self.connection.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass

        self.http = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.http.daemon_threads = True
        threading.Thread(target=self.http.serve_forever, daemon=True).start()
        self.url = f"http://127.0.0.1:{self.http.server_address[1]}/track.flac"


class Bridge:
    """The application's bridge, held open by an ignored test."""

    def __init__(self, root, upstream, exporter):
        root.mkdir(parents=True)
        env = dict(engine.private_env(root), SONANTE_AUDIO_CHECK_ROOT=str(root),
                   SONANTE_AUDIO_CHECK_UPSTREAM=upstream)
        self.log = open(root / "bridge.log", "w")
        self.process = subprocess.Popen(
            [exporter, "--ignored", "--exact", "--nocapture", "navidrome::proxy::tests::serve_bridge_for_audio_check"],
            env=env, stdin=subprocess.PIPE, stdout=self.log, stderr=self.log)
        url = root / "url"
        end = time.monotonic() + 30
        while not url.exists():
            if self.process.poll() is not None or time.monotonic() > end:
                raise RuntimeError("bridge failed:\n" + (root / "bridge.log").read_text())
            time.sleep(0.05)
        self.url = url.read_text()

    def close(self):
        self.process.stdin.close()
        self.process.wait(30)
        self.log.close()


def play(work, exporter, url, paced, actions=lambda player: None, timeout=300):
    (work / "music").mkdir(parents=True)
    sink = None
    if paced:
        pacer = work / "pacer.py"
        pacer.write_text(sacd.PACER.replace("RATE", str(paced)))
        pacer.chmod(0o700)
        output = work / "output.bin"
        output.touch()
        sink = f"|{pacer} {output}"
    player = engine.Engine(work / "p", work / "music", exporter, sink=sink)
    player.command("clear")
    player.command(f'add "{url}"')
    player.command("setvol 100")
    player.command("play")
    actions(player)
    player.wait(lambda: player.status()["state"] == "stop", timeout)
    error = player.status().get("error")
    fmt = next((line for line in (work / "p" / "engine.log").read_text().split("\n") if "exception" in line), "")
    player.close()
    if paced:
        # The pacer's file has no format in its name: the device's 24-bit format.
        return widen("S24_LE", output.read_bytes()), error
    captured = list((work / "p" / "capture").glob("*.raw"))
    if not captured:
        return b"", error or fmt
    return widen(captured[0].stem.split("_", 2)[2], captured[0].read_bytes()), error


def judge(got, want, whole):
    got = got.rstrip(b"\0")
    want = want.rstrip(b"\0")
    if got == want:
        return "whole", whole
    if want.startswith(got):
        return f"cut at {len(got) * 100 / len(want):.1f}% (a clean prefix)", not whole
    return f"DIFFERENT ({len(got)} bytes for {len(want)})", False


def first_difference(a, b):
    low, high = 0, min(len(a), len(b))
    while low < high:
        mid = (low + high + 1) // 2
        low, high = (mid, high) if a[low:mid] == b[low:mid] else (low, mid - 1)
    return low


def judge_pause(got, want, rate):
    """A pause drops what sat in the engine's 500 ms output buffer, and nothing else."""
    got, want = got.rstrip(b"\0"), want.rstrip(b"\0")
    gap, at = len(want) - len(got), first_difference(got, want)
    if 0 <= gap <= rate * 8 // 2 + 8192 and got[at:] == want[at + gap:]:
        return f"whole but {gap / rate / 8:.2f} s of output buffer at the pause", True
    return f"DIFFERENT ({len(got)} bytes for {len(want)}, from {at})", False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("scenarios", nargs="*")
    args = parser.parse_args()
    exporter = engine.exporter_binary()
    failed = []
    with tempfile.TemporaryDirectory(prefix="sa-") as temp:
        work = Path(temp)
        small = Source(work, "small", 48000, 40)
        size = len(small.flac)
        # name: (server options, the track comes out whole)
        cases = {
            "start": (dict(cuts=[5000]), True),
            "middle": (dict(cuts=[size // 2]), True),
            "end": (dict(cuts=[size - 3000]), True),
            "twice": (dict(cuts=[size // 3, size // 3]), True),
            "range": (dict(), True),
            "etag": (dict(cuts=[size // 2], change_etag=True), False),
            "no-range": (dict(cuts=[size // 2], ranges=False), False),
            "gone": (dict(cuts=[size // 2], gone=True), False),
            "stopped": (dict(cuts=[size // 2], gone=True), None),
            "pause60": (dict(idle=10), True),
        }
        large = []
        for name in args.scenarios or cases:
            options, whole = cases[name]
            if name in ("pause60", "range"):
                if not large:
                    large.append(Source(work, "large", 192000, 150))
                source = large[0]
            else:
                source = small
            server = Server(source.flac, **options)
            bridge = Bridge(work / name / "bridge", server.url, exporter)
            want = source.samples
            paced, actions = None, lambda player: None
            if name == "range":  # the engine's own request for part of the file is the one cut
                paced = source.rate * 8
                server.cuts = [None, 3_000_000]

                def actions(player):
                    time.sleep(3)
                    player.command("seekcur 120")
            if name == "pause60":
                paced = source.rate * 8 * PACE

                def actions(player):
                    time.sleep(3)
                    player.command("pause 1")
                    time.sleep(60)
                    player.command("pause 0")
            if name == "stopped":
                paced = source.rate * 8

                def actions(player):
                    time.sleep(22)  # past the cut; the bridge is asking again
                    player.command("stop")
                    stopped.append(time.monotonic())
                    time.sleep(12)
            stopped = []
            started = time.monotonic()
            got, error = play(work / name / "run", exporter, bridge.url, paced, actions)
            took = time.monotonic() - started
            bridge.close()
            server.http.shutdown()
            if name == "stopped":
                late = [round(t - stopped[0], 2) for t, _ in server.requests if t > stopped[0] + 0.3]
                ok, result = not late and len(server.requests) > 1, f"requests after stop: {late}"
            elif name == "pause60":
                result, ok = judge_pause(got, want, source.rate)
            elif name == "range":
                tail = want[120 * source.rate * 8:].rstrip(b"\0")
                ok = got.rstrip(b"\0").endswith(tail) and len(server.requests) >= 3
                result = "from the asked point to the end, whole" if ok else "DIFFERENT"
            else:
                result, ok = judge(got, want, whole)
            if not ok:
                failed.append(name)
            print(f"{'ok  ' if ok else 'FAIL'}  {name}: {result}; {len(server.requests)} requests "
                  f"{[r for _, r in server.requests][:4]}; {took:.0f} s; error={error}", flush=True)
    print(f"failed: {failed}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
