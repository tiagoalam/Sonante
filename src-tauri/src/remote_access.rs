//! How long a paired device keeps its access: 30 days without use, or until it is
//! revoked where the interface is the appliance one.
//! The file keeps only the expiry. The last use is the expiry minus the
//! lifetime, so Sonante 0.9.0 reads the same file and nothing is migrated.
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const LIFETIME: u64 = 30 * 24 * 3600;
/// A device in use is written at most once in this interval.
const RENEWAL: u64 = 24 * 3600;
/// Larger differences between the two clocks are a change of date, not drift.
const DRIFT: u64 = 3600;
/// No real expiry is after the year 2200.
pub(crate) const LATEST: u64 = 7_258_118_400;

#[derive(Clone, Copy)]
pub(crate) struct Now {
    pub seconds: u64,
    /// The system says that the date came from a time server.
    pub confirmed: bool,
}

/// The date, without the jumps of an unconfirmed clock while Sonante is open.
fn steady(anchor: &mut Option<(u64, u64)>, wall: u64, uptime: u64, confirmed: bool) -> Now {
    let seconds = match *anchor {
        Some((seen, at)) if !confirmed => {
            let expected = seen.saturating_add(uptime.saturating_sub(at));
            if wall.abs_diff(expected) > DRIFT { expected } else { wall }
        }
        _ => wall,
    };
    *anchor = Some((seconds, uptime));
    Now { seconds, confirmed }
}

#[cfg(target_os = "linux")]
fn uptime_and_confirmation() -> (u64, bool) {
    // Both calls only read. CLOCK_BOOTTIME also counts the time asleep.
    let mut time = unsafe { std::mem::zeroed::<libc::timespec>() };
    let mut status = unsafe { std::mem::zeroed::<libc::timex>() };
    unsafe {
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time);
        let state = libc::adjtimex(&mut status);
        (time.tv_sec.max(0) as u64, state >= 0 && state != libc::TIME_ERROR && status.status & libc::STA_UNSYNC == 0)
    }
}
#[cfg(not(target_os = "linux"))]
fn uptime_and_confirmation() -> (u64, bool) {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    (START.get_or_init(std::time::Instant::now).elapsed().as_secs(), false)
}

pub(crate) fn now() -> Now {
    static ANCHOR: Mutex<Option<(u64, u64)>> = Mutex::new(None);
    let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let (uptime, confirmed) = uptime_and_confirmation();
    match ANCHOR.lock() {
        Ok(mut anchor) => steady(&mut anchor, wall, uptime, confirmed),
        Err(_) => Now { seconds: wall, confirmed },
    }
}

pub(crate) fn last_use(until: u64) -> u64 { until.saturating_sub(LIFETIME) }

/// The new expiry of a device that is in use now, or `None` when nothing has to
/// be written. An expired access never comes back, and a clock that runs behind
/// changes nothing. With `keep_idle` nothing expires, and a use after a long time
/// is written once the date is confirmed: a wrong one could be years ahead.
pub(crate) fn renewed(until: u64, now: Now, keep_idle: bool) -> Option<u64> {
    ((until > now.seconds || (keep_idle && now.confirmed)) && now.seconds >= last_use(until).saturating_add(RENEWAL))
        .then(|| now.seconds.saturating_add(LIFETIME))
}

/// A use recorded in the future came from a clock that was ahead. Once the date
/// is confirmed it goes back to at most 30 days from now.
pub(crate) fn corrected(until: u64, now: Now) -> Option<u64> {
    (now.confirmed && last_use(until) > now.seconds.saturating_add(RENEWAL))
        .then(|| now.seconds.saturating_add(LIFETIME))
}

#[cfg(test)]
mod tests {
    use super::*;
    const DAY: u64 = 24 * 3600;
    const T: u64 = 1_800_000_000;
    fn at(seconds: u64) -> Now { Now { seconds, confirmed: true } }

    #[test]
    fn use_renews_once_a_day_and_thirty_idle_days_end_the_access() {
        let paired = T + LIFETIME;
        let renewed = |until, now| super::renewed(until, now, false);
        assert_eq!(renewed(paired, at(T + DAY - 1)), None);
        assert_eq!(renewed(paired, at(T + DAY)), Some(T + DAY + LIFETIME));
        assert_eq!(renewed(T + DAY + LIFETIME, at(T + DAY + 1)), None);
        assert_eq!(renewed(paired, at(T + LIFETIME - 1)), Some(T + 2 * LIFETIME - 1));
        assert_eq!(renewed(paired, at(T + LIFETIME)), None, "an expired access never comes back");
        let year = at(T + 365 * DAY);
        assert_eq!(super::renewed(paired, year, true), Some(year.seconds + LIFETIME));
        assert_eq!(super::renewed(paired, Now { confirmed: false, ..year }, true), None);
    }

    #[test]
    fn a_wrong_clock_neither_extends_nor_ends_an_access() {
        let until = T + LIFETIME;
        let renewed = |until, now| super::renewed(until, now, false);
        // A board without a clock battery starts in the past.
        let behind = Now { seconds: 1_000, confirmed: false };
        assert_eq!((renewed(until, behind), corrected(until, behind)), (None, None));
        assert!(until > behind.seconds);
        // The date jumps five years ahead while Sonante is open.
        let mut anchor = None;
        steady(&mut anchor, T, 100, false);
        let ahead = steady(&mut anchor, T + 5 * 365 * DAY, 160, false);
        assert_eq!(ahead.seconds, T + 60);
        assert_eq!(renewed(until, ahead), None);
        // A time server puts it right, forwards or back.
        assert_eq!(steady(&mut anchor, T + 90, 190, true).seconds, T + 90);
        let mut board = None;
        steady(&mut board, 1_000, 10, false);
        assert_eq!(steady(&mut board, T, 20, true).seconds, T);
        // An access written while the clock was a year ahead goes back to 30 days.
        assert_eq!(corrected(T + 365 * DAY + LIFETIME, at(T)), Some(T + LIFETIME));
        assert_eq!(corrected(T + 365 * DAY + LIFETIME, Now { seconds: T, confirmed: false }), None);
        assert_eq!(corrected(until, at(T)), None);
    }
}
