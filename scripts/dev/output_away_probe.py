#!/usr/bin/env python3
"""The output goes away while Shared EQ is on, and comes back. Real CamillaDSP, nothing audible.

A private PipeWire with only a null sink: no session manager, no ALSA, no sound card.
Usage: python3 -I output_away_probe.py TEST_BINARY RUNTIME_ROOT
"""
import importlib.util, os, pathlib, shutil, subprocess, sys, tempfile, time

spec = importlib.util.spec_from_file_location("level", pathlib.Path(__file__).with_name("headphone_level_probe.py"))
level = importlib.util.module_from_spec(spec)
spec.loader.exec_module(level)

binary, runtime = sys.argv[1:3]
root = tempfile.mkdtemp(dir="/tmp", prefix="seq-")
os.chmod(root, 0o700)
env = {k: v for k, v in os.environ.items() if k not in ("DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER", "PIPEWIRE_REMOTE")}
env.update(XDG_RUNTIME_DIR=root, PIPEWIRE_RUNTIME_DIR=root, XDG_CONFIG_HOME=f"{root}/config", XDG_DATA_HOME=f"{root}/data")
pathlib.Path(f"{root}/pw.conf").write_text(level.CONF)
server = subprocess.Popen(["pipewire", "-c", f"{root}/pw.conf"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
env.update(PIPEWIRE_REMOTE="sonante-eq-isolated", SONANTE_EQ_TEST_ROOT=root, SONANTE_064_QUALIFIED_MPD_RUNTIME_ROOT=runtime)
try:
    time.sleep(1)
    subprocess.run(["pw-metadata", "0", "default.audio.sink", '{"name":"nullsink"}'], env=env, check=True, stdout=subprocess.DEVNULL)
    sys.exit(subprocess.run([binary, "isolated_output_away_and_back_probe", "--ignored", "--nocapture"], env=env, timeout=50).returncode)
finally:
    server.terminate()
    server.wait()
    shutil.rmtree(root, ignore_errors=True)
