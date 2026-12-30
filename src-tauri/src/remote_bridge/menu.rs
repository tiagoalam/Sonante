//! What the phone's menu knows about each source. A source is read on its own thread and the
//! menu is answered in time with what there is: a silent Plex once held it for 12 to 27 s,
//! past the phone's 15 s, which left the phone without a menu and without the local music.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// All the sources share this wait.
pub(super) const WAIT: Duration = Duration::from_millis(600);
/// A menu opened this soon after a failure does not ask again.
pub(super) const RETRY: Duration = Duration::from_secs(10);
/// A source that failed is tried again this often while a phone is there.
pub(super) const RETRY_UNASKED: Duration = Duration::from_secs(30);

struct Held<T> {
    /// Tells one configuration of the source from another; what was read for one is not the other's.
    owner: String,
    value: Option<T>,
    failed_at: Option<Instant>,
    running: bool,
    /// Grows when an answer differs from what was known.
    changes: u64,
}

pub(super) struct Source<T>(Arc<(Mutex<Held<T>>, Condvar)>);

impl<T> Default for Source<T> {
    fn default() -> Self {
        Self(Arc::new((Mutex::new(Held { owner: String::new(), value: None, failed_at: None, running: false, changes: 0 }), Condvar::new())))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Known<T> {
    /// The last answer, kept while the source does not give another.
    pub value: Option<T>,
    /// It failed last time, or has not answered yet.
    pub unanswered: bool,
}

impl<T: Clone + PartialEq + Send + 'static> Source<T> {
    /// Reads the source on its own thread, unless a read is on its way or it failed just now.
    pub fn ask(&self, owner: &str, retry: Duration, fetch: impl FnOnce() -> Result<T, String> + Send + 'static) {
        let Ok(mut held) = self.0.0.lock() else { return };
        if held.owner != owner {
            held.owner = owner.to_owned();
            held.value = None;
            held.failed_at = None;
            held.running = false;
            held.changes += 1;
        }
        if held.running || held.failed_at.is_some_and(|at| at.elapsed() < retry) { return; }
        held.running = true;
        drop(held);
        let (source, owner) = (self.0.clone(), owner.to_owned());
        std::thread::spawn(move || {
            // A read that panics still ends: the source would otherwise never be asked again.
            let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch)).unwrap_or_else(|_| Err(String::new()));
            if let Ok(mut held) = source.0.lock() {
                if held.owner != owner { return; }
                held.running = false;
                match answer {
                    Ok(value) => {
                        if held.failed_at.take().is_some() || held.value.as_ref() != Some(&value) { held.changes += 1; }
                        held.value = Some(value);
                    }
                    Err(_) => {
                        if held.failed_at.is_none() { held.changes += 1; }
                        held.failed_at = Some(Instant::now());
                    }
                }
            }
            source.1.notify_all();
        });
    }

    /// What is known, waiting until `until` for a read on its way. With `at_once`, a source
    /// that has answered before is not waited for.
    pub fn read(&self, until: Instant, at_once: bool) -> Known<T> {
        let Ok(mut held) = self.0.0.lock() else { return Known { value: None, unanswered: true } };
        while held.running && !(at_once && (held.value.is_some() || held.failed_at.is_some())) {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else { break };
            let Ok((next, _)) = self.0.1.wait_timeout(held, left) else { return Known { value: None, unanswered: true } };
            held = next;
        }
        Known { value: held.value.clone(), unanswered: held.failed_at.is_some() || held.value.is_none() }
    }

    pub fn changes(&self) -> u64 {
        self.0.0.lock().map(|held| held.changes).unwrap_or_default()
    }

    pub fn failed(&self) -> bool {
        self.0.0.lock().is_ok_and(|held| held.failed_at.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    type Libraries = Vec<String>;
    fn answer(source: &Source<Libraries>, at_once: bool, fetch: impl FnOnce() -> Result<Libraries, String> + Send + 'static) -> (Known<Libraries>, Duration) {
        let started = Instant::now();
        source.ask("server", Duration::ZERO, fetch);
        (source.read(started + WAIT, at_once), started.elapsed())
    }
    /// A read that only ends when the test says so, as a server that keeps silent.
    fn silent() -> (mpsc::Sender<Result<Libraries, String>>, impl FnOnce() -> Result<Libraries, String> + Send + 'static) {
        let (send, receive) = mpsc::channel();
        (send, move || receive.recv().map_err(|_| String::new())?)
    }
    fn settled(source: &Source<Libraries>) -> Known<Libraries> { source.read(Instant::now() + Duration::from_secs(5), false) }
    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_silent_source_does_not_hold_the_menu_and_shows_up_when_it_answers() {
        let source = Source::default();
        let (server, fetch) = silent();
        let (known, waited) = answer(&source, true, fetch);
        assert_eq!(known, Known { value: None, unanswered: true });
        assert!(waited < SECOND, "{waited:?}");
        let before = source.changes();
        // Asked again meanwhile: no second read, and the same wait at most.
        let (_, waited) = answer(&source, true, || panic!("a read is already on its way"));
        assert!(waited < SECOND);
        server.send(Ok(vec!["Music".into()])).unwrap();
        assert_eq!(settled(&source), Known { value: Some(vec!["Music".into()]), unanswered: false });
        assert!(source.changes() > before, "the phone is told to read the menu again");
    }

    #[test]
    fn known_libraries_stay_while_the_server_is_silent_or_off() {
        let source = Source::default();
        answer(&source, true, || Ok(vec!["Music".into()]));
        let kept = |unanswered| Known { value: Some(vec!["Music".to_string()]), unanswered };
        // Silent: what is known is given at once, and it is not yet a failure.
        let (server, fetch) = silent();
        let (known, waited) = answer(&source, true, fetch);
        assert_eq!(known, kept(false));
        assert!(waited < Duration::from_millis(200), "{waited:?}");
        let before = source.changes();
        server.send(Err("timeout".into())).unwrap();
        assert_eq!(settled(&source), kept(true));
        assert!(source.changes() > before);
        // Back: the same libraries, no longer marked.
        let before = source.changes();
        source.ask("server", Duration::ZERO, || Ok(vec!["Music".into()]));
        assert_eq!(settled(&source), kept(false));
        assert!(source.changes() > before);
        // The same answer again changes nothing.
        let before = source.changes();
        answer(&source, false, || Ok(vec!["Music".into()]));
        assert_eq!(source.changes(), before);
    }

    #[test]
    fn a_recent_failure_is_remembered_and_another_server_starts_over() {
        let source: Source<Libraries> = Source::default();
        source.ask("server", RETRY, || Err("off".into()));
        assert!(settled(&source).unanswered);
        let started = Instant::now();
        source.ask("server", RETRY, || panic!("it failed just now"));
        assert_eq!(source.read(started + WAIT, true), Known { value: None, unanswered: true });
        assert!(started.elapsed() < Duration::from_millis(200));
        source.ask("other", RETRY, || Ok(vec!["Other".into()]));
        assert_eq!(settled(&source), Known { value: Some(vec!["Other".into()]), unanswered: false });
    }

    #[test]
    fn a_read_that_panics_leaves_the_source_to_be_asked_again() {
        let source: Source<Libraries> = Source::default();
        source.ask("server", Duration::ZERO, || panic!("read"));
        assert!(settled(&source).unanswered);
        source.ask("server", Duration::ZERO, || Ok(Vec::new()));
        assert_eq!(settled(&source), Known { value: Some(Vec::new()), unanswered: false });
    }
}
