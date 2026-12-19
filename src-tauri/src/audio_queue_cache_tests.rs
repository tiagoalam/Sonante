// AUDIO-RELIABILITY-04B: a queue cache that cannot be proven must never be read as
// an empty queue and then overwritten. Synthetic fixtures only: the cache path is a
// private per-test temp directory (see get_queue_cache_path under cfg(test)).
use super::*;
use std::fs;

fn track(uri: &str, title: &str) -> TrackMetadata {
    TrackMetadata { title: title.into(), artist: "Fixture".into(), album: "Fixture".into(), thumb: None, plex_image: None,
        media_locator: None, uri: uri.into(), duration: Some(120.0) }
}

/// Owns the per-test cache directory and removes it afterwards.
struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let path = get_queue_cache_path().unwrap();
        let dir = path.parent().unwrap().to_path_buf();
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn cache(&self) -> PathBuf { self.0.join("queue_cache.json") }
    fn write(&self, bytes: &[u8]) {
        crate::persistence::atomic_write_private(&self.cache(), bytes, "queue_cache.json").unwrap();
    }
    /// Every regular file in the profile directory holding exactly these bytes.
    fn copies_of(&self, bytes: &[u8]) -> usize {
        fs::read_dir(&self.0).unwrap().flatten()
            .filter(|entry| entry.file_type().map(|kind| kind.is_file()).unwrap_or(false))
            .filter(|entry| fs::read(entry.path()).map(|found| found == bytes).unwrap_or(false))
            .count()
    }
}
impl Drop for Profile { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn engine() -> AudioEngine { AudioEngine::new("/no-test-mpd", "/no-test-music") }

fn valid_queue() -> (Vec<TrackMetadata>, Vec<u8>) {
    // Order and duplicates are identity.
    let queue = vec![track("a.flac", "A"), track("b.flac", "B"), track("a.flac", "A")];
    let bytes = AudioEngine::encode_queue_cache_with_resume(&queue, None).unwrap();
    (queue, bytes)
}

fn damaged_payloads() -> Vec<(&'static str, Vec<u8>)> {
    let (_, valid) = valid_queue();
    vec![
        ("truncated", valid[..valid.len() / 2].to_vec()),
        ("garbage", b"\x00\x01not json at all".to_vec()),
        ("unsupported version", br#"{"version":99,"tracks":[]}"#.to_vec()),
        ("wrong shape", br#"{"version":2,"tracks":"nope"}"#.to_vec()),
        ("legacy corrupted", b"[{\"title\":".to_vec()),
        ("blank", b"   \n".to_vec()),
    ]
}

#[test]
fn absence_without_evidence_is_a_legitimate_empty_queue_and_creates_nothing() {
    let profile = Profile::new();
    let engine = engine();
    assert!(engine.queue.is_empty());
    assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
    assert!(!profile.cache().exists(), "a fresh installation gets no cache from a read");
}

#[test]
fn a_proven_empty_queue_is_ready_and_left_byte_for_byte() {
    let profile = Profile::new();
    let bytes = br#"{"version":2,"tracks":[]}"#.to_vec();
    profile.write(&bytes);
    let engine = engine();
    assert!(engine.queue.is_empty());
    assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
    assert_eq!(fs::read(profile.cache()).unwrap(), bytes);
}

#[test]
fn a_valid_queue_with_duplicates_is_restored_in_order_and_pending() {
    let profile = Profile::new();
    let (queue, bytes) = valid_queue();
    profile.write(&bytes);
    let engine = engine();
    assert_eq!(engine.queue.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["a.flac", "b.flac", "a.flac"]);
    assert_eq!(engine.queue.len(), queue.len());
    assert_eq!(engine.startup_restore, StartupQueueRestore::Pending);
    assert_eq!(fs::read(profile.cache()).unwrap(), bytes);
}

#[test]
fn a_damaged_cache_is_preserved_before_anything_can_replace_it() {
    for (label, bytes) in damaged_payloads() {
        let profile = Profile::new();
        profile.write(&bytes);
        let mut engine = engine();
        // It is never presented as a coherent restored queue.
        assert!(engine.queue.is_empty(), "{label}");
        assert!(engine.startup_restore != StartupQueueRestore::Pending, "{label}");
        // The user keeps working: a normal edit persists the new queue...
        if engine.startup_restore == StartupQueueRestore::Ready {
            engine.queue = vec![track("new.flac", "New")];
            engine.save_queue_cache().unwrap();
        }
        // ...and the damaged bytes are still recoverable from a preserved copy.
        assert!(profile.copies_of(&bytes) >= 1, "{label}: the previous bytes were lost");
    }
}

#[test]
fn preserving_a_damaged_cache_is_idempotent_across_restarts() {
    let profile = Profile::new();
    let (_, valid) = valid_queue();
    let bytes = valid[..valid.len() / 3].to_vec();
    profile.write(&bytes);
    for _ in 0..4 { drop(engine()); }
    assert_eq!(profile.copies_of(&bytes), 2, "the cache itself plus exactly one preserved copy");
}

#[test]
fn distinct_damaged_generations_are_each_preserved_and_exhaustion_fails_closed() {
    let profile = Profile::new();
    let mut seen = Vec::new();
    for generation in 0..QUEUE_CACHE_QUARANTINE_SLOTS {
        let bytes = format!("damaged generation {generation}").into_bytes();
        profile.write(&bytes);
        let engine = engine();
        assert_eq!(engine.startup_restore, StartupQueueRestore::Ready, "slot {generation}");
        seen.push(bytes);
    }
    for bytes in &seen { assert!(profile.copies_of(bytes) >= 1); }
    // No slot left: nothing may be started that could replace the unprovable data.
    let last = b"one generation too many".to_vec();
    profile.write(&last);
    let engine = engine();
    assert_eq!(engine.startup_restore, StartupQueueRestore::CacheUnreadable);
    assert_eq!(engine.save_queue_cache().unwrap_err(), "PLAYBACK_QUEUE_CACHE_UNPROVEN");
    assert_eq!(fs::read(profile.cache()).unwrap(), last);
    for bytes in &seen { assert!(profile.copies_of(bytes) >= 1, "earlier copies are never evicted"); }
}

#[test]
fn an_inaccessible_cache_is_not_an_empty_queue_and_is_never_written() {
    let profile = Profile::new();
    // A directory where the file belongs: the entry exists but cannot be read.
    fs::create_dir_all(profile.cache()).unwrap();
    fs::write(profile.cache().join("sentinel"), b"preserved").unwrap();
    let mut engine = engine();
    assert_eq!(engine.startup_restore, StartupQueueRestore::CacheUnreadable);
    assert!(engine.queue.is_empty());
    assert!(!engine.startup_queue_pending());
    assert!(engine.ensure_startup_queue_ready().unwrap_err().starts_with("AUDIO_QUEUE_CACHE_UNPROVEN"));
    assert_eq!(engine.save_queue_cache().unwrap_err(), "PLAYBACK_QUEUE_CACHE_UNPROVEN");
    assert!(engine.reserve_queue_structure().is_none(), "no structural edit while the queue is unproven");
    assert_eq!(fs::read(profile.cache().join("sentinel")).unwrap(), b"preserved");
}

#[test]
fn a_transient_failure_is_retried_and_never_blocks_a_legitimate_attempt() {
    let profile = Profile::new();
    fs::create_dir_all(profile.cache()).unwrap();
    let mut engine = engine();
    assert_eq!(engine.startup_restore, StartupQueueRestore::CacheUnreadable);
    // Still inaccessible: the retry stays protected rather than inventing a queue.
    engine.retry_startup_queue_restore();
    assert_eq!(engine.startup_restore, StartupQueueRestore::CacheUnreadable);
    // The access problem is gone and the cache is now provable.
    fs::remove_dir_all(profile.cache()).unwrap();
    let (_, bytes) = valid_queue();
    profile.write(&bytes);
    engine.retry_startup_queue_restore();
    assert_eq!(engine.startup_restore, StartupQueueRestore::Pending);
    assert_eq!(engine.queue.len(), 3);
    assert_eq!(fs::read(profile.cache()).unwrap(), bytes);
}

#[test]
fn an_inaccessible_cache_that_disappears_is_a_legitimate_absence() {
    let profile = Profile::new();
    fs::create_dir_all(profile.cache()).unwrap();
    let mut engine = engine();
    assert_eq!(engine.startup_restore, StartupQueueRestore::CacheUnreadable);
    fs::remove_dir_all(profile.cache()).unwrap();
    engine.retry_startup_queue_restore();
    assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
}

#[test]
fn an_unproven_queue_cannot_be_declared_engine_unavailable_or_ready_by_recovery() {
    let profile = Profile::new();
    fs::create_dir_all(profile.cache()).unwrap();
    let mut engine = engine();
    assert!(!engine.declare_engine_unavailable(), "recovery must not launder an unproven queue");
    engine.fail_startup_queue_restore_engine_absent();
    assert_eq!(engine.startup_restore, StartupQueueRestore::CacheUnreadable);
    engine.confirm_engine_recovered();
    assert_eq!(engine.startup_restore, StartupQueueRestore::CacheUnreadable);
}

#[test]
fn a_preserved_copy_outlives_the_cache_it_came_from() {
    let profile = Profile::new();
    let (_, bytes) = valid_queue();
    let half = bytes[..bytes.len() / 2].to_vec();
    profile.write(&half);
    drop(engine()); // preserves a copy
    fs::remove_file(profile.cache()).unwrap();
    let engine = engine();
    assert_eq!(engine.startup_restore, StartupQueueRestore::Ready);
    assert_eq!(profile.copies_of(&half), 1);
}

#[test]
fn the_legacy_array_cache_is_still_migrated_losslessly() {
    let profile = Profile::new();
    let (queue, _) = valid_queue();
    profile.write(&serde_json::to_vec(&queue).unwrap());
    let engine = engine();
    assert_eq!(engine.queue.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["a.flac", "b.flac", "a.flac"]);
    assert_eq!(engine.startup_restore, StartupQueueRestore::Pending);
}

#[test]
fn an_unproven_queue_is_refused_by_every_consumer_instead_of_being_projected_as_empty() {
    let profile = Profile::new();
    fs::create_dir_all(profile.cache()).unwrap();
    let mut engine = engine();
    // Playback, queue edits and the Remote queue projection share these guards.
    assert!(engine.play_index(0, false).unwrap_err().starts_with("AUDIO_QUEUE_CACHE_UNPROVEN"));
    assert!(engine.queue_edit_snapshot().unwrap_err().starts_with("AUDIO_QUEUE_CACHE_UNPROVEN"));
    assert!(engine.ensure_startup_queue_ready().is_err());
    assert!(engine.queue_coherent, "unproven is not the same as an uncertain queue");
}

#[test]
fn a_preserved_damaged_cache_raises_the_notice_that_the_previous_queue_was_not_restored() {
    let profile = Profile::new();
    profile.write(b"{\"version\":2,\"tracks\":[");
    drop(engine());
    // The wording the interface shows says "not restored, copy preserved", never "discarded":
    // the notice exists only together with a secured copy.
    assert!(queue_cache_preserved_notice());
    assert_eq!(profile.copies_of(b"{\"version\":2,\"tracks\":["), 2);
}
