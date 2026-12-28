#!/usr/bin/env python3
"""Measures, sample by sample, what a pause costs in each audio mode.

The installed engines play noise into rtsink.so (a virtual ALSA output paced by the clock that
forgets what a sound card would forget on a drop). No sound device is opened. Sources: a file
on disk and the same file from a local test HTTP server.

    python3 -I measure_pause.py <new-empty-work-dir> [--buffer-time MS ...]
"""
import array, http.server, json, os, socket, subprocess, sys, threading, time
from pathlib import Path

RUNTIMES = Path('/usr/lib/sonante/runtimes/v1')
SECONDS = 20


def noise(path, rate):
    """24-bit stereo noise, never zero, plus its FLAC. Returns the samples as s32 (high bytes)."""
    state, samples = 0x2545F491, array.array('i')
    for _ in range(rate * SECONDS * 2):
        state ^= (state << 13) & 0xFFFFFFFF
        state ^= state >> 17
        state ^= (state << 5) & 0xFFFFFFFF
        samples.append(((state >> 8) - (1 << 23)) // 4 | 1)
    raw = b''.join(v.to_bytes(3, 'little', signed=True) for v in samples)
    subprocess.run(['flac', '--silent', '-f', '--force-raw-format', '--endian=little', '--sign=signed',
                    '--channels=2', '--bps=24', f'--sample-rate={rate}', '-o', str(path), '-'],
                   input=raw, check=True)
    return array.array('i', (v << 8 for v in samples))


class Server(http.server.BaseHTTPRequestHandler):
    body = b''

    def do_GET(self):
        start = 0
        asked = self.headers.get('Range', '')
        if asked.startswith('bytes='):
            start = int(asked[6:].split('-')[0] or 0)
        self.send_response(206 if start else 200)
        self.send_header('Content-Type', 'audio/flac')
        self.send_header('Accept-Ranges', 'bytes')
        self.send_header('Content-Length', str(len(self.body) - start))
        if start:
            self.send_header('Content-Range', f'bytes {start}-{len(self.body) - 1}/{len(self.body)}')
        self.end_headers()
        try:
            self.wfile.write(self.body[start:])
        except OSError:
            pass

    def log_message(self, *args):
        pass


def mpd(sock, command):
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(str(sock))
        f = s.makefile('rb')
        f.readline()
        s.sendall((command + '\n').encode())
        reply = ''
        while True:
            line = f.readline().decode()
            if not line or line == 'OK\n':
                return reply
            if line.startswith('ACK'):
                raise RuntimeError(f'{command}: {line}')
            reply += line


def run(work, mode, source, pause_at, pause_for, buffer_ms=None):
    """One play with one pause. Returns (frames of the source missing, silent frames, rest ok)."""
    rate = 48000 if mode == 'shared-eq' else 96000
    name = f'{mode}-{source}-{buffer_ms or "default"}-{pause_at}'
    d = work / name
    d.mkdir()
    flac = work / f'noise-{rate}.flac'
    out = d / 'out.raw'
    pcm = 'default' if mode == 'shared' else 'sink'
    (d / 'asound.conf').write_text(
        f'pcm_type.rtsink {{ lib "{work}/rtsink.so" }}\npcm.!{pcm} {{ type rtsink\n file "{out}" }}\n')
    env = {'PATH': '/usr/bin:/bin', 'HOME': str(d), 'XDG_RUNTIME_DIR': str(d),
           'ALSA_CONFIG_PATH': str(d / 'asound.conf')}
    extra = '' if buffer_ms is None else f' buffer_time "{buffer_ms * 1000}"\n'
    camilla, fifo = None, d / 'eq.fifo'
    if mode == 'direct':
        engine, output = 'mpd-direct', (
            'type "alsa"\n name "Sonante Output"\n device "sink"\n dop "no"\n mixer_type "software"\n'
            f' replay_gain_handler "none"\n pcm_eof_flush "yes"\n sonante_direct_strict "no"\n{extra}')
    elif mode == 'shared':
        engine, output = 'mpd-direct', (
            f'type "alsa"\n name "Sonante Shared"\n device "default"\n mixer_type "software"\n{extra}')
    else:
        engine = 'mpd-eq'
        os.mkfifo(fifo, 0o600)
        (d / 'continuity.state').write_bytes(b'')
        os.chmod(d / 'continuity.state', 0o600)
        output = (f'type "fifo"\n name "Sonante Shared EQ"\n sonante_strict_eq "yes"\n'
                  f' sonante_continuity "{d}/continuity.state"\n path "{fifo}"\n format "48000:32:2"\n'
                  ' mixer_type "software"\n always_on "yes"\n')
        (d / 'camilla.json').write_text(json.dumps({'devices': {
            'samplerate': 48000, 'chunksize': 1024, 'target_level': 4096, 'enable_rate_adjust': False,
            'capture': {'type': 'RawFile', 'channels': 2, 'filename': str(fifo), 'format': 'S32_LE'},
            'playback': {'type': 'Alsa', 'channels': 2, 'device': 'sink', 'format': 'S32_LE'}},
            'filters': {}, 'pipeline': []}))
    log = d / 'mpd.log'
    sock = d / 's'
    (d / 'mpd.conf').write_text(
        f'database {{\n plugin "simple"\n path "{d}/db"\n}}\nmusic_directory "{work}"\npid_file "{d}/pid"\n'
        f'log_file "{log}"\nbind_to_address "{sock}"\nlog_level "warning"\nzeroconf_enabled "no"\n'
        f'audio_buffer_size "16384"\nreplaygain "off"\naudio_output {{\n {output}}}\n')
    env_engine = dict(env, LD_LIBRARY_PATH=str(RUNTIMES / 'lib'))
    server = None
    player = subprocess.Popen([str(RUNTIMES / engine), '--no-daemon', str(d / 'mpd.conf')], env=env_engine,
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=(d / 'engine.err').open('wb'))
    try:
        for _ in range(500):
            if sock.exists():
                break
            time.sleep(0.01)
        if mode == 'shared-eq':
            camilla = subprocess.Popen([str(RUNTIMES / 'camilladsp'), str(d / 'camilla.json')],
                                       env=dict(env, LD_LIBRARY_PATH=str(RUNTIMES / 'lib/camilla')),
                                       stdin=subprocess.DEVNULL, stdout=(d / 'camilla.log').open('wb'),
                                       stderr=subprocess.STDOUT)
        if source == 'server':
            Server.body = flac.read_bytes()
            server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Server)
            server.daemon_threads = True
            threading.Thread(target=server.serve_forever, daemon=True).start()
            mpd(sock, f'addid "http://127.0.0.1:{server.server_port}/noise.flac"')
        else:
            mpd(sock, 'update')
            while 'updating_db' in mpd(sock, 'status'):
                time.sleep(0.02)
            mpd(sock, f'addid "{flac.name}"')
        mpd(sock, 'play')
        time.sleep(pause_at)
        mpd(sock, 'pause 1')
        time.sleep(pause_for)
        mpd(sock, 'pause 0')
        deadline = time.time() + SECONDS * 2
        while 'state: stop' not in mpd(sock, 'status'):
            if time.time() > deadline:
                raise RuntimeError(f'{name}: did not end')
            time.sleep(0.1)
        time.sleep(1.5)
    finally:
        for p in (player, camilla):
            if p:
                p.terminate()
                try:
                    p.wait(5)
                except subprocess.TimeoutExpired:
                    p.kill()
        if server:
            server.shutdown()
    words = array.array('i', out.read_bytes()[:out.stat().st_size // 4 * 4])
    return analyse(words, work.samples[rate], rate)


def analyse(out, src, rate):
    """Walks the output against the source, in frames, reporting every break."""
    key = lambda a, i: a[i * 2:i * 2 + 64].tobytes()
    index = {key(src, i): i for i in range(len(src) // 2 - 32)}
    frames = len(out) // 2
    i, expect, missing, repeated, silent, unknown = 0, 0, 0, 0, 0, 0
    breaks = []
    while i < frames:
        if out[i * 2] == 0 and out[i * 2 + 1] == 0:
            silent += 1
            i += 1
            continue
        if expect < len(src) // 2 and out[i * 2] == src[expect * 2] and out[i * 2 + 1] == src[expect * 2 + 1]:
            i += 1
            expect += 1
            continue
        found = index.get(key(out, i))
        if found is None:
            unknown += 1
            i += 1
            continue
        if found > expect:
            missing += found - expect
        else:
            repeated += expect - found
        breaks.append((round(expect / rate, 3), round((found - expect) / rate, 3)))
        expect = found
    tail = len(src) // 2 - expect
    return {'missing_ms': round(missing * 1000 / rate), 'repeated_ms': round(repeated * 1000 / rate),
            'unplayed_end_ms': round(tail * 1000 / rate), 'silent_ms': round(silent * 1000 / rate),
            'foreign_frames': unknown, 'breaks_s': breaks}


class Work(type(Path())):
    samples: dict


def main():
    args = sys.argv[1:]
    work = Work(args[0]).resolve()
    work.mkdir(parents=True, exist_ok=False)
    buffers = [int(v) for v in args[args.index('--buffer-time') + 1:]] if '--buffer-time' in args else []
    only = [a[7:] for a in args if a.startswith('--only=')]
    here = Path(__file__).resolve().parent
    subprocess.run(['gcc', '-shared', '-fPIC', '-O2', '-DPIC', '-o', str(work / 'rtsink.so'),
                    str(here / 'rtsink.c'), '-lasound'], check=True)
    work.samples = {rate: noise(work / f'noise-{rate}.flac', rate) for rate in (96000, 48000)}
    for mode in (only or ('direct', 'shared', 'shared-eq')):
        for source in ('file', 'server'):
            for at in (4.0, 7.3, 9.8):
                try:
                    print(mode, source, f'pause at {at}s:', run(work, mode, source, at, 2.0), flush=True)
                except Exception as error:
                    print(mode, source, at, 'FAILED', error, flush=True)
    for ms in buffers:
        print('direct file buffer_time', ms, 'ms:', run(work, 'direct', 'file', 5.0, 2.0, ms), flush=True)


if __name__ == '__main__':
    main()
