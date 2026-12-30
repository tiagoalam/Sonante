#!/usr/bin/env python3
"""SACD through the application's own bridge and the distributed mpd-direct, at real-time speed.

  sacd.py [--quick] ISO [SCENARIO...]     scenarios: natural pause7 pause65 seek-end switching (default: all)

The ISO is synthetic (scarletbook-synth). The output is native DSD written to a file by a
pacer that reads at the speed of the music, so the engine holds back exactly as it does in
front of a DAC. With --quick the tracks start without the seek index, which the application's
background worker builds while they play. Opens no audio device."""
import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import engine  # noqa: E402

REALTIME = 705600  # bytes per second of the captured stereo DSD64 (DSD_U8)
SILENCE = 0x69
FAST = 4  # pause and seek scenarios run faster than the music; the stall is the pause itself

PACER = """#!/usr/bin/env python3
import os, sys, time
rate = RATE
with open(sys.argv[1], "ab", buffering=0) as out:
    start, done = time.monotonic(), 0
    while True:
        data = os.read(0, 16384)
        if not data:
            break
        out.write(data)
        done += len(data)
        ahead = done / rate - (time.monotonic() - start)
        if ahead > 0:
            time.sleep(ahead)
        elif ahead < -0.2:  # idle time is not credit: a resumed stream is paced again
            start, done = time.monotonic(), 0
"""


def dsf_channels(data):
    """Per channel, the DSD the engine's DSF reader plays: whole blocks, MSB first."""
    samples = int.from_bytes(data[64:72], "little")
    whole = samples // 8 // 4096
    body = data[92:]
    reverse = bytes(int(f"{i:08b}"[::-1], 2) for i in range(256))
    return [b"".join(body[(2 * i + ch) * 4096:(2 * i + ch + 1) * 4096] for i in range(whole)).translate(reverse)
            for ch in range(2)]


class Server:
    """The application's SACD bridge, held open by the ignored test that serves an image."""

    def __init__(self, root, iso, exporter, extra=None):
        self.root = root
        (root / "library").mkdir(parents=True)
        image = root / "library" / "image.iso"
        os.link(iso, image) if os.stat(iso).st_dev == os.stat(root).st_dev else shutil.copy(iso, image)
        env = dict(engine.private_env(root), SONANTE_AUDIO_CHECK_ROOT=str(root),
                   SONANTE_AUDIO_CHECK_ISO=str(image), **(extra or {}))
        self.log = open(root / "server.log", "w")
        self.process = subprocess.Popen(
            [exporter, "--ignored", "--exact", "--nocapture", "sacd_http::tests::serve_sacd_image_for_audio_check"],
            env=env, stdin=subprocess.PIPE, stdout=self.log, stderr=self.log)
        urls = root / "urls"
        end = time.monotonic() + 600
        while not urls.exists():
            if self.process.poll() is not None or time.monotonic() > end:
                raise RuntimeError("SACD server failed:\n" + (root / "server.log").read_text())
            time.sleep(0.05)
        self.urls = urls.read_text().split("\n")

    def track(self, index):
        return (self.root / f"track-{index}.dsf").read_bytes()

    def close(self):
        self.process.stdin.close()
        self.process.wait(30)
        self.log.close()


class Player:
    def __init__(self, root, exporter, pace=REALTIME):
        (root / "music").mkdir(parents=True)
        pacer = root / "pacer.py"
        pacer.write_text(PACER.replace("RATE", str(pace)))
        pacer.chmod(0o700)
        self.output = root / "output.dsd"
        self.output.touch()
        self.engine = engine.Engine(root / "p", root / "music", exporter, dop=False,
                                    sink=f"|{pacer} {self.output}")

    def queue(self, urls):
        self.engine.command("clear")
        for url in urls:
            self.engine.command(f'add "{url}"')
        self.engine.command("setvol 100")

    def command(self, line):
        return self.engine.command(line)

    def finish(self, timeout):
        """Waits for the queue to end; returns the engine error, if any."""
        self.engine.wait(lambda: self.engine.status()["state"] == "stop", timeout)
        return self.engine.status().get("error")

    def channels(self):
        raw = self.output.read_bytes()
        return [raw[0::2], raw[1::2]]

    def close(self):
        self.engine.close()


def common(a, b):
    """How many bytes `a` and `b` share from the start."""
    low, high = 0, min(len(a), len(b))
    while low < high:
        mid = (low + high + 1) // 2
        low, high = (mid, high) if a[low:mid] == b[low:mid] else (low, mid - 1)
    return low


def one_cut(expected, got):
    """When `got` is a start of `expected` followed by its end, what a single pause or seek
    leaves, the one stretch lost; otherwise None. Needed for images that repeat frames,
    where looking for the next bytes finds an earlier repetition and invents losses."""
    if len(got) > len(expected):
        return None
    head = common(expected, got)
    if head == len(expected):
        return []
    tail = common(expected[::-1], got[::-1])
    if head + tail < len(got):
        return None
    return [(len(got) - tail, len(expected) - len(got))]


def last_start(expected, got):
    """Where the last whole play of `expected` begins in `got`, or its last occurrence. A
    repeating image has the first bytes of a track inside the track as well."""
    probe = expected[:4096]
    room = len(got.rstrip(bytes([SILENCE]))) - len(expected.rstrip(bytes([SILENCE])))
    at = got.rfind(probe, 0, room + len(probe)) if room >= 0 else -1
    return at if at >= 0 else got.rfind(probe)


def differences(expected, got, near=4 << 20):
    """Stretches of `expected` not found in order in `got`: [(expected offset, bytes lost)].
    A negative number means bytes played twice. Silence after the end is ignored."""
    got = got.rstrip(bytes([SILENCE]))
    end = len(expected.rstrip(bytes([SILENCE])))
    single = one_cut(expected[:end], got)
    if single is not None:
        return single
    out, i, j = [], 0, 0
    while i < end and j < len(got):
        step = min(65536, end - i, len(got) - j)
        if expected[i:i + step] == got[j:j + step]:
            i, j = i + step, j + step
            continue
        low, high = 0, step
        while low < high:
            mid = (low + high + 1) // 2
            low, high = (mid, high) if expected[i:i + mid] == got[j:j + mid] else (low, mid - 1)
        i, j = i + low, j + low
        # Skip silence the output added, then find where the music carries on.
        while j < len(got) and got[j] == SILENCE and expected[i] != SILENCE:
            j += 1
        probe = got[j:j + 64]
        if len(probe) < 64:
            break
        base = max(0, i - near)
        found = expected.find(probe, i)
        if found < 0:
            found = expected.rfind(probe, base, i)
        if found < 0:
            out.append((i, end - i))
            return out
        if found != i:
            out.append((i, found - i))
        i = found
    if i < end:
        out.append((i, end - i))
    return out


def scenario(name, player, server, tracks):
    """Returns (expected per channel, engine error)."""
    whole = [b"".join(t[ch] for t in tracks) for ch in range(2)]
    pace = 1 if name in ("natural", "switching") else FAST
    one = len(tracks[0][0]) / (REALTIME / 2)
    seconds = len(whole[0]) / (REALTIME / 2)
    if name == "natural":
        player.queue(server.urls)
        player.command("play")
        return whole, player.finish(seconds + 90)
    if name in ("pause7", "pause65"):
        pause = int(name[5:])
        player.queue(server.urls[:1])
        player.command("play")
        time.sleep(8 / pace)
        player.command("pause 1")
        time.sleep(pause)
        player.command("pause 0")
        return tracks[0], player.finish(one / pace + pause + 60)
    if name == "seek-end":
        player.queue(server.urls[:1])
        player.command("play")
        time.sleep(2)
        player.command(f"seekcur {int(one) - 12}")
        return tracks[0], player.finish(one / pace + 60)
    if name == "switching":
        # Many pauses and track changes in a row, then one track to its end.
        player.queue(server.urls)
        player.command("play")
        for _ in range(8):
            for command in ("next", "pause 1", "pause 0", "previous", "pause 1", "pause 0"):
                time.sleep(0.3)
                player.command(command)
        time.sleep(1)
        player.command(f"play {len(tracks) - 1}")
        return tracks[-1], player.finish(seconds + 90)
    raise ValueError(name)


def judge(name, expected, player):
    result = []
    for ch, got in enumerate(player.channels()):
        if name == "switching":  # earlier tracks came first: judge the last one
            at = last_start(expected[ch], got)
            got = got[at:] if at >= 0 else b""
        lost = differences(expected[ch], got)
        result.append(lost)
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("iso", type=Path)
    parser.add_argument("scenarios", nargs="*",
                        default=["natural", "pause7", "pause65", "seek-end", "switching"])
    parser.add_argument("--quick", action="store_true")
    args = parser.parse_args()
    exporter = engine.exporter_binary()
    failed = 0
    with tempfile.TemporaryDirectory(prefix="sa-") as work:
        server = Server(Path(work) / "s", args.iso.resolve(), exporter,
                        {"SONANTE_AUDIO_CHECK_MODE": "quick"} if args.quick else None)
        try:
            tracks = [dsf_channels(server.track(i)) for i in range(len(server.urls))]
            for name in args.scenarios or ["natural", "pause7", "pause65", "seek-end", "switching"]:
                player = Player(Path(work) / name, exporter,
                                REALTIME if name in ("natural", "switching") else REALTIME * FAST)
                try:
                    expected, error = scenario(name, player, server, tracks)
                finally:
                    player.close()
                lost = judge(name, expected, player)
                # A pause drops what sat in the engine's 500 ms output buffer; a seek skips on purpose.
                allowed = {"pause7": REALTIME // 4 + 4096, "pause65": REALTIME // 4 + 4096, "seek-end": len(expected[0])}.get(name, 0)
                size = sum(n for ch in lost for _, n in ch)
                tail_missing = any(off + n >= len(expected[0].rstrip(bytes([SILENCE]))) and n > 0
                                   for ch in lost for off, n in ch)
                bad = bool(error) or tail_missing or any(abs(n) > allowed for ch in lost for _, n in ch)
                failed += bad
                print(f"{'FAIL' if bad else 'ok  '}  {name}: error={error!r} "
                      f"differences(channel 0)={lost[0][:6]} total_lost={size}", flush=True)
                shutil.rmtree(Path(work) / name)
            if args.quick:
                saved = list((Path(work) / "s" / "app-data" / "sacd-index-v1").glob("*.idx"))
                print(f"background index: {len(saved)} file(s), {sum(f.stat().st_size for f in saved)} bytes")
        finally:
            server.close()
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
