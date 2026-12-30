#!/usr/bin/env python3
"""The notice of a track that could not be played: the distributed mpd-direct into a paced
file output, a server with faults, and the application's own detector reading the engine.
Opens no audio device.

  failed.py

Needs cargo and flac."""
import http.server
import os
import random
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import engine  # noqa: E402

RATE, PACE = 44100, 8


def flac(music, work, name, seconds):
    raw = work / "noise.raw"
    raw.write_bytes(random.Random(name).randbytes(RATE * seconds * 4))
    subprocess.run(["flac", "-s", "-f", "--force-raw-format", "--endian=little", "--sign=signed", "--channels=2",
                    "--bps=16", f"--sample-rate={RATE}", "-o", str(music / f"{name}.flac"), str(raw)], check=True)
    raw.unlink()
    return (music / f"{name}.flac").read_bytes()


def library(work):
    music = work / "music"
    music.mkdir()
    for name in "abc":
        good = flac(music, work, name, 40)
    (music / "cut.flac").write_bytes(good[:len(good) // 3])
    (music / "text.flac").write_text("this is not audio\n" * 200)
    flac(music, work, "short", 3)
    flac(music, work, "short2", 3)
    # STREAMINFO says four times the samples that are there.
    data = bytearray(flac(music, work, "longheader", 40))
    total = 4 * 40 * RATE
    data[21] = data[21] & 0xF0 | total >> 32
    data[22:26] = (total & 0xFFFFFFFF).to_bytes(4, "big")
    (music / "longheader.flac").write_bytes(data)
    (music / "id3tail.flac").write_bytes(good + b"TAG" + bytes(125))
    return music, good


def server(good):
    class Handler(http.server.BaseHTTPRequestHandler):
        dropped = set()

        def log_message(self, *args):
            pass

        def head(self, code, length, extra=()):
            self.send_response(code)
            self.send_header("Content-Type", "audio/flac")
            self.send_header("Content-Length", str(length))
            self.send_header("Accept-Ranges", "bytes")
            for name, value in extra:
                self.send_header(name, value)
            self.end_headers()

        def do_GET(self):
            path = self.path.split("?")[0]
            if path == "/refuse.flac" or (path == "/dies.flac" and path in self.dropped):
                return self.send_error(403)
            start = int((self.headers.get("Range") or "bytes=0-")[6:].split("-")[0] or 0)
            body = good[start:]
            if path == "/slow.flac":
                time.sleep(3)
            if path in ("/dies.flac", "/resumes.flac") and path not in self.dropped:
                self.dropped.add(path)
                self.head(200, len(body))
                self.wfile.write(body[:len(body) // 3])
                self.wfile.flush()
                self.connection.shutdown(2)
                return
            try:
                if start:
                    self.head(206, len(body), [("Content-Range", f"bytes {start}-{len(good) - 1}/{len(good)}")])
                else:
                    self.head(200, len(body))
                self.wfile.write(body)
            except OSError:
                pass

    running = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    running.daemon_threads = True
    threading.Thread(target=running.serve_forever, daemon=True).start()
    return running


def main():
    exporter = engine.exporter_binary()
    with tempfile.TemporaryDirectory(prefix="fa") as temp:
        work = Path(temp)
        music, good = library(work)
        running = server(good)
        pacer = work / "pacer.py"
        pacer.write_text("import sys, time\n"
                         "while True:\n"
                         "    block = sys.stdin.buffer.read(17640)\n"
                         "    if not block:\n"
                         "        break\n"
                         f"    time.sleep(len(block) / {RATE * 4 * PACE})\n")
        player = engine.Engine(work / "e", music, exporter, sink=f"|{sys.executable} {pacer}")
        try:
            player.library()
            env = dict(os.environ, SONANTE_CHECK_SOCKET=player.socket, SONANTE_CHECK_MUSIC=str(music),
                       SONANTE_CHECK_LOG=str(player.root / "data" / "sonante" / "logs" / "mpd.log"),
                       SONANTE_CHECK_SERVER=f"http://127.0.0.1:{running.server_address[1]}")
            done = subprocess.run([exporter, "--ignored", "--exact", "failed_track::tests::failed_track_audio_check",
                                   "--nocapture"], env=env)
        finally:
            player.process.terminate()
            player.process.wait(10)
            running.shutdown()
    sys.exit(done.returncode)


if __name__ == "__main__":
    main()
