//! Best-effort automatic-idle inhibition while MPD confirms playback.
//!
//! The systemd-logind `idle` inhibitor affects automatic idle handling only.
//! It does not request a `sleep`, key, lid, or display-idle inhibitor. D-Bus
//! calls run on this worker, away from the audio engine and UI threads.
//!
//! Keeping the screen on is a second, optional request with its own worker
//! (`screen_awake`); it never changes this one.

use gio::{prelude::*, BusType, DBusCallFlags, DBusConnection, UnixFDList};
use std::{
    os::fd::FromRawFd,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const LOGIN1_BUS: &str = "org.freedesktop.login1";
const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER: &str = "org.freedesktop.login1.Manager";
const DBUS_BUS: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
const DBUS_INTERFACE: &str = "org.freedesktop.DBus";
const RECHECK_INTERVAL: Duration = Duration::from_secs(15);
const DBUS_TIMEOUT_MS: i32 = 3_000;

struct Signals {
    desired_playing: bool,
    stopping: bool,
    wake_pending: bool,
}

struct Inner {
    signals: Mutex<Signals>,
    wake: Condvar,
    worker: Mutex<Option<JoinHandle<()>>>,
    worker_available: AtomicBool,
}

impl Inner {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            signals: Mutex::new(Signals { desired_playing: false, stopping: false, wake_pending: false }),
            wake: Condvar::new(),
            worker: Mutex::new(None),
            worker_available: AtomicBool::new(false),
        })
    }

    fn want(&self, held: bool) {
        if !self.worker_available.load(Ordering::Acquire) {
            return;
        }
        let Ok(mut signals) = self.signals.lock() else {
            return;
        };
        if signals.stopping || signals.desired_playing == held {
            return;
        }
        signals.desired_playing = held;
        signals.wake_pending = true;
        self.wake.notify_one();
    }

    fn stop(&self) {
        if let Ok(mut signals) = self.signals.lock() {
            signals.stopping = true;
            signals.wake_pending = true;
            self.wake.notify_one();
        }
    }

    fn start<B: InhibitorBackend>(self: &Arc<Self>, name: &str, backend: impl FnOnce() -> B + Send + 'static) -> bool {
        let Ok(mut worker) = self.worker.lock() else {
            return false;
        };
        if worker.is_some() {
            return true;
        }
        let inner = self.clone();
        match thread::Builder::new()
            .name(name.into())
            .spawn(move || worker_loop_with_backend(inner, backend()))
        {
            Ok(handle) => {
                *worker = Some(handle);
                self.worker_available.store(true, Ordering::Release);
                true
            }
            Err(_) => false,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct ScreenInputs {
    enabled: bool,
    playing: bool,
}

#[derive(Clone)]
pub(crate) struct EnergyInhibitionState {
    inner: Arc<Inner>,
    screen: Arc<Inner>,
    screen_inputs: Arc<Mutex<ScreenInputs>>,
}

impl EnergyInhibitionState {
    pub(crate) fn new() -> Self {
        Self { inner: Inner::new(), screen: Inner::new(), screen_inputs: Arc::default() }
    }

    pub(crate) fn start_worker(&self) -> bool {
        let idle = self.inner.start("sonante-energy-inhibit", LogindIdleInhibitor::default);
        let screen = self.screen.start("sonante-screen-awake", crate::screen_awake::ScreenInhibitor::default);
        idle && screen
    }

    pub(crate) fn observe_playing(&self, playing: bool) {
        self.inner.want(playing);
        self.screen_inputs(|inputs| inputs.playing = playing);
    }

    /// The listener's choice; off until the interface publishes it.
    pub(crate) fn set_keep_screen_on(&self, enabled: bool) {
        self.screen_inputs(|inputs| inputs.enabled = enabled);
    }

    fn screen_inputs(&self, change: impl FnOnce(&mut ScreenInputs)) {
        let Ok(mut inputs) = self.screen_inputs.lock() else {
            return;
        };
        change(&mut inputs);
        self.screen.want(inputs.enabled && inputs.playing);
    }

    pub(crate) fn observe_mpd_status(
        &self,
        health_available: bool,
        playback: Option<(&str, bool)>,
    ) {
        self.observe_playing(should_inhibit_playback(health_available, playback));
    }

    pub(crate) fn shutdown(&self) {
        self.inner.stop();
        self.screen.stop();
    }
}

#[tauri::command]
pub(crate) fn set_keep_screen_on(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, EnergyInhibitionState>,
    enabled: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("KEEP_SCREEN_ON_UNAVAILABLE".into());
    }
    state.set_keep_screen_on(enabled);
    Ok(())
}

pub(crate) trait InhibitorBackend {
    fn acquire(&mut self) -> Result<(), &'static str>;
    fn release(&mut self);
    fn owner_is_current(&mut self) -> Result<bool, &'static str>;
}

fn reconcile<B: InhibitorBackend>(
    backend: &mut B,
    held: &mut bool,
    playing: bool,
    recheck_owner: bool,
) -> Result<(), &'static str> {
    if !playing {
        if *held {
            backend.release();
            *held = false;
        }
        return Ok(());
    }

    if *held && recheck_owner {
        match backend.owner_is_current() {
            Ok(true) => return Ok(()),
            Ok(false) => {
                backend.release();
                *held = false;
            }
            Err(error) => {
                backend.release();
                *held = false;
                return Err(error);
            }
        }
    } else if *held {
        return Ok(());
    }

    backend.acquire()?;
    *held = true;
    Ok(())
}

fn thread_label() -> &'static str {
    match thread::current().name() {
        Some("sonante-screen-awake") => "Keeping the screen on",
        _ => "Automatic-idle inhibition",
    }
}

fn worker_loop_with_backend<B: InhibitorBackend>(inner: Arc<Inner>, mut backend: B) {
    let mut held = false;
    let mut last_error = None;
    let mut next_owner_check = Instant::now();

    loop {
        let (playing, stopping, event) = {
            let mut signals = match inner.signals.lock() {
                Ok(signals) => signals,
                Err(_) => break,
            };
            if !signals.wake_pending && !signals.stopping {
                let timeout = next_owner_check.saturating_duration_since(Instant::now());
                signals = match inner.wake.wait_timeout(signals, timeout) {
                    Ok((signals, _)) => signals,
                    Err(_) => break,
                };
            }
            let event = signals.wake_pending;
            signals.wake_pending = false;
            (signals.desired_playing, signals.stopping, event)
        };

        if stopping {
            backend.release();
            break;
        }
        let check_due = Instant::now() >= next_owner_check;
        if !event && !check_due {
            continue;
        }
        match reconcile(&mut backend, &mut held, playing, check_due) {
            Ok(()) => {
                if last_error.take().is_some() {
                    eprintln!("[Power] {} recovered.", thread_label());
                }
                if held && check_due {
                    next_owner_check = Instant::now() + RECHECK_INTERVAL;
                } else if !held {
                    next_owner_check = Instant::now() + RECHECK_INTERVAL;
                }
            }
            Err(error) => {
                if last_error != Some(error) {
                    eprintln!("[Power] {} unavailable: {error}.", thread_label());
                    last_error = Some(error);
                }
                next_owner_check = Instant::now() + RECHECK_INTERVAL;
            }
        }
    }
    inner.worker_available.store(false, Ordering::Release);
}

struct LogindIdleInhibitor {
    service_name: &'static str,
    connection: Option<DBusConnection>,
    lease: Option<IdleLease>,
}

impl Default for LogindIdleInhibitor {
    fn default() -> Self {
        Self {
            service_name: LOGIN1_BUS,
            connection: None,
            lease: None,
        }
    }
}

struct IdleLease {
    owner: String,
    // Keeping this list alive keeps logind's returned inhibitor FD open.
    _returned_fds: UnixFDList,
}

fn service_name_parameters(service_name: &str) -> gio::glib::Variant {
    // GDBus methods receive their arguments inside a tuple, even when there
    // is only one string argument.
    (service_name,).to_variant()
}

fn inhibit_parameters() -> gio::glib::Variant {
    ("idle", "Sonante", "Audio playback is active", "block").to_variant()
}

fn parse_has_owner_reply(reply: &gio::glib::Variant) -> Result<bool, &'static str> {
    let (has_owner,): (bool,) = reply
        .get()
        .ok_or("system D-Bus returned an invalid service status")?;
    Ok(has_owner)
}

fn parse_service_owner_reply(reply: &gio::glib::Variant) -> Result<String, &'static str> {
    let (owner,): (String,) = reply
        .get()
        .ok_or("system D-Bus returned an invalid service owner")?;
    Ok(owner)
}

fn parse_inhibit_handle(reply: &gio::glib::Variant) -> Result<i32, &'static str> {
    let (handle,): (gio::glib::variant::Handle,) = reply
        .get()
        .ok_or("systemd-logind returned an invalid inhibitor handle")?;
    Ok(handle.0)
}

impl LogindIdleInhibitor {
    fn connection(&mut self) -> Result<DBusConnection, &'static str> {
        if let Some(connection) = &self.connection {
            return Ok(connection.clone());
        }
        let connection = gio::bus_get_sync(BusType::System, None::<&gio::Cancellable>)
            .map_err(|_| "system D-Bus is unavailable")?;
        self.connection = Some(connection.clone());
        Ok(connection)
    }

    fn call(
        connection: &DBusConnection,
        bus: &str,
        path: &str,
        interface: &str,
        method: &str,
        parameters: &gio::glib::Variant,
    ) -> Result<gio::glib::Variant, &'static str> {
        connection
            .call_sync(
                Some(bus),
                path,
                interface,
                method,
                Some(parameters),
                None,
                DBusCallFlags::NONE,
                DBUS_TIMEOUT_MS,
                None::<&gio::Cancellable>,
            )
            .map_err(|_| "system D-Bus request failed")
    }

    fn service_owner(&mut self) -> Result<Option<String>, &'static str> {
        let connection = self.connection()?;
        let has_owner_reply = Self::call(
            &connection,
            DBUS_BUS,
            DBUS_PATH,
            DBUS_INTERFACE,
            "NameHasOwner",
            &service_name_parameters(self.service_name),
        )?;
        let has_owner = parse_has_owner_reply(&has_owner_reply)?;
        if !has_owner {
            return Ok(None);
        }
        let owner_reply = Self::call(
            &connection,
            DBUS_BUS,
            DBUS_PATH,
            DBUS_INTERFACE,
            "GetNameOwner",
            &service_name_parameters(self.service_name),
        )?;
        let owner = parse_service_owner_reply(&owner_reply)?;
        Ok(Some(owner))
    }
}

impl InhibitorBackend for LogindIdleInhibitor {
    fn acquire(&mut self) -> Result<(), &'static str> {
        if self.lease.is_some() {
            return Ok(());
        }
        let owner = self
            .service_owner()?
            .ok_or("systemd-logind is unavailable")?;
        let connection = self.connection()?;
        let parameters = inhibit_parameters();
        let (reply, returned_fds) = connection
            .call_with_unix_fd_list_sync(
                Some(self.service_name),
                LOGIN1_PATH,
                LOGIN1_MANAGER,
                "Inhibit",
                Some(&parameters),
                None,
                DBusCallFlags::NONE,
                DBUS_TIMEOUT_MS,
                None::<&UnixFDList>,
                None::<&gio::Cancellable>,
            )
            .map_err(|_| "systemd-logind inhibition request failed")?;
        let fd_index = parse_inhibit_handle(&reply)?;
        let duplicated_fd = returned_fds
            .get(fd_index)
            .map_err(|_| "systemd-logind returned an invalid inhibitor handle")?;
        // `g_unix_fd_list_get()` duplicates the descriptor and gio 0.18
        // exposes that owned duplicate as a bare RawFd. Dropping the integer
        // leaks one reference to logind's lease, so close this validation copy
        // while the retained list below remains the sole owner.
        let validation_fd = unsafe { std::os::fd::OwnedFd::from_raw_fd(duplicated_fd) };
        drop(validation_fd);
        if self.service_owner()?.as_deref() != Some(owner.as_str()) {
            return Err("systemd-logind changed during inhibition request");
        }
        self.lease = Some(IdleLease {
            owner,
            _returned_fds: returned_fds,
        });
        Ok(())
    }

    fn release(&mut self) {
        self.lease = None;
    }

    fn owner_is_current(&mut self) -> Result<bool, &'static str> {
        let Some(expected) = self.lease.as_ref().map(|lease| lease.owner.clone()) else {
            return Ok(false);
        };
        Ok(self.service_owner()?.as_deref() == Some(expected.as_str()))
    }
}

fn should_inhibit_playback(health_available: bool, state: Option<(&str, bool)>) -> bool {
    health_available && matches!(state, Some(("play", true)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        os::fd::AsRawFd,
        os::unix::net::UnixStream,
        process::{Child, Command, Stdio},
        sync::mpsc,
    };

    const TEST_LOGIN1_BUS: &str = "org.example.Sonante.TestLogin1";

    #[test]
    fn real_dbus_parameters_have_the_required_tuple_signatures_and_values() {
        let service_name = service_name_parameters(LOGIN1_BUS);
        assert_eq!(service_name.type_().as_str(), "(s)");
        assert_eq!(service_name.get::<(String,)>().unwrap().0, LOGIN1_BUS);

        let inhibit = inhibit_parameters();
        assert_eq!(inhibit.type_().as_str(), "(ssss)");
        assert_eq!(
            inhibit.get::<(String, String, String, String)>().unwrap(),
            (
                "idle".to_owned(),
                "Sonante".to_owned(),
                "Audio playback is active".to_owned(),
                "block".to_owned(),
            )
        );
    }

    #[test]
    fn malformed_dbus_replies_become_errors_instead_of_panics() {
        assert_eq!(
            parse_has_owner_reply(&true.to_variant()),
            Err("system D-Bus returned an invalid service status")
        );
        assert_eq!(
            parse_service_owner_reply(&LOGIN1_BUS.to_variant()),
            Err("system D-Bus returned an invalid service owner")
        );
        assert_eq!(
            parse_inhibit_handle(&(3_i32,).to_variant()),
            Err("systemd-logind returned an invalid inhibitor handle")
        );

        assert_eq!(parse_has_owner_reply(&(true,).to_variant()), Ok(true));
        assert_eq!(
            parse_service_owner_reply(&(":1.42",).to_variant()),
            Ok(":1.42".to_owned())
        );
        assert_eq!(
            parse_inhibit_handle(&(gio::glib::variant::Handle(0),).to_variant()),
            Ok(0)
        );
    }

    #[derive(Default)]
    struct FakeBackend {
        calls: Vec<&'static str>,
        owner_current: bool,
        fail_acquire: bool,
        fail_owner_check: bool,
    }

    impl InhibitorBackend for FakeBackend {
        fn acquire(&mut self) -> Result<(), &'static str> {
            self.calls.push("acquire");
            if self.fail_acquire {
                Err("fake acquire failure")
            } else {
                Ok(())
            }
        }

        fn release(&mut self) {
            self.calls.push("release");
        }

        fn owner_is_current(&mut self) -> Result<bool, &'static str> {
            self.calls.push("owner-check");
            if self.fail_owner_check {
                Err("fake service loss")
            } else {
                Ok(self.owner_current)
            }
        }
    }

    #[test]
    fn mpd_snapshot_requires_available_consistent_play_state() {
        assert!(should_inhibit_playback(true, Some(("play", true))));
        for state in ["pause", "stop"] {
            assert!(!should_inhibit_playback(true, Some((state, true))));
        }
        assert!(!should_inhibit_playback(true, Some(("play", false))));
        assert!(!should_inhibit_playback(false, Some(("play", true))));
        assert!(!should_inhibit_playback(true, None));
    }

    #[test]
    fn transitions_acquire_once_release_on_pause_and_reacquire_on_resume() {
        let mut backend = FakeBackend::default();
        let mut held = false;
        reconcile(&mut backend, &mut held, true, false).unwrap();
        reconcile(&mut backend, &mut held, true, false).unwrap();
        backend.owner_current = true;
        reconcile(&mut backend, &mut held, false, false).unwrap();
        reconcile(&mut backend, &mut held, true, false).unwrap();
        assert!(held);
        assert_eq!(backend.calls, ["acquire", "release", "acquire"]);
    }

    #[test]
    fn service_replacement_or_loss_releases_the_old_lease_and_retries() {
        let mut backend = FakeBackend {
            owner_current: false,
            ..Default::default()
        };
        let mut held = true;
        reconcile(&mut backend, &mut held, true, true).unwrap();
        assert!(held);
        assert_eq!(backend.calls, ["owner-check", "release", "acquire"]);

        backend.fail_owner_check = true;
        assert_eq!(
            reconcile(&mut backend, &mut held, true, true),
            Err("fake service loss")
        );
        assert!(!held);
        backend.fail_owner_check = false;
        reconcile(&mut backend, &mut held, true, false).unwrap();
        assert!(held);
    }

    #[test]
    fn failed_acquire_remains_retryable_and_does_not_claim_a_lease() {
        let mut backend = FakeBackend {
            fail_acquire: true,
            ..Default::default()
        };
        let mut held = false;
        assert_eq!(
            reconcile(&mut backend, &mut held, true, false),
            Err("fake acquire failure")
        );
        assert!(!held);
        backend.fail_acquire = false;
        reconcile(&mut backend, &mut held, true, false).unwrap();
        assert!(held);
    }

    struct WorkerBackend(mpsc::Sender<&'static str>);

    impl InhibitorBackend for WorkerBackend {
        fn acquire(&mut self) -> Result<(), &'static str> {
            self.0.send("acquire").unwrap();
            Ok(())
        }

        fn release(&mut self) {
            self.0.send("release").unwrap();
        }

        fn owner_is_current(&mut self) -> Result<bool, &'static str> {
            Ok(true)
        }
    }

    fn expect_worker_event(events: &mpsc::Receiver<&'static str>, expected: &'static str) {
        assert_eq!(
            events.recv_timeout(Duration::from_secs(2)).unwrap(),
            expected
        );
    }

    fn assert_no_worker_event(events: &mpsc::Receiver<&'static str>) {
        assert!(matches!(
            events.recv_timeout(Duration::from_millis(40)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
    }

    #[test]
    fn worker_coalesces_repeated_play_pause_stop_and_releases_on_shutdown() {
        let state = EnergyInhibitionState::new();
        state.inner.worker_available.store(true, Ordering::Release);
        let (sender, events) = mpsc::channel();
        let inner = state.inner.clone();
        let worker = thread::spawn(move || worker_loop_with_backend(inner, WorkerBackend(sender)));

        let observers = (0..8)
            .map(|_| {
                let observer = state.clone();
                thread::spawn(move || {
                    for _ in 0..4 {
                        observer.observe_mpd_status(true, Some(("play", true)));
                    }
                })
            })
            .collect::<Vec<_>>();
        for observer in observers {
            observer.join().unwrap();
        }
        expect_worker_event(&events, "acquire");
        for _ in 0..4 {
            state.observe_mpd_status(true, Some(("play", true)));
        }
        assert_no_worker_event(&events);

        state.observe_mpd_status(true, Some(("pause", true)));
        expect_worker_event(&events, "release");
        state.observe_mpd_status(true, Some(("stop", true)));
        state.observe_mpd_status(false, Some(("play", true)));
        assert_no_worker_event(&events);

        state.observe_mpd_status(true, Some(("play", true)));
        expect_worker_event(&events, "acquire");
        state.shutdown();
        expect_worker_event(&events, "release");
        worker.join().unwrap();
        assert!(!state.inner.worker_available.load(Ordering::Acquire));
    }

    #[test]
    fn the_screen_is_asked_only_while_playing_with_the_option_on() {
        let state = EnergyInhibitionState::new();
        state.screen.worker_available.store(true, Ordering::Release);
        let (sender, events) = mpsc::channel();
        let inner = state.screen.clone();
        let worker = thread::spawn(move || worker_loop_with_backend(inner, WorkerBackend(sender)));

        // Off until the interface says otherwise.
        state.observe_mpd_status(true, Some(("play", true)));
        assert_no_worker_event(&events);
        state.set_keep_screen_on(true);
        expect_worker_event(&events, "acquire");
        state.observe_mpd_status(true, Some(("pause", true)));
        expect_worker_event(&events, "release");
        state.observe_mpd_status(true, Some(("play", true)));
        expect_worker_event(&events, "acquire");
        state.observe_mpd_status(true, Some(("stop", true)));
        expect_worker_event(&events, "release");
        state.observe_mpd_status(true, Some(("play", true)));
        expect_worker_event(&events, "acquire");
        state.set_keep_screen_on(false);
        expect_worker_event(&events, "release");
        state.set_keep_screen_on(true);
        expect_worker_event(&events, "acquire");
        state.shutdown();
        expect_worker_event(&events, "release");
        worker.join().unwrap();
    }

    #[test]
    fn production_worker_start_is_idempotent_and_shutdown_reaps_it() {
        let state = EnergyInhibitionState::new();
        assert!(state.start_worker());
        assert!(state.start_worker());
        state.shutdown();
        let worker = state.inner.worker.lock().unwrap().take().unwrap();
        worker.join().unwrap();
        assert!(!state.inner.worker_available.load(Ordering::Acquire));
    }

    struct PrivateBus(Child);

    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct StopPrivateService(Arc<AtomicBool>);

    impl Drop for StopPrivateService {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    fn private_bus() -> Option<(PrivateBus, String)> {
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdout = child.stdout.take()?;
        let mut reader = BufReader::new(stdout);
        let mut address = String::new();
        if reader.read_line(&mut address).ok()? == 0 {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        Some((PrivateBus(child), address.trim().to_owned()))
    }

    fn connect_private_bus(address: &str) -> DBusConnection {
        DBusConnection::for_address_sync(
            address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
            None::<&gio::Cancellable>,
        )
        .unwrap()
    }

    fn fd_is_open(fd: i32) -> bool {
        (unsafe { libc::fcntl(fd, libc::F_GETFD) }) != -1
    }

    fn fd_identity(fd: i32) -> Option<(u64, u64)> {
        let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstat(fd, metadata.as_mut_ptr()) } != 0 {
            return None;
        }
        let metadata = unsafe { metadata.assume_init() };
        Some((metadata.st_dev as u64, metadata.st_ino as u64))
    }

    fn matching_fd_count(identity: (u64, u64)) -> usize {
        std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
            .filter(|fd| fd_identity(*fd) == Some(identity))
            .count()
    }

    #[test]
    fn isolated_dbus_fd_lease_is_idempotent_and_closes_every_received_descriptor() {
        let Some((_bus, address)) = private_bus() else {
            eprintln!("skipping private D-Bus integration test: dbus-daemon is unavailable");
            return;
        };
        let service_done = Arc::new(AtomicBool::new(false));
        let service_stop = StopPrivateService(service_done.clone());
        let call_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (ready_sender, ready_receiver) = mpsc::channel();
        let service_address = address.clone();
        let service_done_thread = service_done.clone();
        let service_call_count = call_count.clone();
        let service_thread = thread::spawn(move || {
            let context = gio::glib::MainContext::new();
            context
                .with_thread_default(|| {
                    let connection = connect_private_bus(&service_address);
                    let request_name = connection
                        .call_sync(
                            Some(DBUS_BUS),
                            DBUS_PATH,
                            DBUS_INTERFACE,
                            "RequestName",
                            Some(&(TEST_LOGIN1_BUS, 0_u32).to_variant()),
                            None,
                            DBusCallFlags::NONE,
                            DBUS_TIMEOUT_MS,
                            None::<&gio::Cancellable>,
                        )
                        .unwrap();
                    assert_eq!(request_name.get::<(u32,)>().unwrap().0, 1);

                    let xml = format!(
                        "<node><interface name=\"{LOGIN1_MANAGER}\"><method name=\"Inhibit\"><arg type=\"s\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/><arg type=\"h\" direction=\"out\"/></method></interface></node>"
                    );
                    let node = gio::DBusNodeInfo::for_xml(&xml).unwrap();
                    let interface = node.lookup_interface(LOGIN1_MANAGER).unwrap();
                    let (fd_source, _fd_peer) = UnixStream::pair().unwrap();
                    let identity = fd_identity(fd_source.as_raw_fd()).unwrap();
                    let calls = service_call_count.clone();
                    let registration = connection
                        .register_object(
                            LOGIN1_PATH,
                            &interface,
                            move |_, _, _, _, method, parameters, invocation| {
                                if method != "Inhibit" {
                                    invocation.return_dbus_error(
                                        "org.example.Sonante.UnexpectedMethod",
                                        "unexpected method",
                                    );
                                    return;
                                }
                                let args: (String, String, String, String) =
                                    parameters.get().unwrap();
                                assert_eq!(
                                    args,
                                    (
                                        "idle".into(),
                                        "Sonante".into(),
                                        "Audio playback is active".into(),
                                        "block".into(),
                                    )
                                );
                                calls.fetch_add(1, Ordering::Relaxed);
                                let fds = UnixFDList::new();
                                let handle = fds.append(fd_source.try_clone().unwrap()).unwrap();
                                invocation.return_value_with_unix_fd_list(
                                    Some(&(gio::glib::variant::Handle(handle),).to_variant()),
                                    Some(&fds),
                                );
                            },
                            |_, _, _, _, _| ().to_variant(),
                            |_, _, _, _, _, _| false,
                        )
                        .unwrap();
                    ready_sender.send(identity).unwrap();
                    while !service_done_thread.load(Ordering::Acquire) {
                        context.iteration(false);
                        thread::sleep(Duration::from_millis(1));
                    }
                    connection.unregister_object(registration).unwrap();
                })
                .unwrap();
        });
        let lease_identity = ready_receiver.recv_timeout(Duration::from_secs(2)).unwrap();

        let connection = connect_private_bus(&address);
        let mut backend = LogindIdleInhibitor {
            service_name: TEST_LOGIN1_BUS,
            connection: Some(connection),
            lease: None,
        };
        let baseline_fds = matching_fd_count(lease_identity);

        backend.acquire().unwrap();
        assert_eq!(call_count.load(Ordering::Acquire), 1);
        let held_fd = backend.lease.as_ref().unwrap()._returned_fds.peek_fds()[0];
        assert!(fd_is_open(held_fd));
        let held_fds = matching_fd_count(lease_identity);
        assert_eq!(held_fds, baseline_fds + 1);

        backend.acquire().unwrap();
        assert_eq!(call_count.load(Ordering::Acquire), 1);
        assert_eq!(matching_fd_count(lease_identity), held_fds);

        backend.release();
        assert!(!fd_is_open(held_fd));
        assert_eq!(matching_fd_count(lease_identity), baseline_fds);

        backend.acquire().unwrap();
        assert_eq!(call_count.load(Ordering::Acquire), 2);
        let second_held_fd = backend.lease.as_ref().unwrap()._returned_fds.peek_fds()[0];
        assert!(fd_is_open(second_held_fd));
        backend.release();
        assert!(!fd_is_open(second_held_fd));
        assert_eq!(matching_fd_count(lease_identity), baseline_fds);

        drop(service_stop);
        service_thread.join().unwrap();
    }
}
