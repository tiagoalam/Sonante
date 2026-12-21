//! One cooperative app owner per profile; ledger flock is a separate resource.
use crate::recovery_fs::{Dir, CHANGED, UNSAFE};
use std::{
    fs::{self, File, OpenOptions},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::Path,
    time::{Duration, Instant},
};
const NAME: &str = ".sonante-profile.lock";
const STARTUP_LOCK_GRACE: Duration = Duration::from_secs(2);
const LOCK_RETRY_INTERVAL: Duration = Duration::from_millis(25);
pub(crate) const BUSY: &str = "LIBRARY_RECOVERY_PROFILE_BUSY";
/// Tightens an EXISTING profile directory that is ours but open to group or
/// others (for example 775 after `mkdir` under umask 002, or a copied backup) to
/// 0700, so the strict `Dir::open` check below can admit it. Nothing is loosened.
/// The directory is opened without following links and as a directory, ownership
/// is read from the descriptor and the mode is changed through that same
/// descriptor, so the path cannot be swapped between check and change. Anything
/// else (absent, a symlink, another owner, not a directory) is left untouched
/// and the normal admission refuses it. Only this directory: never a parent and
/// never a file inside it. Returns whether the mode was changed.
pub(crate) fn tighten_existing_profile_directory(path: &Path) -> Result<bool, String> {
    use std::os::unix::fs::PermissionsExt;
    let Ok(directory) = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
    else {
        return Ok(false);
    };
    let metadata = directory.metadata().map_err(|_| UNSAFE)?;
    if !metadata.is_dir() || metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & 0o077 == 0 {
        return Ok(false);
    }
    directory
        .set_permissions(fs::Permissions::from_mode(0o700))
        .map_err(|_| UNSAFE)?;
    Ok(true)
}

pub(crate) struct Lease {
    root: Dir,
    file: File,
    dev: u64,
    ino: u64,
}
impl Lease {
    #[cfg(test)]
    pub fn acquire(path: &Path) -> Result<Self, String> {
        Self::acquire_with_grace(path, Duration::ZERO)
    }

    fn acquire_with_grace(path: &Path, grace: Duration) -> Result<Self, String> {
        if !path.try_exists().map_err(|_| UNSAFE)? {
            // A new XDG_CONFIG_HOME may not exist before AppConfig is loaded.
            // Existing directories are still checked by Dir::open below.
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(path)
                .map_err(|_| UNSAFE)?;
        }
        let root = Dir::open(path)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(root.entry(NAME)?)
            .map_err(|_| UNSAFE)?;
        let mut m = file.metadata().map_err(|_| UNSAFE)?;
        // The lock holds no data. One that is ours, a regular file with a single
        // link, but whose mode was widened (a profile copied without `-p` under
        // umask 002 is 0664) is set back to 0600 through the descriptor that was
        // opened with O_NOFOLLOW, so the path cannot be swapped in between. A
        // link, another owner, a second hard link or any other type still refuse.
        if m.is_file()
            && m.nlink() == 1
            && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o7777 != 0o600
        {
            file.set_permissions(fs::Permissions::from_mode(0o600)).map_err(|_| UNSAFE)?;
            m = file.metadata().map_err(|_| UNSAFE)?;
        }
        if !m.is_file()
            || m.nlink() != 1
            || m.uid() != unsafe { libc::geteuid() }
            || m.mode() & 0o777 != 0o600
        {
            return Err(UNSAFE.into());
        }
        let deadline = Instant::now() + grace;
        while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            // A relaunch may arrive while the previous process is still shutting down.
            // Keep the same descriptor and require exclusive ownership before startup.
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock {
                return Err(UNSAFE.into());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(BUSY.into());
            }
            std::thread::sleep(remaining.min(LOCK_RETRY_INTERVAL));
        }
        let result = Self {
            root,
            file,
            dev: m.dev(),
            ino: m.ino(),
        };
        result.validate()?;
        result.file.sync_all().map_err(|_| UNSAFE)?;
        result.root.sync()?;
        Ok(result)
    }
    pub fn root(&self) -> &Dir {
        &self.root
    }
    pub fn validate(&self) -> Result<(), String> {
        self.root.validate()?;
        let a = fs::symlink_metadata(self.root.entry(NAME)?).map_err(|_| CHANGED)?;
        let b = self.file.metadata().map_err(|_| CHANGED)?;
        if !a.is_file()
            || a.dev() != self.dev
            || a.ino() != self.ino
            || b.nlink() != 1
            || b.uid() != unsafe { libc::geteuid() }
            || b.mode() & 0o777 != 0o600
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}
/// Never claim global absence from procfs. A bundle binds the creator's PID
/// namespace/boot; recovery requires that same scope, a dead creator, no other
/// visible Sonante, and no surviving profile runtime. Unreadable/hidden/nested
/// process inventory is Unknown and cannot authorize effects.
pub(crate) fn process_scope() -> Result<String, String> {
    let status = fs::read_to_string("/proc/self/status").map_err(|_| UNSAFE)?;
    let pid = status
        .lines()
        .find_map(|l| l.strip_prefix("NSpid:"))
        .ok_or(UNSAFE)?;
    if pid.split_whitespace().count() != 1 {
        return Err("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN".into());
    }
    let mounts = fs::read_to_string("/proc/self/mountinfo").map_err(|_| UNSAFE)?;
    if mounts
        .lines()
        .filter(|l| l.contains(" - proc "))
        .any(|l| l.contains("hidepid=") && !l.contains("hidepid=0"))
    {
        return Err("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN".into());
    }
    let scope = fs::read_link("/proc/self/ns/pid").map_err(|_| UNSAFE)?;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|_| UNSAFE)?;
    Ok(format!("{}:{}", boot.trim(), scope.to_string_lossy()))
}
pub(crate) fn creator_start() -> Result<String, String> {
    let stat = fs::read_to_string("/proc/self/stat").map_err(|_| UNSAFE)?;
    Ok(stat
        .rsplit_once(')')
        .ok_or(UNSAFE)?
        .1
        .split_whitespace()
        .nth(19)
        .ok_or(UNSAFE)?
        .to_string())
}
pub(crate) fn legacy_fence(
    root: &Dir,
    scope: &str,
    creator: u32,
    start: &str,
    runtime: &Path,
) -> Result<(), String> {
    let creator_may_exist = scope_after_reboot(scope, &process_scope()?)?;
    if creator_may_exist && creator != std::process::id() {
        match fs::read_to_string(format!("/proc/{creator}/stat")) {
            Ok(stat) => {
                if stat
                    .rsplit_once(')')
                    .and_then(|(_, s)| s.split_whitespace().nth(19))
                    == Some(start)
                {
                    return Err(BUSY.into());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN".into()),
        }
    }
    inspect_inventory(Path::new("/proc"), std::process::id())?;
    runtime_absent(runtime)?;
    root.validate()
}
fn scope_after_reboot(previous: &str, current: &str) -> Result<bool, String> {
    fn parse(s: &str) -> Result<(&str, &str), String> {
        let (boot, namespace) = s
            .split_once(':')
            .ok_or("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN")?;
        if boot.len() != 36
            || !boot.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
            || !namespace.starts_with("pid:[")
            || !namespace.ends_with(']')
        {
            return Err("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN".into());
        }
        Ok((boot, namespace))
    }
    let (a_boot, a_ns) = parse(previous)?;
    let (b_boot, b_ns) = parse(current)?;
    if a_boot != b_boot {
        return Ok(false);
    }
    if a_ns != b_ns {
        return Err("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN".into());
    }
    Ok(true)
}
fn inspect_inventory(proc_root: &Path, own_pid: u32) -> Result<(), String> {
    for item in fs::read_dir(proc_root).map_err(|_| UNSAFE)? {
        let item = item.map_err(|_| UNSAFE)?;
        let name = item.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if pid == own_pid {
            continue;
        }
        let metadata = match fs::metadata(item.path()) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN".into()),
        };
        if metadata.uid() != unsafe { libc::geteuid() } {
            continue;
        }
        let comm = match fs::read_to_string(item.path().join("comm")) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !item.path().exists() => continue,
            Err(_) => return Err("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN".into()),
        };
        if comm.trim().eq_ignore_ascii_case("sonante") {
            return Err(BUSY.into());
        }
    }
    Ok(())
}
fn runtime_absent(runtime: &Path) -> Result<(), String> {
    // A stale runtime is not deleted or signalled. Its owner must be resolved
    // before this operation can proceed, even if its numeric PID was recycled.
    for p in [runtime.to_path_buf(), runtime.with_file_name("mpd.pid")] {
        match fs::symlink_metadata(p) {
            Ok(_) => return Err("LIBRARY_RECOVERY_OWNERSHIP_UNKNOWN".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(UNSAFE.into()),
        }
    }
    Ok(())
}
pub(crate) struct State {
    lease: std::sync::Mutex<Option<std::sync::Arc<Lease>>>,
    error: Option<String>,
    restart: std::sync::atomic::AtomicBool,
}
/// Releases the profile owner (if any) and only then runs `show`, so a failure
/// window never keeps the profile claimed while it waits for a click.
pub(crate) fn show_failure_after_release(owner: Option<&State>, show: impl FnOnce()) {
    if let Some(owner) = owner {
        owner.release();
    }
    show();
}

impl State {
    pub fn new(path: &Path) -> Self {
        let (lease, error) = match Lease::acquire_with_grace(path, STARTUP_LOCK_GRACE) {
            Ok(v) => (Some(std::sync::Arc::new(v)), None),
            Err(e) => (None, Some(e)),
        };
        Self {
            lease: std::sync::Mutex::new(lease),
            error,
            restart: std::sync::atomic::AtomicBool::new(false),
        }
    }
    pub fn lease(&self) -> Result<std::sync::Arc<Lease>, String> {
        self.lease
            .lock()
            .map_err(|_| UNSAFE)?
            .clone()
            .ok_or_else(|| self.error.clone().unwrap_or_else(|| BUSY.into()))
    }
    pub fn request_reopen(&self) {
        self.restart
            .store(true, std::sync::atomic::Ordering::Release);
    }
    pub fn reopen_requested(&self) -> bool {
        self.restart.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn release(&self) {
        if let Ok(mut lease) = self.lease.lock() {
            *lease = None;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    fn fixture(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("sonante-profile-{}-{name}", std::process::id()));
        fs::create_dir(&p).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        p
    }

    #[test]
    fn first_run_lease_absent_xdg_parent_is_admitted_before_other_profile_io() {
        let base = fixture("first-run-absent-xdg");
        let profile = base.join("new-xdg/nested/sonante");
        let state = State::new(&profile);
        let result = crate::managed_save_intent::guard_startup(&profile, || {
            state.lease()?.validate()?;
            crate::config::AppConfig::load_from_path(&profile.join("config.json"))
        });
        if result.is_err() {
            // Characterize why an empty directory seen after failure is not proof
            // that the lease was acquired when run() originally constructed State.
            crate::persistence::prepare_private_file_for_load(
                &profile.join("queue_cache.json"), "queue_cache.json"
            ).unwrap();
            eprintln!("first_run_counterproof: later_directory_created={}, cached_lease_invalid={}",
                profile.is_dir(), state.lease().is_err());
        }
        let config = result.expect("A genuinely new private XDG tree must reach first_run");
        assert!(config.first_run);
        let config_state = crate::ConfigState(std::sync::Mutex::new(config.clone()));
        let transactions = crate::ConfigTransactionState::new();
        let reloaded = crate::read_config_after_startup_reconciliation(
            &config_state, &transactions, &profile
        ).unwrap();
        assert_eq!(reloaded, config);
        assert!(!crate::should_start_mpd_on_startup(true, &config));
        assert!(!profile.join("config.json").exists());
        assert_eq!(fs::metadata(base.join("new-xdg")).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(base.join("new-xdg/nested")).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&profile).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(profile.join(NAME)).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(&profile).unwrap().count(), 1);
        drop(state);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn first_run_lease_existing_parent_and_empty_profile_keep_first_run() {
        for present in [false, true] {
            let base = fixture(if present {"first-run-empty-profile"} else {"first-run-parent"});
            let profile = base.join("sonante");
            if present {
                fs::DirBuilder::new().mode(0o700).create(&profile).unwrap();
            }
            let state = State::new(&profile);
            let config = crate::managed_save_intent::guard_startup(&profile, || {
                state.lease()?.validate()?;
                crate::config::AppConfig::load_from_path(&profile.join("config.json"))
            }).unwrap();
            assert!(config.first_run);
            assert!(!crate::should_start_mpd_on_startup(true, &config));
            assert!(!profile.join("config.json").exists());
            assert_eq!(fs::read_dir(&profile).unwrap().count(), 1);
            drop(state);
            fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn first_run_lease_existing_valid_configuration_is_not_reset() {
        let profile = fixture("first-run-existing-config");
        let mut expected = crate::config::AppConfig::default();
        expected.first_run = false;
        let bytes = serde_json::to_vec(&expected).unwrap();
        fs::write(profile.join("config.json"), &bytes).unwrap();
        fs::set_permissions(profile.join("config.json"), fs::Permissions::from_mode(0o600)).unwrap();
        let state = State::new(&profile);
        let loaded = crate::managed_save_intent::guard_startup(&profile, || {
            state.lease()?.validate()?;
            crate::config::AppConfig::load_from_path(&profile.join("config.json"))
        }).unwrap();
        assert_eq!(loaded, expected);
        assert_eq!(fs::read(profile.join("config.json")).unwrap(), bytes);
        drop(state);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn immediate_relaunch_admits_existing_config_after_previous_owner_exits() {
        let profile = fixture("immediate-relaunch");
        let config_path = profile.join("config.json");
        let mut config = crate::config::AppConfig::default();
        config.first_run = false;
        let bytes = serde_json::to_vec(&config).unwrap();
        fs::write(&config_path, &bytes).unwrap();
        fs::set_permissions(&config_path, fs::Permissions::from_mode(0o600)).unwrap();
        let previous = Lease::acquire(&profile).unwrap();
        let exiting = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(previous);
        });

        let starting = State::new(&profile);
        exiting.join().unwrap();
        let load = |state: &State| {
            crate::managed_save_intent::guard_startup(&profile, || {
                state.lease()?.validate()?;
                crate::config::AppConfig::load_from_path(&config_path)
            })
        };
        let first = load(&starting);
        drop(starting);
        let second = load(&State::new(&profile));
        assert_eq!(fs::read(&config_path).unwrap(), bytes);
        fs::remove_dir_all(profile).unwrap();

        let second = second.expect("a launch after shutdown must load the existing config");
        assert!(crate::should_start_mpd_on_startup(true, &second));
        assert_eq!(first, Ok(second));
    }

    #[test]
    fn first_run_lease_unsafe_profile_never_becomes_first_run() {
        for case in ["file", "symlink", "writable"] {
            let base = fixture(&format!("first-run-refuse-{case}"));
            let profile = base.join("sonante");
            let target = base.join("target");
            fs::DirBuilder::new().mode(0o700).create(&target).unwrap();
            match case {
                "file" => fs::write(&profile, b"preserve").unwrap(),
                "symlink" => std::os::unix::fs::symlink(&target, &profile).unwrap(),
                _ => {
                    fs::DirBuilder::new().mode(0o700).create(&profile).unwrap();
                    fs::set_permissions(&profile, fs::Permissions::from_mode(0o777)).unwrap();
                }
            }
            let state = State::new(&profile);
            assert!(state.lease().is_err());
            let entered = std::cell::Cell::new(false);
            let result = crate::managed_save_intent::guard_startup(&profile, || {
                state.lease()?.validate()?;
                entered.set(true);
                crate::config::AppConfig::load_from_path(&profile.join("config.json"))
            });
            assert!(result.is_err());
            assert!(!entered.get());
            assert!(!target.join(NAME).exists());
            if case=="file" {assert_eq!(fs::read(&profile).unwrap(), b"preserve");}
            if case=="writable" {assert_eq!(fs::metadata(&profile).unwrap().mode() & 0o777, 0o777);}
            drop(state);
            fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn cooperative_child_competitor() {
        if let Some(path) = std::env::var_os("SONANTE_LEASE_TEST_PROFILE") {
            assert!(matches!(Lease::acquire(Path::new(&path)), Err(ref error) if error == BUSY));
            let started = Instant::now();
            let state = State::new(Path::new(&path));
            assert!(started.elapsed() >= STARTUP_LOCK_GRACE);
            assert!(matches!(state.lease(), Err(ref error) if error == BUSY));
            let entered = std::cell::Cell::new(false);
            let result = crate::managed_save_intent::guard_startup(Path::new(&path), || {
                state.lease()?.validate()?;
                entered.set(true);
                Ok(())
            });
            assert!(result.is_err());
            assert!(!entered.get());
        }
    }
    #[test]
    fn two_processes_share_one_profile_lease_and_replacement_is_detected() {
        let path = fixture("two-processes");
        let lease = Lease::acquire(&path).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("profile_lease::tests::cooperative_child_competitor")
            .env("SONANTE_LEASE_TEST_PROFILE", &path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stdout)
        );
        assert!(Lease::acquire(&path).is_err());
        lease.validate().unwrap();
        fs::rename(path.join(NAME), path.join("original-lock")).unwrap();
        fs::write(path.join(NAME), b"").unwrap();
        assert!(lease.validate().is_err());
        drop(lease);
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn unsafe_lock_file_and_symlink_profile_are_refused() {
        for mode in ["symlink", "hardlink"] {
            let path = fixture(mode);
            let lease = Lease::acquire(&path).unwrap();
            drop(lease);
            match mode {
                "symlink" => {
                    fs::rename(path.join(NAME), path.join("original")).unwrap();
                    std::os::unix::fs::symlink("original", path.join(NAME)).unwrap();
                }
                _ => fs::hard_link(path.join(NAME), path.join("extra")).unwrap(),
            };
            assert!(Lease::acquire(&path).is_err());
            fs::remove_dir_all(path).unwrap();
        }
    }
    #[test]
    fn older_or_unreadable_instance_inventory_and_unknown_runtime_refuse_ownership() {
        let path = fixture("legacy-inventory");
        let proc = path.join("proc");
        fs::create_dir(&proc).unwrap();
        let pid = proc.join("1234");
        fs::create_dir(&pid).unwrap();
        fs::write(pid.join("comm"), b"sonante\n").unwrap();
        assert!(inspect_inventory(&proc, 9999).is_err());
        fs::write(pid.join("comm"), b"other-process\n").unwrap();
        assert!(inspect_inventory(&proc, 9999).is_ok());
        fs::remove_file(pid.join("comm")).unwrap();
        assert!(inspect_inventory(&proc, 9999).is_err());
        let socket = path.join("socket");
        assert!(runtime_absent(&socket).is_ok());
        fs::write(&socket, b"unknown runtime marker").unwrap();
        assert!(runtime_absent(&socket).is_err());
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn boot_change_revokes_old_pid_but_same_boot_namespace_change_is_unknown() {
        let old = "00000000-0000-0000-0000-000000000001:pid:[123]";
        assert_eq!(scope_after_reboot(old, old).unwrap(), true);
        assert_eq!(
            scope_after_reboot(old, "00000000-0000-0000-0000-000000000002:pid:[456]").unwrap(),
            false
        );
        assert!(scope_after_reboot(old, "00000000-0000-0000-0000-000000000001:pid:[456]").is_err());
        assert!(scope_after_reboot("unproven", old).is_err());
    }

    fn mode_of(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().mode() & 0o7777
    }

    #[test]
    fn a_775_profile_directory_becomes_0700_and_is_then_admitted() {
        let base = fixture("tighten-775");
        let profile = base.join("sonante");
        fs::create_dir(&profile).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o775)).unwrap();
        fs::write(profile.join("config.json"), b"{}").unwrap();
        fs::set_permissions(profile.join("config.json"), fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(Lease::acquire(&profile).err().as_deref(), Some(UNSAFE), "the strict check still refuses 775");
        assert_eq!(tighten_existing_profile_directory(&profile), Ok(true));
        assert_eq!(mode_of(&profile), 0o700);
        assert_eq!(mode_of(&base), 0o700, "the parent is never touched");
        assert_eq!(mode_of(&profile.join("config.json")), 0o644, "files inside are never touched");
        assert!(Lease::acquire(&profile).is_ok());
    }

    #[test]
    fn every_open_to_others_mode_is_tightened_and_an_intact_0700_is_left_alone() {
        let base = fixture("tighten-modes");
        for mode in [0o750, 0o755, 0o770, 0o777, 0o701] {
            let dir = base.join(format!("d{mode:o}"));
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(tighten_existing_profile_directory(&dir), Ok(true), "{mode:o}");
            assert_eq!(mode_of(&dir), 0o700);
        }
        let intact = base.join("intact");
        fs::create_dir(&intact).unwrap();
        fs::set_permissions(&intact, fs::Permissions::from_mode(0o700)).unwrap();
        let before = fs::metadata(&intact).unwrap();
        assert_eq!(tighten_existing_profile_directory(&intact), Ok(false));
        let after = fs::metadata(&intact).unwrap();
        assert_eq!((before.mode(), before.ctime(), before.ctime_nsec()), (after.mode(), after.ctime(), after.ctime_nsec()), "no chmod, not even ctime");
    }

    #[test]
    fn a_directory_owned_by_someone_else_is_not_changed_and_stays_refused() {
        // /usr is owned by root (or at least not by the test user) and mode 755.
        let usr = Path::new("/usr");
        let owner = fs::metadata(usr).unwrap().uid();
        if owner == unsafe { libc::geteuid() } { return; }
        let before = mode_of(usr);
        assert_eq!(tighten_existing_profile_directory(usr), Ok(false));
        assert_eq!(mode_of(usr), before);
        assert_eq!(Lease::acquire(usr).err().as_deref(), Some(UNSAFE));
    }

    #[test]
    fn a_symlink_is_never_followed_changed_or_admitted() {
        let base = fixture("tighten-symlink");
        let target = base.join("target");
        fs::create_dir(&target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o775)).unwrap();
        let link = base.join("sonante");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(tighten_existing_profile_directory(&link), Ok(false));
        assert_eq!(mode_of(&target), 0o775, "the link target keeps its mode");
        assert_eq!(Lease::acquire(&link).err().as_deref(), Some(UNSAFE));
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    }

    #[test]
    fn a_file_a_missing_path_and_a_dangling_link_are_left_alone() {
        let base = fixture("tighten-other");
        let file = base.join("file");
        fs::write(&file, b"x").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
        assert_eq!(tighten_existing_profile_directory(&file), Ok(false));
        assert_eq!(mode_of(&file), 0o666);
        assert_eq!(tighten_existing_profile_directory(&base.join("missing")), Ok(false));
        assert!(!base.join("missing").exists(), "nothing is created here");
        let dangling = base.join("dangling");
        std::os::unix::fs::symlink(base.join("nowhere"), &dangling).unwrap();
        assert_eq!(tighten_existing_profile_directory(&dangling), Ok(false));
    }

    #[test]
    fn the_startup_path_uses_the_tightening_before_the_lease_and_has_no_panic_for_the_profile() {
        let lib = include_str!("lib.rs");
        let tighten = lib.find("tighten_existing_profile_directory(&profile_directory)").unwrap();
        let state = lib.find("profile_lease::State::new(&profile_directory)").unwrap();
        assert!(tighten < state);
        assert!(!lib.contains("could not prepare Sonante application profile"));
    }

    fn lock_of(profile: &Path) -> std::path::PathBuf {
        profile.join(NAME)
    }

    #[test]
    fn a_lock_with_a_widened_mode_is_set_back_to_0600_and_admitted() {
        for mode in [0o664u32, 0o644, 0o666, 0o640, 0o660, 0o755, 0o4600] {
            let profile = fixture(&format!("lock-{mode:o}"));
            drop(Lease::acquire(&profile).unwrap());
            fs::set_permissions(lock_of(&profile), fs::Permissions::from_mode(mode)).unwrap();
            let lease = Lease::acquire(&profile).unwrap_or_else(|error| panic!("{mode:o}: {error}"));
            assert_eq!(mode_of(&lock_of(&profile)), 0o600, "{mode:o}");
            lease.validate().unwrap();
            drop(lease);
            fs::remove_dir_all(profile).unwrap();
        }
    }

    #[test]
    fn a_lock_without_the_owner_write_bit_is_still_refused_as_before() {
        // It cannot be opened for writing, so there is no descriptor to change: the old refusal stays.
        for mode in [0o400u32, 0o000] {
            let profile = fixture(&format!("lock-readonly-{mode:o}"));
            drop(Lease::acquire(&profile).unwrap());
            fs::set_permissions(lock_of(&profile), fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(Lease::acquire(&profile).err().as_deref(), Some(UNSAFE), "{mode:o}");
            assert_eq!(mode_of(&lock_of(&profile)), mode);
            fs::remove_dir_all(profile).unwrap();
        }
    }

    #[test]
    fn a_lock_that_is_already_0600_is_not_changed() {
        let profile = fixture("lock-intact");
        drop(Lease::acquire(&profile).unwrap());
        let before = fs::symlink_metadata(lock_of(&profile)).unwrap();
        let lease = Lease::acquire(&profile).unwrap();
        let after = fs::symlink_metadata(lock_of(&profile)).unwrap();
        assert_eq!((after.mode() & 0o7777, after.ino(), after.ctime(), after.ctime_nsec()), (0o600, before.ino(), before.ctime(), before.ctime_nsec()));
        drop(lease);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_widened_lock_that_is_a_link_another_kind_or_has_two_links_stays_refused_and_untouched() {
        // A symbolic link, even to a file we own with a widened mode: never followed, never changed.
        let profile = fixture("lock-link");
        fs::write(profile.join("target"), b"x").unwrap();
        fs::set_permissions(profile.join("target"), fs::Permissions::from_mode(0o666)).unwrap();
        std::os::unix::fs::symlink("target", lock_of(&profile)).unwrap();
        assert!(Lease::acquire(&profile).is_err());
        assert_eq!(mode_of(&profile.join("target")), 0o666, "the link target was not changed");
        assert!(fs::symlink_metadata(lock_of(&profile)).unwrap().file_type().is_symlink());
        fs::remove_dir_all(profile).unwrap();
        // A second hard link: refused, mode left as found.
        let profile = fixture("lock-hardlink");
        drop(Lease::acquire(&profile).unwrap());
        fs::set_permissions(lock_of(&profile), fs::Permissions::from_mode(0o664)).unwrap();
        fs::hard_link(lock_of(&profile), profile.join("extra")).unwrap();
        assert!(Lease::acquire(&profile).is_err());
        assert_eq!(mode_of(&lock_of(&profile)), 0o664);
        fs::remove_dir_all(profile).unwrap();
        // A directory where the lock should be: refused, not changed.
        let profile = fixture("lock-directory");
        fs::create_dir(lock_of(&profile)).unwrap();
        fs::set_permissions(lock_of(&profile), fs::Permissions::from_mode(0o775)).unwrap();
        assert!(Lease::acquire(&profile).is_err());
        assert_eq!(mode_of(&lock_of(&profile)), 0o775);
        fs::remove_dir_all(profile).unwrap();
        // A named pipe: refused, not changed.
        let profile = fixture("lock-fifo");
        let path = std::ffi::CString::new(lock_of(&profile).to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o666) }, 0);
        fs::set_permissions(lock_of(&profile), fs::Permissions::from_mode(0o666)).unwrap();
        assert!(Lease::acquire(&profile).is_err());
        assert_eq!(mode_of(&lock_of(&profile)), 0o666);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_lock_owned_by_someone_else_is_refused_by_the_ownership_test_that_gates_the_change() {
        // Changing the owner needs root, so the gate is checked on the same expression the code uses:
        // only `uid == geteuid()` reaches the fchmod. A file of ours qualifies, a foreign uid does not.
        let profile = fixture("lock-owner");
        drop(Lease::acquire(&profile).unwrap());
        let ours = fs::symlink_metadata(lock_of(&profile)).unwrap();
        assert_eq!(ours.uid(), unsafe { libc::geteuid() });
        let source = include_str!("profile_lease.rs");
        let gate = source.find("&& m.uid() == unsafe { libc::geteuid() }\n            && m.mode() & 0o7777 != 0o600").unwrap();
        assert!(source[gate..].find("set_permissions(fs::Permissions::from_mode(0o600))").unwrap() < 200);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_profile_copied_without_p_under_umask_002_is_admitted_with_both_fixes() {
        // 775 folder and 664 lock: what `cp -r` or an archive tool leaves under umask 002.
        let base = fixture("copied-002");
        let profile = base.join("sonante");
        fs::create_dir(&profile).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o775)).unwrap();
        fs::write(lock_of(&profile), b"").unwrap();
        fs::set_permissions(lock_of(&profile), fs::Permissions::from_mode(0o664)).unwrap();
        assert_eq!(tighten_existing_profile_directory(&profile), Ok(true));
        let lease = Lease::acquire(&profile).unwrap();
        assert_eq!((mode_of(&profile), mode_of(&lock_of(&profile))), (0o700, 0o600));
        drop(lease);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn releasing_the_lease_lets_a_second_opener_in_before_any_window_is_shown() {
        let profile = fixture("release-order");
        let state = State::new(&profile);
        assert_eq!(Lease::acquire(&profile).err().as_deref(), Some(BUSY), "held while the first one runs");
        let mut order = Vec::new();
        show_failure_after_release(Some(&state), || {
            // This is the moment the window would be on screen: a second Sonante must be admitted now.
            order.push(if Lease::acquire(&profile).is_ok() { "admitted" } else { "busy" });
        });
        assert_eq!(order, ["admitted"]);
        assert!(state.lease().is_err(), "the first owner no longer holds anything");
        // Without an owner (the busy case itself) the window is shown as before.
        let mut shown = false;
        show_failure_after_release(None, || shown = true);
        assert!(shown);
        fs::remove_dir_all(profile).unwrap();
    }
}
