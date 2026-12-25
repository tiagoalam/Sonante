//! The newest albums of all the Plex music libraries, kept by the PC so the phone never waits for
//! the slowest library. Memory only, for one server and account at a time.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub(super) type Reading<T> = Pin<Box<dyn Future<Output = Result<T, ()>> + Send>>;

/// What is asked of the server. `A` is one album, dated by when it was added.
pub(super) trait Libraries<A>: Send + Sync + 'static {
    fn libraries(&self) -> Reading<Vec<String>>;
    fn recent(&self, library: String) -> Reading<Vec<(u64, A)>>;
}

#[derive(Clone, Copy)]
pub(super) struct Times {
    /// How long one request of the server may take.
    pub deadline: Duration,
    /// How long the phone's request waits for a first reading; the rest goes on behind it.
    pub wait: Duration,
    /// How old a result may be before it is read again.
    pub fresh: Duration,
    /// How long the list of libraries is kept.
    pub libraries: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self { deadline: Duration::from_secs(10), wait: Duration::from_secs(4),
            fresh: Duration::from_secs(30), libraries: Duration::from_secs(600) }
    }
}

struct State<A> {
    owner: String,
    /// Grows when the owner changes, so a reading of the previous account writes nothing.
    epoch: u64,
    libraries: Option<(Vec<String>, Instant)>,
    albums: BTreeMap<String, Vec<(u64, A)>>,
    /// A whole reading has ended with something to show.
    complete: bool,
    reading: bool,
    read_at: Option<Instant>,
}

impl<A> State<A> {
    fn empty(owner: String, epoch: u64) -> Self {
        Self { owner, epoch, libraries: None, albums: BTreeMap::new(), complete: false, reading: false, read_at: None }
    }
}

pub(super) struct Answer<A> {
    pub albums: Vec<A>,
    /// A reading is under way: asking again will bring more or newer albums.
    pub pending: bool,
}

pub(super) struct Recent<A> {
    state: Mutex<State<A>>,
    changed: Condvar,
}

impl<A> Default for Recent<A> {
    fn default() -> Self {
        Self { state: Mutex::new(State::empty(String::new(), 0)), changed: Condvar::new() }
    }
}

impl<A: Clone + Send + 'static> Recent<A> {
    pub(super) fn forget(&self) {
        if let Ok(mut state) = self.state.lock() {
            let epoch = state.epoch + 1;
            *state = State::empty(String::new(), epoch);
        }
        self.changed.notify_all();
    }

    /// Answers at once with what is kept and reads again behind it. Blocks, up to `times.wait`,
    /// only while there is no whole result yet.
    pub(super) fn read(self: &Arc<Self>, owner: &str, server: Arc<dyn Libraries<A>>, limit: usize, times: Times)
        -> Result<Answer<A>, String> {
        let busy = |_| "REMOTE_BUSY".to_string();
        let mut state = self.state.lock().map_err(busy)?;
        if state.owner != owner {
            let epoch = state.epoch + 1;
            *state = State::empty(owner.to_owned(), epoch);
            self.changed.notify_all();
        }
        let epoch = state.epoch;
        if !state.reading && (!state.complete || state.read_at.is_none_or(|at| at.elapsed() >= times.fresh)) {
            state.reading = true;
            let kept = state.libraries.as_ref().filter(|(_, at)| at.elapsed() < times.libraries).map(|(list, _)| list.clone());
            tauri::async_runtime::spawn(self.clone().refresh(epoch, server, kept, times.deadline));
        }
        if !state.complete {
            state = self.changed.wait_timeout_while(state, times.wait,
                |state| state.epoch == epoch && state.reading && !state.complete)
                .map_err(|_| "REMOTE_BUSY".to_string())?.0;
        }
        if state.epoch != epoch { return Err("REMOTE_CHANGED".into()); }
        if !state.reading && !state.complete { return Err("REMOTE_UNAVAILABLE".into()); }
        let dated = state.albums.values().flatten().cloned().collect();
        Ok(Answer { albums: super::browse::newest(dated, limit), pending: state.reading })
    }

    async fn refresh(self: Arc<Self>, epoch: u64, server: Arc<dyn Libraries<A>>, kept: Option<Vec<String>>, deadline: Duration) {
        let list = match kept {
            Some(list) => Some((list, false)),
            None => match tokio::time::timeout(deadline, server.libraries()).await {
                Ok(Ok(list)) => Some((list, true)),
                _ => None,
            },
        };
        let Some((list, asked_now)) = list else { return self.end(epoch, false); };
        if asked_now && !self.write(epoch, |state| {
            // A library that was removed takes its albums along.
            state.albums.retain(|key, _| list.contains(key));
            state.libraries = Some((list.clone(), Instant::now()));
        }) { return; }
        let mut jobs = tokio::task::JoinSet::new();
        for library in list.clone() {
            let server = server.clone();
            jobs.spawn(async move {
                let answer = tokio::time::timeout(deadline, server.recent(library.clone())).await;
                (library, answer)
            });
        }
        let mut answered = list.is_empty();
        while let Some(job) = jobs.join_next().await {
            // One that does not answer keeps what it had.
            let Ok((library, Ok(Ok(albums)))) = job else { continue; };
            answered = true;
            if !self.write(epoch, |state| { state.albums.insert(library, albums); }) { return; }
        }
        self.end(epoch, answered);
    }

    fn write(&self, epoch: u64, change: impl FnOnce(&mut State<A>)) -> bool {
        let Ok(mut state) = self.state.lock() else { return false; };
        if state.epoch != epoch { return false; }
        change(&mut state);
        true
    }

    fn end(&self, epoch: u64, answered: bool) {
        self.write(epoch, |state| {
            state.reading = false;
            if answered { state.complete = true; }
            // Also after a failure: what was kept is shown and the server is left alone for a while.
            state.read_at = Some(Instant::now());
            // A list that led nowhere may be out of date.
            if !answered { state.libraries = None; }
        });
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fake {
        /// Name, delay, and the albums or nothing when it never answers.
        libraries: Vec<(&'static str, u64, Option<Vec<(u64, &'static str)>>)>,
        lists: AtomicUsize,
        reads: AtomicUsize,
    }

    fn fake(libraries: Vec<(&'static str, u64, Option<Vec<(u64, &'static str)>>)>) -> Arc<Fake> {
        Arc::new(Fake { libraries, lists: AtomicUsize::new(0), reads: AtomicUsize::new(0) })
    }

    impl Libraries<&'static str> for Fake {
        fn libraries(&self) -> Reading<Vec<String>> {
            self.lists.fetch_add(1, Ordering::SeqCst);
            let names = self.libraries.iter().map(|(name, _, _)| name.to_string()).collect();
            Box::pin(async move { Ok(names) })
        }
        fn recent(&self, library: String) -> Reading<Vec<(u64, &'static str)>> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let found = self.libraries.iter().find(|(name, _, _)| *name == library).cloned();
            Box::pin(async move {
                let Some((_, delay, albums)) = found else { return Err(()); };
                tokio::time::sleep(Duration::from_millis(delay)).await;
                match albums {
                    Some(albums) => Ok(albums),
                    None => std::future::pending().await,
                }
            })
        }
    }

    fn times() -> Times {
        Times { deadline: Duration::from_millis(600), wait: Duration::from_millis(150),
            fresh: Duration::from_millis(100), libraries: Duration::from_secs(60) }
    }

    fn until_read(cache: &Arc<Recent<&'static str>>, owner: &str, server: &Arc<Fake>) -> Vec<&'static str> {
        for _ in 0..100 {
            let answer = cache.read(owner, server.clone(), 18, Times { fresh: Duration::from_secs(60), ..times() }).unwrap();
            if !answer.pending { return answer.albums; }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("the reading never ended");
    }

    #[test]
    fn a_slow_library_does_not_hold_the_first_answer() {
        let server = fake(vec![("fast", 0, Some(vec![(1, "old")])), ("slow", 400, Some(vec![(2, "new")]))]);
        let cache = Arc::new(Recent::default());
        let started = Instant::now();
        let first = cache.read("a", server.clone(), 18, times()).unwrap();
        assert!(started.elapsed() < Duration::from_millis(350), "{:?}", started.elapsed());
        assert_eq!((first.albums, first.pending), (vec!["old"], true));
        assert_eq!(until_read(&cache, "a", &server), vec!["new", "old"]);
        assert_eq!(server.reads.load(Ordering::SeqCst), 2, "asking again while reading must not read twice");
    }

    #[test]
    fn a_kept_result_is_answered_at_once_and_the_list_of_libraries_is_not_asked_again() {
        let server = fake(vec![("slow", 300, Some(vec![(1, "album")]))]);
        let cache = Arc::new(Recent::default());
        until_read(&cache, "a", &server);
        std::thread::sleep(Duration::from_millis(120));
        let started = Instant::now();
        let again = cache.read("a", server.clone(), 18, times()).unwrap();
        assert!(started.elapsed() < Duration::from_millis(50), "{:?}", started.elapsed());
        assert_eq!((again.albums, again.pending), (vec!["album"], true));
        until_read(&cache, "a", &server);
        assert_eq!((server.lists.load(Ordering::SeqCst), server.reads.load(Ordering::SeqCst)), (1, 2));
    }

    #[test]
    fn a_library_that_never_answers_is_left_out_and_none_answering_is_an_error() {
        let server = fake(vec![("good", 0, Some(vec![(1, "album")])), ("mute", 0, None)]);
        let cache = Arc::new(Recent::default());
        assert_eq!(until_read(&cache, "a", &server), vec!["album"]);
        let mute = fake(vec![("mute", 0, None)]);
        let slow_wait = Times { wait: Duration::from_secs(3), ..times() };
        assert_eq!(Arc::new(Recent::default()).read("a", mute, 18, slow_wait).err().unwrap(), "REMOTE_UNAVAILABLE");
    }

    #[test]
    fn another_account_sees_nothing_of_the_previous_one_even_from_a_reading_under_way() {
        let first = fake(vec![("x", 0, Some(vec![(9, "private")])), ("y", 300, Some(vec![(8, "late")]))]);
        let cache = Arc::new(Recent::default());
        cache.read("a", first, 18, times()).unwrap();
        let second = fake(vec![("x", 50, Some(vec![(1, "other")]))]);
        assert_eq!(until_read(&cache, "b", &second), vec!["other"]);
        std::thread::sleep(Duration::from_millis(350));
        assert_eq!(until_read(&cache, "b", &second), vec!["other"]);
        cache.forget();
        assert!(cache.state.lock().unwrap().albums.is_empty());
    }
}
