//! Asks the music servers about the tracks of a selection: several at once, a few per
//! server, and a server that does not answer is left alone for the rest of the selection.
use crate::playback_notice::ServerSkip;
use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::Instant;

/// Requests in flight to one server: 500 tracks at 50 ms each take about 3 s.
pub(crate) const PER_SERVER: usize = 8;
/// A server is silent when nothing at all came from it for this long while a request
/// waited. It covers the retries of a lost connection attempt and a disk that has to spin
/// up, and a slow server that keeps answering is never taken for a silent one.
pub(crate) const SILENCE_LIMIT: Duration = Duration::from_secs(6);
/// Failures in a row that prove a server away, so that one broken answer skips one track.
const FAILURES: usize = 3;

pub(crate) const REFUSED: &str = "PLAYBACK_SERVER:";
pub(crate) const PLEX_NO_ANSWER: &str = "PLEX_SERVER_NO_ANSWER";
pub(crate) const PLEX_SIGN_IN: &str = "PLEX_SERVER_SIGN_IN";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Server { Plex, Subsonic, Jellyfin }

impl Server {
    pub(crate) fn of(locator: &crate::audio::MediaLocator) -> Option<Self> {
        use crate::audio::MediaLocator;
        match locator {
            MediaLocator::Plex { .. } => Some(Self::Plex),
            MediaLocator::Navidrome { .. } => Some(Self::Subsonic),
            MediaLocator::Jellyfin { .. } => Some(Self::Jellyfin),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self { Self::Plex => "Plex", Self::Subsonic => "Subsonic", Self::Jellyfin => "Jellyfin" }
    }
}

/// Whether this error is the server being away (`false`) or wanting a new sign-in
/// (`true`). Anything else is an answer about the track.
fn outage(error: &str) -> Option<bool> {
    use crate::{jellyfin, navidrome};
    if [PLEX_NO_ANSWER, navidrome::OFFLINE, navidrome::UNAVAILABLE, jellyfin::OFFLINE, jellyfin::UNAVAILABLE,
        jellyfin::TLS].contains(&error) {
        Some(false)
    } else if [PLEX_SIGN_IN, navidrome::AUTH, jellyfin::AUTH, jellyfin::SESSION].contains(&error) {
        Some(true)
    } else {
        None
    }
}

#[derive(Default)]
struct State {
    answered: Option<Instant>,
    failures: usize,
    /// Set once: whether it is for a sign-in.
    away: Option<bool>,
    skipped: [usize; 2],
}

struct One { gate: Semaphore, items: usize, state: Mutex<State> }

pub(crate) struct Servers([One; 3]);

/// The track was left out because of its server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Away { pub(crate) server: Server, pub(crate) sign_in: bool }

impl Away {
    /// One track of this server.
    pub(crate) fn skip(self) -> ServerSkip {
        ServerSkip { server: self.server.name().into(), sign_in: self.sign_in, count: 1 }
    }
}

impl Servers {
    /// `asked` names the server of each track that will be asked about.
    pub(crate) fn new(asked: impl IntoIterator<Item = Server>) -> Self {
        let mut items = [0; 3];
        for server in asked { items[server as usize] += 1; }
        Self(items.map(|items| One { gate: Semaphore::new(PER_SERVER), items, state: Mutex::default() }))
    }

    fn skip(&self, server: Server, sign_in: bool) -> Away {
        self.0[server as usize].state.lock().unwrap_or_else(|e| e.into_inner()).skipped[usize::from(sign_in)] += 1;
        Away { server, sign_in }
    }

    /// Runs one request. `Ok(Err(..))` leaves the track out; `Err` is the server's answer
    /// about the track or a local failure, as without this.
    pub(crate) async fn ask<T>(&self, server: Server, request: impl Future<Output = Result<T, String>>)
        -> Result<Result<T, Away>, String> {
        let one = &self.0[server as usize];
        let state = || one.state.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = one.gate.acquire().await.map_err(|_| "PLAYBACK_SELECTION_INVALID")?;
        let away = state().away;
        if let Some(sign_in) = away { return Ok(Err(self.skip(server, sign_in))); }
        let started = Instant::now();
        let mut request = std::pin::pin!(request);
        let result = loop {
            let quiet_since = state().answered.map_or(started, |at| at.max(started));
            tokio::select! {
                biased;
                result = &mut request => break result,
                _ = tokio::time::sleep_until(quiet_since + SILENCE_LIMIT) => {
                    if state().answered.is_none_or(|at| at <= quiet_since) {
                        // Silent for the whole wait: not asked again in this selection.
                        state().away.get_or_insert(false);
                        return Ok(Err(self.skip(server, false)));
                    }
                }
            }
        };
        match result {
            Ok(value) => {
                let mut state = state();
                state.answered = Some(Instant::now());
                state.failures = 0;
                Ok(Ok(value))
            }
            Err(error) => match outage(&error) {
                Some(sign_in) => {
                    {
                        let mut state = state();
                        state.failures += 1;
                        if sign_in || state.failures >= FAILURES.min(one.items) { state.away.get_or_insert(sign_in); }
                    }
                    Ok(Err(self.skip(server, sign_in)))
                }
                None => {
                    let away = state().away;
                    // A request cut short because its server just went away.
                    if let Some(sign_in) = away { return Ok(Err(self.skip(server, sign_in))); }
                    state().answered = Some(Instant::now());
                    Err(error)
                }
            },
        }
    }

    /// What was left out, by server.
    pub(crate) fn skips(&self) -> Vec<ServerSkip> {
        let mut skips = Vec::new();
        for server in [Server::Plex, Server::Subsonic, Server::Jellyfin] {
            let state = self.0[server as usize].state.lock().unwrap_or_else(|e| e.into_inner());
            for sign_in in [false, true] {
                let count = state.skipped[usize::from(sign_in)];
                if count > 0 { skips.push(ServerSkip { server: server.name().into(), sign_in, count }); }
            }
        }
        skips
    }
}

/// The error of a selection that plays nothing because of these servers.
pub(crate) fn refusal(skips: &[ServerSkip]) -> String {
    let list: Vec<String> = skips.iter()
        .map(|skip| format!("{}={}={}", skip.server, u8::from(skip.sign_in), skip.count)).collect();
    format!("{REFUSED}{}", list.join(","))
}

/// The servers a refusal names; other errors are not about a server.
fn refused(error: &str) -> Option<Vec<ServerSkip>> {
    Some(error.strip_prefix(REFUSED)?.split(',').filter_map(|item| {
        let mut fields = item.split('=');
        Some(ServerSkip { server: fields.next()?.into(), sign_in: fields.next()? == "1", count: fields.next()?.parse().ok()? })
    }).collect())
}

/// Posts the notice of a refused selection.
pub(crate) fn announce_refusal(error: &str) {
    if let Some(servers) = refused(error) { crate::playback_notice::post(crate::playback_notice::Body::ServerRefused { servers }); }
}

/// The same when nothing could be added to the queue: nothing was going to play.
pub(crate) fn announce_queue_refusal(error: &str) {
    if let Some(servers) = refused(error) { crate::playback_notice::post(crate::playback_notice::Body::QueueRefused { servers }); }
}

/// Runs the lookups of a selection, and drops them, with their requests, as soon as the
/// person asked for something else.
pub(crate) async fn unless_superseded<T>(work: impl Future<Output = T>, superseded: impl Fn() -> bool) -> Result<T, String> {
    let watch = async {
        loop {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if superseded() { break; }
        }
    };
    tokio::select! {
        biased;
        _ = watch => Err("PLAYBACK_SUPERSEDED".into()),
        result = work => Ok(result),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::future::join_all as all;

    async fn answer(after: u64, result: Result<usize, &str>) -> Result<usize, String> {
        tokio::time::sleep(Duration::from_millis(after)).await;
        result.map_err(str::to_owned)
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_server_costs_one_wait_and_is_not_asked_again() {
        let servers = Servers::new((0..40).map(|_| Server::Subsonic));
        let started = Instant::now();
        let results = all((0..40).map(|i| servers.ask(Server::Subsonic, answer(3_600_000, Ok(i))))).await;
        assert!(started.elapsed() < SILENCE_LIMIT + Duration::from_millis(200), "{:?}", started.elapsed());
        assert!(results.iter().all(|r| matches!(r, Ok(Err(Away { sign_in: false, .. })))));
        assert_eq!(servers.skips(), [ServerSkip { server: "Subsonic".into(), sign_in: false, count: 40 }]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_server_that_keeps_answering_is_not_given_up() {
        // Answers one at a time, a second apart: the last of each batch waits 8 s.
        let servers = Servers::new((0..16).map(|_| Server::Jellyfin));
        let results = all((0..16u64).map(|i| servers.ask(Server::Jellyfin, answer((i + 1) * 1000, Ok(i as usize))))).await;
        assert!(results.iter().enumerate().all(|(i, r)| r.as_ref().is_ok_and(|r| *r == Ok(i))));
        assert!(servers.skips().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn failures_prove_a_server_away_and_one_does_not() {
        let servers = Servers::new((0..30).map(|_| Server::Subsonic));
        let results = all((0..30).map(|i| servers.ask(Server::Subsonic, answer(5, if i == 0 {
            Err(crate::navidrome::OFFLINE)
        } else { Ok(i) })))).await;
        assert_eq!(results.iter().filter(|r| matches!(r, Ok(Ok(_)))).count(), 29);

        let servers = Servers::new((0..30).map(|_| Server::Subsonic));
        let asked = std::cell::Cell::new(0);
        all((0..30).map(|_| servers.ask(Server::Subsonic, async { asked.set(asked.get() + 1);
            answer(5, Err(crate::navidrome::UNAVAILABLE)).await }))).await;
        assert_eq!(asked.get(), PER_SERVER, "only the requests already under way");
        assert_eq!(servers.skips()[0].count, 30);

        let servers = Servers::new([Server::Plex]);
        assert!(servers.ask(Server::Plex, answer(1, Err(PLEX_SIGN_IN))).await.unwrap().is_err());
        assert!(servers.skips()[0].sign_in);
        let servers = Servers::new([Server::Plex]);
        assert_eq!(servers.ask(Server::Plex, answer(1, Err("PLEX_TRACK_UNAVAILABLE"))).await.err().as_deref(),
            Some("PLEX_TRACK_UNAVAILABLE"));
    }

    #[tokio::test]
    async fn a_new_request_drops_the_lookups() {
        let dropped = std::sync::atomic::AtomicBool::new(false);
        struct Guard<'a>(&'a std::sync::atomic::AtomicBool);
        impl Drop for Guard<'_> { fn drop(&mut self) { self.0.store(true, std::sync::atomic::Ordering::SeqCst); } }
        let started = std::time::Instant::now();
        let result = unless_superseded(async { let _guard = Guard(&dropped); std::future::pending::<()>().await },
            || started.elapsed() > Duration::from_millis(100)).await;
        assert_eq!(result, Err("PLAYBACK_SUPERSEDED".into()));
        assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
    }
}
