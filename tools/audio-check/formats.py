#!/usr/bin/env python3
"""Which file extensions the distributed engines play, through the configuration the
application writes, captured to a file.

  formats.py                        the extensions the application lists, on both engines
  formats.py --samples DIR          also takes DIR/*.mpc and DIR/*.ape (no encoder needed)
  formats.py --also m4b,tta         reports further extensions without requiring them

Fails when a listed extension does not play. Needs cargo, flac, ffmpeg and wavpack.
Opens no audio device."""
import argparse
import re
import shutil
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import direct  # noqa: E402
import engine  # noqa: E402

FFMPEG = {"mp3": ["-c:a", "libmp3lame"], "ogg": ["-c:a", "libvorbis"], "oga": ["-c:a", "libvorbis"],
          "opus": ["-c:a", "libopus"], "aac": ["-c:a", "aac"], "m4a": ["-c:a", "aac"], "mp4": ["-c:a", "aac"],
          "m4b": ["-c:a", "aac", "-f", "mp4"], "wma": ["-c:a", "wmav2"], "tta": ["-c:a", "tta"],
          "caf": ["-c:a", "pcm_s16be"], "mka": ["-c:a", "flac"], "aif": ["-c:a", "pcm_s16be"],
          "aiff": ["-c:a", "pcm_s16be"], "aifc": ["-c:a", "pcm_s16le", "-f", "aiff"],
          "wave": ["-f", "wav"]}


def listed():
    source = (engine.REPO / "experiments/sqlite-catalog/src/lib.rs").read_text()
    body = re.search(r"pub const AUDIO_EXTENSIONS[^=]*=\s*&\[(.*?)\];", source, re.S).group(1)
    return re.findall(r'"([a-z0-9]+)"', body)


def make(folder, extension, source, samples):
    out = folder / f"track.{extension}"
    if extension in ("wav",):
        shutil.copy(source, out)
    elif extension == "flac":
        direct.run("flac", "-s", "-f", "-o", out, source)
    elif extension == "wv":
        direct.run("wavpack", "-q", "-y", source, "-o", out)
    elif extension == "dsf":
        direct.make_dsf(out, direct.dsd(40, extension))
    elif extension == "dff":
        direct.make_dff(out, direct.dsd(40, extension))
    elif extension in FFMPEG:
        direct.run("ffmpeg", "-v", "error", "-y", "-i", source, *FFMPEG[extension], out)
    else:
        found = sorted(samples.glob(f"*.{extension}")) if samples else []
        if not found:
            return None
        shutil.copy(found[0], out)
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--samples", type=Path)
    parser.add_argument("--also", default="")
    args = parser.parse_args()
    exporter = engine.exporter_binary()
    required = listed()
    failed, missing = [], []
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        source = tmp / "source.wav"
        direct.write_wav(source, 44100, 16, direct.pcm(44100, 16, 44100, 7))
        for extension in required + [e for e in args.also.split(",") if e]:
            results = []
            for name in ("mpd-direct", "mpd-eq"):
                music = tmp / f"{extension}-{name}" / "music"
                music.mkdir(parents=True)
                if make(music, extension, source, args.samples) is None:
                    results.append("no file to try")
                    continue
                player = engine.Engine(music.parent / "e", music, exporter, engine=name, eq=name == "mpd-eq")
                try:
                    uris = player.library()
                    if f"track.{extension}" not in uris:
                        results.append("NOT LISTED")
                        continue
                    if name == "mpd-eq":
                        results.append("listed")
                        continue
                    captured = player.play([uris[f"track.{extension}"]], timeout=900)
                    bytes_out = sum(len(value) for value in captured.values())
                    results.append(f"played {bytes_out} bytes" if bytes_out > 100000 else "NO SOUND")
                except (RuntimeError, TimeoutError) as error:
                    results.append("FAILED " + str(error).splitlines()[0])
                finally:
                    player.close()
            print(f".{extension:5} " + " | ".join(results), flush=True)
            if extension in required:
                if any(r.startswith(("NOT", "NO SOUND", "FAILED")) for r in results):
                    failed.append(extension)
                elif "no file to try" in results:
                    missing.append(extension)
    print("not tried:", missing or "none")
    print("listed but do not play:", failed or "none")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
