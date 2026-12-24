//! Turning the device off or restarting it from a paired phone. Off by default.
//! The system decides through logind: nothing is asked, stored or elevated here,
//! and an action the system would not do without a password is never offered.
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Mutex, time::{Duration, Instant}};

const FILE: &str = "remote-power.json";
/// The answer of the system is asked again after this time.
const CHECK_EVERY: Duration = Duration::from_secs(60);
/// After an accepted action nothing else is offered while the system goes down.
const GOING_DOWN: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action { PowerOff, Restart }

pub(crate) trait System: Send + Sync {
    /// Whether the system does it now, for this user, without a password.
    fn allows(&self, action: Action) -> bool;
    fn run(&self, action: Action) -> Result<(), String>;
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved { enabled: bool }

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Offer { pub ticket: String, pub actions: Vec<Action> }

#[derive(Default)]
struct Inner {
    enabled: bool,
    checked: Option<Instant>,
    actions: Vec<Action>,
    /// Valid for one command of this run of Sonante, so a command that a phone
    /// or a network sends again after the device is back does nothing.
    ticket: String,
    sent: Option<Instant>,
}
pub(crate) struct State { system: Box<dyn System>, inner: Mutex<Inner> }

impl State {
    pub(crate) fn new(system: Box<dyn System>) -> Self { Self { system, inner: Mutex::default() } }

    /// An unreadable preference counts as off.
    pub(crate) fn load(&self, directory: &Path) {
        let path = directory.join(FILE);
        let enabled = crate::persistence::read_private_file(&path, 256).ok().flatten()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok()).is_some_and(|saved| saved.enabled);
        if let Ok(mut inner) = self.inner.lock() { inner.enabled = enabled; }
    }

    pub(crate) fn set_enabled(&self, directory: &Path, enabled: bool) -> Result<(), String> {
        let mut inner = self.inner.lock().map_err(|_| "REMOTE_BUSY")?;
        crate::persistence::atomic_write_private(&directory.join(FILE),
            &serde_json::to_vec(&Saved { enabled }).map_err(|_| "REMOTE_PREFERENCES")?, FILE).map_err(|_| "REMOTE_PREFERENCES")?;
        *inner = Inner { enabled, ..Inner::default() };
        Ok(())
    }

    pub(crate) fn enabled(&self) -> bool { self.inner.lock().is_ok_and(|inner| inner.enabled) }

    /// What the system allows, asked now. It may wait for the system.
    pub(crate) fn check(&self) -> Vec<Action> {
        let actions = [Action::PowerOff, Action::Restart].into_iter().filter(|action| self.system.allows(*action)).collect::<Vec<_>>();
        if let Ok(mut inner) = self.inner.lock() {
            inner.checked = Some(Instant::now());
            inner.actions = actions.clone();
        }
        actions
    }

    /// Never waits for the system. The second value asks for a new `check`.
    pub(crate) fn offer(&self) -> (Option<Offer>, bool) {
        let Ok(mut inner) = self.inner.lock() else { return (None, false); };
        if !inner.enabled || inner.sent.is_some_and(|at| at.elapsed() < GOING_DOWN) { return (None, false); }
        let stale = inner.checked.is_none_or(|at| at.elapsed() >= CHECK_EVERY);
        if stale { inner.checked = Some(Instant::now()); }
        if inner.actions.is_empty() { return (None, stale); }
        if inner.ticket.is_empty() {
            let Ok(ticket) = crate::remote::random_id() else { return (None, stale); };
            inner.ticket = ticket;
        }
        (Some(Offer { ticket: inner.ticket.clone(), actions: inner.actions.clone() }), stale)
    }

    pub(crate) fn run(&self, action: Action, ticket: &str, current: &crate::remote::Guard) -> Result<(), String> {
        {
            let mut inner = self.inner.lock().map_err(|_| "REMOTE_BUSY")?;
            if !inner.enabled || inner.ticket.is_empty() || inner.ticket != ticket || !inner.actions.contains(&action) {
                return Err("REMOTE_CHANGED".into());
            }
            // Used before the system is called: whatever happens, it is not repeated.
            inner.ticket.clear();
            inner.sent = Some(Instant::now());
        }
        let result = if self.system.allows(action) {
            crate::remote::authorized_effect(current, || {
                if !self.enabled() { return Err("REMOTE_CHANGED".into()); }
                self.system.run(action)
            })
        } else { Err("REMOTE_UNAVAILABLE".into()) };
        if result.is_err() {
            if let Ok(mut inner) = self.inner.lock() { inner.sent = None; inner.checked = None; }
        }
        result
    }
}

/// logind, on the system bus and without interactive authorization.
pub(crate) struct Logind;
#[cfg(target_os = "linux")]
impl Logind {
    fn call(method: &str, parameters: Option<&gio::glib::Variant>) -> Result<gio::glib::Variant, String> {
        // No test may ever reach the computer that runs it.
        if cfg!(test) { return Err("REMOTE_UNAVAILABLE".into()); }
        gio::bus_get_sync(gio::BusType::System, None::<&gio::Cancellable>).and_then(|bus| bus.call_sync(
            Some("org.freedesktop.login1"), "/org/freedesktop/login1", "org.freedesktop.login1.Manager",
            method, parameters, None, gio::DBusCallFlags::NONE, 3_000, None::<&gio::Cancellable>,
        )).map_err(|_| "REMOTE_UNAVAILABLE".into())
    }
}
#[cfg(target_os = "linux")]
impl System for Logind {
    fn allows(&self, action: Action) -> bool {
        // "challenge" means that a password would be asked.
        Self::call(match action { Action::PowerOff => "CanPowerOff", Action::Restart => "CanReboot" }, None)
            .ok().and_then(|reply| reply.get::<(String,)>()).is_some_and(|(answer,)| answer == "yes")
    }
    fn run(&self, action: Action) -> Result<(), String> {
        use gio::prelude::*;
        let interactive = (false,).to_variant();
        Self::call(match action { Action::PowerOff => "PowerOff", Action::Restart => "Reboot" }, Some(&interactive)).map(|_| ())
    }
}
#[cfg(not(target_os = "linux"))]
impl System for Logind {
    fn allows(&self, _: Action) -> bool { false }
    fn run(&self, _: Action) -> Result<(), String> { Err("REMOTE_UNAVAILABLE".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

    #[derive(Clone, Default)]
    struct Fake { allows: Arc<Mutex<Vec<Action>>>, ran: Arc<Mutex<Vec<Action>>>, fails: Arc<AtomicBool> }
    impl System for Fake {
        fn allows(&self, action: Action) -> bool { self.allows.lock().unwrap().contains(&action) }
        fn run(&self, action: Action) -> Result<(), String> {
            self.ran.lock().unwrap().push(action);
            if self.fails.load(Ordering::Acquire) { Err("REMOTE_UNAVAILABLE".into()) } else { Ok(()) }
        }
    }
    fn scene(allows: &[Action]) -> (Fake, State, tempfile::TempDir) {
        let fake = Fake::default();
        *fake.allows.lock().unwrap() = allows.to_vec();
        (fake.clone(), State::new(Box::new(fake)), tempfile::tempdir().unwrap())
    }
    fn yes() -> crate::remote::Guard { Arc::new(|| true) }

    #[test]
    fn it_is_off_until_chosen_and_offers_only_what_the_system_allows() {
        let (fake, state, dir) = scene(&[Action::Restart]);
        state.load(dir.path());
        state.check();
        assert_eq!(state.offer(), (None, false), "off by default");
        state.set_enabled(dir.path(), true).unwrap();
        assert_eq!(state.offer(), (None, true), "nothing before the system answers");
        state.check();
        assert_eq!(state.offer().0.unwrap().actions, [Action::Restart]);
        let ticket = state.offer().0.unwrap().ticket;
        assert!(state.run(Action::PowerOff, &ticket, &yes()).is_err());
        fake.allows.lock().unwrap().clear();
        state.check();
        assert_eq!(state.offer().0, None, "no button when a password would be needed");
        assert!(fake.ran.lock().unwrap().is_empty());
        // The choice survives a restart; a damaged file counts as off.
        let again = State::new(Box::new(Fake::default()));
        again.load(dir.path());
        assert!(again.enabled());
        std::fs::write(dir.path().join(FILE), b"{\"enabled\":").unwrap();
        again.load(dir.path());
        assert!(!again.enabled());
    }

    #[test]
    fn a_command_runs_once_and_never_again_after_the_device_is_back() {
        let (fake, state, dir) = scene(&[Action::PowerOff, Action::Restart]);
        state.set_enabled(dir.path(), true).unwrap();
        state.check();
        let ticket = state.offer().0.unwrap().ticket;
        assert!(state.run(Action::PowerOff, &"0".repeat(32), &yes()).is_err());
        assert!(fake.ran.lock().unwrap().is_empty());
        state.run(Action::PowerOff, &ticket, &yes()).unwrap();
        assert!(state.run(Action::PowerOff, &ticket, &yes()).is_err());
        assert_eq!(state.offer().0, None);
        assert_eq!(*fake.ran.lock().unwrap(), [Action::PowerOff]);
        // The same command arrives again after the restart.
        let (next, back, _) = scene(&[Action::PowerOff]);
        back.load(dir.path());
        back.check();
        assert_ne!(back.offer().0.unwrap().ticket, ticket);
        assert!(back.run(Action::PowerOff, &ticket, &yes()).is_err());
        assert!(next.ran.lock().unwrap().is_empty());
    }

    #[test]
    fn a_revoked_phone_and_a_refusal_do_nothing_and_a_failure_asks_again() {
        let (fake, state, dir) = scene(&[Action::Restart]);
        state.set_enabled(dir.path(), true).unwrap();
        state.check();
        let ticket = state.offer().0.unwrap().ticket;
        assert!(state.run(Action::Restart, &ticket, &(Arc::new(|| false) as crate::remote::Guard)).is_err());
        assert!(fake.ran.lock().unwrap().is_empty());
        fake.fails.store(true, Ordering::Release);
        let ticket = state.offer().0.unwrap().ticket;
        assert!(state.run(Action::Restart, &ticket, &yes()).is_err());
        assert_ne!(state.offer().0.unwrap().ticket, ticket, "a new confirmation is needed");
        assert_eq!(fake.ran.lock().unwrap().len(), 1);
        // This build of the tests cannot reach the real service.
        assert!(!Logind.allows(Action::Restart) && Logind.run(Action::Restart).is_err());
    }
}
