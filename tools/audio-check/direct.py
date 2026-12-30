#!/usr/bin/env python3
"""Sound reference of the Direct route: synthetic files through the distributed mpd-direct,
captured to a file and compared sample by sample with the original.

  direct.py --save FILE     run and save the result
  direct.py --compare FILE  run and require the same result

Needs cargo, flac, ffmpeg and wavpack. Opens no audio device."""
import argparse
import hashlib
import json
import platform
import random
import shutil
import struct
import subprocess
import sys
import tempfile
import wave
from array import array
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import engine  # noqa: E402

DSD64 = 2822400


def pcm(rate, bits, frames, seed):
    """Stereo noise below full scale; the first and last frames are never zero."""
    r = random.Random(seed)
    top = (1 << (bits - 1)) - 1
    samples = [r.randrange(-top, top) for _ in range(frames * 2)]
    for i in (0, 1, -2, -1):
        samples[i] = top // 3
    return samples


def write_wav(path, rate, bits, samples):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(bits // 8)
        w.setframerate(rate)
        if bits == 16:
            w.writeframes(array("h", samples).tobytes())
        else:
            w.writeframes(b"".join((s & 0xFFFFFF).to_bytes(3, "little") for s in samples))


def run(*args):
    subprocess.run([str(a) for a in args], check=True, capture_output=True)


def make_pcm(music, name, rate, bits, samples):
    source = music.parent / "source.wav"
    write_wav(source, rate, bits, samples)
    out = music / name
    if name.endswith(".wav"):
        shutil.copy(source, out)
    elif name.endswith(".flac"):
        run("flac", "-s", "-f", "-o", out, source)
    elif name.endswith(".aiff"):
        run("ffmpeg", "-v", "error", "-y", "-i", source, "-c:a", f"pcm_s{bits}be", out)
    elif name.endswith(".m4a"):
        run("ffmpeg", "-v", "error", "-y", "-i", source, "-c:a", "alac", out)
    elif name.endswith(".wv"):
        run("wavpack", "-q", "-y", source, "-o", out)


REVERSE = bytes(int(f"{i:08b}"[::-1], 2) for i in range(256))


def dsd(blocks, seed):
    """Per channel, MSB-first bytes (time order), a whole number of DSF blocks."""
    r = random.Random(seed)
    return [r.randbytes(4096 * blocks) for _ in range(2)]


def make_dsf(path, channels):
    lsb = [c.translate(REVERSE) for c in channels]
    data = b"".join(lsb[ch][i:i + 4096] for i in range(0, len(lsb[0]), 4096) for ch in range(2))
    fmt = b"fmt " + struct.pack("<QIIIIIIQII", 52, 1, 0, 2, 2, DSD64, 1, len(lsb[0]) * 8, 4096, 0)
    head = b"DSD " + struct.pack("<QQQ", 28, 28 + len(fmt) + 12 + len(data), 0)
    path.write_bytes(head + fmt + b"data" + struct.pack("<Q", 12 + len(data)) + data)


def make_dff(path, channels):
    def chunk(name, body):
        return name + struct.pack(">Q", len(body)) + body + (b"\0" if len(body) % 2 else b"")
    prop = (b"SND " + chunk(b"FS  ", struct.pack(">I", DSD64))
            + chunk(b"CHNL", struct.pack(">H", 2) + b"SLFTSRGT")
            + chunk(b"CMPR", b"DSD " + bytes([14]) + b"not compressed"))
    data = bytes(b for pair in zip(*channels) for b in pair)
    body = b"DSD " + chunk(b"FVER", bytes([1, 5, 0, 0])) + chunk(b"PROP", prop) + chunk(b"DSD ", data)
    path.write_bytes(chunk(b"FRM8", body))


def words(fmt, raw):
    """Captured samples as signed integers, and their significant width."""
    if fmt == "S16_LE":
        return array("h", raw), 16
    if fmt == "S32_LE":
        return array("i", raw), 32
    if fmt == "S24_LE":
        return array("i", [(v << 8 & 0xFFFFFFFF ^ 0x80000000) - 0x80000000 >> 8 for v in array("I", raw)]), 24
    if fmt == "S24_3LE":
        return array("i", [int.from_bytes(raw[i:i + 3], "little", signed=True) for i in range(0, len(raw), 3)]), 24
    raise ValueError(f"unexpected PCM format {fmt}")


def locate(haystack, needle, step):
    """Offset (multiple of step) of needle in haystack, or -1."""
    at = -1
    while True:
        at = haystack.find(needle, at + 1)
        if at < 0 or at % step == 0:
            return at


def only(captured):
    if len(captured) != 1:
        raise RuntimeError(f"expected one output format, got {sorted(captured)}")
    return next(iter(captured.items()))


def compare_pcm(captured, rate, bits, samples):
    (out_rate, out_channels, fmt), raw = only(captured)
    got, width = words(fmt, raw)
    if out_rate != rate or out_channels != 2 or width < bits:
        raise RuntimeError(f"output {out_rate}/{out_channels}/{fmt} for a {rate}/{bits} source")
    want = array(got.typecode, [s << (width - bits) for s in samples]).tobytes()
    have = got.tobytes()
    at = locate(have, want, got.itemsize * 2)
    if at < 0:
        raise RuntimeError("captured samples differ from the original")
    lead, trail = have[:at], have[at + len(want):]
    if lead.strip(b"\0") or trail.strip(b"\0"):
        raise RuntimeError("non-silent samples outside the original")
    frame = got.itemsize * 2
    return {"format": f"{out_rate}:{fmt}", "lead_frames": len(lead) // frame, "trail_frames": len(trail) // frame,
            "payload_sha256": hashlib.sha256(want).hexdigest()}


def compare_dsd(captured, channels, dop):
    (rate, out_channels, fmt), raw = only(captured)
    if out_channels != 2:
        raise RuntimeError(f"{out_channels} channels")
    got = [bytearray(), bytearray()]
    if dop:
        if rate != DSD64 // 16 or fmt not in ("S32_LE", "S24_LE", "S24_3LE"):
            raise RuntimeError(f"not DoP: {rate}/{fmt}")
        size = 3 if fmt == "S24_3LE" else 4
        low = 1 if fmt == "S32_LE" else 0  # byte holding the second DSD byte of the frame
        frames = len(raw) // (size * 2)
        for ch in range(2):
            markers = raw[ch * size + low + 2::size * 2]
            keep = [i for i in range(frames) if markers[i] in (0x05, 0xFA)]
            if any(markers[a] == markers[b] for a, b in zip(keep, keep[1:]) if b == a + 1):
                raise RuntimeError("DoP markers do not alternate")
            for i in keep:
                base = i * size * 2 + ch * size + low
                got[ch] += bytes((raw[base + 1], raw[base]))
    elif fmt == "DSD_U8":  # what the engine picks for this virtual device
        if rate != DSD64 // 8:
            raise RuntimeError(f"not native DSD: {rate}/{fmt}")
        got = [bytearray(raw[0::2]), bytearray(raw[1::2])]
    else:
        if rate != DSD64 // 32 or fmt not in ("DSD_U32_BE", "DSD_U32_LE"):
            raise RuntimeError(f"not native DSD: {rate}/{fmt}")
        for ch in range(2):
            for i in range(ch * 4, len(raw), 8):
                word = raw[i:i + 4]
                got[ch] += word if fmt.endswith("BE") else word[::-1]
    result = {"format": f"{rate}:{fmt}:{'dop' if dop else 'native'}"}
    for ch in range(2):
        at = bytes(got[ch]).find(channels[ch])
        if at < 0:
            raise RuntimeError(f"channel {ch}: DSD differs from the original ({len(got[ch])} of {len(channels[ch])})")
        rest = bytes(got[ch][:at]) + bytes(got[ch][at + len(channels[ch]):])
        if rest.strip(b"\x69\x96\x55\xaa\x00"):
            raise RuntimeError("DSD outside the original that is not silence")
        result[f"lead_bytes_{ch}"] = at
        result[f"trail_bytes_{ch}"] = len(got[ch]) - at - len(channels[ch])
        result[f"payload_sha256_{ch}"] = hashlib.sha256(channels[ch]).hexdigest()
    return result


def cases():
    for name, rate, bits in [("flac-16-44.flac", 44100, 16), ("flac-24-48.flac", 48000, 24),
                             ("flac-24-96.flac", 96000, 24), ("flac-24-192.flac", 192000, 24),
                             ("wav-16-44.wav", 44100, 16), ("wav-24-96.wav", 96000, 24),
                             ("aiff-24-96.aiff", 96000, 24), ("alac-24-96.m4a", 96000, 24),
                             ("wavpack-24-96.wv", 96000, 24)]:
        yield name.rsplit(".", 1)[0], "pcm", [(name, rate, bits, pcm(rate, bits, rate * 2 + 137, name))]
    yield "gapless-flac", "pcm", [(f"gap-{i}.flac", 44100, 16, pcm(44100, 16, 44100 + 1117 * i, i))
                                  for i in (1, 2, 3)]
    for kind in ("dsf", "dff"):
        for dop in (True, False):
            yield f"{kind}-dsd64-{'dop' if dop else 'native'}", kind, [(f"track.{kind}", dsd(160, kind), dop)]


def check(name, kind, tracks, work, exporter):
    root = work / name
    music = root / "music"
    music.mkdir(parents=True)
    if kind == "pcm":
        for track, rate, bits, samples in tracks:
            make_pcm(music, track, rate, bits, samples)
    else:
        (make_dsf if kind == "dsf" else make_dff)(music / tracks[0][0], tracks[0][1])
    player = engine.Engine(root / "p", music, exporter, dop=kind == "pcm" or tracks[0][2])
    try:
        library = player.library()
        captured = player.play([library[t[0]] for t in tracks])
    finally:
        player.close()
    if kind == "pcm":
        return compare_pcm(captured, tracks[0][1], tracks[0][2], [s for t in tracks for s in t[3]])
    return compare_dsd(captured, tracks[0][1], tracks[0][2])


def main():
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--save", type=Path)
    group.add_argument("--compare", type=Path)
    args = parser.parse_args()
    exporter = engine.exporter_binary()
    results = {"arch": platform.machine(), "engine_sha256": engine.manifest_sha("mpd-direct"), "cases": {}}
    failed = []
    with tempfile.TemporaryDirectory(prefix="ac-") as work:
        for name, kind, tracks in cases():
            try:
                results["cases"][name] = check(name, kind, tracks, Path(work), exporter)
                print(f"ok    {name}: {results['cases'][name]['format']}", flush=True)
            except Exception as error:  # report every case, then fail
                failed.append(name)
                print(f"FAIL  {name}: {error}", flush=True)
    if args.save:
        args.save.write_text(json.dumps(results, indent=1, sort_keys=True) + "\n")
    if args.compare:
        before = json.loads(args.compare.read_text())
        for name in sorted(set(before["cases"]) | set(results["cases"])):
            if before["cases"].get(name) != results["cases"].get(name):
                failed.append(name)
                print(f"DIFF  {name}: {before['cases'].get(name)} -> {results['cases'].get(name)}")
        # The engine is another binary on each architecture; old references are x86_64 ones.
        arch = before.get("arch", "x86_64")
        if arch != results["arch"]:
            print(f"      engine SHA-256 not compared: the reference is {arch}, this is {results['arch']}")
        elif before["engine_sha256"] != results["engine_sha256"]:
            failed.append("engine")
            print(f"DIFF  engine SHA-256: {before['engine_sha256']} -> {results['engine_sha256']}")
    names = ", ".join(dict.fromkeys(failed))
    print(f"{len(results['cases'])} cases, {len(set(failed))} failed" + (f": {names}" if names else ""))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
