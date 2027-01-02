//! Small bounded HTTP surface: same-origin, literal-IP host, paired bearer API.
use crate::remote::{Backend, Control, Guard, Shared};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, RwLock,
    },
    thread,
    time::{Duration, Instant},
};
#[cfg(not(target_os = "linux"))]
use std::net::TcpListener;
const HTML: &str = include_str!("../remote-web/index.html");
const JS: &str = include_str!("../remote-web/app.js");
const CSS: &str = include_str!("../remote-web/style.css");
struct Request {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
    /// Address of the connected peer, set by the connection handler.
    peer: Option<IpAddr>,
}
struct Response {
    status: u16,
    mime: &'static str,
    body: Vec<u8>,
}
fn response(status: u16, value: serde_json::Value) -> Response {
    Response {
        status,
        mime: "application/json; charset=utf-8",
        body: serde_json::to_vec(&value).unwrap_or_default(),
    }
}
/// Requests one address may make per minute. A library page with its covers is
/// 37 requests and state polling about 40 a minute; the listener itself accepts
/// at most 40 a second. Wrong pairing codes are limited separately.
const REQUESTS_PER_MINUTE: u32 = 1_800;
/// Connections open at once; further ones wait in the listen queue. What may wait on a
/// source takes only part of them, so state and commands always find room: a connection
/// that says nothing is dropped in 0.6 s.
const REQUEST_SLOTS: usize = 64;
/// Covers may wait 12 s on their source.
const COVER_SLOTS: usize = 4;
const COVER_WAITING: usize = 8;
/// Lists and everything else read from a library, which may be a server that keeps silent.
const LIST_SLOTS: usize = 6;
const LIST_WAITING: usize = 8;
const GATE_PATIENCE: Duration = Duration::from_secs(10);
/// Notifications this close together are read as one; a stream of them is still read.
const NOTICE_QUIET: Duration = Duration::from_millis(250);
const NOTICE_PATIENCE: Duration = Duration::from_secs(1);
/// Failed network readings in a row (about 3 s) before the listeners are closed.
const READ_FAILURES: u32 = 3;

/// So many requests of one kind are answered at once, and so many more wait for their turn.
struct Gate { slots: usize, waiting: usize, busy: std::sync::Mutex<(usize, usize)>, freed: std::sync::Condvar }
struct Slot(Arc<Gate>);
impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut busy) = self.0.busy.lock() { busy.0 -= 1; }
        self.0.freed.notify_one();
    }
}
impl Gate {
    fn new(slots: usize, waiting: usize) -> Arc<Self> {
        Arc::new(Self { slots, waiting, busy: Default::default(), freed: Default::default() })
    }
    /// A place for one request, or `None` when too many already wait or the wait is over.
    fn enter(self: &Arc<Self>, current: &dyn Fn() -> bool) -> Option<Slot> {
        let mut busy = self.busy.lock().ok()?;
        if busy.0 >= self.slots {
            if busy.1 >= self.waiting { return None; }
            busy.1 += 1;
            let until = Instant::now() + GATE_PATIENCE;
            while busy.0 >= self.slots && Instant::now() < until && current() {
                busy = self.freed.wait_timeout(busy, Duration::from_millis(100)).ok()?.0;
            }
            busy.1 -= 1;
            if busy.0 >= self.slots { return None; }
        }
        busy.0 += 1;
        Some(Slot(self.clone()))
    }
}

struct Gates { covers: Arc<Gate>, lists: Arc<Gate> }
impl Default for Gates {
    fn default() -> Self { Self { covers: Gate::new(COVER_SLOTS, COVER_WAITING), lists: Gate::new(LIST_SLOTS, LIST_WAITING) } }
}
impl Gates {
    fn of(&self, path: &str) -> Option<&Arc<Gate>> {
        if is_cover(path) { return Some(&self.covers); }
        // The menu, the sources and the audio page answer with what the player already knows.
        let listed = path == "/api/v1/lyrics" || path.strip_prefix("/api/v1/library/")
            .is_some_and(|rest| !matches!(rest, "capabilities" | "sources" | "audio"));
        listed.then_some(&self.lists)
    }
}

fn is_cover(path: &str) -> bool {
    ["/api/v1/artwork/", "/api/v1/queue-artwork/", "/api/v1/library/album-artwork/"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
}

fn error(status: u16, code: &str) -> Response {
    response(status, serde_json::json!({"error":code}))
}

/// Why a cover did not go to the phone. It asks again when the source did not answer and gives up
/// when the cover does not exist or was refused.
fn artwork_failure(problem: &str) -> Response {
    let has = |parts: &[&str]| parts.iter().any(|part| problem.contains(part));
    if problem.ends_with("_OFFLINE") { return error(409, "source_offline"); }
    if has(&["ARTWORK_MISSING", "ARTWORK_DENIED", "ARTWORK_INVALID", "DATA_NOT_FOUND", "_PERMISSION", "_PROTOCOL", "NAVIDROME_AUTH", "SOURCE_DISABLED"]) {
        return error(404, "artwork_missing");
    }
    error(409, &crate::remote::public_error(problem))
}
fn artwork_http_diag(outcome: &str, status: u16, mime: Option<&str>, bytes: Option<usize>) {
    if std::env::var_os("SONANTE_REMOTE_ARTWORK_DIAGNOSTICS").as_deref() != Some(std::ffi::OsStr::new("1")) { return; }
    eprintln!("[RemoteArtwork] source=remote stage=http outcome={outcome} status={status} mime={} bytes={}", mime.unwrap_or("-"),
        bytes.map_or_else(|| "-".to_string(), |value| value.to_string()));
}
/// One diagnostic line for a refused library request: endpoint, offset, status and
/// public code. Never the query values, keys, addresses or tokens.
fn refusal_line(path: &str, reply: &Response) -> Option<String> {
    let rest = path.strip_prefix("/api/v1/library/")?;
    if reply.status < 400 { return None; }
    let (endpoint, query) = rest.split_once('?').unwrap_or((rest, ""));
    let endpoint = endpoint.split('/').next().unwrap_or_default();
    let endpoint = ["albums", "album-artwork", "artists", "genres", "years", "folders", "search", "favorites", "sources", "capabilities", "playlists"]
        .into_iter().find(|known| *known == endpoint).unwrap_or("other");
    let offset = query.split('&').find_map(|pair| pair.strip_prefix("offset="))
        .and_then(|value| value.parse::<u32>().ok()).map_or_else(|| "-".to_owned(), |value| value.to_string());
    let code = serde_json::from_slice::<serde_json::Value>(&reply.body).ok()
        .and_then(|body| body["error"].as_str().map(str::to_owned)).unwrap_or_else(|| "-".to_owned());
    Some(format!("[Remote] request_refused endpoint={endpoint} offset={offset} status={} code={code}", reply.status))
}

fn read_request(mut read: impl Read) -> Result<Request, ()> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut header = Vec::new();
    loop {
        if header.len() >= 8192 || Instant::now() > deadline {
            return Err(());
        }
        let mut b = [0];
        if read.read(&mut b).map_err(|_| ())? != 1 {
            return Err(());
        }
        header.push(b[0]);
        if header.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = std::str::from_utf8(&header).map_err(|_| ())?;
    let mut lines = text.split("\r\n");
    let first = lines.next().ok_or(())?.split(' ').collect::<Vec<_>>();
    if first.len() != 3
        || !matches!(first[0], "GET" | "POST")
        || first[2] != "HTTP/1.1"
        || !first[1].starts_with('/')
        || first[1].len() > 256
        || first[1].bytes().any(|b| b <= 32 || b >= 127)
        || first[1].contains(['#', '\\'])
    {
        return Err(());
    }
    let mut headers = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once(':').ok_or(())?;
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.chars().any(|c| c.is_control())
        {
            return Err(());
        }
        if headers
            .insert(key.to_ascii_lowercase(), value.trim().to_owned())
            .is_some()
        {
            return Err(());
        }
    }
    if headers.contains_key("transfer-encoding") || !headers.contains_key("host") {
        return Err(());
    }
    let len = match headers.get("content-length") {
        Some(value) if value.bytes().all(|b| b.is_ascii_digit()) && !value.is_empty() => {
            value.parse::<usize>().map_err(|_| ())?
        }
        None => 0,
        _ => return Err(()),
    };
    if len > 4096
        || first[0] == "GET" && len != 0
        || first[0] == "POST"
            && headers
                .get("content-type")
                .map(|v| v.split(';').next().unwrap_or("").trim())
                != Some("application/json")
    {
        return Err(());
    }
    let mut body = vec![0; len];
    let mut got = 0;
    while got < len {
        if Instant::now() > deadline {
            return Err(());
        }
        let n = read.read(&mut body[got..]).map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        got += n;
    }
    Ok(Request {
        method: first[0].into(),
        path: first[1].into(),
        headers,
        body,
        peer: None,
    })
}
#[cfg(not(target_os = "linux"))]
fn lan(ip: IpAddr) -> bool {
    matches!(ip,IpAddr::V4(v) if v.is_loopback()||v.is_private()||v.is_link_local())
}
fn origin_allowed(req: &Request, local: SocketAddr) -> bool {
    req.headers
        .get("host")
        .is_some_and(|host| host == &local.to_string())
        && req
            .headers
            .get("origin")
            .is_none_or(|origin| origin == &format!("http://{local}"))
        && req
            .headers
            .get("sec-fetch-site")
            .is_none_or(|v| matches!(v.as_str(), "same-origin" | "none"))
}
fn token(req: &Request) -> Option<String> {
    let value = req.headers.get("authorization")?.strip_prefix("Bearer ")?;
    (value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())).then(|| value.to_owned())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    code: String,
    name: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LibraryPlay {
    album: String,
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    track: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LibraryPlaylistPlay {
    playlist: String,
    revision: String,
    #[serde(default)]
    index: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LibraryFavoriteToggle {
    album: String,
    enabled: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LibraryRadioAction {
    station: String,
    #[serde(default)]
    enabled: Option<bool>,
}

fn valid_library_path(path: &str) -> bool {
    match path {
        "/api/v1/library/sources"
        | "/api/v1/library/rediscovery?source=local"
        | "/api/v1/library/capabilities"
        | "/api/v1/library/albums"
        | "/api/v1/library/folders"
        | "/api/v1/library/artists"
        | "/api/v1/library/genres"
        | "/api/v1/library/years"
        | "/api/v1/library/search"
        | "/api/v1/library/personal-collections"
        | "/api/v1/library/playlists"
        | "/api/v1/library/radio/filters"
        | "/api/v1/library/radio/favorites"
        | "/api/v1/library/audio" => true,
        _ => {
            if let Some((endpoint, query)) = path.split_once('?') {
                if endpoint == "/api/v1/library/folders" {
                    if query.is_empty() || query.len() > 256 { return false; }
                    let mut source_ok = false;
                    for pair in query.split('&') {
                        let Some((key, value)) = pair.split_once('=') else { return false; };
                        match key {
                            "source" => {
                                source_ok = value == "local" || value.strip_prefix("sqlite-").is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()));
                                if !source_ok { return false; }
                            }
                            "parent" => if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) { return false; },
                            "offset" => if value.is_empty() || value.len() > 6 || !value.bytes().all(|b| b.is_ascii_digit()) { return false; },
                            "limit" => if value.is_empty() || value.len() > 2 || !value.bytes().all(|b| b.is_ascii_digit()) { return false; },
                            _ => return false,
                        }
                    }
                    return source_ok;
                }
                if matches!(endpoint,
                    "/api/v1/library/albums" | "/api/v1/library/artists"
                    | "/api/v1/library/folders"
                    | "/api/v1/library/genres" | "/api/v1/library/search"
                    | "/api/v1/library/favorites" | "/api/v1/library/favorites/tracks" | "/api/v1/library/explore"
                    | "/api/v1/library/current-track"
                    | "/api/v1/library/current-navigation"
                    | "/api/v1/library/history"
                    | "/api/v1/library/years"
                    | "/api/v1/library/personal-collections"
                    | "/api/v1/library/playlists" | "/api/v1/library/radio/search"
                    | "/api/v1/library/radio/favorites")
                    && !query.is_empty() && query.len() <= 256
                    && !query.bytes().any(|byte| byte <= 32 || byte >= 127 || byte == b'#')
                {
                    return true;
                }
            }
            if let Some(key) = path.strip_prefix("/api/v1/library/album-artwork/") {
                return key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit());
            }
            if let Some(key) = path.strip_prefix("/api/v1/library/albums/") {
                return key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit());
            }
            if let Some(key) = path.strip_prefix("/api/v1/library/playlists/")
                .or_else(|| path.strip_prefix("/api/v1/library/personal-collections/")) {
                let (key, query) = key.split_once('?').map_or((key, None), |(key, query)| (key, Some(query)));
                return key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit())
                    && query.is_none_or(|query| !query.is_empty() && query.len() <= 256
                        && !query.bytes().any(|byte| byte <= 32 || byte >= 127 || byte == b'#'));
            }
            false
        }
    }
}
/// A device erases its pairing on 401, so 401 is only for a token that is really refused.
/// Closing, restarting or a changed network answer 503 while the token is still accepted.
fn route(
    req: Request,
    local: SocketAddr,
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
    backend: Arc<dyn Backend>,
    network_current: Guard,
) -> Response {
    let bearer = token(&req);
    let reply = dispatch(req, local, stop.clone(), shared.clone(), backend.clone(), network_current.clone());
    if reply.status < 400 || reply.status == 503 {
        return reply;
    }
    let accepted = bearer.is_some_and(|token| shared.auth.lock().map_or(true, |auth| auth.allowed(&token)));
    let serving = !stop.load(Ordering::Acquire) && network_current() && backend.active();
    if accepted && (reply.status == 401 || !serving) {
        return error(503, "unavailable");
    }
    reply
}
fn dispatch(
    req: Request,
    local: SocketAddr,
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
    backend: Arc<dyn Backend>,
    network_current: Guard,
) -> Response {
    if !network_current() {
        return error(503, "network_changed");
    }
    if !origin_allowed(&req, local) {
        return error(403, "origin");
    }
    if req.method == "GET" {
        let asset = match req.path.as_str() {
            "/" => Some(("text/html; charset=utf-8", HTML)),
            "/app.js" => Some(("text/javascript; charset=utf-8", JS)),
            "/style.css" => Some(("text/css; charset=utf-8", CSS)),
            _ => None,
        };
        if let Some((mime, body)) = asset {
            return Response {
                status: 200,
                mime,
                body: body.as_bytes().to_vec(),
            };
        }
    }
    if !backend.active() || stop.load(Ordering::Acquire) || !network_current() {
        return error(503, "unavailable");
    }
    shared.keep_idle(backend.keeps_idle_devices());
    if req.method == "POST" && req.path == "/api/v1/pair" {
        if !network_current() {
            return error(503, "network_changed");
        }
        let Ok(pair) = serde_json::from_slice::<Pair>(&req.body) else {
            return error(400, "invalid");
        };
        if pair.name.len() > 192 {
            return error(400, "invalid");
        }
        return match shared
            .pair(&pair.code, &pair.name, req.peer)
            .map_err(|e| match e.as_str() {
                "invalid" => "invalid",
                "device_limit" => "device_limit",
                "pairing_failed" => "pairing_failed",
                "pairing_closed" => "pairing_closed",
                "busy" => "busy",
                _ => "unavailable",
            }) {
            Ok(token) => response(
                200,
                serde_json::json!({"schema":1,"token":token,"expires_in":crate::remote::CLIENT_LIFETIME}),
            ),
            Err(code) => error(403, code),
        };
    }
    let Some(token) = token(&req) else {
        return error(401, "unauthorized");
    };
    let auth = shared.clone();
    let active = stop.clone();
    let bearer = token.clone();
    let gate = backend.clone();
    let current: Guard = Arc::new(move || {
        !active.load(Ordering::Acquire)
            && network_current()
            && gate.active()
            && auth.auth.lock().is_ok_and(|v| v.allowed(&bearer))
    });
    if !current() {
        return error(401, "unauthorized");
    }
    shared.note_use(&token);
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/v1/state") => {
            let frame = shared.snapshot();
            let mut snapshot = serde_json::to_value(&frame).unwrap_or_default();
            if let Some(badge) = backend.bit_perfect(&frame) { snapshot["bit_perfect"] = badge; }
            if let Some(screen) = backend.screen() {
                snapshot["screen"] = serde_json::to_value(screen).unwrap_or_default();
            }
            if let Some(timer) = backend.sleep_timer() { snapshot["sleep"] = timer; }
            if let Some(power) = backend.power() { snapshot["power"] = power; }
            if let Some(audio) = backend.audio() { snapshot["audio"] = audio; }
            if backend.folders_missing() { snapshot["folders_missing"] = true.into(); }
            if let Some(folders) = backend.music_folders() { snapshot["folder_problems"] = folders; }
            if let Some(revision) = backend.capabilities_revision() { snapshot["capabilities_revision"] = revision.into(); }
            response(200, snapshot)
        }
        ("GET", "/api/v1/output") => match backend.output() {
            Ok(value) if current() => response(200, value),
            Ok(_) => error(401, "unauthorized"),
            Err(e) => error(409, &crate::remote::public_error(&e)),
        },
        ("GET", "/api/v1/lyrics") => {
            if !crate::remote_lyrics::admit_request() {
                return error(429, "busy");
            }
            match backend.lyrics() {
                Ok(value) if current() => response(200, value),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        ("GET", path) if path.starts_with("/api/v1/queue?") => {
            let offset = path
                .strip_prefix("/api/v1/queue?offset=")
                .filter(|n| !n.is_empty() && n.len() <= 6 && n.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|n| n.parse::<usize>().ok())
                .filter(|n| *n < 100_000);
            let Some(offset) = offset else {
                return error(400, "invalid");
            };
            match backend.queue(offset) {
                Ok(page) if current() => {
                    response(200, serde_json::to_value(page).unwrap_or_default())
                }
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        ("GET", path) if path.starts_with("/api/v1/artwork/") => {
            let key = path.trim_start_matches("/api/v1/artwork/");
            if key.len() != 64
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return error(404, "artwork_missing");
            }
            // The music changed on the way: this says nothing about the cover.
            if key != shared.snapshot().media {
                return error(409, "changed");
            }
            match backend.artwork(key, current.clone()) {
                Ok(Some((mime, bytes))) if current() && bytes.len() <= 2 * 1024 * 1024 => {
                    Response {
                        status: 200,
                        mime: match mime.as_str() {
                            "image/png" => "image/png",
                            "image/jpeg" => "image/jpeg",
                            "image/webp" => "image/webp",
                            "image/gif" => "image/gif",
                            _ => return error(404, "artwork_missing"),
                        },
                        body: bytes,
                    }
                }
                Ok(_) => error(404, "artwork_missing"),
                Err(problem) => artwork_failure(&problem),
            }
        }
        ("GET", path) if path.starts_with("/api/v1/queue-artwork/") => {
            let key = path.trim_start_matches("/api/v1/queue-artwork/");
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return error(404, "artwork_missing");
            }
            match backend.queue_artwork(key, current.clone()) {
                Ok(Some((mime, bytes))) if current() && bytes.len() <= 2 * 1024 * 1024 => {
                    Response {
                        status: 200,
                        mime: match mime.as_str() {
                            "image/png" => "image/png",
                            "image/jpeg" => "image/jpeg",
                            "image/webp" => "image/webp",
                            "image/gif" => "image/gif",
                            _ => return error(404, "artwork_missing"),
                        },
                        body: bytes,
                    }
                }
                Ok(_) => error(404, "artwork_missing"),
                Err(problem) => artwork_failure(&problem),
            }
        }
        ("GET", path) if path.starts_with("/api/v1/library/album-artwork/") => {
            if !valid_library_path(path) { return error(404, "unavailable"); }
            let key = path.trim_start_matches("/api/v1/library/album-artwork/");
            match backend.library_artwork(key, current.clone()) {
                Ok(Some((kind, bytes))) if current() => {
                    if bytes.len() > 2 * 1024 * 1024 {
                        artwork_http_diag("response-too-large", 413, Some(&kind), Some(bytes.len()));
                        return error(413, "unavailable");
                    }
                    let mime = match kind.as_str() {
                        "image/png" => "image/png",
                        "image/jpeg" => "image/jpeg",
                        "image/webp" => "image/webp",
                        "image/gif" => "image/gif",
                        _ => {
                            artwork_http_diag("unsupported-content-type", 415, Some(&kind), Some(bytes.len()));
                            return error(415, "unavailable");
                        }
                    };
                    artwork_http_diag("ready", 200, Some(mime), Some(bytes.len()));
                    Response { status: 200, mime, body: bytes }
                }
                Ok(Some(_)) => { artwork_http_diag("request-obsolete", 409, None, None); error(409, "changed") }
                Ok(None) => { artwork_http_diag("not-found", 404, None, None); error(404, "artwork_missing") }
                Err(problem) => {
                    let answer = artwork_failure(&problem);
                    artwork_http_diag("resolution-error", answer.status, None, None);
                    answer
                }
            }
        }
        ("GET", path) if path.starts_with("/api/v1/library/") => {
            if !valid_library_path(path) { return error(404, "unavailable"); }
            #[cfg(not(windows))]
            let lookup = if let Some(query) = path.strip_prefix("/api/v1/library/search?") {
                let source = query.split('&').find_map(|p| p.strip_prefix("source=")).unwrap_or("");
                match shared.search_guard(&token, source, current.clone()) {
                    Ok(lookup) => lookup,
                    Err(_) => return error(409, "busy"),
                }
            } else { current.clone() };
            #[cfg(windows)]
            let lookup = current.clone();
            match backend.library(path, lookup.clone()) {
                Ok(payload) if lookup() => response(200, payload),
                Ok(_) if !current() => error(401, "unauthorized"),
                Ok(_) => error(409, "changed"),
                Err(_) if (path == "/api/v1/library/rediscovery?source=local"
                    || path.starts_with("/api/v1/library/personal-collections")) && !current() => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        ("POST", "/api/v1/library/play") => {
            let Ok(play) = serde_json::from_slice::<LibraryPlay>(&req.body) else {
                return error(400, "invalid");
            };
            if play.album.len() != 64
                || !play.album.bytes().all(|byte| byte.is_ascii_hexdigit())
                || play.index.is_some_and(|index| index >= 500)
                || play.track.as_deref().is_some_and(|track| play.index.is_none() || !crate::remote::opaque(track))
            {
                return error(400, "invalid");
            }
            match backend.library_play(&play.album, play.index, play.track.as_deref(), current.clone()) {
                Ok(media) if current() => response(200, serde_json::json!({"accepted":true,"media":media})),
                Ok(_) => error(401, "unauthorized"),
                Err(_) if !current() => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        #[cfg(not(windows))]
        ("POST", "/api/v1/library/favorites/track") => {
            if !serde_json::from_slice::<crate::remote_bridge::TrackFavorite>(&req.body).is_ok_and(|request| request.valid()) {
                return error(400, "invalid");
            }
            match backend.library_action(&req.path, &req.body, current.clone()) {
                Ok(payload) if current() => response(200, payload),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        #[cfg(not(windows))]
        ("POST", "/api/v1/library/playlists/edit") => {
            if !serde_json::from_slice::<crate::remote_bridge::PlaylistEdit>(&req.body).is_ok_and(|edit| edit.valid()) {
                return error(400, "invalid");
            }
            match backend.library_action(&req.path, &req.body, current.clone()) {
                Ok(payload) if current() => response(200, payload),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        #[cfg(not(windows))]
        ("POST", "/api/v1/library/personal-collections/edit") => {
            if !serde_json::from_slice::<crate::remote_bridge::CollectionEdit>(&req.body).is_ok_and(|edit| edit.valid()) {
                return error(400, "invalid");
            }
            match backend.library_action(&req.path, &req.body, current.clone()) {
                Ok(payload) if current() => response(200, payload),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        #[cfg(not(windows))]
        ("POST", "/api/v1/library/personal-collections/play") => {
            if !serde_json::from_slice::<crate::remote_bridge::CollectionPlay>(&req.body).is_ok_and(|request| request.valid()) {
                return error(400, "invalid");
            }
            if !crate::remote::may_start_music(&shared.snapshot()) { return error(409, "unavailable"); }
            match backend.library_action(&req.path, &req.body, current.clone()) {
                Ok(payload) if current() => response(200, payload),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        #[cfg(not(windows))]
        ("POST", "/api/v1/library/history/play") => {
            if !crate::remote::may_start_music(&shared.snapshot()) { return error(409, "unavailable"); }
            match backend.library_action(&req.path, &req.body, current.clone()) {
                Ok(payload) if current() => response(200, payload),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        ("POST", "/api/v1/library/playlists/play") => {
            let Ok(play) = serde_json::from_slice::<LibraryPlaylistPlay>(&req.body) else {
                return error(400, "invalid");
            };
            if play.playlist.len() != 64
                || !play.playlist.bytes().all(|byte| byte.is_ascii_hexdigit())
                || play.revision.len() != 64
                || !play.revision.bytes().all(|byte| byte.is_ascii_hexdigit())
                || play.index.is_some_and(|index| index >= 500)
            { return error(400, "invalid"); }
            match backend.library_action("/api/v1/library/playlists/play", &req.body, current.clone()) {
                Ok(payload) if current() => response(200, payload),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        ("POST", "/api/v1/library/favorites/toggle") => {
            let Ok(action) = serde_json::from_slice::<LibraryFavoriteToggle>(&req.body) else {
                return error(400, "invalid");
            };
            if action.album.len() != 64 || !action.album.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return error(400, "invalid");
            }
            let _enabled = action.enabled;
            match backend.library_action("/api/v1/library/favorites/toggle", &req.body, current.clone()) {
                Ok(payload) if current() => response(200, payload),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        ("POST", "/api/v1/library/radio/play" | "/api/v1/library/radio/favorite") => {
            let Ok(action) = serde_json::from_slice::<LibraryRadioAction>(&req.body) else {
                return error(400, "invalid");
            };
            if action.station.len() != 64 || !action.station.bytes().all(|byte| byte.is_ascii_hexdigit())
                || (req.path.ends_with("/play") && action.enabled.is_some())
                || (req.path.ends_with("/favorite") && action.enabled.is_none())
            { return error(400, "invalid"); }
            match backend.library_action(&req.path, &req.body, current.clone()) {
                Ok(payload) if current() => response(200, payload),
                Ok(_) => error(401, "unauthorized"),
                Err(e) => error(409, &crate::remote::public_error(&e)),
            }
        }
        ("POST", "/api/v1/control") => {
            let Ok(control) = serde_json::from_slice::<Control>(&req.body) else {
                return error(400, "invalid");
            };
            if !control.valid() {
                return error(400, "invalid");
            }
            let snapshot = shared.snapshot();
            if !matches!(&control.command, crate::remote::Command::ScreenLayout { .. }
                    | crate::remote::Command::SleepTimer { .. } | crate::remote::Command::Power { .. }
                    | crate::remote::Command::AudioRetry {} | crate::remote::Command::MusicFolder { .. }
                    | crate::remote::Command::Output { .. })
                && !snapshot.available
            {
                return error(409, "unavailable");
            }
            let claimed = match shared.auth.lock() {
                Ok(mut auth) => auth.claim(&token, &control),
                Err(_) => Err("busy".into()),
            };
            let result = match claimed {
                Ok(Some(result)) => result,
                Err(code) => return error(409, &code),
                Ok(None) => {
                    let result = if current() {
                        backend
                            .control(control.command, current.clone())
                            .map_err(|e| crate::remote::public_error(&e))
                    } else {
                        Err("unauthorized".into())
                    };
                    if let Ok(mut auth) = shared.auth.lock() {
                        auth.finish(&token, &control.request_id, result.clone());
                    }
                    result
                }
            };
            match result {
                Ok(()) => response(200, serde_json::json!({"accepted":true})),
                Err(code) => error(409, &code),
            }
        }
        _ => error(404, "not_found"),
    }
}

#[cfg(test)]
pub(crate) fn test_library_request(
    path: &str,
    token: &str,
    shared: Arc<Shared>,
    backend: Arc<dyn Backend>,
) -> (u16, serde_json::Value) {
    let local: SocketAddr = "192.168.1.20:8787".parse().unwrap();
    let req = Request {
        method: "GET".into(),
        path: path.into(),
        headers: BTreeMap::from([
            ("host".into(), local.to_string()),
            ("authorization".into(), format!("Bearer {token}")),
        ]),
        body: Vec::new(),
        peer: None,
    };
    let response = route(
        req,
        local,
        Arc::new(AtomicBool::new(false)),
        shared,
        backend,
        Arc::new(|| true),
    );
    (
        response.status,
        serde_json::from_slice(&response.body).unwrap_or(serde_json::Value::Null),
    )
}

fn write_response(mut stream: impl Write, reply: Response) -> std::io::Result<()> {
    write!(stream,"HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nPermissions-Policy: camera=(), microphone=(), geolocation=(), fullscreen=(self)\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' blob: data:; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; form-action 'self'\r\n\r\n",reply.status,if reply.status==200{"OK"}else{"Error"},reply.mime,reply.body.len())?;
    stream.write_all(&reply.body)
}
#[cfg(not(target_os = "linux"))]
fn connection(
    mut stream: TcpStream,
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
    backend: Arc<dyn Backend>,
) {
    let Ok(peer) = stream.peer_addr() else {
        return;
    };
    if !lan(peer.ip()) {
        return;
    }
    let Ok(local) = stream.local_addr() else {
        return;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(600)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let reply = match read_request(&mut stream) {
        Ok(mut request) if !stop.load(Ordering::Acquire) => {
            request.peer = Some(peer.ip());
            route(request, local, stop, shared, backend, Arc::new(|| true))
        }
        _ => error(400, "invalid"),
    };
    let _ = write_response(stream, reply);
}

fn connection_on_binding(
    mut stream: TcpStream,
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
    backend: Arc<dyn Backend>,
    interface: crate::remote_network_policy::InterfaceIdentity,
    snapshot: Arc<crate::remote_network_policy::NetworkSnapshot>,
    expected_generation: u64,
    current_generation: Arc<AtomicU64>,
    gates: Arc<Gates>,
) {
    let network_current: Guard = Arc::new(move || {
        current_generation.load(Ordering::Acquire) == expected_generation
    });
    if !network_current() {
        return;
    }
    let Ok(peer) = stream.peer_addr() else {
        return;
    };
    let Ok(local) = stream.local_addr() else {
        return;
    };
    let (IpAddr::V4(local_ip), IpAddr::V4(peer_ip)) = (local.ip(), peer.ip()) else {
        return;
    };
    if crate::remote_network_policy::peer_network_scope(
        &snapshot,
        &interface,
        local_ip,
        peer_ip,
        None,
    ) != crate::remote_network_policy::PeerScope::WithinConnectedPrefix
    {
        return;
    }
    let _ = stream.set_read_timeout(Some(Duration::from_millis(600)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let reply = match read_request(&mut stream) {
        Ok(mut request) if !stop.load(Ordering::Acquire) && network_current() => {
            request.peer = Some(peer.ip());
            let path = request.path.clone();
            let waiting = || network_current() && !stop.load(Ordering::Acquire);
            let slot = gates.of(&path).map(|gate| gate.enter(&waiting));
            let reply = match slot {
                Some(None) => error(503, "unavailable"),
                _ => route(request, local, stop.clone(), shared, backend, network_current.clone()),
            };
            if let Some(line) = refusal_line(&path, &reply) { eprintln!("{line}"); }
            reply
        }
        Err(()) => error(400, "invalid"),
        Ok(_) => error(503, "network_changed"),
    };
    if network_current() && !stop.load(Ordering::Acquire) {
        let _ = write_response(stream, reply);
    }
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn serve(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
    backend: Arc<dyn Backend>,
) {
    let mut tasks: Vec<thread::JoinHandle<()>> = Vec::new();
    let mut budgets: BTreeMap<IpAddr, (Instant, u32)> = BTreeMap::new();
    while !stop.load(Ordering::Acquire) {
        let mut index = 0;
        while index < tasks.len() {
            if tasks[index].is_finished() {
                let task = tasks.swap_remove(index);
                let _ = task.join();
            } else {
                index += 1;
            }
        }
        if tasks.len() >= REQUEST_SLOTS {
            thread::sleep(Duration::from_millis(25));
            continue;
        }
        match listener.accept() {
            Ok((stream, peer)) => {
                if !lan(peer.ip()) {
                    continue;
                }
                let now = Instant::now();
                budgets.retain(|_, v| now.duration_since(v.0) < Duration::from_secs(60));
                if !budgets.contains_key(&peer.ip()) && budgets.len() >= 32 {
                    continue;
                }
                let budget = budgets.entry(peer.ip()).or_insert((now, 0));
                if budget.1 >= REQUESTS_PER_MINUTE {
                    continue;
                }
                budget.1 += 1;
                let stop = stop.clone();
                let shared = shared.clone();
                let backend = backend.clone();
                if let Ok(task) = thread::Builder::new()
                    .name("sonante-remote-request".into())
                    .spawn(move || connection(stream, stop, shared, backend))
                {
                    tasks.push(task);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25))
            }
            Err(_) => break,
        }
    }
    stop.store(true, Ordering::Release);
    for task in tasks {
        let _ = task.join();
    }
}

/// Waits for the next attempt after a network failure: 1, 2, 4, 8, 16 and then always 30 seconds.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Retry { failures: u32, at: Option<Instant> }
#[cfg(target_os = "linux")]
impl Retry {
    fn delay(failures: u32) -> Duration {
        Duration::from_secs((1_u64 << failures.saturating_sub(1).min(5)).min(30))
    }
    fn failed(&mut self) {
        self.failures = self.failures.saturating_add(1);
        self.at = Some(Instant::now() + Self::delay(self.failures));
    }
    fn due(&self) -> bool { self.at.is_some_and(|at| Instant::now() >= at) }
}

#[cfg(target_os = "linux")]
pub(crate) fn serve_network(
    initial: crate::remote_network_runtime::Bindings,
    monitor: crate::remote_network_runtime::NetworkMonitor,
    port: u16,
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
    backend: Arc<dyn Backend>,
    generation: Arc<AtomicU64>,
    active_addresses: Arc<RwLock<Vec<std::net::Ipv4Addr>>>,
    serving: Arc<AtomicBool>,
    effective_enabled: Arc<AtomicBool>,
) {
    serve_bindings(initial, monitor, port, stop, shared, backend, generation,
        active_addresses, serving, effective_enabled, crate::remote_network_runtime::read_network);
}

/// A network problem closes the listeners and tries again; only `stop` ends the service.
/// A notification that changes nothing leaves listeners, requests and advertisement alone.
#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
fn serve_bindings(
    mut bindings: crate::remote_network_runtime::Bindings,
    mut monitor: crate::remote_network_runtime::NetworkMonitor,
    port: u16,
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
    backend: Arc<dyn Backend>,
    generation: Arc<AtomicU64>,
    active_addresses: Arc<RwLock<Vec<std::net::Ipv4Addr>>>,
    serving: Arc<AtomicBool>,
    effective_enabled: Arc<AtomicBool>,
    read: impl Fn(u64) -> std::io::Result<crate::remote_network_runtime::Reading>,
) {
    use crate::remote_network_runtime::Change;
    let publish = |bindings: &crate::remote_network_runtime::Bindings| {
        let active = !bindings.listeners.is_empty();
        if let Ok(mut addresses) = active_addresses.write() {
            *addresses = bindings.addresses.clone();
        }
        serving.store(active, Ordering::Release);
        effective_enabled.store(active, Ordering::Release);
    };
    // Make accepted requests stale before dropping the listeners they came from.
    let give_up = || {
        let next = crate::remote_network_runtime::next_generation();
        generation.store(next, Ordering::Release);
        next
    };
    let mut rebuild = Retry::default();
    let mut watch = Retry::default();
    let mut noticed: Option<(Instant, Instant)> = None;
    let mut advertised_equipment = None;
    let mut identity_checked = Instant::now();
    let gates = Arc::new(Gates::default());
    let mut tasks: Vec<thread::JoinHandle<()>> = Vec::new();
    let mut budgets: BTreeMap<IpAddr, (Instant, u32)> = BTreeMap::new();
    while !stop.load(Ordering::Acquire) {
        let mut index = 0;
        while index < tasks.len() {
            if tasks[index].is_finished() {
                let task = tasks.swap_remove(index);
                let _ = task.join();
            } else {
                index += 1;
            }
        }

        let changed = match monitor.changed() {
            Some(changed) => changed,
            // The watcher ended. The current listeners go on while it is started again, and
            // a change may have been missed, so a new watcher always reads the network again.
            None if watch.at.is_none() || watch.due() => match monitor.restart() {
                Ok(()) => { watch = Retry::default(); true }
                Err(problem) => {
                    eprintln!("[Remote] network_monitor=unavailable kind={:?}", problem.kind());
                    watch.failed();
                    false
                }
            },
            None => false,
        };
        if changed {
            let now = Instant::now();
            noticed = Some((noticed.map_or(now, |(first, _)| first), now));
        }
        let settled = noticed.is_some_and(|(first, last)| {
            last.elapsed() >= NOTICE_QUIET || first.elapsed() >= NOTICE_PATIENCE
        });
        if settled || rebuild.due() {
            noticed = None;
            match read(bindings.generation) {
                Ok(reading) => {
                    let differs = bindings.snapshot.interfaces() != reading.snapshot.interfaces();
                    match bindings.compare(&reading) {
                        Change::Same => rebuild = Retry::default(),
                        Change::Access => {
                            rebuild = Retry::default();
                            bindings.adopt(&reading.snapshot);
                            eprintln!("[Remote] network=changed listeners=kept");
                        }
                        Change::Listeners => {
                            // After a closure the listeners start under the generation that
                            // closing them published.
                            let next = if bindings.affects_listeners(&reading) {
                                give_up()
                            } else {
                                generation.load(Ordering::Acquire)
                            };
                            let result = bindings.rebind(reading, port, backend.active(), &backend.equipment(), next);
                            publish(&bindings);
                            if differs {
                                eprintln!("[Remote] network=changed listeners={}", bindings.listeners.len());
                            }
                            match result {
                                Ok(()) => rebuild = Retry::default(),
                                Err(problem) => {
                                    rebuild.failed();
                                    eprintln!("[Remote] network_refresh=unavailable kind={:?}", problem.kind());
                                }
                            }
                        }
                    }
                }
                Err(problem) => {
                    // A passing failure leaves what works; a lasting one closes it.
                    rebuild.failed();
                    if rebuild.failures >= READ_FAILURES && !bindings.listeners.is_empty() {
                        give_up();
                        bindings.close();
                        publish(&bindings);
                        eprintln!("[Remote] network_refresh=unavailable kind={:?}", problem.kind());
                    }
                }
            }
        }

        if advertised_equipment.is_none() || identity_checked.elapsed() >= Duration::from_secs(1) {
            identity_checked = Instant::now();
            let current = backend.equipment();
            if advertised_equipment.as_ref() != Some(&current) {
                bindings.refresh_equipment(&current);
                advertised_equipment = Some(current);
            }
        }
        let snapshot = Arc::new(bindings.snapshot.clone());
        let active_generation = bindings.generation;
        debug_assert_eq!(snapshot.generation(), active_generation);
        let mut listener_failed = false;
        for binding in &bindings.listeners {
            while tasks.len() < REQUEST_SLOTS {
                match binding.listener.accept() {
                    Ok((stream, peer)) => {
                        if !network_peer_prefilter(peer.ip()) {
                            continue;
                        }
                        let now = Instant::now();
                        budgets.retain(|_, value| now.duration_since(value.0) < Duration::from_secs(60));
                        if !budgets.contains_key(&peer.ip()) && budgets.len() >= 32 {
                            continue;
                        }
                        let budget = budgets.entry(peer.ip()).or_insert((now, 0));
                        if budget.1 >= REQUESTS_PER_MINUTE {
                            if budget.1 == REQUESTS_PER_MINUTE {
                                eprintln!("[Remote] request_refused reason=per_minute_limit");
                                budget.1 += 1;
                            }
                            continue;
                        }
                        budget.1 += 1;
                        let stop = stop.clone();
                        let shared = shared.clone();
                        let backend = backend.clone();
                        let interface = binding.interface.clone();
                        let snapshot = snapshot.clone();
                        let generation = generation.clone();
                        let gates = gates.clone();
                        if let Ok(task) = thread::Builder::new()
                            .name("sonante-remote-request".into())
                            .spawn(move || {
                                connection_on_binding(
                                    stream,
                                    stop,
                                    shared,
                                    backend,
                                    interface,
                                    snapshot,
                                    active_generation,
                                    generation,
                                    gates,
                                )
                            })
                        {
                            tasks.push(task);
                        }
                    }
                    // The other side gave up before being answered; the listener is fine.
                    Err(error) if matches!(error.kind(), std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::Interrupted) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => {
                        listener_failed = true;
                        break;
                    }
                }
            }
        }
        if listener_failed {
            eprintln!("[Remote] listener=unavailable");
            give_up();
            bindings.close();
            publish(&bindings);
            rebuild.failed();
            continue;
        }
        // Listener sockets are nonblocking; the kernel netlink monitor is
        // event-driven and this short wait only bounds accept shutdown.
        thread::sleep(Duration::from_millis(25));
    }
    stop.store(true, Ordering::Release);
    serving.store(false, Ordering::Release);
    effective_enabled.store(false, Ordering::Release);
    generation.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut addresses) = active_addresses.write() {
        addresses.clear();
    }
    drop(bindings);
    for task in tasks {
        let _ = task.join();
    }
}

#[cfg(target_os = "linux")]
fn network_peer_prefilter(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.is_private() || address.is_loopback()
        }
        IpAddr::V6(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_folder_routes_are_bounded_by_the_library_query_allowlist() {
        assert!(valid_library_path("/api/v1/library/folders?source=local&offset=0&limit=50"));
        assert!(valid_library_path("/api/v1/library/folders?source=sqlite-7&parent=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        assert!(!valid_library_path("/api/v1/library/folders?source=local&path=/home/user/Music"));
        assert!(!valid_library_path("/api/v1/library/folders?source=local&parent=../Music"));
    }
    #[test]
    fn new_simple_mode_routes_remain_inside_the_library_query_allowlist() {
        assert!(valid_library_path("/api/v1/library/years?source=sqlite-7&offset=0&limit=36"));
        assert!(valid_library_path(&format!("/api/v1/library/current-track?media={}", "a".repeat(64))));
        assert!(valid_library_path("/api/v1/library/history?limit=6"));
        assert!(!valid_library_path("/api/v1/library/history?limit=6#private"));
    }
    use std::{io::Cursor, sync::atomic::AtomicUsize};
    struct Fake {
        calls: AtomicUsize,
        revokes: Option<Arc<Shared>>,
        effects: AtomicUsize,
        enabled: AtomicBool,
        disable_on_control: bool,
    }
    impl Backend for Fake {
        fn active(&self) -> bool {
            self.enabled.load(Ordering::Acquire)
        }
        fn audio(&self) -> Option<serde_json::Value> { Some("failed".into()) }
        fn queue(&self, offset: usize) -> Result<crate::remote::QueuePage, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(crate::remote::QueuePage {
                revision: format!("q1:{}", "a".repeat(64)),
                total: 0,
                offset,
                tracks: Vec::new(),
                protected_index: None,
            })
        }
        fn control(&self, _command: crate::remote::Command, current: Guard) -> Result<(), String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.disable_on_control {
                self.enabled.store(false, Ordering::Release);
            }
            if let Some(shared) = &self.revokes {
                *shared.auth.lock().unwrap() = crate::remote::Auth::default();
            }
            if !current() {
                return Err("REMOTE_CHANGED".into());
            }
            self.effects.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn artwork(
            &self,
            _key: &str,
            _current: Guard,
        ) -> Result<Option<(String, Vec<u8>)>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }
        fn queue_artwork(
            &self,
            _key: &str,
            _current: Guard,
        ) -> Result<Option<(String, Vec<u8>)>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }
        fn library(&self, path: &str, _current: Guard) -> Result<serde_json::Value, String> {
            if path != "/api/v1/library/rediscovery?source=local" && !path.starts_with("/api/v1/library/personal-collections") {
                return Err("REMOTE_UNAVAILABLE".into());
            }
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(shared) = &self.revokes {
                *shared.auth.lock().unwrap() = crate::remote::Auth::default();
                return Err("REMOTE_CHANGED".into());
            }
            Ok(serde_json::json!({ "items": [{ "id": "a".repeat(64), "title": "Fixture" }] }))
        }
        fn library_play(&self, _album: &str, _index: Option<usize>, _track: Option<&str>, current: Guard) -> Result<Option<String>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(shared) = &self.revokes {
                *shared.auth.lock().unwrap() = crate::remote::Auth::default();
            }
            if !current() { return Err("REMOTE_CHANGED".into()); }
            self.effects.fetch_add(1, Ordering::SeqCst);
            Ok(Some("f".repeat(64)))
        }
        fn library_action(&self, _path: &str, _body: &[u8], current: Guard) -> Result<serde_json::Value, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(shared) = &self.revokes {
                *shared.auth.lock().unwrap() = crate::remote::Auth::default();
            }
            if !current() { return Err("REMOTE_CHANGED".into()); }
            self.effects.fetch_add(1, Ordering::SeqCst);
            Ok(serde_json::json!({"accepted":true,"favorite":true}))
        }
    }
    fn scene() -> (Arc<Shared>, Arc<Fake>, String) {
        let shared = Arc::new(Shared::default());
        let token = shared.auth.lock().unwrap().test_token();
        *shared.snapshot.lock().unwrap() = Some(crate::remote::Stamped {
            snapshot: crate::remote::Snapshot {
                schema: 1,
                available: true,
                media: "a".repeat(64),
                ..Default::default()
            },
            at: Instant::now(),
        });
        (
            shared,
            Arc::new(Fake {
                calls: AtomicUsize::new(0),
                effects: AtomicUsize::new(0),
                enabled: AtomicBool::new(true),
                disable_on_control: false,
                revokes: None,
            }),
            token,
        )
    }
    fn request(method: &str, path: &str, token: &str, body: Option<serde_json::Value>) -> Request {
        let body = body
            .map(|v| serde_json::to_vec(&v).unwrap())
            .unwrap_or_default();
        let mut headers = BTreeMap::from([("host".into(), "192.168.1.20:8787".into())]);
        if !token.is_empty() {
            headers.insert("authorization".into(), format!("Bearer {token}"));
        }
        Request {
            method: method.into(),
            path: path.into(),
            headers,
            body,
            peer: None,
        }
    }
    fn run(req: Request, shared: Arc<Shared>, backend: Arc<impl Backend>) -> Response {
        route(
            req,
            "192.168.1.20:8787".parse().unwrap(),
            Arc::new(AtomicBool::new(false)),
            shared,
            backend,
            Arc::new(|| true),
        )
    }
    #[test]
    fn an_uncertain_queue_leaves_the_phone_only_the_ways_to_start_other_music() {
        let (shared, backend, token) = scene();
        let state = |available: bool, error: crate::audio::PlaybackDiagnostic| {
            let mut stamped = shared.snapshot.lock().unwrap();
            let snapshot = &mut stamped.as_mut().unwrap().snapshot;
            (snapshot.available, snapshot.playback_error) = (available, Some(error));
        };
        let id = std::cell::Cell::new(0);
        let control = |token: &str, action: &str| {
            id.set(id.get() + 1);
            let body = serde_json::json!({"request_id": format!("retry-{:03}", id.get()), "command": {"action": action, "media": "a".repeat(64)}});
            run(request("POST", "/api/v1/control", token, Some(body)), shared.clone(), backend.clone()).status
        };
        let start = |token: &str, path: &str, body: serde_json::Value| run(request("POST", path, token, Some(body)), shared.clone(), backend.clone());
        let recent = || serde_json::json!({"selection": "a".repeat(64)});
        let refused = |reply: Response| String::from_utf8_lossy(&reply.body).contains("\"unavailable\"") && reply.status == 409;

        state(false, crate::audio::PlaybackDiagnostic::QueueUncertain);
        for action in ["play", "next", "previous", "pause"] { assert_eq!(control(&token, action), 409); }
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        assert_eq!(start("", "/api/v1/library/history/play", recent()).status, 401);
        start(&token, "/api/v1/library/history/play", recent());
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1, "new music replaces the uncertain queue");

        state(true, crate::audio::PlaybackDiagnostic::OutputBusy);
        for action in ["play", "next", "previous", "pause"] { assert_eq!(control(&token, action), 200); }
        assert_eq!(control("", "next"), 401);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 5);

        // An old observation authorizes nothing and no longer says what is wrong.
        for error in [crate::audio::PlaybackDiagnostic::OutputBusy, crate::audio::PlaybackDiagnostic::QueueUncertain] {
            state(error == crate::audio::PlaybackDiagnostic::OutputBusy, error);
            shared.snapshot.lock().unwrap().as_mut().unwrap().at = Instant::now() - Duration::from_secs(7);
            assert_eq!(shared.snapshot().playback_error, None);
            assert_eq!(control(&token, "play"), 409);
            assert!(refused(start(&token, "/api/v1/library/history/play", recent())));
        }
        assert_eq!(backend.calls.load(Ordering::SeqCst), 5);
    }

    #[test]
    fn the_interface_in_use_decides_on_each_request_whether_an_idle_device_is_let_in() {
        struct Screen(Arc<Fake>, AtomicBool);
        impl Backend for Screen {
            fn active(&self) -> bool { true }
            fn keeps_idle_devices(&self) -> bool { self.1.load(Ordering::SeqCst) }
            fn queue(&self, offset: usize) -> Result<crate::remote::QueuePage, String> { self.0.queue(offset) }
            fn control(&self, command: crate::remote::Command, current: Guard) -> Result<(), String> { self.0.control(command, current) }
            fn artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> { self.0.artwork(key, current) }
            fn queue_artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> { self.0.queue_artwork(key, current) }
        }
        let (shared, fake, token) = scene();
        shared.auth.lock().unwrap().test_idle_for(40);
        let backend = Arc::new(Screen(fake, AtomicBool::new(false)));
        let status = || run(request("GET", "/api/v1/state", &token, None), shared.clone(), backend.clone()).status;
        assert_eq!(status(), 401);
        backend.1.store(true, Ordering::SeqCst);
        assert_eq!(status(), 200);
        let id = shared.client_id_for_token(&token).unwrap();
        shared.revoke_client(&id).unwrap();
        assert_eq!(status(), 401);
    }

    #[test]
    fn the_audio_can_be_tried_again_while_the_player_is_not_available() {
        let (shared, backend, token) = scene();
        for (index, snapshot) in [Some(false), None].into_iter().enumerate() {
            match snapshot {
                Some(available) => shared.snapshot.lock().unwrap().as_mut().unwrap().snapshot.available = available,
                None => *shared.snapshot.lock().unwrap() = None,
            }
            let body = |more: serde_json::Value| {
                let mut command = serde_json::json!({"action": "audio_retry"});
                command.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                serde_json::json!({"request_id": format!("audio-retry-{index}"), "command": command})
            };
            let send = |token: &str, more| run(request("POST", "/api/v1/control", token, Some(body(more))), shared.clone(), backend.clone()).status;
            assert_eq!(send("", serde_json::json!({})), 401);
            assert_eq!(send(&token, serde_json::json!({"volume": 100})), 400);
            assert_eq!(send(&token, serde_json::json!({})), 200);
            assert_eq!(send(&token, serde_json::json!({})), 200);
            assert_eq!(backend.effects.load(Ordering::SeqCst), index + 1, "asked once, done once");
        }
        let seen = run(request("GET", "/api/v1/state", &token, None), shared, backend);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&seen.body).unwrap()["audio"], "failed");
    }

    #[test]
    fn screen_control_requires_pairing_and_valid_layout_without_audio_readiness() {
        let (shared, backend, token) = scene();
        *shared.snapshot.lock().unwrap() = None;
        let screen = |layout: &str, index: usize| serde_json::json!({
            "request_id": format!("screen-{index:02}"),
            "command": {
                "action": "screen_layout",
                "layout": layout,
                "revision": if index < 2 { "a".repeat(32) } else { "c".repeat(32) },
                "intent": if index < 2 { "b".repeat(32) } else { "d".repeat(32) }
            }
        });
        for (index, bearer, layout, expected) in [
            (0, "", "lyrics", 401),
            (1, &token, "unknown", 400),
            (2, &token, "lyrics", 200),
            (3, &token, "vu", 200),
        ] {
            let req = request("POST", "/api/v1/control", bearer, Some(screen(layout, index)));
            assert_eq!(run(req, shared.clone(), backend.clone()).status, expected);
        }
        assert_eq!(backend.effects.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn audio_controls_require_pairing_and_reject_unknown_outputs_and_replays() {
        let (shared, backend, token) = scene();
        let audio = |action: serde_json::Value| serde_json::json!({
            "request_id": "audio-test-01", "command": action
        });
        let eq = audio(serde_json::json!({"action": "audio_equalizer", "revision": "a".repeat(64)}));
        let req = request("POST", "/api/v1/control", "", Some(eq.clone()));
        assert_eq!(run(req, shared.clone(), backend.clone()).status, 401);
        let unknown = audio(serde_json::json!({
            "action": "audio_equalizer", "revision": "a".repeat(64), "device": "hw:1,0"
        }));
        let req = request("POST", "/api/v1/control", &token, Some(unknown));
        assert_eq!(run(req, shared.clone(), backend.clone()).status, 400);
        for _ in 0..2 {
            let req = request("POST", "/api/v1/control", &token, Some(eq.clone()));
            assert_eq!(run(req, shared.clone(), backend.clone()).status, 200);
        }
        shared.revoke().unwrap();
        let req = request("POST", "/api/v1/control", &token, Some(eq));
        assert_eq!(run(req, shared, backend.clone()).status, 401);
        assert_eq!(backend.effects.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stale_network_generation_is_rejected_before_pairing_mutates_auth_state() {
        let (shared, backend, _) = scene();
        let req = request(
            "POST",
            "/api/v1/pair",
            "",
            Some(serde_json::json!({"code":"123456","name":"Fixture"})),
        );
        let response = route(
            req,
            "192.168.1.20:8787".parse().unwrap(),
            Arc::new(AtomicBool::new(false)),
            shared.clone(),
            backend.clone(),
            Arc::new(|| false),
        );
        assert_eq!(response.status, 503);
        assert!(!shared.has_pending_pairing());
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn a_phone_scrolling_the_library_is_not_cut_off() {
        // Simulated layer: the real listener on loopback with a fake backend; static asset
        // requests stand for pages and covers. No network, browser or catalog.
        use std::{io::{Read, Write}, net::TcpStream};
        let generation_value = crate::remote_network_runtime::next_generation();
        let bindings = crate::remote_network_runtime::Bindings::loopback_fixture(0, generation_value).unwrap();
        let address = bindings.listeners[0].listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let monitor = crate::remote_network_runtime::NetworkMonitor::idle_for_test(stop.clone());
        let (shared, backend, _) = scene();
        let server_stop = stop.clone();
        let server = thread::spawn(move || serve_network(
            bindings, monitor, address.port(), server_stop, shared, backend,
            Arc::new(AtomicU64::new(generation_value)), Arc::new(RwLock::new(vec![std::net::Ipv4Addr::LOCALHOST])),
            Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(true)),
        ));
        let open = || {
            let mut client = TcpStream::connect(address).unwrap();
            client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            client.write_all(format!("GET /style.css HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes()).unwrap();
            client
        };
        let answered = |mut client: TcpStream| {
            let mut head = [0; 12];
            client.read_exact(&mut head).is_ok() && &head == b"HTTP/1.1 200"
        };
        // Ten pages of 36 albums with their covers, within one minute.
        let scrolled = (0..370).filter(|_| answered(open())).count();
        // All request slots held by slow requests: the next one waits its turn.
        let slow = (0..REQUEST_SLOTS).map(|_| TcpStream::connect(address).unwrap()).collect::<Vec<_>>();
        thread::sleep(Duration::from_millis(200));
        let queued = answered(open());
        drop(slow);
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert_eq!((scrolled, queued), (370, true));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn a_network_problem_closes_the_listeners_only_until_the_next_attempt() {
        // Simulated layer: loopback listeners, a fake network change and a network that
        // cannot be read for a while. Also covers a watcher that ended and a malformed request.
        use std::{io::{Read, Write}, net::TcpStream};
        assert_eq!([1, 2, 3, 4, 5, 6, 60].map(|failures| Retry::delay(failures).as_secs()), [1, 2, 4, 8, 16, 30, 30]);
        for watcher_ends in [false, true] {
            let closed = Arc::new(AtomicBool::new(false));
            let first = crate::remote_network_runtime::next_generation();
            let bindings = crate::remote_network_runtime::Bindings::loopback_fixture(0, first).unwrap();
            let address = bindings.listeners[0].listener.local_addr().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let (monitor, change) = if watcher_ends {
                (crate::remote_network_runtime::NetworkMonitor::ended_for_test(stop.clone()), None)
            } else {
                let (monitor, change) = crate::remote_network_runtime::NetworkMonitor::with_sender_for_test(stop.clone());
                (monitor, Some(change))
            };
            let (shared, backend, _) = scene();
            let builds = Arc::new(AtomicUsize::new(0));
            let (server_stop, server_builds) = (stop.clone(), builds.clone());
            let serving = Arc::new(AtomicBool::new(true));
            let (server_serving, server_closed) = (serving.clone(), closed.clone());
            let server = thread::spawn(move || serve_bindings(
                bindings, monitor, address.port(), server_stop, shared, backend,
                Arc::new(AtomicU64::new(first)), Arc::new(RwLock::new(vec![std::net::Ipv4Addr::LOCALHOST])),
                server_serving, Arc::new(AtomicBool::new(true)),
                move |next| {
                    let attempt = server_builds.fetch_add(1, Ordering::SeqCst);
                    if attempt < READ_FAILURES as usize {
                        // One failure leaves the listeners; only the third closes them.
                        assert!(!server_closed.load(Ordering::SeqCst));
                        Err(std::io::ErrorKind::InvalidData.into())
                    } else {
                        Ok(loopback_reading(next, &[1]))
                    }
                },
            ));
            if let Some(change) = &change { change.send(()).unwrap(); }
            let ask = |request: String| {
                let mut client = TcpStream::connect(address).ok()?;
                client.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
                client.write_all(request.as_bytes()).ok()?;
                let mut head = [0; 12];
                client.read_exact(&mut head).ok()?;
                Some(String::from_utf8_lossy(&head).into_owned())
            };
            let deadline = Instant::now() + Duration::from_secs(8);
            while serving.load(Ordering::SeqCst) && Instant::now() < deadline { thread::sleep(Duration::from_millis(20)); }
            assert!(!serving.load(Ordering::SeqCst), "a lasting failure closes the listeners");
            assert!(TcpStream::connect(address).is_err());
            while !serving.load(Ordering::SeqCst) && Instant::now() < deadline { thread::sleep(Duration::from_millis(20)); }
            let mut answer = None;
            while answer.is_none() && Instant::now() < deadline {
                answer = ask(format!("GET /style.css HTTP/1.1\r\nHost: {address}\r\n\r\n"));
            }
            let malformed = ask("GET / HTTP/1.1\r\nHost: x\r\nHost: y\r\n\r\n".into());
            let running = !server.is_finished();
            stop.store(true, Ordering::Release);
            server.join().unwrap();
            assert!(running, "the service must survive (watcher_ends={watcher_ends})");
            assert_eq!(answer.as_deref(), Some("HTTP/1.1 200"), "watcher_ends={watcher_ends}");
            assert_eq!(malformed.as_deref(), Some("HTTP/1.1 400"));
        }
    }
    #[test]
    fn a_refused_library_request_is_logged_without_query_values_or_keys() {
        let reply = error(409, "unavailable");
        let line = refusal_line("/api/v1/library/albums?source=local&offset=144&artist=secret", &reply).unwrap();
        assert_eq!(line, "[Remote] request_refused endpoint=albums offset=144 status=409 code=unavailable");
        let key = "a".repeat(64);
        let line = refusal_line(&format!("/api/v1/library/album-artwork/{key}"), &reply).unwrap();
        assert!(!line.contains(&key) && line.contains("endpoint=album-artwork"));
        assert!(refusal_line("/api/v1/library/albums", &response(200, serde_json::json!({}))).is_none());
    }
    #[test]
    fn pairing_failures_are_counted_per_peer_address_through_the_route() {
        let (shared, backend, _) = scene();
        let code = shared.test_open_pairing();
        let wrong = if code == "000000" { "999999" } else { "000000" };
        let pair = |code: &str, peer: &str| {
            let mut req = request(
                "POST",
                "/api/v1/pair",
                "",
                Some(serde_json::json!({"code":code,"name":"Fixture"})),
            );
            req.peer = Some(peer.parse().unwrap());
            run(req, shared.clone(), backend.clone())
        };
        for _ in 0..5 {
            assert_eq!(pair(wrong, "192.168.1.77").status, 403);
        }
        // The noisy peer is refused even with the right code; the window stays open.
        assert_eq!(pair(&code, "192.168.1.77").status, 403);
        assert!(shared.has_pending_pairing());
        assert_eq!(pair(&code, "192.168.1.78").status, 200);
    }
    #[cfg(target_os = "linux")]
    /// The loopback interface carrying 127.0.0.`last` for each value, all to be served.
    #[cfg(target_os = "linux")]
    fn loopback_reading(generation: u64, last: &[u8]) -> crate::remote_network_runtime::Reading {
        use crate::remote_network_policy::*;
        let identity = InterfaceIdentity::new(1, "lo").unwrap();
        let prefix = Ipv4Prefix::new(8).unwrap();
        let addresses: Vec<_> = last.iter().map(|n| std::net::Ipv4Addr::new(127, 0, 0, *n)).collect();
        let route = Ipv4Route::directly_connected(std::net::Ipv4Addr::new(127, 0, 0, 0), prefix, 0).unwrap();
        let lo = InterfaceSnapshot::new(identity.clone(), InterfaceKind::Loopback, OperationalState::Up,
            BridgeUplink::Absent, addresses.iter().map(|a| Ipv4Assignment::new(*a, prefix)).collect(), vec![route]).unwrap();
        crate::remote_network_runtime::Reading {
            snapshot: NetworkSnapshot::new(generation, vec![lo]).unwrap(),
            targets: addresses.into_iter().map(|a| (identity.clone(), a)).collect(),
        }
    }

    /// One request as the phone makes it: a new connection, given up after 3 s.
    #[cfg(target_os = "linux")]
    fn phone_asks(address: SocketAddr, path: &str, token: &str) -> Option<u16> {
        use std::{io::{Read, Write}, net::TcpStream};
        let mut client = TcpStream::connect_timeout(&address, Duration::from_secs(3)).ok()?;
        client.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
        client.write_all(format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\n\r\n").as_bytes()).ok()?;
        let mut answer = Vec::new();
        client.read_to_end(&mut answer).ok()?;
        String::from_utf8_lossy(&answer).split(' ').nth(1)?.parse().ok()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_paired_phone_keeps_the_state_for_a_minute_of_network_and_source_trouble() {
        // Release check of the Remote. Simulated layer: loopback listeners, injected network
        // readings and a source whose covers never come back in time. Takes about 70 s.
        use crate::remote_network_policy::*;
        use std::sync::atomic::AtomicU8;
        struct Hung(Arc<Fake>);
        impl Backend for Hung {
            fn active(&self) -> bool { true }
            fn queue(&self, offset: usize) -> Result<crate::remote::QueuePage, String> { self.0.queue(offset) }
            fn control(&self, command: crate::remote::Command, current: Guard) -> Result<(), String> { self.0.control(command, current) }
            fn artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> { self.0.artwork(key, current) }
            fn queue_artwork(&self, _key: &str, _current: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
                thread::sleep(Duration::from_secs(12));
                Err("NAVIDROME_OFFLINE".into())
            }
        }
        // Which addresses the network offers, and whether an unrelated bridge is there.
        const ONE: u8 = 0;
        const BOTH: u8 = 1;
        const OTHER: u8 = 2;
        let offered = Arc::new(AtomicU8::new(ONE));
        let unrelated = Arc::new(AtomicBool::new(false));
        let first = crate::remote_network_runtime::next_generation();
        let bindings = crate::remote_network_runtime::Bindings::loopback_fixture(0, first).unwrap();
        let address = bindings.listeners[0].listener.local_addr().unwrap();
        let moved: SocketAddr = format!("127.0.0.2:{}", address.port()).parse().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let (monitor, change) = crate::remote_network_runtime::NetworkMonitor::with_sender_for_test(stop.clone());
        let (shared, backend, token) = scene();
        let generation = Arc::new(AtomicU64::new(first));
        let (server_stop, server_generation) = (stop.clone(), generation.clone());
        let (wanted, bridge) = (offered.clone(), unrelated.clone());
        let server = thread::spawn(move || serve_bindings(
            bindings, monitor, address.port(), server_stop, shared, Arc::new(Hung(backend)), server_generation,
            Arc::new(RwLock::new(vec![std::net::Ipv4Addr::LOCALHOST])),
            Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(true)),
            move |next| {
                let mut reading = loopback_reading(next, match wanted.load(Ordering::SeqCst) {
                    ONE => &[1],
                    BOTH => &[1, 2],
                    _ => &[2],
                });
                if bridge.load(Ordering::SeqCst) {
                    let docker = InterfaceSnapshot::new(InterfaceIdentity::new(7, "docker0").unwrap(),
                        InterfaceKind::Virtual, OperationalState::Down, BridgeUplink::Absent,
                        vec![Ipv4Assignment::new(std::net::Ipv4Addr::new(172, 17, 0, 1), Ipv4Prefix::new(16).unwrap())],
                        Vec::new()).unwrap();
                    let mut all = reading.snapshot.interfaces().to_vec();
                    all.push(docker);
                    reading.snapshot = NetworkSnapshot::new(next, all).unwrap();
                }
                Ok(reading)
            },
        ));
        let started = Instant::now();
        let done = Arc::new(AtomicBool::new(false));
        // Six covers asked for all the time, as a phone scrolling a list does.
        let covers: Vec<_> = (0..6).map(|_| {
            let (token, done) = (token.clone(), done.clone());
            thread::spawn(move || {
                let mut refused = 0;
                while !done.load(Ordering::SeqCst) {
                    if phone_asks(address, &format!("/api/v1/queue-artwork/{}", "a".repeat(64)), &token) == Some(401) { refused += 1; }
                    thread::sleep(Duration::from_millis(100));
                }
                refused
            })
        }).collect();
        let notices = {
            let (done, unrelated, change) = (done.clone(), unrelated.clone(), change.clone());
            thread::spawn(move || {
                let mut turn = 0;
                while !done.load(Ordering::SeqCst) {
                    // Every other notice finds an unrelated interface come or gone.
                    if turn % 4 == 2 { unrelated.fetch_xor(true, Ordering::SeqCst); }
                    let _ = change.try_send(());
                    turn += 1;
                    thread::sleep(Duration::from_secs(2));
                }
            })
        };
        let mut lost = Vec::new();
        let states = |at: SocketAddr, until: u64, lost: &mut Vec<(u64, Option<u16>)>| {
            while started.elapsed() < Duration::from_secs(until) {
                let status = phone_asks(at, "/api/v1/state", &token);
                if status != Some(200) { lost.push((started.elapsed().as_secs(), status)); }
                thread::sleep(Duration::from_millis(1500));
            }
        };
        states(address, 40, &mut lost);
        // A second address appears: the first one goes on.
        let before = generation.load(Ordering::SeqCst);
        offered.store(BOTH, Ordering::SeqCst);
        let _ = change.try_send(());
        states(address, 50, &mut lost);
        states(moved, 53, &mut lost);
        // The first address goes away: the phone finds the other one, still paired.
        offered.store(OTHER, Ordering::SeqCst);
        let _ = change.try_send(());
        thread::sleep(Duration::from_millis(1500));
        let gone = std::net::TcpStream::connect(address).is_err();
        states(moved, 62, &mut lost);
        // And it comes back, without anything being restarted.
        offered.store(ONE, Ordering::SeqCst);
        let _ = change.try_send(());
        thread::sleep(Duration::from_millis(1500));
        states(address, 70, &mut lost);
        done.store(true, Ordering::SeqCst);
        let refused: u32 = covers.into_iter().map(|c| c.join().unwrap()).sum();
        notices.join().unwrap();
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert!(gone, "an address the network lost stops being served");
        assert_ne!(before, generation.load(Ordering::SeqCst));
        assert_eq!((lost, refused), (Vec::new(), 0));
    }

    /// The real network code with a fake player, for a measurement on this machine:
    /// `SONANTE_REMOTE_MEASURE_PORT=8797 cargo test measure_the_listeners -- --ignored --nocapture`.
    /// No profile, no advertisement, no audio. Serves for 140 s.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "opens a port on the local network; run by hand"]
    fn measure_the_listeners_on_this_network() {
        let Some(port) = std::env::var("SONANTE_REMOTE_MEASURE_PORT").ok().and_then(|p| p.parse().ok()) else { return };
        let stop = Arc::new(AtomicBool::new(false));
        let monitor = crate::remote_network_runtime::NetworkMonitor::start(stop.clone()).unwrap();
        let first = crate::remote_network_runtime::next_generation();
        let bindings = crate::remote_network_runtime::Bindings::build(port, "0123456789abcdef0123456789abcdef",
            false, &crate::remote::Equipment::default(), first).unwrap();
        let (shared, backend, _) = scene();
        let generation = Arc::new(AtomicU64::new(first));
        let (server_stop, server_generation) = (stop.clone(), generation.clone());
        let server = thread::spawn(move || serve_network(bindings, monitor, port, server_stop, shared, backend,
            server_generation, Arc::new(RwLock::new(Vec::new())), Arc::new(AtomicBool::new(true)),
            Arc::new(AtomicBool::new(true))));
        thread::sleep(Duration::from_secs(140));
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        // The loop's own last step accounts for one.
        println!("generation changes while serving: {}", generation.load(Ordering::SeqCst) - first - 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn network_notices_without_a_real_change_lose_no_state() {
        // Simulated layer: a loopback listener, notices every 2 s that change nothing and
        // network work that takes 700 ms, as stopping and starting the advertisement does.
        let first = crate::remote_network_runtime::next_generation();
        let bindings = crate::remote_network_runtime::Bindings::loopback_fixture(0, first).unwrap();
        let address = bindings.listeners[0].listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let (monitor, change) = crate::remote_network_runtime::NetworkMonitor::with_sender_for_test(stop.clone());
        let (shared, backend, token) = scene();
        let server_stop = stop.clone();
        let server = thread::spawn(move || serve_bindings(
            bindings, monitor, address.port(), server_stop, shared, backend,
            Arc::new(AtomicU64::new(first)), Arc::new(RwLock::new(vec![std::net::Ipv4Addr::LOCALHOST])),
            Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(true)),
            move |next| {
                thread::sleep(Duration::from_millis(700));
                Ok(loopback_reading(next, &[1]))
            },
        ));
        let started = Instant::now();
        let notices = thread::spawn(move || while started.elapsed() < Duration::from_secs(10) {
            let _ = change.try_send(());
            thread::sleep(Duration::from_secs(2));
        });
        // Every 1.5 s, and 4 more times in between so the closed window is not missed by luck.
        let mut lost = Vec::new();
        while started.elapsed() < Duration::from_secs(10) {
            let status = phone_asks(address, "/api/v1/state", &token);
            if status != Some(200) { lost.push((started.elapsed().as_millis(), status)); }
            thread::sleep(Duration::from_millis(300));
        }
        notices.join().unwrap();
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert!(lost.is_empty(), "lost states: {lost:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn phones_browsing_a_silent_server_and_silent_connections_leave_room_for_state_and_pause() {
        // Simulated layer: every library read hangs for 0.7 s, as a server that keeps silent.
        use std::{io::{Read, Write}, net::TcpStream};
        struct Silent(Arc<Fake>);
        impl Backend for Silent {
            fn active(&self) -> bool { true }
            fn queue(&self, offset: usize) -> Result<crate::remote::QueuePage, String> { self.0.queue(offset) }
            fn control(&self, command: crate::remote::Command, current: Guard) -> Result<(), String> { self.0.control(command, current) }
            fn artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> { self.0.artwork(key, current) }
            fn queue_artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> { self.0.queue_artwork(key, current) }
            fn library(&self, _path: &str, _current: Guard) -> Result<serde_json::Value, String> {
                thread::sleep(Duration::from_millis(700));
                Err("REMOTE_UNAVAILABLE".into())
            }
        }
        let first = crate::remote_network_runtime::next_generation();
        let bindings = crate::remote_network_runtime::Bindings::loopback_fixture(0, first).unwrap();
        let address = bindings.listeners[0].listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let monitor = crate::remote_network_runtime::NetworkMonitor::idle_for_test(stop.clone());
        let (shared, backend, token) = scene();
        let server_stop = stop.clone();
        let server = thread::spawn(move || serve_network(
            bindings, monitor, address.port(), server_stop, shared,
            Arc::new(Silent(backend)),
            Arc::new(AtomicU64::new(first)), Arc::new(RwLock::new(vec![std::net::Ipv4Addr::LOCALHOST])),
            Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(true)),
        ));
        // Three phones, each with the six requests a browser keeps open, all lists.
        let lists: Vec<_> = (0..18).map(|_| {
            let token = token.clone();
            thread::spawn(move || phone_asks(address, "/api/v1/library/albums?source=navidrome&offset=0&limit=36", &token))
        }).collect();
        thread::sleep(Duration::from_millis(400));
        let quiet: Vec<_> = (0..30).map(|_| TcpStream::connect(address).unwrap()).collect();
        let started = Instant::now();
        let state = phone_asks(address, "/api/v1/state", &token);
        let state_took = started.elapsed();
        let body = serde_json::json!({"request_id": "pause-test-001", "command": {"action": "pause", "media": "a".repeat(64)}}).to_string();
        let started = Instant::now();
        let mut client = TcpStream::connect(address).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        client.write_all(format!("POST /api/v1/control HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
        let mut head = [0; 12];
        client.read_exact(&mut head).unwrap();
        let pause_took = started.elapsed();
        drop(quiet);
        let lists: Vec<_> = lists.into_iter().map(|list| list.join().unwrap()).collect();
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert_eq!((state, std::str::from_utf8(&head).unwrap()), (Some(200), "HTTP/1.1 200"));
        let limit = Duration::from_millis(500);
        assert!(state_took < limit && pause_took < limit, "state {state_took:?}, pause {pause_took:?}");
        // Those that did not fit were told so at once; none is left without an answer.
        assert!(lists.iter().all(Option::is_some), "{lists:?}");
        eprintln!("state {state_took:?}, pause {pause_took:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn covers_of_a_source_that_does_not_answer_do_not_hold_the_state() {
        // Simulated layer: covers that hang for 6 s, as an unanswering source does.
        struct Hung(Arc<Fake>);
        impl Backend for Hung {
            fn active(&self) -> bool { true }
            fn queue(&self, offset: usize) -> Result<crate::remote::QueuePage, String> { self.0.queue(offset) }
            fn control(&self, command: crate::remote::Command, current: Guard) -> Result<(), String> { self.0.control(command, current) }
            fn artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> { self.0.artwork(key, current) }
            fn queue_artwork(&self, _key: &str, _current: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
                thread::sleep(Duration::from_secs(6));
                Ok(None)
            }
        }
        let first = crate::remote_network_runtime::next_generation();
        let bindings = crate::remote_network_runtime::Bindings::loopback_fixture(0, first).unwrap();
        let address = bindings.listeners[0].listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let monitor = crate::remote_network_runtime::NetworkMonitor::idle_for_test(stop.clone());
        let (shared, backend, token) = scene();
        let server_stop = stop.clone();
        let server = thread::spawn(move || serve_network(
            bindings, monitor, address.port(), server_stop, shared,
            Arc::new(Hung(backend)),
            Arc::new(AtomicU64::new(first)), Arc::new(RwLock::new(vec![std::net::Ipv4Addr::LOCALHOST])),
            Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(true)),
        ));
        // A phone keeps at most six requests of a kind open: these are its covers.
        let covers: Vec<_> = (0..6).map(|_| {
            let token = token.clone();
            thread::spawn(move || phone_asks(address, &format!("/api/v1/queue-artwork/{}", "a".repeat(64)), &token))
        }).collect();
        thread::sleep(Duration::from_millis(300));
        let states: Vec<_> = (0..3).map(|_| phone_asks(address, "/api/v1/state", &token)).collect();
        for cover in covers { let _ = cover.join(); }
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert_eq!(states, vec![Some(200); 3]);
    }

    #[test]
    #[ignore = "sandbox denies loopback sockets; run this isolated listener case in Konsole"]
    fn loopback_remote_listener_serves_and_shuts_down_with_its_network_generation() {
        use std::{
            io::{Read, Write},
            net::TcpStream,
        };

        let generation_value = crate::remote_network_runtime::next_generation();
        let bindings = crate::remote_network_runtime::Bindings::loopback_fixture(
            0,
            generation_value,
        )
        .unwrap();
        let address = bindings.listeners[0].listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let monitor = crate::remote_network_runtime::NetworkMonitor::idle_for_test(stop.clone());
        let (shared, backend, _) = scene();
        let generation = Arc::new(AtomicU64::new(generation_value));
        let addresses = Arc::new(RwLock::new(vec![std::net::Ipv4Addr::LOCALHOST]));
        let serving = Arc::new(AtomicBool::new(true));
        let enabled = Arc::new(AtomicBool::new(true));
        let addresses_after_stop = addresses.clone();
        let serving_after_stop = serving.clone();
        let enabled_after_stop = enabled.clone();
        let server_stop = stop.clone();
        let server = thread::spawn(move || {
            serve_network(
                bindings,
                monitor,
                address.port(),
                server_stop,
                shared,
                backend,
                generation,
                addresses,
                serving,
                enabled,
            )
        });

        let mut client = TcpStream::connect(address).unwrap();
        client
            .write_all(format!("GET / HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes())
            .unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert!(!serving_after_stop.load(Ordering::Acquire));
        assert!(!enabled_after_stop.load(Ordering::Acquire));
        assert!(addresses_after_stop.read().unwrap().is_empty());
    }
    #[test]
    fn remote_http_rejects_duplicate_lengths_chunking_extra_headers_and_oversized_bodies() {
        for bytes in ["GET / HTTP/1.1\r\nHost: x\r\nHost: y\r\n\r\n","POST / HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 4097\r\n\r\n","POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n","POST / HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\n{}","GET //outside/#secret HTTP/1.1\r\nHost: x\r\n\r\n","GET / HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\n\r\nx"]{assert!(read_request(Cursor::new(bytes.as_bytes())).is_err());}
        assert!(read_request(Cursor::new(
            b"GET / HTTP/1.1\r\nHost: 192.168.1.20:8787\r\n\r\n"
        ))
        .is_ok());
    }
    #[test]
    fn remote_api_requires_bearer_even_on_lan_and_never_calls_backend_for_unauthorized_requests() {
        let (shared, backend, _) = scene();
        for path in [
            "/api/v1/state",
            "/api/v1/queue?offset=0",
            "/api/v1/artwork/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "/api/v1/queue-artwork/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert_eq!(
                run(
                    request("GET", path, "", None),
                    shared.clone(),
                    backend.clone()
                )
                .status,
                401
            );
        }
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            run(request("GET", "/", "", None), shared, backend).status,
            200
        );
    }
    #[test]
    fn the_output_state_requires_a_paired_token() {
        let (shared, backend, token) = scene();
        assert_eq!(run(request("GET", "/api/v1/output", "", None), shared.clone(), backend.clone()).status, 401);
        assert_eq!(run(request("GET", "/api/v1/output", &token, None), shared, backend).status, 409);
    }

    #[test]
    fn lyrics_require_a_paired_token_and_take_nothing_from_the_phone() {
        let (shared, backend, token) = scene();
        assert_eq!(run(request("GET", "/api/v1/lyrics", "", None), shared.clone(), backend.clone()).status, 401);
        // The route has no query: a path or a search text is not even a request it knows.
        assert_eq!(run(request("GET", "/api/v1/lyrics?q=song", &token, None), shared.clone(), backend.clone()).status, 404);
        let reply = run(request("GET", "/api/v1/lyrics", &token, None), shared, backend);
        assert_eq!(reply.status, 409);
    }

    #[test]
    fn a_cover_the_source_kept_away_is_told_apart_from_a_missing_or_refused_one() {
        for (problem, code) in [
            ("PLEX_ARTWORK_OFFLINE", "source_offline"), (crate::jellyfin::OFFLINE, "source_offline"), (crate::navidrome::OFFLINE, "source_offline"),
            ("LOCAL_ARTWORK_OFFLINE", "source_offline"), ("LOCAL_COVER_SOURCE_OFFLINE", "source_offline"),
            ("PLEX_ARTWORK_MISSING", "artwork_missing"), ("PLEX_ARTWORK_DENIED", "artwork_missing"), (crate::jellyfin::DATA_NOT_FOUND, "artwork_missing"),
            (crate::navidrome::AUTH, "artwork_missing"), (crate::jellyfin::SESSION, "source_session"),
            ("REMOTE_CHANGED", "changed"), ("REMOTE_BUSY", "busy"), ("VIEW_STALE: again", "unavailable"),
        ] {
            let body = super::artwork_failure(problem).body;
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"], code, "{problem}");
        }
    }

    #[test]
    fn queue_artwork_requires_a_paired_token_and_unknown_opaque_keys_stay_private() {
        let (shared, backend, token) = scene();
        let key = "a".repeat(64);
        assert_eq!(run(request("GET", &format!("/api/v1/queue-artwork/{key}"), "", None), shared.clone(), backend.clone()).status, 401);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        let missing = run(request("GET", &format!("/api/v1/queue-artwork/{key}"), &token, None), shared, backend.clone());
        assert_eq!(missing.status, 404);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&missing.body).unwrap()["error"], "artwork_missing");
    }

    #[test]
    fn collection_routes_require_authentication_reject_unknown_paths_and_validate_play_ids() {
        let (shared, backend, token) = scene();
        let unauthenticated = run(request("GET", "/api/v1/library/sources", "", None), shared.clone(), backend.clone());
        assert_eq!(unauthenticated.status, 401);

        let malformed = run(request("GET", "/api/v1/library/no-such-route", &token, None), shared.clone(), backend.clone());
        assert_eq!(malformed.status, 404);

        let invalid_play = run(
            request("POST", "/api/v1/library/play", &token, Some(serde_json::json!({"album":"../private","index":0}))),
            shared.clone(), backend.clone(),
        );
        assert_eq!(invalid_play.status, 400);

        let accepted_route_uses_existing_auth_guard = run(
            request("GET", "/api/v1/library/albums?source=sqlite-2&offset=0&limit=36", &token, None),
            shared.clone(),
            backend.clone(),
        );
        // The fake backend intentionally does not provide a collection, but
        // the route reaches it only after the bearer-token check.
        assert_eq!(accepted_route_uses_existing_auth_guard.status, 409);
        for path in [
            "/api/v1/library/favorites?source=navidrome&offset=0&limit=36",
            "/api/v1/library/explore?source=navidrome",
            "/api/v1/library/capabilities",
            "/api/v1/library/audio",
            "/api/v1/library/current-navigation?media=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "/api/v1/library/playlists?offset=0&limit=36",
            "/api/v1/library/playlists/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa?offset=0&limit=36",
            "/api/v1/library/radio/filters",
            "/api/v1/library/radio/favorites?offset=0&limit=36",
            "/api/v1/library/radio/search?offset=0&name=jazz",
        ] {
            let response = run(request("GET", path, &token, None), shared.clone(), backend.clone());
            assert_eq!(response.status, 409, "authorized route should reach the backend: {path}");
        }
    }

    #[test]
    fn closing_sonante_answers_unavailable_and_only_a_refused_token_answers_unauthorized() {
        // The desktop starts closing while a request is being served: the phone must not
        // read that as a lost pairing. A revoked token is still refused with 401.
        struct Closing(Arc<Fake>);
        impl Closing {
            fn close(&self) -> Result<serde_json::Value, String> {
                self.0.enabled.store(false, Ordering::Release);
                Err("REMOTE_CHANGED".into())
            }
        }
        impl Backend for Closing {
            fn active(&self) -> bool { self.0.active() }
            fn queue(&self, offset: usize) -> Result<crate::remote::QueuePage, String> {
                self.0.enabled.store(false, Ordering::Release);
                self.0.queue(offset)
            }
            fn control(&self, _command: crate::remote::Command, _current: Guard) -> Result<(), String> {
                self.close().map(|_| ())
            }
            fn artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
                self.0.artwork(key, current)
            }
            fn queue_artwork(&self, key: &str, current: Guard) -> Result<Option<(String, Vec<u8>)>, String> {
                self.0.queue_artwork(key, current)
            }
            fn library(&self, _path: &str, _current: Guard) -> Result<serde_json::Value, String> {
                self.0.enabled.store(false, Ordering::Release);
                Ok(serde_json::json!({"items": []}))
            }
            fn library_play(&self, _album: &str, _index: Option<usize>, _track: Option<&str>, _current: Guard) -> Result<Option<String>, String> {
                self.close().map(|_| None)
            }
            fn library_action(&self, _path: &str, _body: &[u8], _current: Guard) -> Result<serde_json::Value, String> {
                self.close()
            }
        }
        let key = "a".repeat(64);
        let (shared, fake, token) = scene();
        let backend = Arc::new(Closing(fake.clone()));
        let send = |bearer: &str, method: &str, path: &str, body: Option<serde_json::Value>| {
            fake.enabled.store(true, Ordering::Release);
            let reply = route(request(method, path, bearer, body), "192.168.1.20:8787".parse().unwrap(),
                Arc::new(AtomicBool::new(false)), shared.clone(), backend.clone(), Arc::new(|| true));
            (reply.status, serde_json::from_slice::<serde_json::Value>(&reply.body).unwrap()["error"].clone())
        };
        let requests = [
            ("GET", "/api/v1/queue?offset=0", None),
            ("GET", "/api/v1/library/rediscovery?source=local", None),
            ("GET", "/api/v1/library/favorites?source=all&offset=0&limit=36", None),
            ("POST", "/api/v1/library/play", Some(serde_json::json!({"album": key}))),
            ("POST", "/api/v1/library/favorites/toggle", Some(serde_json::json!({"album": key, "enabled": true}))),
            ("POST", "/api/v1/control", Some(serde_json::json!({
                "request_id": "closing-001", "command": {"action": "pause", "media": key}
            }))),
        ];
        for (method, path, body) in requests.clone() {
            assert_eq!(send(&token, method, path, body), (503, "unavailable".into()), "{path}");
        }
        shared.revoke().unwrap();
        for (method, path, body) in requests {
            assert_eq!(send(&token, method, path, body), (401, "unauthorized".into()), "{path}");
        }
    }
    #[test]
    fn rediscovery_route_requires_a_current_pairing_and_a_local_query() {
        const PATH: &str = "/api/v1/library/rediscovery?source=local";
        let (shared, backend, token) = scene();
        let fetch = |path, bearer| run(request("GET", path, bearer, None), shared.clone(), backend.clone());

        assert_eq!(fetch(PATH, "").status, 401);
        assert_eq!(fetch("/api/v1/library/rediscovery?source=navidrome", &token).status, 404);
        assert_eq!(fetch("/api/v1/library/rediscovery?source=local&limit=100", &token).status, 404);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        let response = fetch(PATH, &token);
        assert_eq!(response.status, 200);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&response.body).unwrap(),
            serde_json::json!({ "items": [{ "id": "a".repeat(64), "title": "Fixture" }] }));

        backend.enabled.store(false, Ordering::Release);
        assert_eq!(fetch(PATH, &token).status, 503);

        let revoking = Arc::new(Fake {
            revokes: Some(shared.clone()),
            enabled: AtomicBool::new(true),
            ..Arc::try_unwrap(backend).ok().unwrap()
        });
        let revoked = run(request("GET", PATH, &token, None), shared.clone(), revoking.clone());
        assert_eq!(revoked.status, 401);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&revoked.body).unwrap(),
            serde_json::json!({ "error": "unauthorized" }));
        assert_eq!(run(request("GET", PATH, &token, None), shared, revoking.clone()).status, 401);
        assert_eq!(revoking.calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn personal_collections_require_pairing_and_refuse_revoked_reads_and_play() {
        let (shared, backend, token) = scene();
        let key = "a".repeat(64);
        let root = "/api/v1/library/personal-collections";
        let detail = format!("{root}/{key}?offset=0&limit=8");
        for path in [root, &detail] {
            assert_eq!(run(request("GET", path, "", None), shared.clone(), backend.clone()).status, 401);
            assert_eq!(run(request("GET", path, &token, None), shared.clone(), backend.clone()).status, 200);
        }
        assert_eq!(run(request("GET", &format!("{root}/invalid"), &token, None), shared.clone(), backend.clone()).status, 404);
        assert_eq!(run(request("POST", &detail, &token, None), shared.clone(), backend.clone()).status, 404);
        let revoked_reader = Arc::new(Fake { revokes: Some(shared.clone()), ..Arc::try_unwrap(backend).ok().unwrap() });
        assert_eq!(run(request("GET", &detail, &token, None), shared.clone(), revoked_reader.clone()).status, 401);
        let token = shared.auth.lock().unwrap().test_token();
        let play = "/api/v1/library/play";
        for body in [
            serde_json::json!({"album":key,"index":0,"track":"../private"}),
            serde_json::json!({"album":key,"track":key}),
        ] {
            assert_eq!(run(request("POST", play, &token, Some(body)), shared.clone(), revoked_reader.clone()).status, 400);
        }
        let body = serde_json::json!({"album":key,"index":0,"track":key});
        assert_eq!(run(request("POST", play, &token, Some(body)), shared, revoked_reader.clone()).status, 401);
        assert_eq!(revoked_reader.effects.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn library_play_returns_only_the_opaque_media_key_for_confirmation() {
        let (shared, backend, token) = scene();
        let album = "b".repeat(64);
        let response = run(request("POST", "/api/v1/library/play", &token, Some(serde_json::json!({"album":album,"index":0}))), shared, backend.clone());
        assert_eq!(response.status, 200);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&response.body).unwrap(), serde_json::json!({"accepted":true,"media":"f".repeat(64)}));
        assert_eq!(backend.effects.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn remote_library_mutations_require_opaque_ids_and_recheck_revocation_at_effect() {
        let (shared, backend, token) = scene();
        let key = "a".repeat(64);
        let revision = "b".repeat(64);
        let invalid = run(request("POST", "/api/v1/library/playlists/play", &token, Some(serde_json::json!({"playlist":"../private","revision":revision}))), shared.clone(), backend.clone());
        assert_eq!(invalid.status, 400);
        assert_eq!(backend.effects.load(Ordering::SeqCst), 0);

        let valid = run(request("POST", "/api/v1/library/radio/play", &token, Some(serde_json::json!({"station":key}))), shared.clone(), backend.clone());
        assert_eq!(valid.status, 200);
        assert_eq!(backend.effects.load(Ordering::SeqCst), 1);

        let revoking_backend = Arc::new(Fake {
            calls: AtomicUsize::new(0), effects: AtomicUsize::new(0), enabled: AtomicBool::new(true),
            disable_on_control: false, revokes: Some(shared.clone()),
        });
        let revoked = run(request("POST", "/api/v1/library/favorites/toggle", &token, Some(serde_json::json!({"album":key,"enabled":true}))), shared, revoking_backend.clone());
        assert_eq!(revoked.status, 409);
        assert_eq!(revoking_backend.effects.load(Ordering::SeqCst), 0);
    }
    #[cfg(not(windows))]
    #[test]
    fn playing_a_collection_takes_its_opaque_key_and_revision_only() {
        let (shared, backend, token) = scene();
        let key = "a".repeat(64);
        let post = |body| run(request("POST", "/api/v1/library/personal-collections/play", &token, Some(body)), shared.clone(), backend.clone());
        for body in [serde_json::json!({"collection": "7", "revision": key}), serde_json::json!({"collection": key}), serde_json::json!({"collection": key, "revision": key, "shuffle": true})] {
            assert_eq!(post(body).status, 400);
        }
        assert_eq!(backend.effects.load(Ordering::SeqCst), 0);
        assert_eq!(post(serde_json::json!({"collection": key, "revision": key})).status, 200);
        assert_eq!(backend.effects.load(Ordering::SeqCst), 1);
    }
    #[cfg(not(windows))]
    #[test]
    fn remote_mutation_schema_refuses_forged_selections_and_requires_delete_confirmation() {
        let (shared,backend,token) = scene();
        let album = "a".repeat(64);
        let revision = format!("q1:{}", "b".repeat(64));
        let req = |path,body| run(request("POST", path, &token, Some(body)),shared.clone(),backend.clone());
        for command in [
            serde_json::json!({"action":"queue_add","album":album,"index":0,"placement":"end","revision":revision}),
            serde_json::json!({"action":"queue_add","album":album,"index":999,"track":"d".repeat(64),"placement":"next","revision":revision}),
            serde_json::json!({"action":"queue_move","occurrence":album,"target":album,"revision":revision}),
            serde_json::json!({"action":"queue_remove","occurrence":"/private.flac","revision":revision}),
            serde_json::json!({"action":"cycle_repeat","expected":{"repeat":false,"random":false,"single":"unsupported"}}),
            serde_json::json!({"action":"queue_clear"}),
            serde_json::json!({"action":"queue_clear","revision":"b".repeat(64)}),
        ] {
            assert_eq!(req("/api/v1/control", serde_json::json!({"request_id":"new-test-001","command":command})).status,400);
        }
        for body in [
            serde_json::json!({"action":"delete","playlist":album,"revision":album,"confirmed":false}),
            serde_json::json!({"action":"add","playlist":album,"revision":album,"album":album,"uri":"http://fixture.invalid/"}),
            serde_json::json!({"action":"create","name":"bad\nname"}),
        ] { assert_eq!(req("/api/v1/library/playlists/edit",body).status,400); }
        for body in [
            serde_json::json!({"action":"remove","collection":album,"revision":album,"item":album,"confirmed":false}),
            serde_json::json!({"action":"add","collection":album,"album":"v1:private"}),
        ] { assert_eq!(req("/api/v1/library/personal-collections/edit",body).status,400); }
        assert_eq!(req("/api/v1/library/favorites/track",serde_json::json!({"album":album,"track":"fake/path","enabled":true})).status,400);
        assert_eq!(backend.effects.load(Ordering::SeqCst),0);
        // The same request twice, as a phone does after a lost answer, clears once.
        let clear = || req("/api/v1/control", serde_json::json!({"request_id":"clear-test-001","command":{"action":"queue_clear","revision":revision}}));
        assert_eq!((clear().status, clear().status), (200, 200));
        assert_eq!(backend.effects.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn remote_queue_endpoint_preserves_a_legitimate_empty_queue_as_a_valid_response() {
        let (shared, backend, token) = scene();
        let response = run(request("GET", "/api/v1/queue?offset=0", &token, None), shared, backend);
        assert_eq!(response.status, 200);
        let page: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
        assert_eq!(page["total"], 0);
        assert_eq!(page["offset"], 0);
        assert_eq!(page["tracks"], serde_json::json!([]));
    }
    #[test]
    fn remote_dns_rebinding_and_cross_origin_requests_are_refused_before_authentication_or_effects()
    {
        let (shared, backend, token) = scene();
        for (name, value) in [
            ("host", "attacker.invalid:8787"),
            ("host", "192.168.1.20:9999"),
            ("origin", "http://attacker.invalid"),
            ("origin", "null"),
            ("sec-fetch-site", "cross-site"),
        ] {
            let mut req = request("GET", "/api/v1/state", &token, None);
            req.headers.insert(name.into(), value.into());
            assert_eq!(run(req, shared.clone(), backend.clone()).status, 403);
        }
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            run(
                request("GET", "/api/v1/state", &token, None),
                shared,
                backend
            )
            .status,
            200
        );
    }
    #[test]
    fn remote_http_mutation_replay_is_idempotent_and_revoked_requests_cannot_apply() {
        let (shared, backend, token) = scene();
        let body = serde_json::json!({"request_id":"fixture-command","command":{"action":"next","media":"a".repeat(64)}});
        for _ in 0..2 {
            assert_eq!(
                run(
                    request("POST", "/api/v1/control", &token, Some(body.clone())),
                    shared.clone(),
                    backend.clone()
                )
                .status,
                200
            );
        }
        assert_eq!(backend.effects.load(Ordering::SeqCst), 1);
        *shared.auth.lock().unwrap() = crate::remote::Auth::default();
        assert_eq!(
            run(
                request("POST", "/api/v1/control", &token, Some(body)),
                shared,
                backend.clone()
            )
            .status,
            401
        );
        assert_eq!(backend.effects.load(Ordering::SeqCst), 1);
    }

    #[cfg(not(windows))]
    #[test]
    fn remote_live_eq_commands_require_pairing_validate_inputs_and_deduplicate_effects() {
        let (shared, backend, token) = scene();
        let revision = "a".repeat(64);
        let preset = crate::equalizer::flat_preset();
        for (number, command) in [
            serde_json::json!({"action":"audio_apply_preset","revision":revision}),
            serde_json::json!({"action":"audio_apply_draft","revision":revision,"preset":preset}),
            serde_json::json!({"action":"audio_compare","revision":revision,"side":"reference","token":null}),
            serde_json::json!({"action":"audio_compare","revision":revision,"side":"finish","token":"cmp_1_1"}),
            serde_json::json!({"action":"audio_equipment_preset","revision":revision,"id":"fixture-dac",
                "edit":"add","reference":{"kind":"built_in","id":"flat"}}),
            serde_json::json!({"action":"audio_headphone","revision":revision}),
            serde_json::json!({"action":"sleep_timer","minutes":30,"revision":0}),
            serde_json::json!({"action":"sleep_timer","minutes":null,"revision":1}),
            serde_json::json!({"action":"sleep_timer","minutes":null,"until":"disc","revision":2}),
            serde_json::json!({"action":"power","operation":"restart","ticket":"0".repeat(32)}),
            serde_json::json!({"action":"audio_retry"}),
        ].into_iter().enumerate() {
            let body = serde_json::json!({"request_id":format!("eq-command-{number}"),"command":command});
            let send = |bearer| {
                run(request("POST", "/api/v1/control", bearer, Some(body.clone())), shared.clone(), backend.clone())
            };
            assert_eq!(send("").status, 401);
            assert_eq!(send(&token).status, 200);
            assert_eq!(send(&token).status, 200);
            assert_eq!(backend.effects.load(Ordering::SeqCst), number + 1);
        }
        for command in [
            serde_json::json!({"action":"audio_apply_draft","revision":revision,"preset":{"bands":[]}}),
            serde_json::json!({"action":"audio_compare","revision":revision,"side":"finish","token":null}),
            serde_json::json!({"action":"audio_compare","revision":revision,"side":"equalized","token":"stale"}),
            serde_json::json!({"action":"audio_equipment_preset","revision":revision,"id":"fixture-dac",
                "edit":"remove","reference":null}),
            serde_json::json!({"action":"audio_headphone","revision":"old"}),
            serde_json::json!({"action":"sleep_timer","minutes":45,"revision":0}),
            serde_json::json!({"action":"sleep_timer","minutes":15,"until":"track","revision":0}),
            serde_json::json!({"action":"sleep_timer","until":"queue","revision":0}),
            serde_json::json!({"action":"power","operation":"restart","ticket":""}),
            serde_json::json!({"action":"power","operation":"halt","ticket":"0".repeat(32)}),
        ] {
            let body = serde_json::json!({"request_id":"invalid-eq-command","command":command});
            assert_eq!(run(request("POST", "/api/v1/control", &token, Some(body)),
                shared.clone(), backend.clone()).status, 400);
        }
        assert_eq!(backend.calls.load(Ordering::SeqCst), 11);
    }

    #[test]
    fn remote_shared_mute_uses_paired_control_and_deduplicates_without_changing_volume() {
        let (shared, backend, token) = scene();
        let context = "a".repeat(64);
        let send = |bearer, id, command| {
            let body = serde_json::json!({"request_id":id,"command":command});
            run(request("POST", "/api/v1/control", bearer, Some(body)), shared.clone(), backend.clone())
        };
        for (id, muted) in [("mute-request-01", true), ("mute-request-02", false)] {
            let command = serde_json::json!({"action":"shared_mute","muted":muted,"context":context});
            assert_eq!(send("", id, command.clone()).status, 401);
            assert_eq!(send(&token, id, command.clone()).status, 200);
            assert_eq!(send(&token, id, command).status, 200);
        }
        assert_eq!(send(&token, "mute-request-03", serde_json::json!({"action":"shared_mute","muted":false,"context":"52"})).status, 400);
        assert_eq!(send(&token, "mute-request-04", serde_json::json!({"action":"volume","value":37})).status, 200);
        assert_eq!(backend.effects.load(Ordering::SeqCst), 3);

        let backend = Arc::new(Fake {
            revokes: Some(shared.clone()), calls: AtomicUsize::new(0), effects: AtomicUsize::new(0),
            enabled: AtomicBool::new(true), disable_on_control: false,
        });
        let body = serde_json::json!({"request_id":"mute-revoked-01","command":{"action":"shared_mute","muted":false,"context":context}});
        assert_eq!(run(request("POST", "/api/v1/control", &token, Some(body)), shared, backend.clone()).status, 409);
        assert_eq!(backend.effects.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn remotely_presented_individually_revoked_token_is_rejected_before_backend_access() {
        let (shared, backend, token) = scene();
        let client_id = shared.client_id_for_token(&token).unwrap();
        shared.revoke_client(&client_id).unwrap();
        assert_eq!(
            run(
                request("GET", "/api/v1/state", &token, None),
                shared,
                backend.clone()
            )
            .status,
            401
        );
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn remote_revocation_between_admission_and_effect_invalidates_the_backend_guard() {
        let (shared, _, token) = scene();
        let backend = Arc::new(Fake {
            calls: AtomicUsize::new(0),
            effects: AtomicUsize::new(0),
            enabled: AtomicBool::new(true),
            disable_on_control: false,
            revokes: Some(shared.clone()),
        });
        let body = serde_json::json!({"request_id":"fixture-command","command":{"action":"next","media":"a".repeat(64)}});
        assert_eq!(
            run(
                request("POST", "/api/v1/control", &token, Some(body)),
                shared,
                backend.clone()
            )
            .status,
            409
        );
        assert_eq!(backend.effects.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn remote_invalid_commands_and_arbitrary_media_paths_never_reach_the_backend() {
        let (shared, backend, token) = scene();
        for command in [
            serde_json::json!({"action":"seek","seconds":-1,"media":"a".repeat(64)}),
            serde_json::json!({"action":"play","uri":"/private/file.flac"}),
            serde_json::json!({"action":"queue_play","index":0,"revision":"old"}),
        ] {
            let body = serde_json::json!({"request_id":"fixture-command","command":command});
            assert_eq!(
                run(
                    request("POST", "/api/v1/control", &token, Some(body)),
                    shared.clone(),
                    backend.clone()
                )
                .status,
                400
            );
        }
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn remote_beta_disabled_blocks_pairing_state_queue_and_commands_even_before_worker_cleanup() {
        let (shared, backend, token) = scene();
        backend.enabled.store(false, Ordering::Release);
        for (method, path, body) in [
            ("GET", "/api/v1/state", None),
            ("GET", "/api/v1/queue?offset=0", None),
            (
                "POST",
                "/api/v1/pair",
                Some(serde_json::json!({"code":"123456","name":"Fixture"})),
            ),
            (
                "POST",
                "/api/v1/control",
                Some(
                    serde_json::json!({"request_id":"fixture-beta","command":{"action":"next","media":"a".repeat(64)}}),
                ),
            ),
        ] {
            assert_eq!(
                run(
                    request(method, path, &token, body),
                    shared.clone(),
                    backend.clone()
                )
                .status,
                503
            );
        }
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        assert_eq!(backend.effects.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn remote_disabling_beta_during_a_pending_command_invalidates_its_effect_guard() {
        let (shared, _, token) = scene();
        let backend = Arc::new(Fake {
            calls: AtomicUsize::new(0),
            effects: AtomicUsize::new(0),
            revokes: None,
            enabled: AtomicBool::new(true),
            disable_on_control: true,
        });
        let body = serde_json::json!({"request_id":"fixture-beta","command":{"action":"next","media":"a".repeat(64)}});
        assert_eq!(
            run(
                request("POST", "/api/v1/control", &token, Some(body)),
                shared,
                backend.clone()
            )
            .status,
            503
        );
        assert_eq!(backend.effects.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn remote_http_responses_are_no_store_same_origin_and_have_no_cookies_or_cors() {
        let mut bytes = Vec::new();
        write_response(&mut bytes, response(200, serde_json::json!({"schema":1}))).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("Cache-Control: no-store"));
        assert!(text.contains("frame-ancestors 'none'"));
        assert!(text.contains("Referrer-Policy: no-referrer"));
        assert!(!text.contains("Access-Control-Allow-Origin"));
        assert!(!text.contains("Set-Cookie"));
    }
}
