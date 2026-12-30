//! Explicit loopback-only HTTP Range bridge for pre-authorized DSF readers.
//!
//! The request path contains only an ephemeral random capability and a route
//! generated from readers already supplied by the backend. It never resolves
//! filesystem paths. This module is intentionally not started from app setup.

use sonante_sqlite_catalog::SacdDsfReader;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 4;
const BODY_BLOCK_BYTES: usize = 64 * 1024;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);
/// How often a body write that the engine is not taking looks at the session again.
const WRITE_POLL: Duration = Duration::from_millis(200);
/// A block taken faster than this means the engine is still filling its buffer.
const HUNGRY_SEND: Duration = Duration::from_millis(20);
const ACCEPT_POLL: Duration = Duration::from_millis(10);

type ReaderRoutes = Arc<BTreeMap<String, Arc<Mutex<SacdDsfReader>>>>;

/// One playback queue's temporary media capabilities. The MPD receives only
/// URLs from this server; the logical locators remain on the queue metadata.
pub(crate) struct SacdPlaybackSession {
    _server: SacdDsfServer,
    urls: BTreeMap<String, String>,
}

impl SacdPlaybackSession {
    pub(crate) fn bind(entries: Vec<(String, SacdDsfReader)>) -> io::Result<Self> {
        if entries.is_empty() || entries.len() > 64 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "SACD playback session size is invalid"));
        }
        let mut locators = Vec::with_capacity(entries.len());
        let mut readers = Vec::with_capacity(entries.len());
        for (locator, reader) in entries {
            if !crate::sqlite_library::SqliteLibraryState::is_sqlite_sacd_locator(&locator)
                || locators.iter().any(|existing| existing == &locator)
            {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "SACD playback locator is invalid or duplicated"));
            }
            locators.push(locator);
            readers.push(reader);
        }
        let server = SacdDsfServer::bind(readers)?;
        let urls = locators.iter().enumerate().filter_map(|(index, locator)| {
            server.url_for(index).map(|url| (locator.clone(), url))
        }).collect::<BTreeMap<_, _>>();
        if urls.len() != locators.len() {
            return Err(io::Error::new(io::ErrorKind::AddrNotAvailable, "SACD session route registration failed"));
        }
        Ok(Self { _server: server, urls })
    }

    pub(crate) fn url_for(&self, locator: &str) -> Option<&str> {
        self.urls.get(locator).map(String::as_str)
    }
}

impl crate::audio::QueueMediaResource for SacdPlaybackSession {
    fn owns_transport(&self, locator: &str, uri: &str) -> bool {
        self.urls.get(locator).is_some_and(|owned| owned == uri)
    }
}

pub(crate) struct SacdDsfServer {
    address: SocketAddr,
    token: String,
    route_ids: Vec<String>,
    stopped: Arc<AtomicBool>,
    routes: ReaderRoutes,
    active: Arc<Mutex<BTreeMap<u64, TcpStream>>>,
    listener_thread: Option<JoinHandle<()>>,
}

impl SacdDsfServer {
    /// Bind to loopback only. Each vector entry is an already-authorized,
    /// identity-checked DSF reader; callers cannot register arbitrary paths.
    pub(crate) fn bind(readers: Vec<SacdDsfReader>) -> io::Result<Self> {
        if readers.is_empty() || readers.len() > 64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "SACD server requires between 1 and 64 authorized readers",
            ));
        }
        let token = random_hex(32)?;
        let route_ids = (0..readers.len())
            .map(|index| format!("r{index:02x}"))
            .collect::<Vec<_>>();
        let routes = Arc::new(
            route_ids
                .iter()
                .cloned()
                .zip(
                    readers
                        .into_iter()
                        .map(|reader| Arc::new(Mutex::new(reader))),
                )
                .collect::<BTreeMap<_, _>>(),
        );
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        if !address.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "SACD media listener did not bind to loopback",
            ));
        }

        let stopped = Arc::new(AtomicBool::new(false));
        let active = Arc::new(Mutex::new(BTreeMap::new()));
        let listener_stopped = stopped.clone();
        let listener_active = active.clone();
        let listener_routes = routes.clone();
        let listener_token = token.clone();
        let listener_thread = thread::Builder::new()
            .name("sonante-sacd-http".into())
            .spawn(move || {
                let mut workers: Vec<JoinHandle<()>> = Vec::new();
                let next_id = AtomicU64::new(1);
                while !listener_stopped.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, peer)) => {
                            // A loopback listener should only receive loopback
                            // peers; reject anything unexpected defensively.
                            if !peer.ip().is_loopback() {
                                let _ = response_empty(&stream, 404, "Not Found", &[]);
                                continue;
                            }
                            // Make accepted socket mode explicit: some Unix
                            // systems inherit O_NONBLOCK from the listener.
                            if stream.set_nonblocking(false).is_err() {
                                continue;
                            }
                            if stream.set_read_timeout(Some(SOCKET_TIMEOUT)).is_err()
                                || stream.set_write_timeout(Some(WRITE_POLL)).is_err()
                            {
                                continue;
                            }
                            let id = next_id.fetch_add(1, Ordering::Relaxed);
                            let mut guard = listener_active
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if guard.len() >= MAX_CONNECTIONS {
                                drop(guard);
                                let _ = response_empty(&stream, 503, "Service Unavailable", &[]);
                                continue;
                            }
                            let tracked = match stream.try_clone() {
                                Ok(stream) => stream,
                                Err(_) => continue,
                            };
                            guard.insert(id, tracked);
                            drop(guard);

                            let thread_routes = listener_routes.clone();
                            let thread_token = listener_token.clone();
                            let thread_stopped = listener_stopped.clone();
                            let thread_active = listener_active.clone();
                            match thread::Builder::new()
                                .name("sonante-sacd-http-request".into())
                                .spawn(move || {
                                    serve_connection(
                                        stream,
                                        &thread_token,
                                        &thread_routes,
                                        &thread_stopped,
                                    );
                                    thread_active
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                                        .remove(&id);
                                }) {
                                Ok(worker) => workers.push(worker),
                                Err(_) => {
                                    listener_active
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                                        .remove(&id);
                                }
                            }
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(ACCEPT_POLL)
                        }
                        Err(_) => break,
                    }
                    let mut index = 0;
                    while index < workers.len() {
                        if workers[index].is_finished() {
                            let worker = workers.swap_remove(index);
                            let _ = worker.join();
                        } else {
                            index += 1;
                        }
                    }
                }

                for stream in listener_active
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .values()
                {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                for worker in workers {
                    let _ = worker.join();
                }
            })?;

        Ok(Self {
            address,
            token,
            route_ids,
            stopped,
            routes,
            active,
            listener_thread: Some(listener_thread),
        })
    }

    pub(crate) fn address(&self) -> SocketAddr {
        self.address
    }

    #[cfg(test)]
    fn active_count(&self) -> usize {
        self.active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// The caller must keep the returned capability private and must not log
    /// it. It expires when this server is shut down or dropped.
    pub(crate) fn url_for(&self, index: usize) -> Option<String> {
        if self.stopped.load(Ordering::Acquire) {
            return None;
        }
        let route = self.route_ids.get(index)?;
        Some(format!(
            "http://{}/s/{}/{route}.dsf",
            self.address, self.token
        ))
    }

    pub(crate) fn shutdown(&mut self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        for stream in self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
        for route in self.routes.values() {
            route
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .cancel();
        }
        if let Some(join) = self.listener_thread.take() {
            let _ = join.join();
        }
        self.token.clear();
    }
}

impl Drop for SacdDsfServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn random_hex(bytes: usize) -> io::Result<String> {
    let mut random = vec![0; bytes];
    getrandom::fill(&mut random)
        .map_err(|error| io::Error::other(format!("generate SACD capability: {error}")))?;
    let mut output = String::with_capacity(bytes * 2);
    for byte in random {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    Ok(output)
}

struct Request {
    method: String,
    target: String,
    range: Option<String>,
}

fn read_request(stream: &mut TcpStream) -> io::Result<Request> {
    let mut bytes = Vec::with_capacity(1024);
    let mut chunk = [0; 1024];
    loop {
        if bytes.len() >= MAX_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "request header is too large",
            ));
        }
        let count = stream.read(&mut chunk)?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "request ended early",
            ));
        }
        bytes.extend_from_slice(&chunk[..count]);
        if bytes.len() > MAX_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "request header is too large",
            ));
        }
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            if end + 4 != bytes.len() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "request bodies and pipelining are not supported",
                ));
            }
            return parse_request(&bytes[..end]);
        }
    }
}

fn parse_request(header: &[u8]) -> io::Result<Request> {
    let text = std::str::from_utf8(header)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "request is not ASCII/UTF-8"))?;
    if !text.is_ascii() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "request is not ASCII",
        ));
    }
    let mut lines = text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "request line is missing"))?;
    let mut words = request_line.split(' ');
    let method = words.next().unwrap_or_default();
    let target = words.next().unwrap_or_default();
    let version = words.next().unwrap_or_default();
    if method.is_empty()
        || target.is_empty()
        || !matches!(version, "HTTP/1.0" | "HTTP/1.1")
        || words.next().is_some()
        || !target.starts_with('/')
        || target
            .bytes()
            .any(|byte| matches!(byte, b'?' | b'#' | b'\\' | b'%'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "malformed request line",
        ));
    }
    let mut range = None;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed header"))?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "malformed header name",
            ));
        }
        if name.eq_ignore_ascii_case("transfer-encoding")
            || (name.eq_ignore_ascii_case("content-length") && value.trim() != "0")
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "request body is not supported",
            ));
        }
        if name.eq_ignore_ascii_case("range") {
            if range.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "duplicate range header",
                ));
            }
            range = Some(value.trim().to_owned());
        }
    }
    Ok(Request {
        method: method.to_owned(),
        target: target.to_owned(),
        range,
    })
}

fn serve_connection(
    mut stream: TcpStream,
    token: &str,
    routes: &ReaderRoutes,
    stopped: &AtomicBool,
) {
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(_) => {
            let _ = response_empty(&stream, 400, "Bad Request", &[]);
            return;
        }
    };
    if !matches!(request.method.as_str(), "GET" | "HEAD") {
        let _ = response_empty(
            &stream,
            405,
            "Method Not Allowed",
            &[("Allow", "GET, HEAD".into())],
        );
        return;
    }
    let Some((provided_token, route_id)) = parse_target(&request.target) else {
        let _ = response_empty(&stream, 404, "Not Found", &[]);
        return;
    };
    if !constant_time_eq(provided_token.as_bytes(), token.as_bytes()) {
        let _ = response_empty(&stream, 404, "Not Found", &[]);
        return;
    }
    let Some(reader) = routes.get(route_id) else {
        let _ = response_empty(&stream, 404, "Not Found", &[]);
        return;
    };
    if stopped.load(Ordering::Acquire) {
        let _ = response_empty(&stream, 503, "Service Unavailable", &[]);
        return;
    }
    // Access to each virtual reader is serialized. This keeps the mutable
    // scarletbook cursor state exclusive while the process-wide connection
    // bound prevents an unbounded queue of waiting requests.
    let size = reader
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .size();
    let selected = match request.range.as_deref() {
        None => (0, size.saturating_sub(1), false),
        Some(header) => match parse_range(header, size) {
            Ok(range) => (range.0, range.1, true),
            Err(()) => {
                let _ = response_empty(
                    &stream,
                    416,
                    "Range Not Satisfiable",
                    &[("Content-Range", format!("bytes */{size}"))],
                );
                return;
            }
        },
    };
    let (start, end, partial) = selected;
    let content_length = if size == 0 { 0 } else { end - start + 1 };
    let mut header = if partial {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {content_length}\r\nContent-Range: bytes {start}-{end}/{size}\r\n"
        )
    } else {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {content_length}\r\n")
    };
    header
        .push_str("Content-Type: audio/x-dsf\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n");
    if stream.write_all(header.as_bytes()).is_err() || request.method == "HEAD" || size == 0 {
        return;
    }

    let mut offset = start;
    let mut remaining = content_length;
    let mut buffer = [0; BODY_BLOCK_BYTES];
    while remaining > 0 && !stopped.load(Ordering::Acquire) {
        let requested = remaining.min(buffer.len() as u64) as usize;
        let read = {
            let _reading = crate::sacd_background::ForegroundRead::begin();
            reader
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .read_at(offset, &mut buffer[..requested])
        };
        let count = match read {
            Ok(count) if count > 0 => count,
            _ => return,
        };
        let sending = std::time::Instant::now();
        if !send_body(&mut stream, &buffer[..count], stopped) {
            return;
        }
        if sending.elapsed() < HUNGRY_SEND {
            crate::sacd_background::engine_is_hungry();
        }
        offset = offset.saturating_add(count as u64);
        remaining = remaining.saturating_sub(count as u64);
    }
}

/// Sends a block of the body, carrying on from the byte where a partial write stopped.
///
/// A paused engine, or one with a full buffer, takes nothing for as long as it likes, so
/// there is no deadline: only a socket the engine closed, or the end of the session, ends
/// the wait. False means the response cannot go on.
fn send_body(stream: &mut impl Write, mut bytes: &[u8], stopped: &AtomicBool) -> bool {
    while !bytes.is_empty() {
        if stopped.load(Ordering::Acquire) {
            return false;
        }
        match stream.write(bytes) {
            Ok(0) => return false,
            Ok(sent) => bytes = &bytes[sent..],
            Err(error) if matches!(error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {}
            Err(_) => return false,
        }
    }
    true
}

fn parse_target(target: &str) -> Option<(&str, &str)> {
    let rest = target.strip_prefix("/s/")?;
    let (token, route) = rest.split_once('/')?;
    let route = route.strip_suffix(".dsf")?;
    if token.len() != 64
        || !token.bytes().all(|byte| byte.is_ascii_hexdigit())
        || route.is_empty()
        || !route.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return None;
    }
    Some((token, route))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |difference, (left, right)| difference | (left ^ right))
        == 0
}

fn parse_range(value: &str, size: u64) -> Result<(u64, u64), ()> {
    if size == 0 {
        return Err(());
    }
    let (unit, spec) = value.split_once('=').ok_or(())?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return Err(());
    }
    if spec.is_empty() || spec.contains(',') {
        return Err(());
    }
    let (first, last) = spec.split_once('-').ok_or(())?;
    if first.is_empty() {
        let suffix = last.parse::<u64>().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        let length = suffix.min(size);
        return Ok((size - length, size - 1));
    }
    let start = first.parse::<u64>().map_err(|_| ())?;
    if start >= size {
        return Err(());
    }
    let end = if last.is_empty() {
        size - 1
    } else {
        let end = last.parse::<u64>().map_err(|_| ())?;
        if end < start {
            return Err(());
        }
        end.min(size - 1)
    };
    Ok((start, end))
}

fn response_empty(
    stream: &TcpStream,
    status: u16,
    reason: &str,
    extra: &[(&str, String)],
) -> io::Result<()> {
    let mut response =
        format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n");
    for (name, value) in extra {
        response.push_str(name);
        response.push_str(": ");
        response.push_str(value);
        response.push_str("\r\n");
    }
    response.push_str("\r\n");
    let mut stream = stream;
    stream.write_all(response.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sacd_media::{
        open_cached_dsf_reader, SacdIndexWorker, SacdWorkerStatus, SACD_TEST_LOCK,
    };
    use sonante_sqlite_catalog::{Catalog, SacdAreaSlot, SacdIndexCancellation};
    use std::{
        fs,
        io::{Read, Write},
        sync::atomic::{AtomicU64, Ordering},
        time::{Duration, Instant},
    };

    static NEXT: AtomicU64 = AtomicU64::new(1);
    const FIXTURE: &[u8] =
        include_bytes!("../../experiments/sacd-iso/tests/fixtures/dst-features-2ch-6ch.iso");

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "sonante-sacd-http-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn indexed_reader(temp: &TempDir) -> SacdDsfReader {
        let root = temp.0.join("library");
        let db = temp.0.join("catalog.sqlite3");
        let cache = temp.0.join("app-data");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("fixture.iso"), FIXTURE).unwrap();
        let mut catalog = Catalog::open(&db).unwrap();
        let source = catalog.add_source(&root, "fixture").unwrap();
        let locator = catalog
            .sacd_albums_for_source(source.source_id)
            .unwrap()
            .into_iter()
            .find(|album| album.area_slot == SacdAreaSlot::Stereo)
            .unwrap()
            .tracks[0]
            .locator
            .encode()
            .unwrap();
        drop(catalog);

        let mut worker =
            SacdIndexWorker::start(db.clone(), cache.clone(), locator.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match worker.status() {
                SacdWorkerStatus::Ready(_) => break,
                SacdWorkerStatus::Failed(error) | SacdWorkerStatus::Obsolete(error) => {
                    panic!("SACD index worker failed: {error}")
                }
                SacdWorkerStatus::Cancelled => panic!("SACD index worker cancelled"),
                SacdWorkerStatus::NotStarted | SacdWorkerStatus::Indexing(_) => {
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        worker.join();
        open_cached_dsf_reader(&db, &cache, &locator, SacdIndexCancellation::default()).unwrap()
    }

    fn request(
        address: SocketAddr,
        target: &str,
        method: &str,
        headers: &[(&str, &str)],
    ) -> Vec<u8> {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        write!(stream, "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n").unwrap();
        for (name, value) in headers {
            write!(stream, "{name}: {value}\r\n").unwrap();
        }
        stream.write_all(b"\r\n").unwrap();
        let mut response = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            if let Some(end) = response.windows(4).position(|window| window == b"\r\n\r\n") {
                let header_end = end + 4;
                let header = String::from_utf8_lossy(&response[..end]);
                let declared = header
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                let expected = header_end + if method == "HEAD" { 0 } else { declared };
                if response.len() >= expected {
                    response.truncate(expected);
                    return response;
                }
            }
            let count = stream
                .read(&mut chunk)
                .unwrap_or_else(|error| panic!("HTTP {method} response failed: {error}"));
            if count == 0 {
                return response;
            }
            response.extend_from_slice(&chunk[..count]);
        }
    }

    fn header_end(response: &[u8]) -> usize {
        response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .unwrap()
            + 4
    }

    fn request_target(url: &str) -> String {
        let without_scheme = url.strip_prefix("http://").unwrap();
        format!("/{}", without_scheme.split_once('/').unwrap().1)
    }
    /// Serves every stereo track of an image through the application's bridge, for
    /// tools/audio-check/sacd.py. Writes each track's address and whole DSF into the
    /// directory, then serves until standard input closes.
    #[test]
    #[ignore = "serves a SACD image for tools/audio-check"]
    fn serve_sacd_image_for_audio_check() {
        let root = std::path::PathBuf::from(std::env::var("SONANTE_AUDIO_CHECK_ROOT").unwrap());
        let iso = std::path::PathBuf::from(std::env::var("SONANTE_AUDIO_CHECK_ISO").unwrap());
        let (database, cache) = (root.join("catalog.sqlite3"), root.join("app-data"));
        let mut catalog = Catalog::open(&database).unwrap();
        let source = catalog.add_source(iso.parent().unwrap(), "audio-check").unwrap();
        let locators: Vec<String> = catalog.sacd_albums_for_source(source.source_id).unwrap().into_iter()
            .find(|album| album.area_slot == SacdAreaSlot::Stereo).unwrap()
            .tracks.iter().map(|track| track.locator.encode().unwrap()).collect();
        drop(catalog);
        // "quick" plays without the index, as a first session does, while it is built
        // behind; the reference files still come from exact readers, over a cache apart.
        let quick = std::env::var("SONANTE_AUDIO_CHECK_MODE").is_ok_and(|mode| mode == "quick");
        let playing_cache = cache.clone();
        let cache = if quick { root.join("reference-data") } else { cache };
        let mut entries = Vec::new();
        for (number, locator) in locators.iter().enumerate() {
            let mut worker = SacdIndexWorker::start(database.clone(), cache.clone(), locator.clone()).unwrap();
            worker.join();
            assert!(matches!(worker.status(), SacdWorkerStatus::Ready(_)), "{:?}", worker.status());
            let mut reader = open_cached_dsf_reader(&database, &cache, locator, SacdIndexCancellation::default()).unwrap();
            let mut file = fs::File::create(root.join(format!("track-{number}.dsf"))).unwrap();
            std::io::copy(&mut reader, &mut file).unwrap();
            let fresh = if quick {
                let reader = crate::sacd_media::open_playback_reader(&database, &playing_cache, locator, number == 0)
                    .unwrap().expect("starts without the index");
                assert!(reader.is_provisional());
                reader
            } else {
                open_cached_dsf_reader(&database, &cache, locator, SacdIndexCancellation::default()).unwrap()
            };
            entries.push((locator.clone(), fresh));
        }
        let session = SacdPlaybackSession::bind(entries).unwrap();
        let urls: Vec<&str> = locators.iter().map(|locator| session.url_for(locator).unwrap()).collect();
        fs::write(root.join("urls.tmp"), urls.join("\n")).unwrap();
        fs::rename(root.join("urls.tmp"), root.join("urls")).unwrap();
        if quick {
            crate::sacd_background::schedule(database.clone(), playing_cache.clone(), locators[0].clone());
        }
        let mut line = String::new();
        while std::io::stdin().read_line(&mut line).unwrap() != 0 { line.clear(); }
    }

    /// Takes a few bytes, then nothing for a while, as a socket does in front of a paused engine.
    struct Stalling {
        taken: Vec<u8>,
        calls: usize,
        stop_after: Option<(usize, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    }

    impl Write for Stalling {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.calls += 1;
            if let Some((calls, stopped)) = &self.stop_after {
                if self.calls > *calls { stopped.store(true, Ordering::Release); }
            }
            if self.calls % 40 != 0 { return Err(io::ErrorKind::WouldBlock.into()); }
            let sent = bytes.len().min(7);
            self.taken.extend_from_slice(&bytes[..sent]);
            Ok(sent)
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }

    #[test]
    fn body_write_waits_without_a_deadline_and_resumes_at_the_right_byte() {
        let body: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let running = std::sync::atomic::AtomicBool::new(false);
        let mut socket = Stalling { taken: Vec::new(), calls: 0, stop_after: None };
        assert!(send_body(&mut socket, &body, &running));
        assert_eq!(socket.taken, body);
    }

    #[test]
    fn ending_the_session_ends_a_stalled_body_write() {
        let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut socket = Stalling { taken: Vec::new(), calls: 0, stop_after: Some((100, stopped.clone())) };
        assert!(!send_body(&mut socket, &[0; 1000], &stopped));
    }

    /// A real socket whose peer reads nothing: ending the session frees it and its thread.
    #[test]
    fn a_stalled_engine_connection_is_released_within_a_second() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut served, _) = listener.accept().unwrap();
        served.set_write_timeout(Some(WRITE_POLL)).unwrap();
        let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stopped.clone();
        let writer = thread::spawn(move || send_body(&mut served, &vec![0; 64 << 20], &flag));
        thread::sleep(Duration::from_millis(500));
        assert!(!writer.is_finished(), "the write must still be waiting for the engine");
        let asked = Instant::now();
        stopped.store(true, Ordering::Release);
        assert!(!writer.join().unwrap());
        assert!(asked.elapsed() < Duration::from_secs(1), "{:?}", asked.elapsed());
    }

    #[test]
    fn loopback_server_serves_authenticated_ranges_and_shuts_down() {
        let _serial = SACD_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let temp = TempDir::new();
        let reader = indexed_reader(&temp);
        let size = reader.size();
        let mut server = SacdDsfServer::bind(vec![reader]).unwrap();
        assert!(server.address().ip().is_loopback());
        let full_url = server.url_for(0).unwrap();
        let target = request_target(&full_url);

        let head = request(server.address(), &target, "HEAD", &[]);
        assert!(head.starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert!(String::from_utf8_lossy(&head).contains(&format!("Content-Length: {size}\r\n")));
        assert!(head.len() == header_end(&head));

        let initial = request(server.address(), &target, "GET", &[("Range", "bytes=0-27")]);
        assert!(initial.starts_with(b"HTTP/1.1 206 Partial Content\r\n"));
        assert!(String::from_utf8_lossy(&initial).contains("Content-Range: bytes 0-27/"));
        let body = &initial[header_end(&initial)..];
        assert_eq!(body.len(), 28);
        assert_eq!(&body[..4], b"DSD ");

        if size <= 8 * 1024 * 1024 {
            let complete = request(server.address(), &target, "GET", &[]);
            assert!(complete.starts_with(b"HTTP/1.1 200 OK\r\n"));
            assert_eq!(complete.len() - header_end(&complete), size as usize);
        }

        let mid_start = size / 2;
        let mid = request(
            server.address(),
            &target,
            "GET",
            &[("Range", &format!("bytes={mid_start}-{}", mid_start + 31))],
        );
        assert!(mid.starts_with(b"HTTP/1.1 206 Partial Content\r\n"));
        assert_eq!(mid.len() - header_end(&mid), 32);

        let concurrent_target_a = target.clone();
        let concurrent_target_b = target.clone();
        let address = server.address();
        let first = thread::spawn(move || {
            request(
                address,
                &concurrent_target_a,
                "GET",
                &[("Range", "bytes=120-220")],
            )
        });
        let second = thread::spawn(move || {
            request(
                address,
                &concurrent_target_b,
                "GET",
                &[("Range", "bytes=240-340")],
            )
        });
        for response in [first.join().unwrap(), second.join().unwrap()] {
            assert!(response.starts_with(b"HTTP/1.1 206 Partial Content\r\n"));
            assert_eq!(response.len() - header_end(&response), 101);
        }

        let end_start = size - 16;
        let tail = request(
            server.address(),
            &target,
            "GET",
            &[("Range", &format!("bytes={end_start}-"))],
        );
        assert!(tail.starts_with(b"HTTP/1.1 206 Partial Content\r\n"));
        assert_eq!(tail.len() - header_end(&tail), 16);

        for range in [
            "bytes=999999999999999999999-",
            "bytes=0-1,4-5",
            "not-a-range",
        ] {
            let response = request(server.address(), &target, "GET", &[("Range", range)]);
            assert!(response.starts_with(b"HTTP/1.1 416 Range Not Satisfiable\r\n"));
            assert!(String::from_utf8_lossy(&response)
                .contains(&format!("Content-Range: bytes */{size}\r\n")));
        }

        let (_, target_tail) = target.strip_prefix("/s/").unwrap().split_once('/').unwrap();
        let invalid_token = format!(
            "/s/0000000000000000000000000000000000000000000000000000000000000000/{target_tail}"
        );
        assert!(request(server.address(), &invalid_token, "GET", &[])
            .starts_with(b"HTTP/1.1 404 Not Found\r\n"));
        assert!(request(server.address(), "/s/../etc/passwd", "GET", &[])
            .starts_with(b"HTTP/1.1 404 Not Found\r\n"));
        assert!(request(server.address(), &target, "POST", &[])
            .starts_with(b"HTTP/1.1 405 Method Not Allowed\r\n"));
        assert!(request(server.address(), "/s/broken", "GET", &[])
            .starts_with(b"HTTP/1.1 404 Not Found\r\n"));

        let malformed = TcpStream::connect(server.address()).unwrap();
        malformed
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut malformed = malformed;
        malformed
            .write_all(b"GET /s/x HTTP/1.1\r\nBroken Header\r\n\r\n")
            .unwrap();
        let mut malformed_response = Vec::new();
        malformed.read_to_end(&mut malformed_response).unwrap();
        assert!(malformed_response.starts_with(b"HTTP/1.1 400 Bad Request\r\n"));

        let mut disconnected = TcpStream::connect(server.address()).unwrap();
        write!(
            disconnected,
            "GET {target} HTTP/1.1\r\nRange: bytes=0-\r\n\r\n"
        )
        .unwrap();
        let _ = disconnected.shutdown(Shutdown::Read);
        drop(disconnected);
        let after_disconnect = request(server.address(), &target, "HEAD", &[]);
        assert!(after_disconnect.starts_with(b"HTTP/1.1 200 OK\r\n"));

        let mut slow_clients = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            let mut client = TcpStream::connect(server.address()).unwrap();
            client.write_all(b"GET /slow HTTP/1.1\r\n").unwrap();
            slow_clients.push(client);
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while server.active_count() < MAX_CONNECTIONS && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(server.active_count(), MAX_CONNECTIONS);
        let overload = request(server.address(), &target, "HEAD", &[]);
        assert!(overload.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n"));
        drop(slow_clients);
        let deadline = Instant::now() + Duration::from_secs(2);
        while server.active_count() > 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(server.active_count(), 0);

        let mut shutdown_client = TcpStream::connect(server.address()).unwrap();
        shutdown_client
            .write_all(b"GET /slow HTTP/1.1\r\n")
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while server.active_count() < 1 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(server.active_count(), 1);
        server.shutdown();
        assert!(server.url_for(0).is_none());
        let mut shutdown_response = Vec::new();
        let _ = shutdown_client.read_to_end(&mut shutdown_response);
    }
}
