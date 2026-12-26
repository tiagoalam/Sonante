//! On a dedicated device nobody is there to open Sonante again after a crash. In the Appliance
//! interface a small guard, split off before anything else starts, waits for Sonante and opens it
//! again when it ends by itself. What the user closed stays closed, and the attempts are few.
//! The new start is an ordinary one: the queue comes back stopped.
use std::{sync::atomic::{AtomicBool, AtomicPtr, Ordering}, time::{Duration, Instant}};

/// The wait before each attempt. After the last one Sonante stays closed.
const WAITS: [Duration; 3] = [Duration::from_secs(3), Duration::from_secs(10), Duration::from_secs(30)];
/// Open for this long, a crash is a new one and the attempts start over.
const STEADY: Duration = Duration::from_secs(600);
/// Before this an exit with a code is a start that was refused: the reason is already on screen.
const STARTED: Duration = Duration::from_secs(20);

/// Set as soon as someone asks Sonante to close. It lives in memory shared with the guard, so that
/// a crash on the way out does not open Sonante again.
static CLOSING: AtomicPtr<AtomicBool> = AtomicPtr::new(std::ptr::null_mut());
static REOPENED: AtomicBool = AtomicBool::new(false);

fn shared_flag() -> Option<&'static AtomicBool> {
    // SAFETY: the pointer is null or a page mapped for the whole life of the process.
    unsafe { CLOSING.load(Ordering::Acquire).as_ref() }
}
pub(crate) fn closing() { if let Some(flag) = shared_flag() { flag.store(true, Ordering::Release); } }
/// Closing did not work out and Sonante goes on.
pub(crate) fn still_open() { if let Some(flag) = shared_flag() { flag.store(false, Ordering::Release); } }
/// This Sonante was opened by the guard, not by a person.
pub(crate) fn reopened() -> bool { REOPENED.load(Ordering::Acquire) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End { Code(i32), Signal(i32) }

/// Whether this end was a crash. The library that draws the window ends the process with code 1
/// when it loses the screen, so a code counts too, but only after a real start.
fn crashed(end: End, open_for: Duration, closing: bool) -> bool {
    !closing && match end {
        End::Code(code) => code != 0 && open_for >= STARTED,
        // How the session, the system and `kill` ask a program to close.
        End::Signal(signal) => !matches!(signal, libc::SIGTERM | libc::SIGINT | libc::SIGHUP | libc::SIGQUIT),
    }
}

#[derive(Default)]
struct Attempts(usize);
impl Attempts {
    fn next(&mut self, open_for: Duration) -> Option<Duration> {
        if open_for >= STEADY { self.0 = 0; }
        let wait = WAITS.get(self.0).copied();
        self.0 += 1;
        wait
    }
}

fn wait_for(child: libc::pid_t) -> Option<End> {
    let mut status = 0;
    loop {
        // SAFETY: waits only for the child that this process created.
        if unsafe { libc::waitpid(child, &mut status, 0) } == child {
            return Some(if libc::WIFSIGNALED(status) { End::Signal(libc::WTERMSIG(status)) } else { End::Code(libc::WEXITSTATUS(status)) });
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted { return None; }
    }
}

/// Returns in the process that becomes Sonante. The guard never returns: it ends with Sonante's code.
/// Must run before the first thread: only a process with one thread can be split safely.
fn guard(still_wanted: impl Fn() -> bool, pause: impl Fn(Duration)) {
    // SAFETY: an anonymous page of its own, checked before use and never unmapped.
    let page = unsafe { libc::mmap(std::ptr::null_mut(), std::mem::size_of::<AtomicBool>(), libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_SHARED | libc::MAP_ANONYMOUS, -1, 0) };
    if page == libc::MAP_FAILED { return; }
    CLOSING.store(page.cast(), Ordering::Release);
    let mut attempts = Attempts::default();
    loop {
        still_open();
        let started = Instant::now();
        // SAFETY: called with a single thread, before Sonante starts anything.
        let child = unsafe { libc::fork() };
        // Without a guard Sonante opens as it always did.
        if child == 0 {
            // Whoever ends the process they opened ends Sonante, as before there was a guard.
            // SAFETY: only sets what the kernel sends to this process.
            unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); }
        }
        if child <= 0 { return; }
        let Some(end) = wait_for(child) else { std::process::exit(1) };
        let open_for = started.elapsed();
        let code = match end { End::Code(code) => code, End::Signal(signal) => 128 + signal };
        if !crashed(end, open_for, shared_flag().is_some_and(|flag| flag.load(Ordering::Acquire))) || !still_wanted() { std::process::exit(code); }
        let Some(wait) = attempts.next(open_for) else {
            eprintln!("[Appliance] Sonante ended by itself again ({end:?}). It stays closed.");
            std::process::exit(code);
        };
        eprintln!("[Appliance] Sonante ended by itself ({end:?}). Opening again in {} s, attempt {} of {}.", wait.as_secs(), attempts.0, WAITS.len());
        pause(wait);
        REOPENED.store(true, Ordering::Release);
    }
}

/// Reads one preference without touching the file: this runs before the profile is prepared.
fn appliance(config: &std::path::Path) -> bool {
    #[derive(serde::Deserialize)]
    struct Mode { interface_mode: Option<crate::config::InterfaceMode> }
    std::fs::read(config).ok().and_then(|bytes| serde_json::from_slice::<Mode>(&bytes).ok())
        .is_some_and(|mode| mode.interface_mode == Some(crate::config::InterfaceMode::Appliance))
}

/// The first thing Sonante does. Only the installed program, and only in the Appliance interface.
pub fn keep_open() {
    let config = crate::persistence::sonante_config_dir().join("config.json");
    if !crate::autostart::installed() || std::env::var_os(crate::NULL_OUTPUT_TEST_ENV).is_some() || !appliance(&config) { return; }
    guard(|| appliance(&config), std::thread::sleep);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_is_told_apart_from_closing_and_from_a_refused_start() {
        let hour = Duration::from_secs(3600);
        for signal in [libc::SIGSEGV, libc::SIGABRT, libc::SIGBUS, libc::SIGKILL] {
            assert!(crashed(End::Signal(signal), hour, false));
            assert!(crashed(End::Signal(signal), Duration::ZERO, false), "also while it starts");
            assert!(!crashed(End::Signal(signal), hour, true), "a crash on the way out is still a close");
        }
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] { assert!(!crashed(End::Signal(signal), hour, false)); }
        assert!(!crashed(End::Code(0), hour, false));
        assert!(crashed(End::Code(1), hour, false), "the screen was lost");
        assert!(!crashed(End::Code(1), Duration::from_secs(5), false), "the start was refused and said why");
    }

    #[test]
    fn the_attempts_end_and_start_over_after_a_steady_run() {
        let mut attempts = Attempts::default();
        let short = Duration::from_secs(30);
        assert_eq!([(); 5].map(|()| attempts.next(short)), [Some(WAITS[0]), Some(WAITS[1]), Some(WAITS[2]), None, None]);
        assert_eq!(attempts.next(STEADY), Some(WAITS[0]));
        assert_eq!(attempts.next(short), Some(WAITS[1]));
    }

    #[test]
    fn only_the_appliance_interface_is_guarded_and_the_file_is_not_touched() {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("config.json");
        assert!(!appliance(&config) && !config.exists());
        for (text, wanted) in [(r#"{"interface_mode":"appliance","other":[1]}"#, true), (r#"{"interface_mode":"desktop"}"#, false), ("{}", false), ("not json", false)] {
            std::fs::write(&config, text).unwrap();
            assert_eq!(appliance(&config), wanted, "{text}");
            assert_eq!(std::fs::read_to_string(&config).unwrap(), text);
        }
    }

    const SCENE: &str = "SONANTE_KEEP_OPEN_SCENE";
    /// Plays Sonante in a process of its own: run by the next test, and nothing when run alone.
    #[test]
    fn scene() {
        let (Some(scene), Some(folder)) = (std::env::var_os(SCENE), std::env::var_os("SONANTE_KEEP_OPEN_FOLDER")) else { return };
        let log = std::path::Path::new(&folder).join("starts");
        guard(|| scene != "left_appliance", |_| {});
        let starts = std::fs::read(&log).map_or(0, |bytes| bytes.len());
        std::fs::write(&log, vec![if reopened() { b'r' } else { b's' }; starts + 1]).unwrap();
        // SAFETY: ends this test process as the scene asks.
        unsafe {
            match scene.to_str().unwrap() {
                "crash" | "left_appliance" => libc::raise(libc::SIGABRT),
                "crash_once" if starts == 0 => libc::raise(libc::SIGKILL),
                "crash_while_closing" => { closing(); libc::raise(libc::SIGABRT) }
                "asked" => libc::raise(libc::SIGTERM),
                _ => 0,
            };
            libc::_exit(0)
        }
    }

    #[test]
    fn a_real_process_is_opened_again_after_a_crash_and_only_then() {
        for (scene, starts, code) in [("crash", 4, 128 + libc::SIGABRT), ("crash_once", 2, 0), ("closed", 1, 0),
            ("crash_while_closing", 1, 128 + libc::SIGABRT), ("asked", 1, 128 + libc::SIGTERM), ("left_appliance", 1, 128 + libc::SIGABRT)] {
            let folder = tempfile::tempdir().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "keep_open::tests::scene", "--test-threads=1"])
                .env(SCENE, scene).env("SONANTE_KEEP_OPEN_FOLDER", folder.path())
                .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().unwrap();
            let log = std::fs::read(folder.path().join("starts")).unwrap();
            assert_eq!((log.len(), status.code()), (starts, Some(code)), "{scene}");
            assert_eq!(log[0] == b'r', starts > 1, "{scene}: a reopened Sonante knows it");
        }
    }
}
