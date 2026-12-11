use crate::sacd_virtual::VirtualDsf;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_CONCURRENT: usize = 4;
const BODY_BLOCK_BYTES: usize = 64 * 1024;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Counters {
    requests: AtomicU64,
    status_200: AtomicU64,
    status_206: AtomicU64,
    status_400: AtomicU64,
    status_404: AtomicU64,
    status_405: AtomicU64,
    status_416: AtomicU64,
    status_503: AtomicU64,
    logical_body_bytes: AtomicU64,
    source_reader_bytes: AtomicU64,
    disconnects: AtomicU64,
    read_errors: AtomicU64,
    max_active: AtomicU64,
    reads_in_progress: AtomicU64,
    trace: Mutex<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub requests: u64,
    pub status_200: u64,
    pub status_206: u64,
    pub status_400: u64,
    pub status_404: u64,
    pub status_405: u64,
    pub status_416: u64,
    pub status_503: u64,
    pub logical_body_bytes: u64,
    pub source_reader_bytes: u64,
    pub disconnects: u64,
    pub read_errors: u64,
    pub max_active: u64,
    pub reads_in_progress: u64,
}

impl Counters {
    fn snapshot(&self) -> Stats {
        Stats {
            requests: self.requests.load(Ordering::Relaxed),
            status_200: self.status_200.load(Ordering::Relaxed),
            status_206: self.status_206.load(Ordering::Relaxed),
            status_400: self.status_400.load(Ordering::Relaxed),
            status_404: self.status_404.load(Ordering::Relaxed),
            status_405: self.status_405.load(Ordering::Relaxed),
            status_416: self.status_416.load(Ordering::Relaxed),
            status_503: self.status_503.load(Ordering::Relaxed),
            logical_body_bytes: self.logical_body_bytes.load(Ordering::Relaxed),
            source_reader_bytes: self.source_reader_bytes.load(Ordering::Relaxed),
            disconnects: self.disconnects.load(Ordering::Relaxed),
            read_errors: self.read_errors.load(Ordering::Relaxed),
            max_active: self.max_active.load(Ordering::Relaxed),
            reads_in_progress: self.reads_in_progress.load(Ordering::Relaxed),
        }
    }
}

pub struct Server {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<BTreeMap<u64, TcpStream>>>,
    counters: Arc<Counters>,
    listener_thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(routes: BTreeMap<String, Arc<Mutex<VirtualDsf>>>) -> io::Result<Self> {
        Self::start_with_chunk_delay(routes, Duration::ZERO)
    }

    pub fn start_with_chunk_delay(
        routes: BTreeMap<String, Arc<Mutex<VirtualDsf>>>,
        chunk_delay: Duration,
    ) -> io::Result<Self> {
        if routes.keys().any(|route| !valid_route_id(route)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "route IDs must use ASCII letters, digits, underscore, or hyphen",
            ));
        }
        let token = random_token()?;
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(Mutex::new(BTreeMap::new()));
        let counters = Arc::new(Counters::default());
        let route_map = Arc::new(routes);
        let thread_stop = stop.clone();
        let thread_active = active.clone();
        let thread_counters = counters.clone();
        let thread_token = token.clone();
        let listener_thread = thread::Builder::new()
            .name("sacd-http-listener".into())
            .spawn(move || {
                let mut workers: Vec<JoinHandle<()>> = Vec::new();
                let next_id = AtomicU64::new(1);
                while !thread_stop.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            if let Err(e) = stream.set_read_timeout(Some(SOCKET_TIMEOUT)) {
                                let _ = e;
                                continue;
                            }
                            if let Err(e) = stream.set_write_timeout(Some(SOCKET_TIMEOUT)) {
                                let _ = e;
                                continue;
                            }
                            let id = next_id.fetch_add(1, Ordering::Relaxed);
                            let mut active_guard =
                                thread_active.lock().unwrap_or_else(|p| p.into_inner());
                            if active_guard.len() >= MAX_CONCURRENT {
                                drop(active_guard);
                                thread_counters.status_503.fetch_add(1, Ordering::Relaxed);
                                let _ = response_empty(&stream, 503, "Service Unavailable", &[]);
                                continue;
                            }
                            let clone = match stream.try_clone() {
                                Ok(clone) => clone,
                                Err(_) => continue,
                            };
                            active_guard.insert(id, clone);
                            drop(active_guard);
                            let active_for_worker = thread_active.clone();
                            let token_for_worker = thread_token.clone();
                            let routes_for_worker = route_map.clone();
                            let counters_for_worker = thread_counters.clone();
                            let delay_for_worker = chunk_delay;
                            let worker = thread::Builder::new()
                                .name("sacd-http-request".into())
                                .spawn(move || {
                                    serve_connection(
                                        stream,
                                        &token_for_worker,
                                        &routes_for_worker,
                                        &counters_for_worker,
                                        delay_for_worker,
                                    );
                                    active_for_worker
                                        .lock()
                                        .unwrap_or_else(|p| p.into_inner())
                                        .remove(&id);
                                });
                            match worker {
                                Ok(worker) => workers.push(worker),
                                Err(_) => {
                                    thread_active
                                        .lock()
                                        .unwrap_or_else(|p| p.into_inner())
                                        .remove(&id);
                                }
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(_) => break,
                    }
                    let mut i = 0;
                    while i < workers.len() {
                        if workers[i].is_finished() {
                            let worker = workers.swap_remove(i);
                            let _ = worker.join();
                        } else {
                            i += 1;
                        }
                    }
                    let current = thread_active
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .len() as u64;
                    thread_counters
                        .max_active
                        .fetch_max(current, Ordering::Relaxed);
                }
                for stream in thread_active
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .values()
                {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                for worker in workers {
                    let _ = worker.join();
                }
            })?;
        Ok(Self {
            addr,
            token,
            stop,
            active,
            counters,
            listener_thread: Some(listener_thread),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn url_for(&self, route_id: &str) -> String {
        format!(
            "http://{}/s/{}/track/{}.dsf",
            self.addr, self.token, route_id
        )
    }

    pub fn path_for(&self, route_id: &str) -> String {
        format!("/s/{}/track/{}.dsf", self.token, route_id)
    }

    pub fn stats(&self) -> Stats {
        self.counters.snapshot()
    }

    pub fn trace(&self) -> Vec<String> {
        self.counters
            .trace
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn active_count(&self) -> usize {
        self.active.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    pub fn read_in_progress(&self) -> u64 {
        self.counters.reads_in_progress.load(Ordering::Relaxed)
    }

    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        for stream in self
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
        if let Some(join) = self.listener_thread.take() {
            let _ = join.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn random_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(token, "{byte:02x}");
    }
    Ok(token)
}

fn response_empty(
    stream: &TcpStream,
    code: u16,
    reason: &str,
    extra: &[(&str, String)],
) -> io::Result<()> {
    let mut header =
        format!("HTTP/1.1 {code} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n");
    for (name, value) in extra {
        header.push_str(name);
        header.push_str(": ");
        header.push_str(value);
        header.push_str("\r\n");
    }
    header.push_str("\r\n");
    let mut stream = stream;
    stream.write_all(header.as_bytes())
}

fn response_headers(
    stream: &TcpStream,
    code: u16,
    reason: &str,
    size: u64,
    range: Option<(u64, u64)>,
) -> io::Result<()> {
    let mut header = format!("HTTP/1.1 {code} {reason}\r\nContent-Type: audio/dsf\r\nAccept-Ranges: bytes\r\nConnection: close\r\n");
    let content_len = range.map(|(a, b)| b - a + 1).unwrap_or(size);
    header.push_str(&format!("Content-Length: {content_len}\r\n"));
    if let Some((start, end)) = range {
        header.push_str(&format!("Content-Range: bytes {start}-{end}/{size}\r\n"));
    }
    header.push_str("\r\n");
    let mut stream = stream;
    stream.write_all(header.as_bytes())
}

fn const_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn read_headers(stream: &mut TcpStream) -> Result<Vec<u8>, ()> {
    let mut raw = Vec::with_capacity(1024);
    let mut buf = [0u8; 1024];
    loop {
        if raw.len() >= MAX_HEADER_BYTES {
            return Err(());
        }
        let room = (MAX_HEADER_BYTES - raw.len()).min(buf.len());
        let n = stream.read(&mut buf[..room]).map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        raw.extend_from_slice(&buf[..n]);
        if raw.windows(4).any(|w| w == b"\r\n\r\n") {
            return Ok(raw);
        }
    }
}

fn parse_request(raw: &[u8]) -> Result<(String, String, Option<String>), u16> {
    let text = std::str::from_utf8(raw).map_err(|_| 400u16)?;
    let end = text.find("\r\n\r\n").ok_or(400u16)?;
    if end + 4 != raw.len() {
        return Err(400);
    }
    let header = &text[..end];
    let mut lines = header.split("\r\n");
    let request = lines.next().ok_or(400u16)?;
    let mut parts = request.split_whitespace();
    let method = parts.next().ok_or(400u16)?;
    let path = parts.next().ok_or(400u16)?;
    let version = parts.next().ok_or(400u16)?;
    if parts.next().is_some() || !matches!(version, "HTTP/1.0" | "HTTP/1.1") {
        return Err(400);
    }
    let mut range = None;
    let mut content_length = 0u64;
    for line in lines {
        let (key, value) = line.split_once(':').ok_or(400u16)?;
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if key == "range" {
            if range.is_some() {
                return Err(400);
            }
            range = Some(value.to_string());
        } else if key == "content-length" {
            content_length = value.parse().map_err(|_| 400u16)?;
        } else if key == "transfer-encoding" {
            return Err(400);
        }
    }
    if content_length != 0 {
        return Err(400);
    }
    Ok((method.to_string(), path.to_string(), range))
}

fn route_id(path: &str, token: &str) -> Option<String> {
    let parts = path.split('/').collect::<Vec<_>>();
    if parts.len() != 5 || !parts[0].is_empty() || parts[1] != "s" || parts[3] != "track" {
        return None;
    }
    if !const_time_eq(parts[2].as_bytes(), token.as_bytes()) {
        return None;
    }
    parts[4]
        .strip_suffix(".dsf")
        .filter(|id| valid_route_id(id))
        .map(str::to_string)
}

fn valid_route_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn parse_range(value: &str, size: u64) -> Result<(u64, u64), ()> {
    let spec = value.strip_prefix("bytes=").ok_or(())?;
    if spec.contains(',') {
        return Err(());
    }
    let (left, right) = spec.split_once('-').ok_or(())?;
    if left.is_empty() {
        let suffix = right.parse::<u64>().map_err(|_| ())?;
        if suffix == 0 || size == 0 {
            return Err(());
        }
        let length = suffix.min(size);
        return Ok((size - length, size - 1));
    }
    let start = left.parse::<u64>().map_err(|_| ())?;
    if start >= size {
        return Err(());
    }
    let end = if right.is_empty() {
        size - 1
    } else {
        right.parse::<u64>().map_err(|_| ())?.min(size - 1)
    };
    if end < start {
        return Err(());
    }
    Ok((start, end))
}

fn serve_connection(
    mut stream: TcpStream,
    token: &str,
    routes: &BTreeMap<String, Arc<Mutex<VirtualDsf>>>,
    counters: &Counters,
    chunk_delay: Duration,
) {
    counters.requests.fetch_add(1, Ordering::Relaxed);
    let mut reader = match stream.try_clone() {
        Ok(reader) => reader,
        Err(_) => return,
    };
    let raw = match read_headers(&mut reader) {
        Ok(raw) => raw,
        Err(()) => {
            let _ = response_empty(&stream, 400, "Bad Request", &[]);
            counters.status_400.fetch_add(1, Ordering::Relaxed);
            counters
                .trace
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push("request status=400 reason=header_limit_or_timeout".into());
            return;
        }
    };
    let (method, path, requested_range) = match parse_request(&raw) {
        Ok(req) => req,
        Err(code) => {
            let reason = if code == 400 {
                "Bad Request"
            } else {
                "Method Not Allowed"
            };
            let _ = response_empty(&stream, code, reason, &[]);
            if code == 400 {
                counters.status_400.fetch_add(1, Ordering::Relaxed);
            } else {
                counters.status_405.fetch_add(1, Ordering::Relaxed);
            }
            counters
                .trace
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(format!("request status={code} reason=malformed"));
            return;
        }
    };
    if method != "GET" && method != "HEAD" {
        let _ = response_empty(
            &stream,
            405,
            "Method Not Allowed",
            &[("Allow", "GET, HEAD".into())],
        );
        counters.status_405.fetch_add(1, Ordering::Relaxed);
        counters
            .trace
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push("request method=unsupported status=405".into());
        return;
    }
    let id = match route_id(&path, token) {
        Some(id) => id,
        None => {
            let _ = response_empty(&stream, 404, "Not Found", &[]);
            counters.status_404.fetch_add(1, Ordering::Relaxed);
            counters
                .trace
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push("request route=unresolved status=404".into());
            return;
        }
    };
    let source = match routes.get(&id) {
        Some(source) => source,
        None => {
            let _ = response_empty(&stream, 404, "Not Found", &[]);
            counters.status_404.fetch_add(1, Ordering::Relaxed);
            counters
                .trace
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push("request route=unresolved status=404".into());
            return;
        }
    };
    let mut source = match source.lock() {
        Ok(source) => source,
        Err(_) => {
            let _ = response_empty(&stream, 500, "Internal Server Error", &[]);
            counters.read_errors.fetch_add(1, Ordering::Relaxed);
            return;
        }
    };
    let size = source.size();
    let selected = match requested_range.as_deref() {
        None => None,
        Some(value) => match parse_range(value, size) {
            Ok(range) => Some(range),
            Err(()) => {
                let _ = response_empty(
                    &stream,
                    416,
                    "Range Not Satisfiable",
                    &[
                        ("Accept-Ranges", "bytes".into()),
                        ("Content-Range", format!("bytes */{size}")),
                    ],
                );
                counters.status_416.fetch_add(1, Ordering::Relaxed);
                counters
                    .trace
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(format!(
                    "request method={method} route=resolved range=invalid status=416 size={size}"
                ));
                return;
            }
        },
    };
    let status = if selected.is_some() { 206 } else { 200 };
    let (start, end) = selected.unwrap_or((0, size.saturating_sub(1)));
    let range_label = selected
        .map(|(a, b)| format!("{a}-{b}"))
        .unwrap_or_else(|| "none".into());
    counters
        .trace
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(format!(
        "request method={method} route=resolved range={range_label} status={status} content_length={}",
        end.saturating_sub(start).saturating_add(1)
    ));
    if response_headers(
        &stream,
        status,
        if status == 206 {
            "Partial Content"
        } else {
            "OK"
        },
        size,
        selected,
    )
    .is_err()
    {
        counters.disconnects.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if status == 206 {
        counters.status_206.fetch_add(1, Ordering::Relaxed);
    } else {
        counters.status_200.fetch_add(1, Ordering::Relaxed);
    }
    if method == "HEAD" || size == 0 {
        return;
    }
    let mut offset = start;
    let mut body = vec![0u8; BODY_BLOCK_BYTES];
    while offset <= end {
        let wanted = ((end - offset + 1).min(body.len() as u64)) as usize;
        counters.reads_in_progress.fetch_add(1, Ordering::AcqRel);
        let read_result = source.read_at(offset, &mut body[..wanted]);
        counters.reads_in_progress.fetch_sub(1, Ordering::AcqRel);
        let read = match read_result {
            Ok(n) if n > 0 => n,
            Ok(_) => {
                counters.read_errors.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Err(_) => {
                counters.read_errors.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        counters.source_reader_bytes.fetch_add(
            source.bytes_read.swap(0, Ordering::Relaxed),
            Ordering::Relaxed,
        );
        if stream.write_all(&body[..read]).is_err() {
            counters.disconnects.fetch_add(1, Ordering::Relaxed);
            return;
        }
        counters
            .logical_body_bytes
            .fetch_add(read as u64, Ordering::Relaxed);
        offset += read as u64;
        if !chunk_delay.is_zero() {
            thread::sleep(chunk_delay);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bounded_byte_ranges() {
        assert_eq!(parse_range("bytes=0-9", 100), Ok((0, 9)));
        assert_eq!(parse_range("bytes=20-", 100), Ok((20, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Ok((90, 99)));
        assert_eq!(parse_range("bytes=95-200", 100), Ok((95, 99)));
        assert!(parse_range("bytes=100-", 100).is_err());
        assert!(parse_range("bytes=8-4", 100).is_err());
        assert!(parse_range("bytes=0-1,4-5", 100).is_err());
    }

    #[test]
    fn route_resolution_requires_exact_shape_and_capability() {
        let token = "aabbcc";
        assert_eq!(
            route_id("/s/aabbcc/track/track-1.dsf", token).as_deref(),
            Some("track-1")
        );
        assert_eq!(route_id("/s/wrong/track/track-1.dsf", token), None);
        assert_eq!(route_id("/s/aabbcc/track/../../etc/passwd", token), None);
        assert_eq!(route_id("/s/aabbcc/track/track-1.dsf/extra", token), None);
        assert_eq!(route_id("/s/aabbcc/track/name%2fother.dsf", token), None);
        assert!(!valid_route_id("../etc/passwd"));
        assert!(!valid_route_id("album name"));
    }

    #[test]
    fn rejects_request_bodies_and_transfer_encoding() {
        assert!(parse_request(b"GET /s/t/track/1.dsf HTTP/1.1\r\nHost: localhost\r\n\r\n").is_ok());
        assert_eq!(
            parse_request(b"GET / HTTP/1.1\r\nContent-Length: 1\r\n\r\nx"),
            Err(400)
        );
        assert_eq!(
            parse_request(b"GET / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"),
            Err(400)
        );
        assert_eq!(
            parse_request(b"GET / HTTP/1.1\r\nRange: bytes=0-1\r\nRange: bytes=2-3\r\n\r\n"),
            Err(400)
        );
    }
}
