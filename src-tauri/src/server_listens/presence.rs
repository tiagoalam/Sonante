//! "Now playing" on Plex and Jellyfin, only with the source's key on. It shows an activity
//! and never counts a play: the count is the listen report's alone. Nothing here is kept,
//! retried or waited for by playback; a report that fails is gone. Subsonic announces
//! itself in one call, in the parent module.
use super::{Env, Reporter, Source};
use std::{sync::Arc, time::{Duration, Instant}};
use tokio::sync::watch;

/// A report while nothing changes, so that the server keeps the activity.
const EVERY: Duration = Duration::from_secs(10);
/// A position further than this from where it should be is a seek.
const SEEK: f64 = 3.0;
/// The status is read every second. Without one for this long, the activity is removed.
const QUIET: Duration = Duration::from_secs(30);
/// One report to a server that does not answer.
const WAIT: Duration = Duration::from_secs(5);

/// The server track of a source with its key on, as the engine's status has it.
#[derive(Clone, Debug)]
pub(crate) struct Now {
    pub(crate) source: Source,
    pub(crate) account: String,
    pub(crate) item: String,
    pub(crate) queue_index: usize,
    pub(crate) paused: bool,
    pub(crate) position: f64,
    pub(crate) duration: f64,
    pub(crate) at: Instant,
}
impl Now {
    fn same(&self, other: &Now) -> bool {
        self.source == other.source && self.account == other.account && self.item == other.item && self.queue_index == other.queue_index
    }
    fn position_at(&self, at: Instant) -> f64 {
        let moved = if self.paused { 0.0 } else { at.saturating_duration_since(self.at).as_secs_f64() };
        let position = self.position + moved;
        if self.duration > 0.0 { position.min(self.duration) } else { position }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase { Start, Progress, Stop }
/// What a server is told.
#[derive(Clone, Debug)]
pub(crate) struct Report {
    pub(crate) phase: Phase,
    pub(crate) item: String,
    /// One per activity, from its start to its end.
    pub(crate) session: String,
    pub(crate) paused: bool,
    pub(crate) position: f64,
    pub(crate) duration: f64,
}
/// What is due, given what the server was last told and what plays now.
pub(crate) fn step(told: Option<&Now>, now: Option<&Now>) -> Option<Phase> {
    match (told, now) {
        (None, None) => None,
        (None, Some(_)) => Some(Phase::Start),
        (Some(_), None) => Some(Phase::Stop),
        (Some(told), Some(now)) if !told.same(now) => Some(Phase::Stop),
        (Some(told), Some(now)) => (now.paused != told.paused
            || (now.position - told.position_at(now.at)).abs() > SEEK
            || now.at.saturating_duration_since(told.at) >= EVERY).then_some(Phase::Progress),
    }
}
struct Activity {
    told: Now,
    session: String,
    /// The connection it started on, which also ends it: by then the source may be off
    /// or another server chosen.
    reporter: Option<Reporter>,
}
async fn open(env: &impl Env, now: &Now) -> Option<Reporter> {
    let reporter = tokio::time::timeout(WAIT, env.reporter(now.source)).await.ok()?.ok()?;
    (reporter.account().as_deref() == Some(now.account.as_str())).then_some(reporter)
}
async fn tell(activity: &Activity, phase: Phase, position: f64) {
    let Some(reporter) = &activity.reporter else { return; };
    let now = &activity.told;
    let report = Report { phase, item: now.item.clone(), session: activity.session.clone(), paused: now.paused, position, duration: now.duration };
    let _ = tokio::time::timeout(WAIT, reporter.playing(&report)).await;
}
/// Follows the latest state only: what happened while a server was slow is not replayed.
/// Ends, after telling the server, when the sender is dropped.
pub(super) async fn run(env: Arc<impl Env>, mut latest: watch::Receiver<Option<Now>>) {
    let mut activity: Option<Activity> = None;
    let mut started = 0u64;
    let mut quiet = false;
    loop {
        let closing = latest.has_changed().is_err();
        let now = latest.borrow_and_update().clone().filter(|_| !closing && !quiet);
        match step(activity.as_ref().map(|a| &a.told), now.as_ref()) {
            Some(Phase::Start) => {
                let Some(now) = now else { continue; };
                started += 1;
                let reporter = open(env.as_ref(), &now).await;
                let next = Activity { told: now, session: format!("sonante-{}-{started}", std::process::id()), reporter };
                tell(&next, Phase::Start, next.told.position).await;
                activity = Some(next);
                continue;
            }
            Some(Phase::Progress) => {
                let (Some(current), Some(now)) = (activity.as_mut(), now) else { continue; };
                if current.reporter.is_none() { current.reporter = open(env.as_ref(), &now).await; }
                current.told = now;
                tell(current, Phase::Progress, current.told.position).await;
                continue;
            }
            Some(Phase::Stop) => {
                if let Some(ended) = activity.take() {
                    tell(&ended, Phase::Stop, ended.told.position_at(Instant::now())).await;
                }
                continue;
            }
            None => {}
        }
        if closing { return; }
        match tokio::time::timeout(QUIET, latest.changed()).await {
            Ok(_) => quiet = false,
            Err(_) => quiet = true,
        }
    }
}
