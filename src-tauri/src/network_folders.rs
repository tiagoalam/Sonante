//! Sonante opened by the session may be there before the network. Only then, and only for music
//! folders on network mounts, the audio engine waits for them: a disk that is unplugged or a
//! folder that was deleted never holds the opening. The window is already there meanwhile.
use sonante_sqlite_catalog::mounts;
use std::{path::PathBuf, sync::atomic::{AtomicBool, Ordering}, time::Duration};
use tauri::Emitter;

pub(crate) const LIMIT: Duration = Duration::from_secs(120);
const TURN: Duration = Duration::from_secs(1);
pub(crate) const EVENT: &str = "network-folders-missing";

/// The limit passed and a folder did not come. Told on the PC and on the phone.
#[derive(Default)]
pub(crate) struct State(AtomicBool);
impl State {
    pub(crate) fn missing(&self) -> bool { self.0.load(Ordering::Acquire) }
}
pub(crate) fn tell(app: &tauri::AppHandle, missing: bool) {
    use tauri::Manager;
    app.state::<State>().0.store(missing, Ordering::Release);
    let _ = app.emit(EVENT, missing);
}
#[tauri::command]
pub(crate) fn network_folders_missing(state: tauri::State<'_, State>) -> bool { state.missing() }

pub(crate) fn away(folders: &[PathBuf]) -> bool { !mounts::missing(folders).is_empty() }

/// Asks for the mounts. How often they are really asked is decided by `mounts`.
pub(crate) fn ask(folders: &[PathBuf]) {
    for folder in folders { if mounts::asleep(folder) { mounts::admit(folder); } }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome { Arrived, Expired, Cancelled }

pub(crate) fn wait(limit: Duration, mut now: impl FnMut() -> Duration, mut cancelled: impl FnMut() -> bool,
    mut away: impl FnMut() -> bool, mut ask: impl FnMut(), mut sleep: impl FnMut(Duration)) -> Outcome {
    loop {
        if cancelled() { return Outcome::Cancelled; }
        if !away() { return Outcome::Arrived; }
        if now() >= limit { return Outcome::Expired; }
        ask();
        if !away() { return Outcome::Arrived; }
        sleep(TURN);
    }
}

/// After the limit: whether the notice can go. `whole` says if the engine has every folder, and is
/// None while no engine runs, because its own retry may still start it.
pub(crate) fn settle(mut cancelled: impl FnMut() -> bool, mut away: impl FnMut() -> bool,
    mut whole: impl FnMut() -> Option<bool>, mut sleep: impl FnMut(Duration)) -> bool {
    loop {
        if cancelled() { return false; }
        if !away() { if let Some(whole) = whole() { return whole; } }
        sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn case(comes_at: u64, closes_at: u64) -> (Outcome, u64) {
        let clock = Cell::new(0);
        let outcome = wait(LIMIT, || Duration::from_secs(clock.get()), || clock.get() >= closes_at,
            || clock.get() < comes_at, || {}, |turn| clock.set(clock.get() + turn.as_secs()));
        (outcome, clock.get())
    }

    #[test]
    fn it_waits_until_the_folders_come_and_never_longer_than_two_minutes() {
        assert_eq!(case(0, 999), (Outcome::Arrived, 0));
        assert_eq!(case(13, 999), (Outcome::Arrived, 13));
        assert_eq!(case(999, 999), (Outcome::Expired, 120));
        assert_eq!(case(999, 5), (Outcome::Cancelled, 5));
    }

    #[test]
    fn the_notice_goes_only_when_the_engine_has_every_folder() {
        let case = |back_at: u64, engine_at: u64, whole: bool, closes_at: u64| {
            let clock = Cell::new(0);
            let gone = settle(|| clock.get() >= closes_at, || clock.get() < back_at,
                || (clock.get() >= engine_at).then_some(whole), |turn| clock.set(clock.get() + turn.as_secs()));
            (gone, clock.get())
        };
        assert_eq!(case(20, 0, true, 999), (true, 20));
        assert_eq!(case(20, 50, true, 999), (true, 50), "the engine comes back after the folder");
        assert_eq!(case(20, 0, false, 999), (false, 20), "an engine opened without the folder needs a reopening");
        assert_eq!(case(999, 0, true, 30), (false, 30));
    }

    #[test]
    fn only_a_network_mount_that_is_not_there_is_waited_for() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        let (nas, disk) = (root.join("nas"), root.join("disk"));
        for folder in [&nas, &disk] { std::fs::create_dir(folder).unwrap(); }
        let deleted = root.join("deleted");
        assert!(!away(&[disk.clone(), deleted.clone(), nas.clone()]), "empty, deleted and local folders do not hold the opening");
        let sleeping = mounts::SleepingFolder::new(&nas, true);
        assert!(away(&[disk, deleted, nas.join("Music")]));
        drop(sleeping);
        assert!(!away(&[nas.join("Music")]));
    }

    /// What the reader, the queue, the views and the covers do at the opening: all of them pass
    /// by the same door, so a sleeping folder is never touched while there is no network.
    #[test]
    fn a_queue_of_a_sleeping_folder_is_unavailable_at_once_and_comes_back_with_it() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        let nas = root.join("nas");
        std::fs::create_dir_all(nas.join("album")).unwrap();
        std::fs::write(nas.join("album/01.wav"), crate::sqlite_library::synthetic_wav_for_tests("T")).unwrap();
        let library = crate::SqliteLibraryState::open(root.join("catalog.sqlite3")).unwrap();
        library.add_source_for_tests(&nas);
        let source = library.source_roots().unwrap();
        assert_eq!(source, [nas.clone()]);
        use base64::Engine;
        let uri = format!("sqlite-track://1/{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("album/01.wav"));
        assert!(library.resolve_playback_locator(&uri).is_ok());
        let sleeping = mounts::SleepingFolder::new(&nas, true);
        let started = std::time::Instant::now();
        for _ in 0..12 { assert_eq!(library.resolve_playback_locator(&uri).unwrap_err(), "SQLITE_TRACK_UNAVAILABLE_OR_CHANGED"); }
        assert!(library.playback_locator_source_unavailable(&uri) && !library.playback_locator_file_missing(&uri));
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(sleeping);
        assert!(library.resolve_playback_locator(&uri).is_ok(), "no reopening is needed for the library");
    }

    /// Only in the machine of scripts/dev/automount_vm.sh, with a real systemd automount: every
    /// reader of the opening insists at once, without network and then with a server that is off.
    #[test]
    #[ignore = "needs scripts/dev/automount_vm.sh"]
    fn a_real_automount_outlives_an_opening_without_network() {
        let nas = PathBuf::from("/mnt/nas");
        let (up, folder) = (std::path::Path::new("/run/net-up"), nas.join("Music"));
        let run = |command: &str| assert!(std::process::Command::new("sh").args(["-c", command]).status().unwrap().success(), "{command}");
        let state = || String::from_utf8(std::process::Command::new("systemctl").args(["show", "-P", "Result", "mnt-nas.automount"]).output().unwrap().stdout).unwrap();
        std::fs::write(up, "").unwrap();
        std::fs::create_dir_all(folder.join("album")).unwrap();
        for index in 0..12 { std::fs::write(folder.join(format!("album/{index:02}.wav")), crate::sqlite_library::synthetic_wav_for_tests("T")).unwrap(); }
        let library = crate::SqliteLibraryState::open("/run/catalog.sqlite3").unwrap();
        library.add_source_for_tests(&folder);
        use base64::Engine;
        let uri = |index: usize| format!("sqlite-track://1/{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("album/{index:02}.wav")));
        run("umount /mnt/nas && rm /run/net-up");
        let insist = |time: Duration| std::thread::scope(|scope| {
            let until = std::time::Instant::now() + time;
            for reader in 0..4 {
                let (library, folder, uri) = (&library, &folder, &uri);
                scope.spawn(move || while std::time::Instant::now() < until {
                    match reader {
                        0 => for index in 0..12 { assert!(library.resolve_playback_locator(&uri(index)).is_err()); },
                        1 => assert!(crate::local_media::mirror::canonical_configured_roots(std::slice::from_ref(folder)).is_err()),
                        2 => assert!(library.playback_locator_source_unavailable(&uri(0))),
                        _ => ask(std::slice::from_ref(folder)),
                    }
                    std::thread::sleep(Duration::from_millis(20));
                });
            }
        });
        assert!(away(std::slice::from_ref(&folder)));
        insist(Duration::from_secs(3));
        assert_eq!(state().trim(), "success", "without network");
        println!("COUNT without-network");
        run("journalctl --sync; journalctl -b --no-pager | grep -c 'Got automount request for /mnt/nas'");
        run("modprobe dummy && ip link add test0 type dummy && ip address add 192.0.2.1/24 dev test0 && ip link set test0 up");
        insist(Duration::from_secs(22));
        assert_eq!(state().trim(), "success", "with the server off");
        println!("COUNT server-off");
        run("journalctl --sync; journalctl -b --no-pager | grep -c 'Got automount request for /mnt/nas'");
        let started = std::time::Instant::now();
        let arrival = std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(3)); std::fs::write("/run/net-up", "").unwrap(); });
        let outcome = wait(LIMIT, || started.elapsed(), || false, || away(std::slice::from_ref(&folder)), || ask(std::slice::from_ref(&folder)), std::thread::sleep);
        arrival.join().unwrap();
        println!("COUNT arrived-after {:?}", started.elapsed());
        assert_eq!(outcome, Outcome::Arrived);
        for index in 0..12 { assert!(library.resolve_playback_locator(&uri(index)).is_ok()); }
    }
}
