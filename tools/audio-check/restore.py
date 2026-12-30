#!/usr/bin/env python3
"""Going back to a saved position on a server that is slow to open the file, as the
application does it: play held paused, wait for `audio:`, seek, resume. With the
distributed mpd-direct; nothing before the position may reach the output. Opens no audio
device."""
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import drop  # noqa: E402
import engine  # noqa: E402

AT = 17
DELAYS = (0.2, 2, 15)  # how long the fake server takes to open the file


def main():
    exporter = engine.exporter_binary()
    failed = []
    with tempfile.TemporaryDirectory(prefix="sa-") as temp:
        work = Path(temp)
        source = drop.Source(work, "slow", 48000, 40)
        for delay in DELAYS:
            root = work / f"d{delay}"
            (root / "music").mkdir(parents=True)
            server = drop.Server(source.flac, delay=delay)
            player = engine.Engine(root / "p", root / "music", exporter)
            player.answer = max(DELAYS) * 4  # a seek opens the file again, delay and all
            player.command("clear")
            player.command(f'add "{server.url}"')
            player.command("setvol 100")
            started = time.monotonic()
            player.command("command_list_begin\nplay 0\npause 1\ncommand_list_end")
            player.wait(lambda: "audio" in player.status(), 30)
            opened = time.monotonic() - started
            state = player.status()["state"]
            player.command(f"seekcur {AT}")
            player.command("pause 0")
            player.wait(lambda: player.status()["state"] == "stop", 30)
            player.close()
            path = next((root / "p" / "capture").glob("*.raw"))
            got = drop.widen(path.stem.split("_", 2)[2], path.read_bytes()).rstrip(b"\0")
            want = source.samples[AT * source.rate * 8:].rstrip(b"\0")
            ok = got == want and state == "pause"
            if not ok:
                failed.append(delay)
            print(f"{'ok  ' if ok else 'FAIL'}  opens after {delay} s: audio: after {opened:.2f} s, state {state}; "
                  f"output {len(got) / source.rate / 8:.3f} s, {'from the saved position' if got == want else 'DIFFERENT'}")
            server.http.shutdown()
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
