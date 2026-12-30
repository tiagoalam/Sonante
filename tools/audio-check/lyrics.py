#!/usr/bin/env python3
"""How far the clock of the engine (`elapsed`) runs ahead of the sound, in the three routes,
after starting, seeking, pausing and changing track. It is what the lyric line waits for.

A private PipeWire whose only device is a null sink records what would be heard; each frame
carries its own number. No sound card is opened: ALSA's default device is that PipeWire.

Needs pipewire, wireplumber and pw-record."""
import argparse
import bisect
import statistics
from array import array
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
import wave
from pathlib import Path


sys.path.insert(0, str(Path(__file__).resolve().parent))
import engine  # noqa: E402

RATE = 48000
STEP = 1 << 24
TRACKS = [40, 12]  # seconds
PIPEWIRE = """context.properties = { default.clock.rate = 48000 default.clock.quantum = 1024 default.clock.min-quantum = 32 default.clock.max-quantum = 2048 core.daemon = true core.name = pipewire-0 }
context.spa-libs = { audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }
context.modules = [
 { name = libpipewire-module-protocol-native }
 { name = libpipewire-module-metadata }
 { name = libpipewire-module-spa-node-factory }
 { name = libpipewire-module-client-node }
 { name = libpipewire-module-access }
 { name = libpipewire-module-adapter }
 { name = libpipewire-module-link-factory }
 { name = libpipewire-module-session-manager }
]
context.objects = [
 { factory = adapter args = { factory.name = support.null-audio-sink node.name = "private-null" media.class = "Audio/Sink" audio.position = [ FL FR ] audio.rate = 48000 monitor.channel-volumes = false priority.session = 2000 object.linger = true } }
]
"""


def numbered(path, index, seconds):
    samples = array("H")
    for frame in range(int(seconds * RATE)):
        number = frame + STEP * index
        samples.append(number >> 16)
        samples.append(number & 0xffff)
    with wave.open(str(path), "wb") as out:
        out.setnchannels(2)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(samples.tobytes())


def measure(route, root):
    for sub in ("run", "music", "state"):
        (root / sub).mkdir(mode=0o700, parents=True)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("PIPEWIRE", "PULSE", "DBUS", "DISPLAY", "WAYLAND", "ALSA_", "XDG_"))}
    env.update(XDG_RUNTIME_DIR=str(root / "run"), PIPEWIRE_RUNTIME_DIR=str(root / "run"),
               XDG_STATE_HOME=str(root / "state"), XDG_CONFIG_HOME=str(root / "state"), HOME=str(root),
               DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent")
    (root / "asound.conf").write_text('pcm.!default { type pipewire playback_node "private-null" }\n')
    engine_env = dict(env, ALSA_CONFIG_PATH=str(root / "asound.conf"))
    (root / "pw.conf").write_text(PIPEWIRE)
    processes = []

    def start(args, log, environment=env, **kwargs):
        kwargs.setdefault("stdout", open(root / log, "w"))
        process = subprocess.Popen([str(a) for a in args], env=environment, stderr=open(root / f"{log}.err", "w"), **kwargs)
        processes.append(process)
        return process

    stop = threading.Event()
    try:
        start(["pipewire", "-c", root / "pw.conf"], "pipewire")
        time.sleep(.6)
        start(["wireplumber", "-p", "policy"], "wireplumber")
        time.sleep(1)
        if route == "shared":
            output = 'audio_output {\n type "alsa"\n name "Sonante Shared"\n device "default"\n mixer_type "none"\n}'
        elif route == "direct":
            output = ('audio_output {\n type "alsa"\n name "Sonante Output"\n device "default"\n dop "yes"\n mixer_type "software"\n'
                      ' replay_gain_handler "none"\n pcm_eof_flush "yes"\n sonante_direct_strict "no"\n}\nreplaygain "off"')
        else:
            os.mkfifo(root / "eq.fifo", 0o600)
            holder = os.open(root / "eq.fifo", os.O_RDWR | os.O_NONBLOCK)
            import fcntl
            fcntl.fcntl(holder, 1031, 65536)  # F_SETPIPE_SZ, as the application does
            (root / "continuity.state").touch(mode=0o600)
            output = (f'audio_output {{\n type "fifo"\n name "Sonante Shared EQ"\n sonante_strict_eq "yes"\n'
                      f' sonante_continuity "{root}/continuity.state"\n path "{root}/eq.fifo"\n format "48000:32:2"\n mixer_type "none"\n always_on "yes"\n}}')
            (root / "camilla.json").write_text(json.dumps({"devices": {
                "samplerate": RATE, "chunksize": 1024, "target_level": 4096, "volume_ramp_time": 100,
                "capture": {"type": "RawFile", "channels": 2, "filename": str(root / "eq.fifo"), "format": "S32_LE"},
                "playback": {"type": "PipeWire", "channels": 2, "node_name": "eqcheck", "node_description": "eqcheck",
                             "node_group_name": "eqcheck", "autoconnect_to": "private-null"},
                "enable_rate_adjust": False}}))
            start([engine.RUNTIME / "camilladsp", root / "camilla.json"], "camilladsp")
            time.sleep(.5)
        for index, seconds in enumerate(TRACKS, 1):
            numbered(root / "music" / f"{index}.wav", index, seconds)
        (root / "mpd.conf").write_text(
            f'music_directory "{root}/music"\ndb_file "{root}/db"\nbind_to_address "{root}/s"\n'
            f'audio_buffer_size "16384"\nauto_update "no"\nlog_file "{root}/mpd.log"\n{output}\n')
        start([engine.RUNTIME / ("mpd-eq" if route == "eq" else "mpd-direct"), "--no-daemon", root / "mpd.conf"], "mpd", engine_env)
        for _ in range(100):
            try:
                control = socket.socket(socket.AF_UNIX)
                control.connect(str(root / "s"))
                break
            except OSError:
                time.sleep(.05)
        stream = control.makefile("rw")
        stream.readline()

        def command(line):
            stream.write(line + "\n")
            stream.flush()
            out = {}
            while (row := stream.readline().strip()) != "OK":
                if row.startswith("ACK") or not row:
                    raise RuntimeError(f"{line}: {row}")
                key, _, value = row.partition(": ")
                out[key] = value
            return out

        recorder = start(["pw-record", "--target", "private-null", "-P", "{ stream.capture.sink=true }", "--latency", "256",
                          "--rate", RATE, "--channels", "2", "--format", "f32", "--raw", "-"], "record", stdout=subprocess.PIPE)
        chunks = []  # (arrival time, bytes)

        def read():
            while not stop.is_set():
                data = os.read(recorder.stdout.fileno(), 1 << 16)
                if not data:
                    break
                chunks.append((time.monotonic(), data))

        threading.Thread(target=read, daemon=True).start()
        command("update")
        time.sleep(.6)
        for index in range(1, len(TRACKS) + 1):
            command(f"add {index}.wav")

        windows = {}  # situation -> [(time, song, elapsed)]

        def observe(name, seconds):
            end = time.monotonic() + seconds
            while time.monotonic() < end:
                status = command("status")
                if status.get("state") == "play" and "elapsed" in status:
                    windows.setdefault(name, []).append((time.monotonic(), int(status["song"]) + 1, float(status["elapsed"])))
                time.sleep(.02)

        command("play 0")
        time.sleep(2.5)
        observe("playing", 3)
        command("seekcur 12")
        time.sleep(2.5)
        observe("after a seek", 3)
        command("pause 1")
        time.sleep(1)
        command("pause 0")
        time.sleep(2.5)
        observe("after a pause", 2)
        command("seekcur 38")
        time.sleep(2 + 2.5)
        observe("next track", 3)
        time.sleep(.3)
        stop.set()
    finally:
        stop.set()
        for process in reversed(processes):
            process.terminate()
        for process in processes:
            try:
                process.wait(3)
            except subprocess.TimeoutExpired:
                process.kill()

    # What was heard. The recorder hands over blocks; the earliest arrivals of the run, against
    # the number of frames recorded by then, are the best clock of the sink.
    counted = 0
    offsets = []
    for arrived, part in chunks:
        counted += len(part) // 8
        offsets.append(arrived - counted / RATE)
    origin = sorted(offsets)[len(offsets) // 50]
    data = b"".join(part for _, part in chunks)
    samples = array("f", data[:len(data) // 8 * 8])
    heard_at, heard = [], []  # when a numbered frame reached the sink; its (track, seconds)
    for frame in range(len(samples) // 2):
        left, right = samples[2 * frame], samples[2 * frame + 1]
        if left == 0 and right == 0:
            continue
        word = (round(left * 32768) & 0xffff) << 16 | (round(right * 32768) & 0xffff)
        heard_at.append(origin + (frame + 1) / RATE)
        heard.append((word >> 24, (word & (STEP - 1)) / RATE))
    result = {}
    for name, rows in windows.items():
        leads = []
        for when, song, elapsed in rows:
            at = bisect.bisect_left(heard_at, when)
            if at == 0 or at >= len(heard_at) or heard_at[at] - when > .05 or not 1 <= heard[at][0] <= len(TRACKS):
                continue
            # The same instant in the tracks' own time; across a change of track, through the lengths.
            now = sum(TRACKS[:heard[at][0] - 1]) + heard[at][1]
            clock = sum(TRACKS[:song - 1]) + elapsed
            leads.append((clock - now) * 1000)
        result[name] = (statistics.median(leads), min(leads), max(leads), len(leads)) if leads else None
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--route", choices=["shared", "direct", "eq"], action="append")
    args = parser.parse_args()
    for route in args.route or ["shared", "direct", "eq"]:
        with tempfile.TemporaryDirectory(prefix="ly") as tmp:
            for name, lead in measure(route, Path(tmp) / route).items():
                print(f"{route:7} {name:14} " + ("not measured" if lead is None else
                      f"median {lead[0]:6.0f} ms  from {lead[1]:6.0f} to {lead[2]:6.0f}  ({lead[3]} readings)"), flush=True)


if __name__ == "__main__":
    main()
