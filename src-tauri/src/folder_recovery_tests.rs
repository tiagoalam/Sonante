use super::*;
use crate::local_media::mirror;
use std::fs;
use std::os::unix::fs::PermissionsExt;

struct Fixture(tempfile::TempDir);
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        Self(dir)
    }
    fn path(&self, name: &str) -> PathBuf { fs::canonicalize(self.0.path()).unwrap().join(name) }
    fn library(&self) -> PathBuf { self.path("library") }
    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.path(name);
        fs::create_dir_all(folder.join("Album")).unwrap();
        fs::write(folder.join("Album/track.wav"), name).unwrap();
        folder
    }
    /// The managed v2 generation a current profile has.
    fn publish(&self, folders: &[PathBuf]) {
        let staging = self.path("library.next");
        let mirror::ManagedGenerationPreparation::Prepared(prepared) =
            mirror::prepare_managed_generation(&self.library(), &staging, folders, "test-one").unwrap() else { panic!("prepared") };
        mirror::publish_prepared_managed_generation(&self.library(), &prepared).unwrap().cleanup_previous().unwrap();
    }
    fn recreate(&self, name: &str) -> PathBuf {
        fs::rename(self.path(name), self.path(&format!("old-{name}"))).unwrap();
        self.folder(name)
    }
}
fn known(_: &Path) -> Vec<PathBuf> { vec![PathBuf::from("Album/track.wav")] }
fn here(_: &Path) -> bool { true }
fn text(path: &Path) -> String { path.to_str().unwrap().to_string() }

#[test]
fn the_cause_is_named_and_the_current_folder_is_offered_only_when_it_holds_known_music() {
    let f = Fixture::new();
    let (music, other) = (f.folder("Music"), f.folder("Other"));
    f.publish(&[music.clone(), other.clone()]);
    let folders = vec![text(&music), text(&other)];
    let one = |known: Known, mounted: Mounted| {
        let mut found = diagnose(&f.library(), &folders, known, mounted);
        assert!(found.len() <= 1, "{found:?}");
        found.pop()
    };
    assert_eq!(one(&known, &here), None);
    f.recreate("Music");
    let changed = one(&known, &here).unwrap();
    assert_eq!((changed.cause, changed.refusal, changed.can_use_current), (Cause::Changed, None, true));
    assert_eq!(changed.folder, folders[0]);
    assert_eq!(one(&|_| vec![PathBuf::from("Album/gone.wav")], &here).unwrap().refusal, Some(Refusal::NoKnownFiles));
    assert_eq!(one(&|_| Vec::new(), &here).unwrap().refusal, Some(Refusal::NoKnownFiles));
    let away = |path: &Path| path != music;
    assert_eq!(one(&known, &away).unwrap().cause, Cause::NotMounted);
    assert!(use_current(&f.library(), &folders[0], &known, &away).is_err());
    fs::remove_dir_all(music.join("Album")).unwrap();
    assert_eq!(one(&known, &here).unwrap().refusal, Some(Refusal::Empty));
    fs::set_permissions(&music, fs::Permissions::from_mode(0)).unwrap();
    let unreadable = one(&known, &here).unwrap().cause;
    fs::set_permissions(&music, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(unreadable, Cause::Unreadable);
    fs::remove_dir(&music).unwrap();
    assert_eq!(one(&known, &here).unwrap().cause, Cause::Missing);
    assert_eq!(use_current(&f.library(), &folders[1], &known, &here).unwrap_err(), "FOLDER_ACTION_REFUSED:no_problem");
}

#[test]
fn using_the_current_folder_keeps_ids_and_library_for_one_folder_and_for_one_of_two() {
    for count in [1, 2] {
        let f = Fixture::new();
        let folders = (0..count).map(|i| f.folder(&format!("Music{i}"))).collect::<Vec<_>>();
        f.publish(&folders);
        let manifest = mirror::read_manifest(&f.library()).unwrap();
        let configured = folders.iter().map(|p| text(p)).collect::<Vec<_>>();
        f.recreate("Music0");
        assert!(crate::local_media::resolve_local_sources(&f.library(), &configured).is_err());
        use_current(&f.library(), &configured[0], &known, &here).unwrap();
        assert!(crate::local_media::resolve_local_sources(&f.library(), &configured).is_ok());
        assert_eq!(mirror::read_manifest(&f.library()).unwrap(), manifest);
        assert!(diagnose(&f.library(), &configured, &known, &here).is_empty());
    }
}

#[test]
fn a_legacy_library_is_diagnosed_and_adopted_the_same_way() {
    let f = Fixture::new();
    let music = f.folder("Music");
    fs::create_dir(f.library()).unwrap();
    std::os::unix::fs::symlink(&music, f.library().join("Music")).unwrap();
    let (current, _) = mirror::identity_sources(&f.library()).unwrap();
    crate::source_identity::reserve(&f.library(), &[music.clone()], &current, None).unwrap();
    f.recreate("Music");
    let folders = vec![text(&music)];
    assert_eq!(diagnose(&f.library(), &folders, &known, &here)[0].cause, Cause::Changed);
    use_current(&f.library(), &folders[0], &known, &here).unwrap();
    assert!(crate::local_media::resolve_local_sources(&f.library(), &folders).is_ok());
    assert!(mirror::remove_source_offline(&f.library(), &f.path("library.removal"), &music, "none").unwrap().is_none(),
        "a legacy library is reconciled by the engine start itself");
}

#[test]
fn a_folder_is_removed_from_the_engine_library_without_opening_any_music_folder() {
    let f = Fixture::new();
    let (music, other) = (f.folder("Music"), f.folder("Other"));
    f.publish(&[music.clone(), other.clone()]);
    // Both folders are in trouble: removing one must not depend on the other.
    f.recreate("Other");
    fs::rename(&music, f.path("unplugged")).unwrap();
    let staging = f.path("library.removal");
    let publication = mirror::remove_source_offline(&f.library(), &staging, &music, "removed-one").unwrap().unwrap();
    publication.rollback().unwrap();
    assert_eq!(mirror::read_manifest(&f.library()).unwrap().sources.len(), 2);
    mirror::cleanup_managed_generation(&staging).unwrap();
    let publication = mirror::remove_source_offline(&f.library(), &staging, &music, "removed-two").unwrap().unwrap();
    publication.cleanup_previous().unwrap();
    let manifest = mirror::read_manifest(&f.library()).unwrap();
    assert_eq!(manifest.sources.values().collect::<Vec<_>>(), [&other]);
    let id = manifest.sources.keys().next().unwrap();
    assert!(fs::symlink_metadata(f.library().join(id).join("Album/track.wav")).unwrap().file_type().is_symlink());
    assert!(!staging.exists());
    assert_eq!(fs::read_to_string(f.path("unplugged/Album/track.wav")).unwrap(), "Music");
    use_current(&f.library(), &text(&other), &known, &here).unwrap();
    assert!(crate::local_media::resolve_local_sources(&f.library(), &[text(&other)]).is_ok());
}

#[test]
fn the_only_folder_of_a_managed_library_can_be_removed_and_added_back() {
    let f = Fixture::new();
    let music = f.folder("Music");
    f.publish(&[music.clone()]);
    mirror::remove_source_offline(&f.library(), &f.path("library.removal"), &music, "removed-only").unwrap().unwrap()
        .cleanup_previous().unwrap();
    assert!(mirror::read_manifest(&f.library()).unwrap().sources.is_empty());
    assert!(crate::local_media::resolve_local_sources(&f.library(), &[]).is_ok(), "the empty library opens");
    f.publish(&[music.clone()]);
    assert!(crate::local_media::resolve_local_sources(&f.library(), &[text(&music)]).is_ok());
    let manifest = mirror::read_manifest(&f.library()).unwrap();
    let (id, root) = manifest.sources.iter().next().unwrap();
    assert_eq!(root, &music);
    assert!(fs::symlink_metadata(f.library().join(id).join("Album/track.wav")).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(music.join("Album/track.wav")).unwrap(), "Music");
}

#[test]
fn only_the_removed_folders_own_queue_entries_are_taken_out() {
    let removed = RemovedFolder {
        root: "/music".into(), catalog_source: Some(3), engine_id: Some("Music".into()), remaining: vec!["/music/kept".into()],
    };
    let local = |uri: &str| TrackMetadata {
        title: "t".into(), artist: "a".into(), album: "b".into(), thumb: None, plex_image: None,
        media_locator: Some(MediaLocator::Local { uri: uri.into() }), uri: uri.into(), duration: None,
    };
    let sqlite = |source: i64| format!("sqlite-track://{source}/YS5mbGFj");
    for uri in [sqlite(3).as_str(), "Music/a.flac", "/music/a.flac", "file:///music/b.flac"] {
        assert!(removed.owns(&local(uri)), "{uri}");
    }
    for uri in [sqlite(4).as_str(), "Music2/a.flac", "/music2/a.flac", "/music/kept/a.flac", "http://host/Music/a.flac"] {
        assert!(!removed.owns(&local(uri)), "{uri}");
    }
}

#[test]
fn the_phone_reads_the_last_result_while_one_slow_check_runs_apart() {
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let passed = Arc::new(Mutex::new(0));
    let clock = passed.clone();
    let after = |seconds| *passed.lock().unwrap() = seconds;
    let watch = Arc::new(Watch::with_clock(move || start + Duration::from_secs(*clock.lock().unwrap())));
    let problem = |folder: &str| FolderProblem { folder: folder.into(), cause: Cause::Missing, refusal: None, can_use_current: false };
    // Every check waits to be told what it found, like a large network folder.
    let (started, starts) = mpsc::channel::<mpsc::Sender<Vec<FolderProblem>>>();
    let read = || {
        let started = started.clone();
        watch.read(move || {
            let (answer, found) = mpsc::channel();
            started.send(answer).unwrap();
            found.recv().unwrap()
        })
    };
    let next = || starts.recv_timeout(Duration::from_secs(5)).expect("a check starts");
    let none_starts = || assert!(starts.recv_timeout(Duration::from_millis(50)).is_err(), "no other check");
    let finish = |answer: mpsc::Sender<Vec<FolderProblem>>, found| {
        answer.send(found).unwrap();
        for _ in 0..5_000 {
            if !watch.busy() { return; }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the check did not finish");
    };

    assert!(read().is_empty(), "answered before the check ends");
    let first = next();
    after(120);
    assert!(read().is_empty());
    none_starts();
    finish(first, vec![problem("/a")]);
    // Thirty seconds from the end of the check, not from its start.
    after(149);
    assert_eq!(read(), vec![problem("/a")]);
    none_starts();
    after(150);
    assert_eq!(read(), vec![problem("/a")]);
    let second = next();

    // An action ends while that check is still running: what it finds is old.
    watch.acted();
    assert!(read().is_empty());
    none_starts();
    finish(second, vec![problem("/a")]);
    assert!(read().is_empty());
    let third = next();
    finish(third, vec![problem("/b")]);
    assert_eq!(read(), vec![problem("/b")]);
    none_starts();
    // With no check running, an action makes the next reading start one at once.
    watch.acted();
    assert!(read().is_empty());
    finish(next(), Vec::new());
}
