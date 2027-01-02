#!/usr/bin/env python3
""""Keep playing something similar" at the end of a queue: the distributed mpd-direct, an output
that takes seconds to close and files that take long to open, and the application's own watcher
and queue code. Opens no audio device.

  continue.py

Needs cargo and cc."""
import os
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import engine  # noqa: E402

# A disk that wakes up, or a folder of the network: every open of a new record takes this long.
SLOW = r"""
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static void wait_for(const char *path) {
    const char *ms = getenv("CHECK_OPEN_MS");
    if (ms && path && strstr(path, "/new") && strstr(path, ".wav")) usleep(atoi(ms) * 1000);
}
#define OPEN(name) int name(const char *path, int flags, ...) { \
    va_list a; va_start(a, flags); int mode = va_arg(a, int); va_end(a); wait_for(path); \
    return ((int (*)(const char *, int, ...))dlsym(RTLD_NEXT, #name))(path, flags, mode); }
#define OPENAT(name) int name(int dir, const char *path, int flags, ...) { \
    va_list a; va_start(a, flags); int mode = va_arg(a, int); va_end(a); wait_for(path); \
    return ((int (*)(int, const char *, int, ...))dlsym(RTLD_NEXT, #name))(dir, path, flags, mode); }
OPEN(open) OPEN(open64) OPENAT(openat) OPENAT(openat64)
"""

# name, seconds the output takes to close, milliseconds per open, tracks of the record, mode
CASES = [("output closes in 2 s", 2, 0, 3, "watch"),
         ("output closes in 5 s", 5, 0, 3, "watch"),
         ("added by hand while closing", 5, 0, 3, "manual"),
         ("record on a slow disk", 0, 150, 12, "watch"),
         ("record with a CUE sheet", 2, 0, 3, "cue"),
         ("record after one with a CUE sheet", 2, 0, 3, "after-cue")]


def main():
    exporter = engine.exporter_binary()
    wrong = []
    with tempfile.TemporaryDirectory(prefix="cs") as temp:
        (Path(temp) / "slow.c").write_text(SLOW)
        shim = f"{temp}/slow.so"
        subprocess.run(["cc", "-shared", "-fPIC", "-o", shim, f"{temp}/slow.c", "-ldl"], check=True)
        for number, (name, close, delay, tracks, mode) in enumerate(CASES):
            work = Path(temp) / str(number)
            music = work / "music"
            music.mkdir(parents=True)
            for track in ["first"] + [f"new{n}" for n in range(tracks)]:
                with wave.open(str(music / f"{track}.wav"), "wb") as out:
                    out.setnchannels(2)
                    out.setsampwidth(2)
                    out.setframerate(44100)
                    out.writeframes(bytes(44100 * 4 * ((8 if mode == "after-cue" else 4) if track == "first" else 30)))
            # Takes the audio at the pace of a sound card, and then the seconds to close.
            slow = work / "slow.py"
            slow.write_text("import sys, time\n"
                            "while True:\n"
                            "    block = sys.stdin.buffer.read(17640)\n"
                            "    if not block:\n"
                            "        break\n"
                            "    time.sleep(len(block) / 176400)\n"
                            f"time.sleep({close})\n")
            os.environ.update(LD_PRELOAD=shim, CHECK_OPEN_MS=str(delay))
            player = engine.Engine(work / "e", work / "e", exporter, sink=f"|{sys.executable} {slow}")
            os.environ.pop("LD_PRELOAD")
            try:
                env = dict(os.environ, SONANTE_CHECK_SOCKET=player.socket, SONANTE_CHECK_MUSIC=str(music),
                           SONANTE_CHECK_MODE=mode, SONANTE_CHECK_TRACKS=str(tracks))
                done = subprocess.run([exporter, "--ignored", "--exact",
                                       "continue_similar::tests::continue_similar_audio_check", "--nocapture"],
                                      env=env, capture_output=True, text=True, timeout=90)
            finally:
                player.process.terminate()
                player.process.wait(20)
            result = next((line for line in done.stdout.splitlines() if line.startswith("RESULT ")), None)
            if not result:
                result = (done.stdout + done.stderr)[-1500:]
            print(f"{name}: {result}", flush=True)
            print("\n".join(l for l in done.stderr.splitlines() if l.startswith("CMD")))
            # By hand it is refused, and nothing is lost; the watcher goes on playing.
            expected = (f"outcome=QUEUE_INSERT_UNAVAILABLE coherent=true app=1 engine=1 state=stop" if mode == "manual"
                        else f"outcome=ok coherent=true app={tracks + 1} engine={tracks + 1} state=play")
            if expected not in result:
                wrong.append(name)
    print(f"failed: {wrong}")
    sys.exit(bool(wrong))


if __name__ == "__main__":
    main()
