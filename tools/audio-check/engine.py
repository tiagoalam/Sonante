"""Runs a distributed Sonante engine with the configuration the application writes, with no
audio device: ALSA_CONFIG_PATH holds only a file plugin over the null PCM, so there is
nothing else the engine could open."""
import json
import os
import socket
import subprocess
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
RUNTIME = Path(os.environ.get("SONANTE_RUNTIME", "/usr/lib/sonante/runtimes/v1"))
DEVICE = "sonante_check"


def manifest_sha(name):
    return json.loads((RUNTIME / "manifest.json").read_text())["binaries"][name]


def exporter_binary():
    """The test binary that holds export_engine_config_for_audio_check (built once)."""
    out = subprocess.run(
        ["cargo", "test", "--lib", "--no-run", "--message-format=json"],
        cwd=REPO / "src-tauri", check=True, capture_output=True, text=True).stdout
    for line in out.splitlines():
        message = json.loads(line)
        if message.get("executable") and message.get("profile", {}).get("test"):
            return message["executable"]
    raise RuntimeError("test binary not found")


def private_env(root):
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("ALSA_", "PIPEWIRE_", "PULSE_", "MPD_", "LISTEN_", "XDG_", "SONANTE_"))}
    for name, sub in [("XDG_CONFIG_HOME", "config"), ("XDG_DATA_HOME", "data"),
                      ("XDG_CACHE_HOME", "cache"), ("XDG_STATE_HOME", "state"),
                      ("XDG_RUNTIME_DIR", "run")]:
        (root / sub).mkdir(mode=0o700, exist_ok=True)
        env[name] = str(root / sub)
    for sub in ("data/sonante", "data/sonante/logs"):  # the application creates them at start
        (root / sub).mkdir(mode=0o700, exist_ok=True)
    env.pop("DBUS_SESSION_BUS_ADDRESS", None)
    env["HOME"] = str(root)
    return env


class Engine:
    """One engine process with its own profile under `root` (keep the path short: unix socket)."""

    # Seconds a command may take to answer; a check whose server is slow on purpose raises it.
    answer = 10

    def __init__(self, root, music, exporter, engine="mpd-direct", dop=True, sink=None, edit=None, eq=False, preset=None):
        """`sink` replaces the capture file, e.g. "|command" to pace the output."""
        self.root = Path(root)
        self.root.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.capture = self.root / "capture"
        self.capture.mkdir(exist_ok=True)
        env = private_env(self.root)
        export = dict(env,
                      SONANTE_AUDIO_CHECK_ROOT=str(self.root),
                      SONANTE_AUDIO_CHECK_ENGINE=str(RUNTIME / engine),
                      SONANTE_AUDIO_CHECK_ENGINE_SHA256=manifest_sha(engine),
                      SONANTE_AUDIO_CHECK_DEVICE=DEVICE,
                      SONANTE_AUDIO_CHECK_DOP="yes" if dop else "no",
                      SONANTE_AUDIO_CHECK_MUSIC=str(music))
        if eq:  # the equalizer route: the engine writes to the pipe at self.pipe
            export["SONANTE_AUDIO_CHECK_EQ"] = "yes"
        if preset:  # also writes camilla.json, with a file in the place of PipeWire
            export["SONANTE_AUDIO_CHECK_PRESET"] = preset
        self.pipe = self.root / "run" / "sonante" / ("shared-eq-" + "0" * 32) / "pcm.f32le"
        done = subprocess.run(
            [exporter, "--ignored", "--exact", "supervisor::tests::export_engine_config_for_audio_check"],
            env=export, capture_output=True, text=True)
        if done.returncode or "1 passed" not in done.stdout:
            raise RuntimeError("config export failed:\n" + done.stdout + done.stderr)
        self.conf = self.root / "app-mpd.conf"
        if edit:  # for comparisons with another configuration than the application's
            self.conf.write_text(edit(self.conf.read_text()))
        self.music = Path(music)
        asound = self.root / "asound.conf"
        asound.write_text(
            "pcm.check_null { type null }\n"
            f"pcm.{DEVICE} {{ type file slave.pcm \"check_null\" "
            f"file \"{sink or f'{self.capture}/%r_%c_%f.raw'}\" format \"raw\" }}\n")
        env["ALSA_CONFIG_PATH"] = str(asound)
        self.socket = str(self.root / "mpd.socket")
        self.log = open(self.root / "engine.log", "w")
        self.process = subprocess.Popen([str(RUNTIME / engine), "--no-daemon", str(self.conf)],
                                        env=env, stdin=subprocess.DEVNULL, stdout=self.log, stderr=self.log)
        self.wait(lambda: os.path.exists(self.socket) or self.process.poll() is not None)
        if self.process.poll() is not None:
            raise RuntimeError("engine did not start: " + (self.root / "engine.log").read_text())

    def command(self, line):
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(self.answer)
            s.connect(self.socket)
            f = s.makefile("rwb")
            f.readline()
            f.write(line.encode() + b"\n")
            f.flush()
            out = []
            while True:
                row = f.readline().decode()
                if not row or row.startswith("ACK"):
                    raise RuntimeError(f"{line}: {row.strip()}")
                if row == "OK\n":
                    return out
                out.append(row.rstrip("\n"))

    def status(self):
        return dict(row.split(": ", 1) for row in self.command("status"))

    def wait(self, condition, timeout=30):
        end = time.monotonic() + timeout
        while not condition():
            if time.monotonic() > end:
                raise TimeoutError("engine condition")
            time.sleep(0.02)

    def library(self):
        """Database URIs by file name; the application mirrors each folder under the library."""
        self.command("update")
        self.wait(lambda: "updating_db" not in self.status())
        return {uri.rsplit("/", 1)[-1]: uri for uri in
                (row[6:] for row in self.command("listall") if row.startswith("file: "))}

    def play(self, uris, timeout=120):
        """Plays the queue to its end and returns {(rate, channels, format): bytes written}."""
        self.command("clear")
        for uri in uris:
            self.command(f'add "{uri}"')
        self.command("setvol 100")
        self.command("play")
        self.wait(lambda: self.status()["state"] == "stop", timeout)
        error = self.status().get("error")
        if error:
            raise RuntimeError(f"engine error: {error}")
        self.close()
        result = {}
        for path in sorted(self.capture.glob("*.raw")):
            rate, channels, fmt = path.stem.split("_", 2)
            result[(int(rate), int(channels), fmt)] = path.read_bytes()
        return result

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self.log.close()
