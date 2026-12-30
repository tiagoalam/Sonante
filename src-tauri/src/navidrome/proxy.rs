//! Loopback-only media bridge. MPD receives no server address or credentials.
use super::{api, UNAVAILABLE};
use reqwest::header::{CONTENT_RANGE, ETAG, LAST_MODIFIED, RANGE};
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{tcp::OwnedReadHalf, TcpListener, TcpStream},
    sync::{Notify, Semaphore},
};
/// A server whose original files this bridge delivers. The secret and the
/// authentication stay on this side.
pub(crate) trait Upstream: Send + Sync + 'static {
    fn active(&self) -> bool;
    fn secret(&self) -> &str;
    fn original(&self, song: &str) -> Result<reqwest::RequestBuilder, String>;
}
pub fn bind() -> Result<(std::net::TcpListener, u16), String> {
    let listener =
        std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|_| UNAVAILABLE)?;
    listener.set_nonblocking(true).map_err(|_| UNAVAILABLE)?;
    let port = listener.local_addr().map_err(|_| UNAVAILABLE)?.port();
    Ok((listener, port))
}
pub(crate) fn start<C: Upstream>(listener: std::net::TcpListener, connection: Weak<C>, stop: Arc<Notify>) {
    tauri::async_runtime::spawn(async move {
        let Ok(listener) = TcpListener::from_std(listener) else {
            return;
        };
        let slots = Arc::new(Semaphore::new(6));
        loop {
            let accepted =
                tokio::select! {_ = stop.notified()=>break,result=listener.accept()=>result};
            let Ok((stream, peer)) = accepted else { break };
            if !peer.ip().is_loopback() {
                continue;
            }
            let Some(connection) = connection.upgrade().filter(|c| c.active()) else {
                break;
            };
            let Ok(slot) = slots.clone().try_acquire_owned() else {
                continue;
            };
            tokio::spawn(async move {
                let _slot = slot;
                let _ = serve(stream, &*connection).await;
            });
        }
    });
}
fn range(value: &str) -> bool {
    let Some(value) = value.strip_prefix("bytes=") else {
        return false;
    };
    if value.len() > 48 {
        return false;
    }
    let Some((start, end)) = value.split_once('-') else {
        return false;
    };
    (!start.is_empty() || !end.is_empty())
        && start.bytes().all(|b| b.is_ascii_digit())
        && end.bytes().all(|b| b.is_ascii_digit())
}
fn parse<'a>(request: &'a str, secret: &str) -> Option<(String, Option<&'a str>, bool)> {
    let mut lines = request.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?;
    let target = first.next()?;
    let version = first.next()?;
    if !["GET", "HEAD"].contains(&method)
        || !["HTTP/1.0", "HTTP/1.1"].contains(&version)
        || first.next().is_some()
    {
        return None;
    }
    let song = target
        .strip_prefix("/nav/")?
        .strip_prefix(secret)?
        .strip_prefix('/')?;
    let song = api::decode_proxy_id(song)?;
    let mut selected = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("range") {
            let value = value.trim();
            if selected.is_some() || !range(value) {
                return None;
            }
            selected = Some(value);
        }
    }
    Some((song, selected, method == "HEAD"))
}
async fn reject(stream: &mut TcpStream, status: &str) -> Result<(), String> {
    stream
        .write_all(
            format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .map_err(|_| UNAVAILABLE.into())
}
/// How long a server that dropped the connection has to send anything again.
const RESUME_WITHIN: Duration = Duration::from_secs(30);
const FIRST_WAIT: Duration = Duration::from_millis(500);
const LONGEST_WAIT: Duration = Duration::from_secs(8);

/// What the first answer said of the body it was sending: enough to ask for the rest of
/// it and to know that the rest is of the same file.
struct Body {
    /// Position in the file of the next byte, and past the last one of this body.
    next: u64,
    end: u64,
    total: u64,
    etag: Option<String>,
    modified: Option<String>,
}

fn text(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    Some(response.headers().get(name)?.to_str().ok()?.to_owned())
}

fn content_range(response: &reqwest::Response) -> Option<(u64, u64, u64)> {
    let value = text(response, CONTENT_RANGE)?;
    let (span, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = span.split_once('-')?;
    let (first, last, total) = (first.parse().ok()?, last.parse().ok()?, total.parse().ok()?);
    (first <= last && last < total).then_some((first, last, total))
}

impl Body {
    /// `None` when the server does not say how long the file is: nothing to resume.
    fn of(response: &reqwest::Response) -> Option<Self> {
        let (next, end, total) = match response.status().as_u16() {
            200 => response.content_length().map(|length| (0, length, length))?,
            206 => content_range(response).map(|(first, last, total)| (first, last + 1, total))?,
            _ => return None,
        };
        if response.content_length().is_some_and(|length| length != end - next) {
            return None;
        }
        Some(Self {
            next,
            end,
            total,
            // A weak tag does not promise the same bytes.
            etag: text(response, ETAG).filter(|tag| !tag.starts_with("W/")),
            modified: text(response, LAST_MODIFIED),
        })
    }

    fn range(&self) -> String {
        if self.end == self.total {
            format!("bytes={}-", self.next)
        } else {
            format!("bytes={}-{}", self.next, self.end - 1)
        }
    }

    /// Exactly the bytes asked for, of the same file. Anything in doubt is not spliced.
    fn continued_by(&self, response: &reqwest::Response) -> bool {
        response.status().as_u16() == 206
            && content_range(response) == Some((self.next, self.end - 1, self.total))
            && response.content_length().is_none_or(|length| length == self.end - self.next)
            && self.etag.as_ref().is_none_or(|tag| text(response, ETAG).as_ref() == Some(tag))
            && self.modified.as_ref().is_none_or(|date| text(response, LAST_MODIFIED).as_ref() == Some(date))
    }
}

/// Runs `work` unless the engine closes its connection (stop, another track) or the
/// server connection is retired, which end the request at once.
async fn unless_abandoned<C: Upstream, T>(
    engine: &mut OwnedReadHalf,
    connection: &C,
    work: impl std::future::Future<Output = T>,
) -> Result<T, String> {
    tokio::pin!(work);
    let mut ignored = [0u8; 64];
    loop {
        tokio::select! {
            done = &mut work => return Ok(done),
            read = engine.read(&mut ignored) => {
                if matches!(read, Ok(0) | Err(_)) {
                    return Err(UNAVAILABLE.into());
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if !connection.active() {
                    return Err(UNAVAILABLE.into());
                }
            }
        }
    }
}

/// Asks again, with growing waits, for the rest of a body that was cut. `quiet` is since
/// when nothing has arrived; an error ends the stream as a cut always did.
async fn resume<C: Upstream>(
    engine: &mut OwnedReadHalf,
    connection: &C,
    song: &str,
    body: &Body,
    quiet: tokio::time::Instant,
    wait: &mut Duration,
) -> Result<reqwest::Response, String> {
    let deadline = quiet + RESUME_WITHIN;
    loop {
        if tokio::time::Instant::now() + *wait >= deadline {
            return Err(UNAVAILABLE.into());
        }
        unless_abandoned(engine, connection, tokio::time::sleep(*wait)).await?;
        *wait = (*wait * 2).min(LONGEST_WAIT);
        if !connection.active() {
            return Err(UNAVAILABLE.into());
        }
        let request = connection.original(song)?.header(RANGE, body.range());
        let answer = unless_abandoned(engine, connection, tokio::time::timeout_at(deadline, request.send())).await?;
        match answer {
            Ok(Ok(response)) if body.continued_by(&response) => return Ok(response),
            // A server that is restarting or busy may still come back.
            Ok(Ok(response))
                if response.status().is_server_error() || matches!(response.status().as_u16(), 408 | 429) => {}
            Ok(Ok(_)) => return Err(UNAVAILABLE.into()),
            Ok(Err(_)) => {}
            Err(_) => return Err(UNAVAILABLE.into()),
        }
    }
}

async fn serve<C: Upstream>(mut stream: TcpStream, connection: &C) -> Result<(), String> {
    let port = stream.local_addr().map_err(|_| UNAVAILABLE)?.port();
    let mut buffer = Vec::new();
    let request = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let mut chunk = [0u8; 1024];
            let count = stream.read(&mut chunk).await.map_err(|_| UNAVAILABLE)?;
            if count == 0 {
                return Err(UNAVAILABLE.to_string());
            }
            buffer.extend_from_slice(&chunk[..count]);
            if let Some(end) = buffer.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                if end + 4 > 8192 {
                    return Err(UNAVAILABLE.to_string());
                }
                buffer.truncate(end + 4);
                break;
            }
            if buffer.len() >= 8192 {
                return Err(UNAVAILABLE.to_string());
            }
        }
        String::from_utf8(buffer).map_err(|_| UNAVAILABLE.to_string())
    })
    .await
    .map_err(|_| UNAVAILABLE)??;
    let Some((song, range, head)) = parse(&request, connection.secret()) else {
        return reject(&mut stream, "404 Not Found").await;
    };
    if !connection.active() {
        return reject(&mut stream, "410 Gone").await;
    }
    // The address the engine knows this stream by, as it reports it in `file`.
    let key = api::proxy_id(&song).map(|id| format!("http://127.0.0.1:{port}/nav/{}/{id}", connection.secret()));
    let key = key.ok_or(UNAVAILABLE)?;
    let refused = |key: &str| if !head { crate::stream_witness::refused(key) };
    let mut request = connection.original(&song)?;
    if let Some(range) = range {
        request = request.header(reqwest::header::RANGE, range)
    }
    let mut response = match request.send().await {
        Ok(response) => response,
        Err(_) => {
            refused(&key);
            return reject(&mut stream, "502 Bad Gateway").await;
        }
    };
    if !connection.active() {
        return reject(&mut stream, "410 Gone").await;
    }
    let status = match response.status().as_u16() {
        200 => "200 OK",
        206 => "206 Partial Content",
        416 => "416 Range Not Satisfiable",
        _ => {
            refused(&key);
            return reject(&mut stream, "502 Bad Gateway").await;
        }
    };
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream");
    if content_type.contains("json")
        || content_type.contains("xml")
        || content_type.contains("html")
    {
        refused(&key);
        return reject(&mut stream, "502 Bad Gateway").await;
    }
    let mut witness = (!head).then(|| crate::stream_witness::begin(
        &key, range.is_some(), response.status().as_u16(), response.content_length()));
    let mut header = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    for name in [
        reqwest::header::CONTENT_TYPE,
        reqwest::header::CONTENT_RANGE,
        reqwest::header::ACCEPT_RANGES,
    ] {
        if let Some(value) = response
            .headers()
            .get(&name)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() <= 192 && !v.chars().any(char::is_control))
        {
            header.push_str(&format!("{}: {}\r\n", name.as_str(), value));
        }
    }
    if let Some(length) = response.content_length() {
        header.push_str(&format!("Content-Length: {length}\r\n"));
    }
    header.push_str("\r\n");
    tokio::time::timeout(Duration::from_secs(20), stream.write_all(header.as_bytes()))
        .await
        .map_err(|_| UNAVAILABLE)?
        .map_err(|_| UNAVAILABLE)?;
    if let Some(witness) = witness.as_mut() {
        let mut body = Body::of(&response);
        let (mut from_engine, mut to_engine) = stream.into_split();
        let mut quiet = None;
        let mut wait = FIRST_WAIT;
        loop {
            witness.waiting();
            let received = unless_abandoned(&mut from_engine, connection, response.chunk()).await?;
            let chunk = match received {
                Ok(Some(chunk)) => chunk,
                Ok(None) if body.as_ref().is_none_or(|body| body.next >= body.end) => break,
                _ => {
                    // Whatever follows, this stream met a network failure.
                    witness.interrupted();
                    let body = body.as_ref().filter(|body| body.next < body.end).ok_or(UNAVAILABLE)?;
                    let since = *quiet.get_or_insert_with(tokio::time::Instant::now);
                    response = resume(&mut from_engine, connection, &song, body, since, &mut wait).await?;
                    continue;
                }
            };
            if chunk.is_empty() {
                continue;
            }
            (quiet, wait) = (None, FIRST_WAIT);
            witness.received(&chunk);
            if let Some(body) = body.as_mut() {
                // More than announced is not the file that was promised.
                body.next += chunk.len() as u64;
                if body.next > body.end {
                    return Err(UNAVAILABLE.into());
                }
            }
            if !connection.active() {
                return Err(UNAVAILABLE.into());
            }
            // A paused engine reads nothing for as long as the pause lasts. It closes
            // the socket when it gives the stream up; only a retired connection is
            // dropped from this side.
            let write = to_engine.write_all(&chunk);
            tokio::pin!(write);
            loop {
                match tokio::time::timeout(Duration::from_secs(5), &mut write).await {
                    Ok(written) => break written.map_err(|_| UNAVAILABLE)?,
                    Err(_) if connection.active() => {}
                    Err(_) => return Err(UNAVAILABLE.into()),
                }
            }
        }
        witness.finish();
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bridge_accepts_only_its_capability_and_one_bounded_range() {
        let encoded = api::proxy_id("song-1").unwrap();
        assert_eq!(
            parse(
                &format!("GET /nav/secret/{encoded} HTTP/1.1\r\nRange: bytes=0-100\r\n\r\n"),
                "secret"
            ),
            Some(("song-1".into(), Some("bytes=0-100"), false))
        );
        for r in [
            "GET /nav/wrong/song HTTP/1.1\r\n\r\n",
            "POST /nav/secret/song HTTP/1.1\r\n\r\n",
            "GET /nav/secret/626164006964 HTTP/1.1\r\n\r\n",
            "GET /nav/secret/song HTTP/1.1\r\nRange: bytes=1-2,4-5\r\n\r\n",
            "GET /nav/secret/song HTTP/1.1\r\nRange: bytes=1-2\r\nRange: bytes=3-4\r\n\r\n",
        ] {
            assert!(parse(r, "secret").is_none());
        }
        assert!(range("bytes=10-"));
        assert!(range("bytes=-10"));
        assert!(!range("bytes=-"));
    }

    struct Fixture { base: String, client: reqwest::Client }

    impl Upstream for Fixture {
        fn active(&self) -> bool { true }
        fn secret(&self) -> &str { "secret" }
        fn original(&self, _: &str) -> Result<reqwest::RequestBuilder, String> {
            Ok(self.client.get(&self.base))
        }
    }

    fn bridge(base: String) -> (Arc<Fixture>, Arc<Notify>, String) {
        let fixture = Arc::new(Fixture { base, client: api::client().unwrap() });
        let (listener, port) = bind().unwrap();
        let stop = Arc::new(Notify::new());
        start(listener, Arc::downgrade(&fixture), stop.clone());
        let url = format!("http://127.0.0.1:{port}/nav/secret/{}", api::proxy_id("song").unwrap());
        (fixture, stop, url)
    }

    const LENGTH: usize = 300_000;

    fn file() -> Vec<u8> {
        (0..LENGTH).map(|at| (at / 7 + at / 253) as u8).collect()
    }

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Fault { None, OtherTag, NoRange, Refused, Gone }

    /// Answers each request with what it asks for, dropping the connection after
    /// `cuts[n]` bytes of the n-th body. Returns the address and the ranges asked.
    fn server(cuts: &'static [usize], fault: Fault) -> (String, Arc<std::sync::Mutex<Vec<Option<String>>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/track.flac", listener.local_addr().unwrap());
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = asked.clone();
        std::thread::spawn(move || {
            let data = file();
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                    request.push(byte[0]);
                }
                let range = String::from_utf8_lossy(&request).to_ascii_lowercase()
                    .lines().find_map(|line| line.strip_prefix("range: bytes=").map(str::to_owned));
                let number = { let mut seen = seen.lock().unwrap(); seen.push(range.clone()); seen.len() - 1 };
                if number > 0 && matches!(fault, Fault::Refused | Fault::Gone) {
                    let status = if fault == Fault::Refused { "401 Unauthorized" } else { "503 Service Unavailable" };
                    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let (mut first, mut last, mut status, mut extra) = (0, data.len() - 1, "200 OK", String::new());
                if let Some(range) = range.filter(|_| fault != Fault::NoRange) {
                    let (from, to) = range.split_once('-').unwrap();
                    first = from.parse().unwrap();
                    last = to.parse().unwrap_or(last);
                    status = "206 Partial Content";
                    extra = format!("Content-Range: bytes {first}-{last}/{}\r\n", data.len());
                }
                let tag = if fault == Fault::OtherTag && number > 0 { "two" } else { "one" };
                let body = &data[first..=last];
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: audio/flac\r\nETag: \"{tag}\"\r\n\
                    {extra}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(&body[..cuts.get(number).copied().unwrap_or(body.len()).min(body.len())]);
            }
        });
        (address, asked)
    }

    /// What the engine receives of a request to the bridge.
    fn engine(url: &str, range: Option<&str>) -> Vec<u8> {
        use std::io::{Read, Write};
        let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut stream = std::net::TcpStream::connect(host).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        let range = range.map(|range| format!("Range: {range}\r\n")).unwrap_or_default();
        write!(stream, "GET /{path} HTTP/1.1\r\n{range}\r\n").unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        let body = answer.windows(4).position(|bytes| bytes == b"\r\n\r\n").unwrap() + 4;
        answer.split_off(body)
    }

    #[test]
    fn a_dropped_server_connection_is_resumed_at_the_next_byte() {
        let (address, asked) = server(&[1000, 100_000], Fault::None);
        let (_fixture, stop, url) = bridge(address);
        assert!(engine(&url, None) == file());
        assert_eq!(*asked.lock().unwrap(), [None, Some("1000-".into()), Some("101000-".into())]);
        stop.notify_one();
        // The engine's own request for a stretch of the file.
        let (address, asked) = server(&[500], Fault::None);
        let (_fixture, stop, url) = bridge(address);
        assert!(engine(&url, Some("bytes=2000-9999")) == file()[2000..10_000]);
        assert_eq!(*asked.lock().unwrap(), [Some("2000-9999".into()), Some("2500-9999".into())]);
        stop.notify_one();
    }

    #[test]
    fn nothing_in_doubt_is_spliced() {
        for fault in [Fault::OtherTag, Fault::NoRange, Fault::Refused] {
            let (address, asked) = server(&[1000], fault);
            let (_fixture, stop, url) = bridge(address);
            assert!(engine(&url, None) == file()[..1000], "{fault:?}");
            assert_eq!(asked.lock().unwrap().len(), 2, "{fault:?}");
            stop.notify_one();
        }
    }

    #[test]
    fn leaving_the_track_ends_the_retries_at_once() {
        use std::io::Write;
        let (address, asked) = server(&[1000], Fault::Gone);
        let (_fixture, stop, url) = bridge(address);
        let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut stream = std::net::TcpStream::connect(host).unwrap();
        write!(stream, "GET /{path} HTTP/1.1\r\n\r\n").unwrap();
        std::thread::sleep(Duration::from_millis(2500));
        let before = asked.lock().unwrap().len();
        assert!(before >= 2, "it was retrying");
        drop(stream);
        std::thread::sleep(Duration::from_secs(5));
        assert_eq!(asked.lock().unwrap().len(), before);
        stop.notify_one();
    }

    /// For tools/audio-check/drop.py: the bridge in front of its fake server, until
    /// standard input closes.
    #[test]
    #[ignore = "serves the bridge for tools/audio-check"]
    fn serve_bridge_for_audio_check() {
        let root = std::path::PathBuf::from(std::env::var("SONANTE_AUDIO_CHECK_ROOT").unwrap());
        let (_fixture, stop, url) = bridge(std::env::var("SONANTE_AUDIO_CHECK_UPSTREAM").unwrap());
        std::fs::write(root.join("url.tmp"), url).unwrap();
        std::fs::rename(root.join("url.tmp"), root.join("url")).unwrap();
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        stop.notify_one();
    }

    #[test]
    fn opaque_remote_ids_are_encoded_for_the_local_proxy_path() {
        for id in ["song-1", "track/β?part=1", "曲目#2"] {
            let encoded = api::proxy_id(id).unwrap();
            assert!(encoded.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert_eq!(api::decode_proxy_id(&encoded).as_deref(), Some(id));
            let request = format!("GET /nav/secret/{encoded} HTTP/1.1\r\n\r\n");
            assert_eq!(parse(&request, "secret").unwrap().0, id);
        }
        for encoded in ["", "0", "../", "zz"] {
            assert!(api::decode_proxy_id(encoded).is_none());
        }
        assert_eq!(api::decode_proxy_id("2e2e2f").as_deref(), Some("../"));
        assert_eq!(api::decode_proxy_id("2e2e").as_deref(), Some(".."));
    }
}
