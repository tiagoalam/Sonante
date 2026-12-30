use super::*;
use std::{io::{BufRead, BufReader, Write}, net::TcpListener, os::unix::net::UnixStream,
    process::{Command, Stdio}, sync::{atomic::{AtomicUsize, Ordering}, Arc}, thread};

/// The registry and the engine log are one per process.
static SERIAL: Mutex<()> = Mutex::new(());
fn alone() -> MutexGuard<'static, ()> { SERIAL.lock().unwrap_or_else(|p| p.into_inner()) }

fn directory(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sonante-witness-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn header(bits: u8, rate: u32, channels: u8) -> Vec<u8> {
    let mut bytes = b"fLaC\x80\0\0\x22".to_vec();
    bytes.extend_from_slice(&[0; 34]);
    let packed = (rate << 12) | (u32::from(channels - 1) << 9) | (u32::from(bits - 1) << 4);
    bytes[18..22].copy_from_slice(&packed.to_be_bytes());
    bytes
}

#[test]
fn the_header_is_read_only_from_a_plain_flac_stream() {
    assert_eq!(flac_header(&header(24, 192_000, 2)), Some(Flac { bits: 24, rate: 192_000, channels: 2 }));
    assert_eq!(flac_header(&header(16, 44_100, 1)), Some(Flac { bits: 16, rate: 44_100, channels: 1 }));
    let mut tagged = b"ID3\x04\0\0\0\0\0\0".to_vec();
    tagged.extend(header(16, 44_100, 2));
    assert_eq!(flac_header(&tagged), None);
    assert_eq!(flac_header(&header(16, 44_100, 2)[..41]), None);
    assert_eq!(flac_header(b"RIFF"), None);
}

#[test]
fn a_resumed_stream_is_not_called_bit_perfect() {
    let _alone = alone();
    let root = directory("resumed");
    let log = root.join("mpd.log");
    fs::write(&log, "started\n").unwrap();
    set_engine_log(Some(log));
    let body = { let mut b = header(24, 96_000, 2); b.resize(1000, 7); b };
    let mut stream = begin("resumed", false, 200, Some(1000));
    stream.waiting();
    stream.received(&body[..400]);
    stream.interrupted();
    stream.waiting();
    stream.received(&body[400..]);
    stream.finish();
    drop(stream);
    assert_eq!(verdict("resumed"), Verdict::Faulty(Fault::Cut));
}

#[test]
fn each_fault_of_a_transfer_stays_until_the_stream_is_neither_current_nor_next() {
    let _alone = alone();
    let root = directory("unit");
    let log = root.join("mpd.log");
    fs::write(&log, "started\n").unwrap();
    set_engine_log(Some(log.clone()));
    let body = { let mut b = header(24, 96_000, 2); b.resize(1000, 7); b };
    let whole = |key: &str, partial: bool, status: u16, length: Option<u64>, sent: usize| {
        let mut stream = begin(key, partial, status, length);
        for chunk in body[..sent].chunks(10) { stream.waiting(); stream.received(chunk); }
        stream.finish();
    };
    let sound = Verdict::Sound(Flac { bits: 24, rate: 96_000, channels: 2 });
    whole("ok", false, 200, Some(1000), 1000);
    assert_eq!(verdict("ok"), sound);
    assert_eq!(verdict("never asked"), Verdict::Unknown);
    whole("cut", false, 200, Some(1000), 900);
    whole("partial", true, 206, Some(1000), 1000);
    whole("status", false, 206, Some(1000), 1000);
    whole("chunked", false, 200, None, 1000);
    refused("refused");
    for (key, fault) in [("cut", Fault::Cut), ("partial", Fault::Partial), ("status", Fault::Status),
        ("chunked", Fault::UnknownLength), ("refused", Fault::Status)] {
        assert_eq!(verdict(key), Verdict::Faulty(fault), "{key}");
    }
    // A clean request afterwards does not erase what happened.
    whole("cut", false, 200, Some(1000), 1000);
    assert_eq!(verdict("cut"), Verdict::Faulty(Fault::Cut));
    whole("resized", false, 200, Some(1000), 1000);
    whole("resized", false, 200, Some(999), 999);
    assert_eq!(verdict("resized"), Verdict::Faulty(Fault::LengthChanged));
    // Seeking: the header of the first request is not enough any more.
    whole("seek", false, 200, Some(1000), 1000);
    whole("seek", true, 206, Some(500), 500);
    assert_eq!(verdict("seek"), Verdict::Faulty(Fault::Partial));
    // A server that stops answering is judged while it is still silent.
    let mut slow = begin("slow", false, 200, Some(1000));
    slow.waiting(); slow.received(&body[..100]); slow.waiting();
    assert_eq!(verdict("slow"), sound);
    thread::sleep(STALL);
    assert_eq!(verdict("slow"), Verdict::Faulty(Fault::Stalled));
    drop(slow);
    // Silence reported by the engine after the stream began.
    let fresh = |text: &str| { let mut f = fs::OpenOptions::new().append(true).open(&log).unwrap(); f.write_all(text.as_bytes()).unwrap(); };
    whole("silent", false, 200, Some(1000), 1000);
    assert_eq!(verdict("silent"), sound);
    fresh("alsa_output: Decoder is too slow; playing silence to avoid xrun\n");
    assert_eq!(verdict("silent"), Verdict::Faulty(Fault::Silence));
    // The engine would not write it again so soon, so a stream that begins now is unproven too.
    whole("too soon", false, 200, Some(1000), 1000);
    assert_eq!(verdict("too soon"), Verdict::Faulty(Fault::Silence));
    // It was playing when the engine complained: it is disturbed too.
    assert_eq!(verdict("ok"), Verdict::Faulty(Fault::Silence));
    forget_all_but(&["ok"]);
    assert_eq!(verdict("silent"), Verdict::Unknown);
    assert_eq!(verdict("ok"), Verdict::Faulty(Fault::Silence), "kept while current");
    // A log that was replaced, or none at all, proves nothing.
    forget_all_but(&[]);
    fs::write(&log, "started again\n").unwrap();
    whole("ok", false, 200, Some(1000), 1000);
    assert_eq!(verdict("ok"), sound);
    fs::write(&log, "").unwrap();
    assert_eq!(verdict("ok"), Verdict::Faulty(Fault::NoEngineLog));
    set_engine_log(None);
    whole("unlogged", false, 200, Some(1000), 1000);
    assert_eq!(verdict("unlogged"), Verdict::Faulty(Fault::NoEngineLog));
    forget_all_but(&[]);
    fs::remove_dir_all(root).unwrap();
}

/// The same judgement through the real bridge, without an engine: what a client
/// receives, and what the witness then says of that address.
#[test]
fn the_bridge_witnesses_what_it_hands_over() {
    let _alone = alone();
    let root = directory("bridge");
    let log = root.join("mpd.log");
    fs::write(&log, "started\n").unwrap();
    set_engine_log(Some(log));
    let mut file = header(24, 96_000, 2);
    file.resize(300_000, 7);
    let file = Arc::new(file);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let fetch = |mode: Server, range: bool| {
        let (address, _) = serve(file.clone(), mode);
        let upstream = Arc::new(Test { client: reqwest::Client::new(), secret: "secret".into(), address: Mutex::new(address) });
        let (listener, port) = crate::navidrome::proxy::bind().unwrap();
        let stop = Arc::new(tokio::sync::Notify::new());
        crate::navidrome::proxy::start(listener, Arc::downgrade(&upstream), stop.clone());
        let url = format!("http://127.0.0.1:{port}/nav/secret/{}", crate::navidrome::api::proxy_id("t").unwrap());
        let body = runtime.block_on(async {
            let mut request = reqwest::Client::new().get(&url);
            if range { request = request.header("range", "bytes=1000-"); }
            match request.send().await { Ok(reply) => reply.bytes().await.map(|b| b.to_vec()).unwrap_or_default(), Err(_) => Vec::new() }
        });
        // The bridge closes its side after the last byte; let it put the verdict down.
        thread::sleep(Duration::from_millis(100));
        stop.notify_one();
        (verdict(&url), body)
    };
    let (sound, body) = fetch(Server::Clean, false);
    assert_eq!(sound, Verdict::Sound(Flac { bits: 24, rate: 96_000, channels: 2 }));
    assert_eq!(body, *file, "the bridge hands over the server's bytes");
    for (mode, range, fault) in [(Server::Clean, true, Fault::Partial), (Server::Cut { after: 50 }, false, Fault::Cut),
        (Server::Unsized, false, Fault::UnknownLength), (Server::Refuses, false, Fault::Status),
        (Server::Stop { after: 1, for_ms: 1500 }, false, Fault::Stalled)] {
        assert_eq!(fetch(mode, range).0, Verdict::Faulty(fault), "{mode:?}");
    }
    forget_all_but(&[]);
    fs::remove_dir_all(root).unwrap();
}

// ---- The distributed engine, on a virtual output, through the real bridge ----

const ENGINE: &str = "/usr/lib/sonante/runtimes/v1/mpd-direct";
const RATE: u32 = 96_000;
const SECONDS: u32 = 60;

#[derive(Debug, Clone, Copy)]
enum Server {
    Clean,
    /// Stops for this long once, after this many per cent of the file.
    Stop { after: usize, for_ms: u64 },
    /// Never stops for long, but delivers slower than the music plays.
    Trickle,
    Cut { after: usize },
    Unsized,
    Refuses,
    /// No server at all: the engine reads the same FLAC from disk, as a reference.
    Disk,
}

fn serve(file: Arc<Vec<u8>>, mode: Server) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/file.flac", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    thread::spawn(move || for stream in listener.incoming() {
        let (Ok(mut stream), file) = (stream, file.clone()) else { return };
        count.fetch_add(1, Ordering::SeqCst);
        thread::spawn(move || {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut line, mut start) = (String::new(), 0usize);
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    start = range.trim().split('-').next().unwrap_or("").parse().unwrap_or(0);
                }
                line.clear();
            }
            let head = match mode {
                Server::Refuses => "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n".to_owned(),
                Server::Unsized => "HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nConnection: close\r\n\r\n".to_owned(),
                _ if start > 0 => format!("HTTP/1.1 206 Partial Content\r\nContent-Type: audio/flac\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Length: {}\r\n\r\n",
                    file.len() - 1, file.len(), file.len() - start),
                _ => format!("HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\n\r\n", file.len()),
            };
            if stream.write_all(head.as_bytes()).is_err() || matches!(mode, Server::Refuses) { return; }
            let mut stopped = false;
            for (n, chunk) in file[start..].chunks(16 * 1024).enumerate() {
                let done = (start + n * 16 * 1024) * 100 / file.len();
                match mode {
                    Server::Stop { after, for_ms } if !stopped && done >= after && n > 4 => {
                        stopped = true;
                        thread::sleep(Duration::from_millis(for_ms));
                    }
                    // This noise needs about 550 kB/s; 16 kB every 40 ms is about 400.
                    Server::Trickle if n > 8 => thread::sleep(Duration::from_millis(40)),
                    Server::Cut { after } if done >= after => return,
                    _ => {}
                }
                if stream.write_all(chunk).is_err() { return; }
            }
        });
    });
    (address, requests)
}

struct Test { client: reqwest::Client, secret: String, address: Mutex<String> }
impl crate::navidrome::proxy::Upstream for Test {
    fn active(&self) -> bool { true }
    fn secret(&self) -> &str { &self.secret }
    fn original(&self, _: &str) -> Result<reqwest::RequestBuilder, String> {
        Ok(self.client.get(self.address.lock().unwrap().clone()))
    }
}

/// Stereo 24-bit noise, never silent for a whole frame, and its FLAC.
fn material(root: &Path) -> (Vec<i32>, Vec<u8>) {
    let mut state = 0x2545_f491u32;
    let samples: Vec<i32> = (0..RATE * SECONDS * 2).map(|_| {
        state ^= state << 13; state ^= state >> 17; state ^= state << 5;
        ((state >> 8) as i32 - (1 << 23)) / 4 | 1
    }).collect();
    let raw: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()[..3].to_vec()).collect();
    fs::write(root.join("in.raw"), raw).unwrap();
    assert!(Command::new("flac").args(["--silent", "--force-raw-format", "--endian=little", "--sign=signed",
        "--channels=2", "--bps=24", "--sample-rate=96000", "-o"]).arg(root.join("in.flac")).arg(root.join("in.raw"))
        .status().unwrap().success());
    (samples, fs::read(root.join("in.flac")).unwrap())
}

struct Engine { child: std::process::Child, socket: PathBuf }
impl Engine {
    fn command(&self, command: &str) -> String {
        let mut stream = UnixStream::connect(&self.socket).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        stream.write_all(format!("{command}\n").as_bytes()).unwrap();
        let mut reply = String::new();
        loop {
            line.clear();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "OK\n" { return reply; }
            assert!(!line.starts_with("ACK"), "{command}: {line}");
            reply.push_str(&line);
        }
    }
}
impl Drop for Engine { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

#[derive(Clone, Copy)]
enum Action { None, Seek, Pause(u64) }

struct Outcome { output: Vec<u8>, verdict: Verdict, ever_faulty: bool, requests: usize, warned: bool }

/// Plays once into `tools/stream-fault/rtsink.c`, which consumes by the clock and reports
/// its fill level, so the engine behaves as with a DAC.
fn play(root: &Path, flac: Arc<Vec<u8>>, mode: Server, action: Action) -> Outcome {
    let run = root.join(format!("run-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&run).unwrap();
    let recorded = run.join("out.raw");
    let plugin = root.join("rtsink.so");
    if !plugin.exists() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/stream-fault/rtsink.c");
        assert!(Command::new("gcc").args(["-shared", "-fPIC", "-O2", "-DPIC", "-o"]).arg(&plugin).arg(source)
            .arg("-lasound").status().unwrap().success());
    }
    fs::write(run.join("asound.conf"), format!("pcm_type.rtsink {{ lib \"{}\" }}\npcm.sink {{ type rtsink\n file \"{}\" }}\n",
        plugin.display(), recorded.display())).unwrap();
    let log = run.join("mpd.log");
    let socket = run.join("s");
    fs::write(run.join("mpd.conf"), format!("database {{\n plugin \"simple\"\n path \"{0}/db\"\n}}\nmusic_directory \"{0}\"\npid_file \"{0}/pid\"\nlog_file \"{1}\"\nbind_to_address \"{2}\"\nlog_level \"warning\"\nzeroconf_enabled \"no\"\naudio_buffer_size \"16384\"\nreplaygain \"off\"\naudio_output {{\n type \"alsa\"\n name \"Sonante Output\"\n device \"sink\"\n dop \"no\"\n mixer_type \"software\"\n replay_gain_handler \"none\"\n pcm_eof_flush \"yes\"\n}}\n", run.display(), log.display(), socket.display())).unwrap();
    set_engine_log(Some(log.clone()));
    let disk = flac.clone();
    let (address, requests) = serve(flac, mode);
    let upstream = Arc::new(Test { client: reqwest::Client::new(), secret: "secret".into(), address: Mutex::new(address) });
    let (listener, port) = crate::navidrome::proxy::bind().unwrap();
    let stop = Arc::new(tokio::sync::Notify::new());
    crate::navidrome::proxy::start(listener, Arc::downgrade(&upstream), stop.clone());
    let url = format!("http://127.0.0.1:{port}/nav/secret/{}", crate::navidrome::api::proxy_id("t").unwrap());
    let child = Command::new(ENGINE).arg("--no-daemon").arg(run.join("mpd.conf"))
        .env_clear().env("PATH", "/usr/bin:/bin").env("HOME", &run).env("XDG_RUNTIME_DIR", &run)
        .env("ALSA_CONFIG_PATH", run.join("asound.conf"))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let engine = Engine { child, socket };
    for _ in 0..500 {
        if UnixStream::connect(&engine.socket).is_ok() { break; }
        thread::sleep(Duration::from_millis(10));
    }
    if matches!(mode, Server::Disk) {
        fs::write(run.join("disk.flac"), &*disk).unwrap();
        engine.command("update");
        while engine.command("status").contains("updating_db") { thread::sleep(Duration::from_millis(20)); }
        engine.command("addid \"disk.flac\"");
    } else {
        engine.command(&format!("addid \"{url}\""));
    }
    engine.command("play");
    let started = Instant::now();
    let (mut ever_faulty, mut last, mut acted, mut heard) = (false, Verdict::Unknown, false, false);
    loop {
        thread::sleep(Duration::from_millis(100));
        let status = engine.command("status");
        let now = verdict(&url);
        ever_faulty |= matches!(now, Verdict::Faulty(_));
        if status.contains("state: play") { heard = true; last = now; }
        let at = if matches!(action, Action::Seek) { 30 } else { 3 };
        if !acted && started.elapsed() >= Duration::from_secs(at) && !matches!(action, Action::None) {
            acted = true;
            match action {
                Action::Seek => { engine.command("seekcur 1"); }
                Action::Pause(seconds) => {
                    engine.command("pause 1");
                    thread::sleep(Duration::from_secs(seconds));
                    engine.command("pause 0");
                }
                Action::None => {}
            }
        }
        if status.contains("state: stop") && (heard || started.elapsed() > Duration::from_secs(8)) { break; }
        assert!(started.elapsed() < Duration::from_secs(200), "{mode:?} did not end: {status}");
    }
    last = match verdict(&url) { faulty @ Verdict::Faulty(_) => faulty, _ => last };
    let warned = fs::read_to_string(&log).unwrap_or_default().contains("Decoder is too slow");
    drop(engine);
    stop.notify_one();
    forget_all_but(&[]);
    let output = fs::read(&recorded).unwrap_or_default();
    fs::remove_dir_all(run).unwrap();
    Outcome { output, verdict: last, ever_faulty, requests: requests.load(Ordering::SeqCst), warned }
}

/// Every frame of the source, in order, and only zeros after it. Otherwise,
/// where the output first differs and how many source frames are then missing.
fn compare(output: &[u8], samples: &[i32]) -> Result<(), String> {
    let words: Vec<i32> = output.chunks_exact(4).map(|w| i32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
    // The engine hands 24-bit audio to ALSA in the high or the low bytes of 32.
    let high = words.first() == Some(&(samples[0] << 8));
    let same = |w: i32, s: i32| if high { w == s << 8 } else { (w << 8) >> 8 == s };
    let common = words.iter().zip(samples).take_while(|(&w, &s)| same(w, s)).count();
    if common == samples.len() && words[common..].iter().all(|&w| w == 0) { return Ok(()); }
    let at = common / 2;
    // Does the rest of the output continue the source a little further on?
    let rest = &words[at * 2..];
    let zeros = rest.iter().take_while(|&&w| w == 0).count() / 2;
    for start in [at, at + zeros] {
        let tail = &words[start * 2..];
        if tail.len() < 2000 { continue; }
        for skip in 0..200_000 {
            let from = (at + skip) * 2;
            if from + 2000 > samples.len() { break; }
            if tail[..2000].iter().zip(&samples[from..]).all(|(&w, &s)| same(w, s)) {
                let after = tail.iter().zip(&samples[from..]).take_while(|(&w, &s)| same(w, s)).count();
                let whole = from + after == samples.len() && tail[after..].iter().all(|&w| w == 0);
                return Err(format!("differs at frame {at}: {} silent frames, {skip} source frames missing, then {}",
                    start - at, if whole { "identical to the end" } else { "differs again" }));
            }
        }
    }
    Err(format!("differs at frame {at} of {} and does not come back", samples.len() / 2))
}

/// The output ends with exactly these samples, and then only zeros.
fn ends_with(output: &[u8], samples: &[i32]) -> bool {
    let words: Vec<i32> = output.chunks_exact(4).map(|w| i32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
    let end = words.len() - words.iter().rev().take_while(|&&w| w == 0).count();
    // Frames end on the right channel, which the source never leaves at zero.
    let Some(tail) = end.checked_sub(samples.len()).map(|start| &words[start..end]) else { return false };
    let high = tail[0] == samples[0] << 8;
    tail.iter().zip(samples).all(|(&w, &s)| if high { w == s << 8 } else { (w << 8) >> 8 == s })
}

/// Run alone: `cargo test --lib faulty_server -- --ignored --nocapture`. Needs the
/// installed engine and `flac`; plays into a virtual output, never into a device.
#[test]
#[ignore = "needs the distributed engine and takes several minutes"]
fn with_a_faulty_server_the_badge_never_covers_samples_that_differ() {
    let _alone = alone();
    let root = directory("engine");
    let (samples, flac) = material(&root);
    let flac = Arc::new(flac);
    let mut failures = Vec::new();
    for (name, mode, action, must_be_sound) in [
        ("clean", Server::Clean, Action::None, true),
        ("pause 30 s", Server::Clean, Action::Pause(30), false),
        ("pause 30 s, file on disk", Server::Disk, Action::Pause(30), false),
        ("stops 5 s near the start", Server::Stop { after: 1, for_ms: 5000 }, Action::None, false),
        // Shorter than the bridge's own limit: only the engine's warning can catch it.
        ("stops 0.7 s near the start", Server::Stop { after: 1, for_ms: 700 }, Action::None, false),
        ("stops 5 s near the end", Server::Stop { after: 85, for_ms: 5000 }, Action::None, false),
        ("trickles", Server::Trickle, Action::None, false),
        ("cut half way", Server::Cut { after: 50 }, Action::None, false),
        ("no length", Server::Unsized, Action::None, false),
        ("refuses", Server::Refuses, Action::None, false),
        ("seek", Server::Clean, Action::Seek, false),
    ] {
        if std::env::var("SONANTE_SCENARIO").is_ok_and(|only| !name.contains(&only)) { continue; }
        let outcome = play(&root, flac.clone(), mode, action);
        let compared = compare(&outcome.output, &samples);
        let same = compared.is_ok();
        println!("{name}: samples {} | output {} frames | badge {:?} | ever off {} | engine warned {} | server requests {}",
            compared.clone().err().unwrap_or_else(|| "identical".into()), outcome.output.len() / 8, outcome.verdict,
            outcome.ever_faulty, outcome.warned, outcome.requests);
        let sound = matches!(outcome.verdict, Verdict::Sound(_));
        if must_be_sound && !(same && sound && !outcome.ever_faulty) { failures.push(format!("{name}: should be sound and identical")); }
        // The rule of item 3: nothing the network did may end with samples changed and the badge on.
        if name.starts_with("pause") {
            // A pause is not the network's doing: it is judged against the file on disk.
            if !compared.clone().err().is_some_and(|why| why.ends_with("identical to the end")) && !same {
                failures.push(format!("{name}: the stream did not survive"));
            }
        } else if name.starts_with("seek") {
            // Served from what the engine already holds: after the jump back, the source
            // from second 1 to the end, exactly. A new request would have to turn the badge off.
            if outcome.requests > 1 && sound { failures.push(format!("{name}: a partial request left the badge on")); }
            let again = &samples[RATE as usize * 2..];
            if outcome.requests == 1 && !ends_with(&outcome.output, again) { failures.push(format!("{name}: the replayed samples differ")); }
        } else if name.contains("0.7 s") {
            if !same && sound { failures.push(format!("{name}: badge left on over changed samples")); }
        } else if !must_be_sound && sound {
            failures.push(format!("{name}: badge left on"));
        }
    }
    fs::remove_dir_all(root).unwrap();
    assert!(failures.is_empty(), "{failures:#?}");
}
