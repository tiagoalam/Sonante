//! Bounded, source-typed listening history. No artwork, catalog or MPD reads.
use crate::audio::{CurrentMedia, MediaLocator, PlaybackStatus, TrackMetadata};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender, TrySendError},
        Mutex,
    },
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
const LIMIT: usize = 100;
const MAX_BYTES: u64 = 1_048_576;
const ERROR: &str = "HISTORY_UNAVAILABLE";
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub played_at: u64,
    pub track: TrackMetadata,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryFile {
    pub version: u32,
    pub enabled: bool,
    pub entries: Vec<HistoryEntry>,
}
impl Default for HistoryFile {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: true,
            entries: vec![],
        }
    }
}
pub struct HistoryStore {
    path: PathBuf,
    data: Option<HistoryFile>,
    last: Option<String>,
    failed: bool,
    pending_event: Option<HistoryEntry>,
    privacy_revision: u64,
    last_elapsed: Option<f64>,
    last_duration: Option<f64>,
    last_playing: bool,
}
pub struct HistoryState {
    pub store: Mutex<HistoryStore>,
    pub(crate) activity_clear: Mutex<()>,
    events: EventWriter,
}
impl Default for HistoryState {
    fn default() -> Self {
        let path = crate::persistence::sonante_config_dir().join("listening-events.sqlite");
        Self {
            store: Mutex::new(HistoryStore::default()),
            activity_clear: Mutex::new(()),
            events: EventWriter::new(path),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySummary {
    pub coverage_started_at: u64,
    pub plays: u64,
    pub distinct_tracks: u64,
    pub active_days: u64,
    pub source_counts: std::collections::BTreeMap<String, u64>,
    pub daily_counts: std::collections::BTreeMap<String, u64>,
    pub top_local_albums: Vec<RankedAlbum>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RankedAlbum {
    pub album: String,
    pub plays: u64,
}

enum EventCommand {
    Record(HistoryEntry),
    Clear,
    Summary {
        start: u64,
        end: u64,
        source: Option<String>,
        reply: mpsc::Sender<Result<ActivitySummary, String>>,
    },
    Recent {
        limit: usize,
        reply: mpsc::Sender<Result<Vec<HistoryEntry>, String>>,
    },
    /// Recording was turned on again: nothing can be said about the time before.
    Restart(u64),
    LocalPlays {
        reply: mpsc::Sender<Result<LocalPlays, String>>,
    },
}
/// The last play of each Local track, and since when the absence of one means something.
pub(crate) struct LocalPlays {
    /// `None` with nothing recorded.
    pub(crate) since: Option<u64>,
    pub(crate) last: Vec<(TrackMetadata, u64)>,
}
#[derive(Clone)]
struct EventWriter {
    sender: SyncSender<EventCommand>,
    warned: std::sync::Arc<AtomicBool>,
}
impl EventWriter {
    fn new(path: PathBuf) -> Self {
        let (sender, receiver) = mpsc::sync_channel::<EventCommand>(1024);
        thread::Builder::new()
            .name("sonante-history-events".into())
            .spawn(move || {
                let mut connection = EventDatabase::open(&path).ok();
                while let Ok(command) = receiver.recv() {
                    match command {
                        EventCommand::Record(entry) => {
                            if let Some(db) = connection.as_mut() {
                                if db.record(&entry).is_err() {
                                    connection = None;
                                    eprintln!("[History] event_store=unavailable");
                                }
                            }
                        }
                        EventCommand::Clear => {
                            if let Some(db) = connection.as_mut() {
                                if db.clear().is_err() {
                                    connection = None;
                                    eprintln!("[History] event_store=unavailable");
                                }
                            }
                        }
                        EventCommand::Summary {
                            start,
                            end,
                            source,
                            reply,
                        } => {
                            let result = connection
                                .as_mut()
                                .ok_or_else(|| ERROR.to_string())
                                .and_then(|db| db.summary(start, end, source.as_deref()));
                            let _ = reply.send(result);
                        }
                        EventCommand::Restart(at) => {
                            if let Some(db) = connection.as_mut() {
                                if db.restart(at).is_err() {
                                    connection = None;
                                    eprintln!("[History] event_store=unavailable");
                                }
                            }
                        }
                        EventCommand::LocalPlays { reply } => {
                            let result = connection
                                .as_mut()
                                .ok_or_else(|| ERROR.to_string())
                                .and_then(|db| db.local_plays());
                            let _ = reply.send(result);
                        }
                        EventCommand::Recent { limit, reply } => {
                            let result = connection
                                .as_mut()
                                .ok_or_else(|| ERROR.to_string())
                                .and_then(|db| db.recent(limit));
                            let _ = reply.send(result);
                        }
                    }
                }
            })
            .ok();
        Self {
            sender,
            warned: std::sync::Arc::new(AtomicBool::new(false)),
        }
    }
    fn record(&self, entry: HistoryEntry) {
        if let Err(error) = self.sender.try_send(EventCommand::Record(entry)) {
            if !self.warned.swap(true, Ordering::Relaxed) {
                let reason = match error {
                    TrySendError::Full(_) => "full",
                    TrySendError::Disconnected(_) => "unavailable",
                };
                eprintln!("[History] event_queue={reason}; playback_unaffected");
            }
        }
    }
    fn clear(&self) -> Result<(), String> {
        self.sender
            .send(EventCommand::Clear)
            .map_err(|_| ERROR.to_string())
    }
    fn summary(
        &self,
        start: u64,
        end: u64,
        source: Option<&str>,
    ) -> Result<ActivitySummary, String> {
        let (reply, receiver) = mpsc::channel();
        self.sender
            .try_send(EventCommand::Summary {
                start,
                end,
                source: source.map(str::to_owned),
                reply,
            })
            .map_err(|_| ERROR.to_string())?;
        receiver
            .recv_timeout(std::time::Duration::from_secs(30))
            .map_err(|_| ERROR.to_string())?
    }
    fn restart(&self, at: u64) -> Result<(), String> {
        self.sender.send(EventCommand::Restart(at)).map_err(|_| ERROR.to_string())
    }
    fn local_plays(&self) -> Result<LocalPlays, String> {
        let (reply, receiver) = mpsc::channel();
        self.sender.try_send(EventCommand::LocalPlays { reply }).map_err(|_| ERROR.to_string())?;
        receiver.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| ERROR.to_string())?
    }
    fn recent(&self, limit: usize) -> Result<Vec<HistoryEntry>, String> {
        let (reply, receiver) = mpsc::channel();
        self.sender
            .try_send(EventCommand::Recent {
                limit: limit.min(1000),
                reply,
            })
            .map_err(|_| ERROR.to_string())?;
        receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| ERROR.to_string())?
    }
}

struct EventDatabase {
    connection: Connection,
    coverage_started_at: u64,
}
impl EventDatabase {
    fn open(path: &std::path::Path) -> Result<Self, String> {
        let parent = path.parent().ok_or(ERROR)?;
        std::fs::create_dir_all(parent).map_err(|_| ERROR)?;
        let parent_meta = std::fs::symlink_metadata(parent).map_err(|_| ERROR)?;
        if parent_meta.file_type().is_symlink()
            || !parent_meta.is_dir()
            || parent_meta.uid() != unsafe { libc::geteuid() }
            || parent_meta.mode() & 0o077 != 0
        {
            return Err(ERROR.into());
        }
        match std::fs::symlink_metadata(path) {
            Ok(meta)
                if meta.is_file()
                    && !meta.file_type().is_symlink()
                    && meta.uid() == unsafe { libc::geteuid() }
                    && meta.nlink() == 1 => {}
            Ok(_) => return Err(ERROR.into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(ERROR.into()),
        }
        let connection = Connection::open(path).map_err(|_| ERROR)?;
        connection
            .busy_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| ERROR)?;
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(|_| ERROR)?;
        connection
            .pragma_update(None, "synchronous", "NORMAL")
            .map_err(|_| ERROR)?;
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| ERROR)?;
        if version > 2 {
            return Err(ERROR.into());
        }
        if version == 0 {
            let tx = connection.unchecked_transaction().map_err(|_| ERROR)?;
            tx.execute_batch("CREATE TABLE event_meta(key TEXT PRIMARY KEY NOT NULL,value TEXT NOT NULL);
                CREATE TABLE track_snapshots(track_id TEXT PRIMARY KEY NOT NULL,source TEXT NOT NULL,library_id TEXT,album_id TEXT,title TEXT NOT NULL,artist TEXT NOT NULL,album TEXT NOT NULL,track_json TEXT NOT NULL);
                CREATE TABLE play_events(id INTEGER PRIMARY KEY,played_at INTEGER NOT NULL,track_id TEXT NOT NULL);
                CREATE INDEX play_events_time_track ON play_events(played_at,track_id);
                CREATE INDEX play_events_track_time ON play_events(track_id,played_at);
                CREATE INDEX track_snapshots_album ON track_snapshots(album_id);
                CREATE INDEX track_snapshots_source_track ON track_snapshots(source,track_id);
                PRAGMA user_version=2;").map_err(|_| ERROR)?;
            let started = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |value| value.as_millis() as u64);
            tx.execute(
                "INSERT INTO event_meta(key,value) VALUES('coverage_started_at',?1)",
                [started.to_string()],
            )
            .map_err(|_| ERROR)?;
            tx.commit().map_err(|_| ERROR)?;
        } else if version == 1 {
            let tx = connection.unchecked_transaction().map_err(|_| ERROR)?;
            tx.execute_batch("CREATE TABLE track_snapshots(track_id TEXT PRIMARY KEY NOT NULL,source TEXT NOT NULL,library_id TEXT,album_id TEXT,title TEXT NOT NULL,artist TEXT NOT NULL,album TEXT NOT NULL,track_json TEXT NOT NULL);
                INSERT OR IGNORE INTO track_snapshots(track_id,source,library_id,album_id,title,artist,album,track_json) SELECT track_id,source,library_id,album_id,title,artist,album,track_json FROM play_events ORDER BY id;
                ALTER TABLE play_events RENAME TO play_events_v1;
                CREATE TABLE play_events(id INTEGER PRIMARY KEY,played_at INTEGER NOT NULL,track_id TEXT NOT NULL);
                INSERT INTO play_events(id,played_at,track_id) SELECT id,played_at,track_id FROM play_events_v1;
                DROP TABLE play_events_v1;
                CREATE INDEX play_events_time_track ON play_events(played_at,track_id);
                CREATE INDEX play_events_track_time ON play_events(track_id,played_at);
                CREATE INDEX track_snapshots_album ON track_snapshots(album_id);
                CREATE INDEX track_snapshots_source_track ON track_snapshots(source,track_id);
                PRAGMA user_version=2;").map_err(|_| ERROR)?;
            tx.commit().map_err(|_| ERROR)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(|_| ERROR)?;
        }
        let coverage_started_at = connection
            .query_row(
                "SELECT value FROM event_meta WHERE key='coverage_started_at'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|_| ERROR)?
            .and_then(|value| value.parse().ok())
            .ok_or(ERROR)?;
        Ok(Self {
            connection,
            coverage_started_at,
        })
    }
    fn record(&mut self, entry: &HistoryEntry) -> Result<(), String> {
        let locator = entry.track.media_locator.as_ref().ok_or(ERROR)?;
        let (source, library_id, album_id) = match locator {
            MediaLocator::Local { uri } => {
                let (library_id, album_id) = local_catalog_scope(uri);
                ("local", library_id, album_id)
            }
            MediaLocator::Plex { server_id, .. } => {
                ("plex", Some(hash_id("plex-server", server_id)), None)
            }
            MediaLocator::Navidrome { account_id, .. } => (
                "navidrome",
                account_id
                    .as_deref()
                    .map(|value| hash_id("navidrome-account", value)),
                None,
            ),
            #[cfg(target_os = "linux")]
            MediaLocator::Jellyfin { account_id, .. } => (
                "jellyfin",
                account_id.as_deref().map(|value| hash_id("jellyfin-account", value)),
                None,
            ),
            _ => return Err(ERROR.into()),
        };
        let track_json = serde_json::to_string(&entry.track).map_err(|_| ERROR)?;
        let tx = self.connection.transaction().map_err(|_| ERROR)?;
        tx.execute("INSERT INTO track_snapshots(track_id,source,library_id,album_id,title,artist,album,track_json) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(track_id) DO UPDATE SET source=excluded.source,library_id=excluded.library_id,album_id=excluded.album_id,title=excluded.title,artist=excluded.artist,album=excluded.album,track_json=excluded.track_json",
            params![entry.id, source, library_id, album_id, entry.track.title, entry.track.artist, entry.track.album, track_json]).map_err(|_| ERROR)?;
        tx.execute(
            "INSERT INTO play_events(played_at,track_id) VALUES(?1,?2)",
            params![i64::try_from(entry.played_at).map_err(|_| ERROR)?, entry.id],
        )
        .map_err(|_| ERROR)?;
        tx.commit().map_err(|_| ERROR)?;
        Ok(())
    }
    fn clear(&mut self) -> Result<(), String> {
        let tx = self.connection.transaction().map_err(|_| ERROR)?;
        tx.execute("DELETE FROM play_events", [])
            .map_err(|_| ERROR)?;
        tx.execute("DELETE FROM track_snapshots", [])
            .map_err(|_| ERROR)?;
        tx.commit().map_err(|_| ERROR)?;
        self.restart(now_ms())
    }
    fn restart(&mut self, at: u64) -> Result<(), String> {
        self.connection.execute("INSERT OR REPLACE INTO event_meta(key,value) VALUES('complete_since',?1)", [at.to_string()])
            .map(|_| ()).map_err(|_| ERROR.into())
    }
    fn local_plays(&mut self) -> Result<LocalPlays, String> {
        let first: Option<i64> = self.connection.query_row("SELECT MIN(played_at) FROM play_events", [], |row| row.get(0)).map_err(|_| ERROR)?;
        let restarted = self.connection.query_row("SELECT value FROM event_meta WHERE key='complete_since'", [], |row| row.get::<_, String>(0))
            .optional().map_err(|_| ERROR)?.and_then(|value| value.parse::<u64>().ok());
        // The first play recorded, too: a history cleared by an earlier version left no mark.
        let since = first.and_then(|first| u64::try_from(first).ok()).map(|first| first.max(restarted.unwrap_or(0)).max(self.coverage_started_at));
        let mut statement = self.connection.prepare("SELECT s.track_json,MAX(p.played_at) FROM play_events p JOIN track_snapshots s USING(track_id) WHERE s.source='local' GROUP BY p.track_id").map_err(|_| ERROR)?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))).map_err(|_| ERROR)?;
        let mut last = Vec::new();
        for row in rows {
            let (track, at) = row.map_err(|_| ERROR)?;
            if let (Ok(track), Ok(at)) = (serde_json::from_str::<TrackMetadata>(&track), u64::try_from(at)) { last.push((track, at)); }
        }
        Ok(LocalPlays { since, last })
    }
    fn summary(
        &mut self,
        start: u64,
        end: u64,
        source: Option<&str>,
    ) -> Result<ActivitySummary, String> {
        let start = i64::try_from(start).map_err(|_| ERROR)?;
        let end = i64::try_from(end).map_err(|_| ERROR)?;
        let (plays, distinct_tracks, active_days) = self.connection.query_row("SELECT COUNT(*),COUNT(DISTINCT p.track_id),COUNT(DISTINCT date(p.played_at/1000,'unixepoch')) FROM play_events p JOIN track_snapshots s USING(track_id) WHERE p.played_at>=?1 AND p.played_at<=?2 AND (?3 IS NULL OR s.source=?3)", params![start,end,source], |row| Ok((row.get::<_,i64>(0)? as u64,row.get::<_,i64>(1)? as u64,row.get::<_,i64>(2)? as u64))).map_err(|_| ERROR)?;
        let mut source_counts = std::collections::BTreeMap::new();
        {
            let mut statement=self.connection.prepare("SELECT s.source,COUNT(*) FROM play_events p JOIN track_snapshots s USING(track_id) WHERE p.played_at>=?1 AND p.played_at<=?2 AND (?3 IS NULL OR s.source=?3) GROUP BY s.source").map_err(|_| ERROR)?;
            let rows = statement
                .query_map(params![start, end, source], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as u64))
                })
                .map_err(|_| ERROR)?;
            for row in rows {
                let (source, count) = row.map_err(|_| ERROR)?;
                source_counts.insert(source, count);
            }
        }
        let mut daily_counts = std::collections::BTreeMap::new();
        {
            let mut statement = self.connection.prepare("SELECT date(p.played_at/1000,'unixepoch'),COUNT(*) FROM play_events p JOIN track_snapshots s USING(track_id) WHERE p.played_at>=?1 AND p.played_at<=?2 AND (?3 IS NULL OR s.source=?3) GROUP BY date(p.played_at/1000,'unixepoch')").map_err(|_| ERROR)?;
            let rows = statement
                .query_map(params![start, end, source], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as u64))
                })
                .map_err(|_| ERROR)?;
            for row in rows {
                let (day, count) = row.map_err(|_| ERROR)?;
                daily_counts.insert(day, count);
            }
        }
        let top_local_albums = {
            let mut statement = self.connection.prepare("SELECT MAX(s.album),COUNT(*) FROM play_events p JOIN track_snapshots s USING(track_id) WHERE s.album_id IS NOT NULL AND p.played_at>=?1 AND p.played_at<=?2 AND (?3 IS NULL OR s.source=?3) GROUP BY s.album_id ORDER BY COUNT(*) DESC,MAX(s.album) COLLATE NOCASE LIMIT 5").map_err(|_| ERROR)?;
            let rows = statement
                .query_map(params![start, end, source], |row| {
                    Ok(RankedAlbum {
                        album: row.get(0)?,
                        plays: row.get::<_, i64>(1)? as u64,
                    })
                })
                .map_err(|_| ERROR)?;
            let mut values = Vec::new();
            for row in rows {
                values.push(row.map_err(|_| ERROR)?);
            }
            values
        };
        Ok(ActivitySummary {
            coverage_started_at: self.coverage_started_at,
            plays,
            distinct_tracks,
            active_days,
            source_counts,
            daily_counts,
            top_local_albums,
        })
    }
    fn recent(&mut self, limit: usize) -> Result<Vec<HistoryEntry>, String> {
        let mut statement = self
            .connection
            .prepare("SELECT p.track_id,p.played_at,s.track_json FROM play_events p JOIN track_snapshots s USING(track_id) ORDER BY p.played_at DESC,p.id DESC LIMIT ?1")
            .map_err(|_| ERROR)?;
        let rows = statement
            .query_map([limit as i64], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|_| ERROR)?;
        let mut values = Vec::new();
        for row in rows {
            let (id, played_at, track_json) = row.map_err(|_| ERROR)?;
            let track = serde_json::from_str(&track_json).map_err(|_| ERROR)?;
            values.push(HistoryEntry {
                id,
                played_at: u64::try_from(played_at).map_err(|_| ERROR)?,
                track,
            });
        }
        Ok(values)
    }
}
/// Writes through the real writer, so that backup tests see what the app stores.
/// The same as `HistoryStore::remap`, in a copy of the play events that nobody else has open.
pub(crate) fn remap_events(path: &std::path::Path, change: &dyn Fn(&str) -> Option<String>) -> Result<(), String> {
    let mut connection = Connection::open(path).map_err(|_| ERROR)?;
    let tx = connection.transaction().map_err(|_| ERROR)?;
    let rows = tx.prepare("SELECT track_id,track_json FROM track_snapshots WHERE source='local'").map_err(|_| ERROR)?
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))).map_err(|_| ERROR)?
        .collect::<rusqlite::Result<Vec<_>>>().map_err(|_| ERROR)?;
    for (old, json) in rows {
        let mut track: TrackMetadata = serde_json::from_str(&json).map_err(|_| ERROR)?;
        let Some(MediaLocator::Local { uri }) = &mut track.media_locator else { continue };
        let Some(changed) = change(uri) else { continue };
        let (library, album) = if crate::portable_backup::is_unresolved_local_reference(&changed) { (None, None) } else { local_catalog_scope(&changed) };
        *uri = changed;
        let new = identity(&track);
        let json = serde_json::to_string(&track).map_err(|_| ERROR)?;
        // The new track may already have plays of its own: the plays are joined, never lost.
        tx.execute("INSERT INTO track_snapshots(track_id,source,library_id,album_id,title,artist,album,track_json) VALUES(?1,'local',?2,?3,?4,?5,?6,?7) ON CONFLICT(track_id) DO NOTHING",
            params![new, library, album, track.title, track.artist, track.album, json]).map_err(|_| ERROR)?;
        if new == old { continue; }
        tx.execute("UPDATE play_events SET track_id=?1 WHERE track_id=?2", params![new, old]).map_err(|_| ERROR)?;
        tx.execute("DELETE FROM track_snapshots WHERE track_id=?1", [&old]).map_err(|_| ERROR)?;
    }
    tx.commit().map_err(|_| ERROR.into())
}
/// Copies the play events with what is still in their log, without changing them.
pub(crate) fn copy_events(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    let source = Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| ERROR)?;
    let mut copy = Connection::open(to).map_err(|_| ERROR)?;
    rusqlite::backup::Backup::new(&source, &mut copy).map_err(|_| ERROR)?
        .run_to_completion(256, std::time::Duration::from_millis(5), None).map_err(|_| ERROR)?;
    copy.pragma_update(None, "journal_mode", "DELETE").map_err(|_| ERROR.into())
}
/// The local references and how many plays there are in a copy of the play events.
pub(crate) fn event_references(path: &std::path::Path) -> Result<(Vec<String>, u64), String> {
    let connection = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| ERROR)?;
    let tracks = connection.prepare("SELECT track_json FROM track_snapshots WHERE source='local'").map_err(|_| ERROR)?
        .query_map([], |row| row.get::<_, String>(0)).map_err(|_| ERROR)?
        .collect::<rusqlite::Result<Vec<_>>>().map_err(|_| ERROR)?;
    let plays: i64 = connection.query_row("SELECT count(*) FROM play_events", [], |row| row.get(0)).map_err(|_| ERROR)?;
    let references = tracks.iter().filter_map(|json| serde_json::from_str::<TrackMetadata>(json).ok())
        .filter_map(|track| match track.media_locator { Some(MediaLocator::Local { uri }) => Some(uri), _ => None }).collect();
    Ok((references, plays.max(0) as u64))
}
#[cfg(test)]
pub(crate) fn record_event_for_test(path: &std::path::Path, entry: &HistoryEntry) {
    EventDatabase::open(path).unwrap().record(entry).unwrap();
}
#[cfg(test)]
pub(crate) fn recent_events_for_test(path: &std::path::Path) -> Vec<HistoryEntry> {
    EventDatabase::open(path).unwrap().recent(100).unwrap()
}
fn hash_id(scope: &str, value: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("{scope}\0{value}").as_bytes())
    )
}
fn local_catalog_scope(uri: &str) -> (Option<String>, Option<String>) {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    let parsed = (|| -> Option<(&str, String)> {
        if let Some(rest) = uri.strip_prefix("sqlite-track://") {
            let (source, encoded) = rest.split_once('/')?;
            let path = URL_SAFE_NO_PAD
                .decode(encoded)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())?;
            Some((source, path))
        } else if let Some(rest) = uri.strip_prefix("sqlite-cue://") {
            let (source, tail) = rest.split_once('/')?;
            let encoded = tail.split('/').next()?;
            let path = URL_SAFE_NO_PAD
                .decode(encoded)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())?;
            Some((source, path))
        } else {
            Some(("default", uri.to_owned()))
        }
    })();
    let Some((source, path)) = parsed else {
        return (None, None);
    };
    let Some(folder) = std::path::Path::new(&path)
        .parent()
        .and_then(|value| value.to_str())
    else {
        return (None, None);
    };
    (
        Some(hash_id("local-library", source)),
        Some(hash_id("local-album", &format!("{source}:{folder}"))),
    )
}
impl Default for HistoryStore {
    fn default() -> Self {
        Self::new(crate::persistence::sonante_config_dir().join("listening-history.json"))
    }
}
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(256).collect()
}
fn valid_local_locator(uri: &str) -> bool {
    if crate::portable_backup::is_unresolved_local_reference(uri) {
        true
    } else if uri.starts_with("sqlite-track://") || uri.starts_with("sqlite-cue://") {
        crate::sqlite_library::SqliteLibraryState::is_sqlite_track_locator(uri)
    } else {
        crate::local_media::is_safe_relative_mpd_uri(uri)
            && crate::local_media::is_catalog_track_uri(uri)
    }
}
fn sanitized(track: &TrackMetadata) -> Option<TrackMetadata> {
    let locator = match &track.media_locator {
        Some(MediaLocator::Local { uri }) if valid_local_locator(uri) => {
            MediaLocator::Local { uri: uri.clone() }
        }
        Some(MediaLocator::Plex {
            server_id,
            part_key,
            rating_key,
            ..
        }) if !server_id.is_empty()
            && server_id.len() <= 256
            && part_key.len() <= 4096
            && part_key.starts_with("/library/parts/")
            && !part_key.contains(['?', '#', '\0', '\r', '\n'])
            && !crate::plex::contains_plex_token(part_key) =>
        {
            MediaLocator::Plex {
                server_id: server_id.clone(),
                part_key: part_key.clone(),
                rating_key: rating_key
                    .as_ref()
                    .filter(|key| {
                        !key.is_empty()
                            && key.len() <= 32
                            && key.bytes().all(|c| c.is_ascii_digit())
                    })
                    .cloned(),
                file_path: None,
            }
        }
        Some(locator @ MediaLocator::Navidrome { .. }) => {
            crate::navidrome::storage_locator(locator)?
        }
        #[cfg(target_os = "linux")]
        Some(locator @ MediaLocator::Jellyfin { .. }) => crate::jellyfin::storage_locator(locator)?,
        None if valid_local_locator(&track.uri) => MediaLocator::Local {
            uri: track.uri.clone(),
        },
        _ => return None,
    };
    Some(TrackMetadata {
        title: clean(&track.title),
        artist: clean(&track.artist),
        album: clean(&track.album),
        uri: String::new(),
        media_locator: Some(locator),
        thumb: None,
        plex_image: track.plex_image.clone().filter(|image| image.is_valid()),
        duration: track.duration.filter(|d| d.is_finite() && *d >= 0.),
    })
}

pub(crate) fn sanitize_for_backup(track:&TrackMetadata)->Option<TrackMetadata>{sanitized(track)}
pub(crate) fn identity(track: &TrackMetadata) -> String {
    let key = match track.media_locator.as_ref().unwrap() {
        MediaLocator::Local { uri } => serde_json::json!(["local", uri]),
        MediaLocator::Plex {
            server_id,
            part_key,
            ..
        } => serde_json::json!(["plex", server_id, part_key]),
        MediaLocator::Navidrome {
            account_id,
            song_id,
            ..
        } => serde_json::json!(["navidrome", account_id, song_id]),
        #[cfg(target_os = "linux")]
        MediaLocator::Jellyfin { account_id, song_id, .. } => serde_json::json!(["jellyfin", account_id, song_id]),
        _ => unreachable!(),
    };
    format!("{:x}", Sha256::digest(key.to_string().as_bytes()))
}
impl HistoryStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            data: None,
            last: None,
            failed: false,
            pending_event: None,
            privacy_revision: 0,
            last_elapsed: None,
            last_duration: None,
            last_playing: false,
        }
    }
    fn load(&mut self) -> Result<(), String> {
        if self.failed {
            return Err(ERROR.into());
        }
        if self.data.is_some() {
            return Ok(());
        }
        let result = (|| {
            let file = match std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&self.path)
            {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    self.data = Some(HistoryFile::default());
                    return Ok(());
                }
                Err(_) => return Err(ERROR.to_string()),
            };
            let meta = file.metadata().map_err(|_| ERROR)?;
            if !meta.is_file()
                || meta.uid() != unsafe { libc::geteuid() }
                || meta.nlink() != 1
                || meta.len() > MAX_BYTES
            {
                return Err(ERROR.into());
            }
            let mut bytes = Vec::new();
            file.take(MAX_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| ERROR)?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err(ERROR.into());
            }
            let mut data: HistoryFile = serde_json::from_slice(&bytes).map_err(|_| ERROR)?;
            if data.version != 1 || data.entries.len() > LIMIT {
                return Err(ERROR.into());
            }
            let mut ids = std::collections::HashSet::new();
            for entry in &mut data.entries {
                entry.track = sanitized(&entry.track).ok_or(ERROR)?;
                if entry.played_at > 8_640_000_000_000_000
                    || entry.id != identity(&entry.track)
                    || !ids.insert(entry.id.clone())
                {
                    return Err(ERROR.into());
                }
            }
            if self.last.is_none() {
                self.last = data.entries.first().map(|entry| entry.id.clone());
            }
            self.data = Some(data);
            Ok(())
        })();
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn save(&self, data: &HistoryFile) -> Result<(), String> {
        let bytes = serde_json::to_vec(data).map_err(|_| ERROR)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(ERROR.into());
        }
        crate::persistence::atomic_write_private(&self.path, &bytes, "listening-history.json")
            .map_err(|_| ERROR.into())
    }
    pub fn list(&mut self) -> Result<HistoryFile, String> {
        self.load()?;
        Ok(self.data.as_ref().unwrap().clone())
    }
    pub(crate) fn privacy_revision(&self) -> u64 {
        self.privacy_revision
    }
    pub fn configure(&mut self, enabled: Option<bool>, clear: bool) -> Result<HistoryFile, String> {
        self.load()?;
        let mut data = self.data.as_ref().unwrap().clone();
        if clear || enabled.is_some_and(|value| value != data.enabled) {
            self.privacy_revision = self.privacy_revision.wrapping_add(1);
        }
        if let Some(enabled) = enabled {
            data.enabled = enabled;
            if !enabled {
                self.data.as_mut().unwrap().enabled = false;
            }
        }
        if clear {
            data.entries.clear();
        }
        self.save(&data)?;
        self.data = Some(data.clone());
        // Keep last observed identity after clear, so an ongoing track does not reappear immediately.
        Ok(data)
    }
    pub fn observe(&mut self, state: &str, track: Option<TrackMetadata>, now: u64) -> bool {
        self.pending_event = None;
        if state == "stop" {
            self.last = None;
            return false;
        }
        if state != "play" {
            return false;
        }
        let Some(track) = track.as_ref().and_then(sanitized) else {
            return false;
        };
        let id = identity(&track);
        if self.load().is_err() {
            return false;
        }
        if !self.data.as_ref().unwrap().enabled {
            self.last = Some(id);
            return false;
        }
        if self.last.as_ref() == Some(&id) {
            return false;
        }
        self.last = Some(id.clone());
        self.pending_event = Some(HistoryEntry {
            id: id.clone(),
            played_at: now,
            track: track.clone(),
        });
        let mut data = self.data.as_ref().unwrap().clone();
        data.entries.retain(|entry| entry.id != id);
        data.entries.insert(
            0,
            HistoryEntry {
                id,
                played_at: now,
                track,
            },
        );
        data.entries.truncate(LIMIT);
        // A failed disk write must neither break playback nor trigger retries every status tick.
        if self.save(&data).is_ok() {
            self.data = Some(data);
            true
        } else {
            self.failed = true;
            eprintln!("[History] persistence=unavailable");
            false
        }
    }
    fn observe_playback(
        &mut self,
        status: &PlaybackStatus,
        track: Option<TrackMetadata>,
        now: u64,
    ) -> bool {
        let current_id = track.as_ref().and_then(sanitized).as_ref().map(identity);
        let repeat = status
            .options
            .as_ref()
            .is_some_and(|options| options.repeat);
        let looped = status.state == "play"
            && self.last_playing
            && repeat
            && current_id
                .as_ref()
                .is_some_and(|id| self.last.as_ref() == Some(id))
            && self.last_duration.is_some_and(|duration| {
                duration > 3.0 && self.last_elapsed.unwrap_or(0.0) >= duration - 1.0
            })
            && status.elapsed.is_finite()
            && status.elapsed <= 1.0;
        if looped {
            self.last = None;
        }
        let changed = self.observe(&status.state, track, now);
        self.last_playing = status.state == "play";
        self.last_elapsed = status.elapsed.is_finite().then_some(status.elapsed);
        self.last_duration = status.duration.is_finite().then_some(status.duration);
        changed
    }
    fn take_pending_event(&mut self) -> Option<HistoryEntry> {
        self.pending_event.take()
    }

    /// The list for the portable backup and how many entries could not go in.
    pub(crate) fn portable_snapshot(path: &std::path::Path) -> Result<(Vec<u8>, u64), String> {
        let mut store = Self::new(path.to_path_buf());
        store.load()?;
        let mut data = store.data.take().ok_or(ERROR)?;
        let before = data.entries.len();
        data.entries.retain(|entry| !crate::portable_backup::is_sensitive(entry));
        let omitted = (before - data.entries.len()) as u64;
        serde_json::to_vec(&data).map(|bytes| (bytes, omitted)).map_err(|_| ERROR.into())
    }

    pub(crate) fn validate_portable(bytes:&[u8])->Result<(),String>{
        let file:HistoryFile=serde_json::from_slice(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?;
        if file.version!=1||file.entries.len()>LIMIT||file.entries.iter().any(|e|e.id.is_empty()||e.id.len()>256||e.played_at==0||sanitized(&e.track).is_none()) {return Err("BACKUP_COMPONENT_INVALID".into());}
        Ok(())
    }
    pub(crate) fn canonical_portable(bytes:&[u8])->Result<Vec<u8>,String>{
        Self::validate_portable(bytes)?;
        let mut file:HistoryFile=serde_json::from_slice(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?;
        for entry in &mut file.entries { entry.track=sanitized(&entry.track).ok_or("BACKUP_COMPONENT_INVALID")?; }
        serde_json::to_vec(&file).map_err(|_|"BACKUP_COMPONENT_INVALID".into())
    }
    /// Rewrites the local references that `change` answers for.
    pub(crate) fn remap(bytes: &[u8], change: &dyn Fn(&str) -> Option<String>) -> Result<Vec<u8>, String> {
        let mut file: HistoryFile = serde_json::from_slice(bytes).map_err(|_| "BACKUP_COMPONENT_INVALID")?;
        for entry in &mut file.entries {
            let Some(MediaLocator::Local { uri }) = &mut entry.track.media_locator else { continue };
            let Some(changed) = change(uri) else { continue };
            *uri = changed;
            entry.id = identity(&entry.track);
        }
        serde_json::to_vec(&file).map_err(|_| "BACKUP_COMPONENT_INVALID".into())
    }
}
pub(crate) fn observed_track(
    status: &PlaybackStatus,
    queue: &[TrackMetadata],
) -> Option<TrackMetadata> {
    if !status.snapshot_consistent || status.playback_error.is_some() {
        return None;
    }
    match status.current_media.as_ref()? {
        CurrentMedia::Local { uri, queue_index } => {
            let track = queue.get(*queue_index)?;
            let matches = match &track.media_locator {
                Some(MediaLocator::Local { uri: expected }) => uri == expected,
                None => uri == &track.uri,
                _ => false,
            };
            matches.then(|| track.clone())
        }
        CurrentMedia::Plex {
            server_id,
            part_key,
            queue_index,
        } => {
            let track = queue.get(*queue_index)?;
            matches!(&track.media_locator, Some(MediaLocator::Plex { server_id: s, part_key: p, .. }) if s == server_id && p == part_key).then(|| track.clone())
        }
        CurrentMedia::Navidrome {
            connection_id,
            song_id,
            queue_index,
        } => {
            let track = queue.get(*queue_index)?;
            matches!(&track.media_locator,Some(MediaLocator::Navidrome {connection_id:c,song_id:s,..}) if c==connection_id && s==song_id).then(||track.clone())
        }
        #[cfg(target_os = "linux")]
        CurrentMedia::Jellyfin { connection_id, song_id, queue_index } => {
            let track = queue.get(*queue_index)?;
            matches!(&track.media_locator, Some(MediaLocator::Jellyfin { connection_id: c, song_id: s, .. }) if c == connection_id && s == song_id).then(|| track.clone())
        }
        _ => None,
    }
}
pub(crate) fn observe(app: &tauri::AppHandle, status: &PlaybackStatus) {
    use tauri::{Emitter, Manager};
    // Clone only the matching occurrence, release Audio before any file access.
    let track = {
        let state = app.state::<crate::AudioState>();
        let Ok(audio) = state.0.lock() else {
            return;
        };
        audio.history_track(status)
    };
    if crate::scrobbling::is_enabled(app) {
        crate::scrobbling::observe(app, status, track.clone());
    }
    if crate::server_listens::is_enabled(app) {
        crate::server_listens::observe(app, status, track.clone());
    }
    if let Some(state) = app.try_state::<HistoryState>() {
        if let Ok(mut store) = state.store.lock() {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |t| t.as_millis() as u64);
            let changed = store.observe_playback(status, track, now);
            let event = store.take_pending_event();
            drop(store);
            let has_event = event.is_some();
            if let Some(event) = event {
                state.events.record(event);
            }
            if changed || has_event {
                let _ = app.emit("listening-history-changed", ());
            }
        }
    }
}

pub(crate) fn activity_summary(
    app: &tauri::AppHandle,
    start: u64,
    end: u64,
    source: Option<&str>,
) -> Result<ActivitySummary, String> {
    use tauri::Manager;
    app.state::<HistoryState>()
        .events
        .summary(start, end, source)
}
pub(crate) fn recent_events(
    app: &tauri::AppHandle,
    limit: usize,
) -> Result<Vec<HistoryEntry>, String> {
    use tauri::Manager;
    app.state::<HistoryState>().events.recent(limit)
}
fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}
pub(crate) fn restart_activity(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    app.state::<HistoryState>().events.restart(now_ms())
}
pub(crate) fn local_plays(app: &tauri::AppHandle) -> Result<LocalPlays, String> {
    use tauri::Manager;
    app.state::<HistoryState>().events.local_plays()
}
pub(crate) fn clear_activity(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    app.state::<HistoryState>().events.clear()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    fn store() -> HistoryStore {
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "sonante-058-history-{}-{id}-{nonce}",
            std::process::id()
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .unwrap();
        HistoryStore::new(path.join("listening-history.json"))
    }
    fn local(n: usize) -> TrackMetadata {
        TrackMetadata {
            title: format!("Track {n}"),
            artist: "Artist".into(),
            album: "Album".into(),
            uri: format!("Source/{n}.flac"),
            media_locator: None,
            thumb: Some("private artwork bytes".into()),
            plex_image: None,
            duration: Some(23.),
        }
    }
    #[test]
    fn history_records_only_playing_and_deduplicates_ticks_pause_seek() {
        let mut store = store();
        store.observe("pause", Some(local(1)), 1);
        assert!(store.list().unwrap().entries.is_empty());
        store.observe("play", Some(local(1)), 2);
        store.observe("play", Some(local(1)), 3);
        store.observe("pause", Some(local(1)), 4);
        store.observe("play", Some(local(1)), 5);
        assert_eq!(store.list().unwrap().entries[0].played_at, 2);
        store.observe("stop", None, 6);
        store.observe("play", Some(local(1)), 7);
        assert_eq!(store.list().unwrap().entries[0].played_at, 7);
        let reopened = HistoryStore::new(store.path.clone()).list().unwrap();
        assert_eq!(reopened.entries.len(), 1);
        assert!(reopened.entries[0].track.thumb.is_none());
        assert!(reopened.entries[0].track.uri.is_empty());
    }
    #[test]
    fn history_is_bounded_and_disable_clear_do_not_repopulate_current_track() {
        let mut store = store();
        for n in 0..105 {
            store.observe("play", Some(local(n)), n as u64);
        }
        let data = store.list().unwrap();
        assert_eq!(data.entries.len(), 100);
        assert_eq!(data.entries[0].track.title, "Track 104");
        store.configure(Some(false), false).unwrap();
        store.observe("play", Some(local(200)), 200);
        assert_eq!(store.list().unwrap().entries.len(), 100);
        store.configure(Some(true), true).unwrap();
        store.observe("play", Some(local(200)), 201);
        assert!(store.list().unwrap().entries.is_empty());
        store.observe("play", Some(local(201)), 202);
        assert_eq!(store.list().unwrap().entries.len(), 1);
    }
    #[test]
    fn history_never_persists_plex_credentials_upnp_or_physical_paths() {
        let mut store = store();
        let mut track = local(1);
        track.uri = "https://fixture.invalid/?X-Plex-Token=SECRET".into();
        track.media_locator = Some(MediaLocator::Plex {
            server_id: "server".into(),
            part_key: "/library/parts/12/file.flac".into(),
            rating_key: Some("45".into()),
            file_path: Some("/private/path".into()),
        });
        store.observe("play", Some(track.clone()), 1);
        let raw = std::fs::read_to_string(&store.path).unwrap();
        assert!(!raw.contains("SECRET"));
        assert!(!raw.contains("/private/path"));
        assert!(!raw.contains("artwork bytes"));
        track.media_locator = Some(MediaLocator::Upnp {
            session_id: "remote".into(),
        });
        store.observe("play", Some(track.clone()), 2);
        track.media_locator = Some(MediaLocator::Local {
            uri: "../escape.flac".into(),
        });
        store.observe("play", Some(track), 3);
        assert_eq!(store.list().unwrap().entries.len(), 1);
    }
    #[test]
    fn history_refuses_symlinks_oversized_or_corrupt_file_without_overwrite() {
        for mode in 0..3 {
            let mut store = store();
            if mode == 0 {
                let target = store.path.with_extension("target");
                std::fs::write(&target, "preserved").unwrap();
                std::os::unix::fs::symlink(target, &store.path).unwrap();
            }
            if mode == 1 {
                let file = std::fs::File::create(&store.path).unwrap();
                file.set_len(MAX_BYTES + 1).unwrap();
            }
            if mode == 2 {
                std::fs::write(&store.path, "invalid").unwrap();
            }
            let before = std::fs::symlink_metadata(&store.path).unwrap();
            store.observe("play", Some(local(1)), 1);
            assert!(store.list().is_err());
            assert_eq!(
                std::fs::symlink_metadata(&store.path).unwrap().len(),
                before.len()
            );
        }
    }
    #[test]
    fn history_failed_write_does_not_retry_or_enable_recording() {
        let mut store = store();
        store.load().unwrap();
        std::fs::create_dir(&store.path).unwrap();
        store.observe("play", Some(local(1)), 1);
        assert!(store.failed);
        store.observe("play", Some(local(2)), 2);
        assert!(store.path.is_dir());
        let mut another = super::tests::store();
        another.configure(Some(false), false).unwrap();
        std::fs::rename(&another.path, another.path.with_extension("preserved")).unwrap();
        std::fs::create_dir(&another.path).unwrap();
        assert!(another.configure(Some(true), false).is_err());
        assert!(!another.data.as_ref().unwrap().enabled);
    }
    #[test]
    fn navidrome_history_is_durable_and_deduplicates_reconnected_sessions() {
        let mut history = store();
        let account = "a".repeat(64);
        let mut track = local(1);
        track.media_locator = Some(MediaLocator::Navidrome {
            account_id: Some(account.clone()),
            connection_id: "OLD_SESSION".into(),
            song_id: "song-a".into(),
        });
        assert!(history.observe("play", Some(track.clone()), 1));
        track.media_locator = Some(MediaLocator::Navidrome {
            account_id: Some(account.clone()),
            connection_id: "NEW_SESSION".into(),
            song_id: "song-a".into(),
        });
        assert!(!history.observe("play", Some(track.clone()), 2));
        let raw = std::fs::read_to_string(&history.path).unwrap();
        assert!(!raw.contains("SESSION"));
        assert!(!raw.contains("private artwork"));
        let saved = HistoryStore::new(history.path.clone()).list().unwrap();
        assert_eq!(saved.entries.len(), 1);
        assert!(
            matches!(&saved.entries[0].track.media_locator,Some(MediaLocator::Navidrome{connection_id,..}) if connection_id.is_empty())
        );
    }

    #[test]
    fn jellyfin_history_is_durable_and_deduplicates_reconnected_sessions() {
        let mut history = store();
        let heard = |session: &str| {
            let mut track = local(1);
            track.media_locator = Some(MediaLocator::Jellyfin { account_id: Some("a".repeat(64)), connection_id: session.into(), song_id: "0123456789abcdef".repeat(2) });
            track
        };
        assert!(history.observe("play", Some(heard("OLD_SESSION")), 1));
        assert!(!history.observe("play", Some(heard("NEW_SESSION")), 2));
        assert!(!std::fs::read_to_string(&history.path).unwrap().contains("SESSION"));
        assert_eq!(HistoryStore::new(history.path.clone()).list().unwrap().entries.len(), 1);
    }

    #[test]
    fn sqlite_history_persists_only_canonical_opaque_locator_and_deduplicates_ticks() {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        let mut history = store();
        let locator = format!(
            "sqlite-track://7/{}",
            URL_SAFE_NO_PAD.encode(b"Album/01.wav")
        );
        let mut track = local(1);
        track.uri = "/private/music/Album/01.wav".into();
        track.media_locator = Some(MediaLocator::Local {
            uri: locator.clone(),
        });

        assert!(history.observe("play", Some(track.clone()), 1));
        assert!(!history.observe("play", Some(track.clone()), 2));
        let raw = std::fs::read_to_string(&history.path).unwrap();
        assert!(raw.contains(&locator));
        assert!(!raw.contains("/private/music"));

        let reopened = HistoryStore::new(history.path.clone()).list().unwrap();
        assert_eq!(reopened.entries.len(), 1);
        assert_eq!(reopened.entries[0].track.uri, "");
        assert_eq!(
            reopened.entries[0].track.media_locator,
            Some(MediaLocator::Local { uri: locator })
        );

        let unsafe_locator = format!(
            "sqlite-track://7/{}",
            URL_SAFE_NO_PAD.encode(b"../outside.wav")
        );
        assert!(
            !crate::sqlite_library::SqliteLibraryState::is_sqlite_track_locator(&unsafe_locator)
        );
        track.media_locator = Some(MediaLocator::Local {
            uri: unsafe_locator,
        });
        assert!(!history.observe("play", Some(track), 3));
        assert_eq!(history.list().unwrap().entries.len(), 1);
    }

    fn event_database() -> (EventDatabase, PathBuf) {
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "sonante-event-db-{}-{id}-{nonce}",
            std::process::id()
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let path = root.join("events.sqlite");
        (EventDatabase::open(&path).unwrap(), path)
    }
    fn event_entry(title: &str, played_at: u64, locator: MediaLocator) -> HistoryEntry {
        let mut track = local(1);
        track.title = title.into();
        track.media_locator = Some(locator);
        track.uri.clear();
        track.thumb = None;
        if let Some(MediaLocator::Plex {
            server_id,
            part_key,
            rating_key,
            ..
        }) = track.media_locator.clone()
        {
            track.media_locator = Some(MediaLocator::Plex {
                server_id,
                part_key,
                rating_key,
                file_path: None,
            });
        }
        HistoryEntry {
            id: identity(&track),
            played_at,
            track,
        }
    }
    #[test]
    fn local_plays_keep_the_last_time_and_say_since_when_absence_counts() {
        let (mut db, _path) = event_database();
        assert_eq!(db.local_plays().unwrap().since, None, "nothing recorded, nothing to say");
        let locator = MediaLocator::Local { uri: "sqlite-track://7/QWxidW0vMDEuZmxhYw".into() };
        let later = now_ms() + 1_000;
        db.record(&event_entry("First", later, locator.clone())).unwrap();
        db.record(&event_entry("First", later + 5_000, locator.clone())).unwrap();
        let plays = db.local_plays().unwrap();
        assert_eq!((plays.since, plays.last.len(), plays.last[0].1), (Some(later), 1, later + 5_000));
        // Turning the history on again moves the date forward, keeping what was played.
        db.restart(later + 9_000).unwrap();
        let plays = db.local_plays().unwrap();
        assert_eq!((plays.since, plays.last.len()), (Some(later + 9_000), 1));
        db.clear().unwrap();
        assert_eq!(db.local_plays().unwrap().since, None);
    }
    #[test]
    fn event_store_is_additive_versioned_private_and_counts_repeated_plays() {
        let (mut db, path) = event_database();
        let local_locator = MediaLocator::Local {
            uri: "sqlite-track://7/QWxidW0vMDEuZmxhYw".into(),
        };
        let first = event_entry("First", 1_700_000_000_000, local_locator.clone());
        let repeated = event_entry("First", 1_700_000_086_400, local_locator.clone());
        let plex = event_entry(
            "Remote",
            1_700_000_172_800,
            MediaLocator::Plex {
                server_id: "private-server-guid".into(),
                part_key: "/library/parts/55/file.flac".into(),
                rating_key: Some("88".into()),
                file_path: Some("/private/music/secret.flac".into()),
            },
        );
        db.record(&first).unwrap();
        db.record(&repeated).unwrap();
        db.record(&plex).unwrap();
        let result = db
            .summary(1_699_999_000_000, 1_700_001_000_000, None)
            .unwrap();
        assert_eq!(result.plays, 3);
        assert_eq!(result.distinct_tracks, 2);
        assert_eq!(result.source_counts.get("local"), Some(&2));
        assert_eq!(result.source_counts.get("plex"), Some(&1));
        let raw_track: String = db
            .connection
            .query_row(
                "SELECT track_json FROM track_snapshots LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(serde_json::from_str::<TrackMetadata>(&raw_track).is_ok());
        assert_eq!(db.recent(10).unwrap().len(), 3);
        assert_eq!(
            db.summary(1_699_999_000_000, 1_700_001_000_000, Some("local"))
                .unwrap()
                .plays,
            2
        );
        let local_album_id: Option<String> = db
            .connection
            .query_row(
                "SELECT album_id FROM track_snapshots WHERE source='local' LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(local_album_id.is_some_and(|value| value.len() == 64));
        let raw = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        assert!(!raw.contains("/private/music/secret.flac"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let coverage = result.coverage_started_at;
        db.clear().unwrap();
        let empty = db.summary(0, i64::MAX as u64, None).unwrap();
        assert_eq!(empty.plays, 0);
        assert_eq!(empty.coverage_started_at, coverage);
        let mut reopened = EventDatabase::open(&path).unwrap();
        assert_eq!(reopened.summary(0, i64::MAX as u64, None).unwrap().plays, 0);
    }
    #[test]
    fn event_store_v1_to_v2_migration_is_transactional_and_preserves_rows_and_coverage() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("sonante-event-v1-{}-{nonce}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let path = root.join("events.sqlite");
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TABLE event_meta(key TEXT PRIMARY KEY NOT NULL,value TEXT NOT NULL); INSERT INTO event_meta VALUES('coverage_started_at','123');
            CREATE TABLE play_events(id INTEGER PRIMARY KEY,played_at INTEGER NOT NULL,track_id TEXT NOT NULL,source TEXT NOT NULL,library_id TEXT,album_id TEXT,title TEXT NOT NULL,artist TEXT NOT NULL,album TEXT NOT NULL,track_json TEXT NOT NULL);
            CREATE INDEX play_events_time ON play_events(played_at); CREATE INDEX play_events_track_time ON play_events(track_id,played_at); CREATE INDEX play_events_source_time ON play_events(source,played_at); PRAGMA user_version=1;").unwrap();
        let track = serde_json::to_string(
            &event_entry(
                "Migration fixture",
                456,
                MediaLocator::Local {
                    uri: "Fixture/Album/one.flac".into(),
                },
            )
            .track,
        )
        .unwrap();
        connection.execute("INSERT INTO play_events(played_at,track_id,source,library_id,album_id,title,artist,album,track_json) VALUES(456,'stable-track','local','library','album','Migration fixture','Artist','Album',?1)",[track]).unwrap();
        drop(connection);
        let mut migrated = EventDatabase::open(&path).unwrap();
        assert_eq!(
            migrated
                .connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            2
        );
        let summary = migrated.summary(0, 1000, None).unwrap();
        assert_eq!(summary.plays, 1);
        assert_eq!(summary.coverage_started_at, 123);
        assert_eq!(
            migrated.recent(5).unwrap()[0].track.title,
            "Migration fixture"
        );
        drop(migrated);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
    #[test]
    fn event_capture_matches_playback_transition_semantics_and_restart_deduplicates_current_track()
    {
        let mut history = store();
        assert!(!history.observe("pause", Some(local(1)), 1));
        assert!(history.take_pending_event().is_none());
        assert!(history.observe("play", Some(local(1)), 2));
        assert!(history.take_pending_event().is_some());
        assert!(!history.observe("play", Some(local(1)), 3));
        assert!(history.take_pending_event().is_none());
        assert!(!history.observe("pause", Some(local(1)), 4));
        assert!(history.take_pending_event().is_none());
        assert!(!history.observe("play", Some(local(1)), 5));
        assert!(history.take_pending_event().is_none());
        history.observe("play", Some(local(2)), 6);
        assert!(history.take_pending_event().is_some());
        history.observe("stop", None, 7);
        assert!(history.take_pending_event().is_none());
        history.observe("play", Some(local(1)), 8);
        assert!(history.take_pending_event().is_some());
        let mut restarted = HistoryStore::new(history.path.clone());
        assert!(!restarted.observe("play", Some(local(1)), 9));
        assert!(restarted.take_pending_event().is_none());
        assert!(!restarted.observe("play", Some(local(1)), 10));
        restarted.observe("play", Some(local(3)), 11);
        assert!(restarted.take_pending_event().is_some());
    }
    fn playback(state: &str, elapsed: f64, repeat: bool) -> PlaybackStatus {
        PlaybackStatus { sound_delay_ms: 0,
            snapshot_consistent: true,
            processing: None,
            options: Some(crate::playback_options::PlaybackOptions {
                repeat,
                random: false,
                single: crate::playback_options::SingleMode::Off,
            }),
            state: state.into(),
            elapsed,
            duration: 100.0,
            audio_format: String::new(),
            current_media: None,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            thumb: None,
            plex_image: None,
            volume: crate::audio::VolumeStatus {
                value: 50,
                muted: false,
                writable: true,
                available: true,
                backend: crate::audio::VolumeBackend::MpdSoftware,
                direct_gain: None,
                direct_token: None,
                shared_token: None,
            },
            is_updating: false,
            playback_error: None, opening: false, notice: None
        }
    }
    #[test]
    fn repeat_mode_recognizes_track_wrap_but_backward_seek_without_repeat_is_not_a_play() {
        let mut history = store();
        let first = playback("play", 1.0, true);
        assert!(history.observe_playback(&first, Some(local(1)), 1));
        history.take_pending_event();
        let near_end = playback("play", 99.5, true);
        assert!(!history.observe_playback(&near_end, Some(local(1)), 2));
        assert!(history.take_pending_event().is_none());
        let wrapped = playback("play", 0.2, true);
        assert!(history.observe_playback(&wrapped, Some(local(1)), 3));
        assert!(history.take_pending_event().is_some());
        let seeking = playback("play", 80.0, false);
        assert!(!history.observe_playback(&seeking, Some(local(1)), 4));
        let seeked = playback("play", 0.2, false);
        assert!(!history.observe_playback(&seeked, Some(local(1)), 5));
        assert!(history.take_pending_event().is_none());
    }
    #[test]
    fn disabling_history_stops_events_but_explicit_clear_preserves_coverage_start() {
        let (mut db, _) = event_database();
        let mut history = store();
        history.configure(Some(false), false).unwrap();
        assert!(!history.observe("play", Some(local(1)), 1));
        assert!(history.take_pending_event().is_none());
        history.configure(Some(true), false).unwrap();
        assert!(history.observe("play", Some(local(2)), 2));
        let event = history.take_pending_event().unwrap();
        db.record(&event).unwrap();
        let start = db.coverage_started_at;
        db.clear().unwrap();
        assert_eq!(db.coverage_started_at, start);
        assert_eq!(db.summary(0, i64::MAX as u64, None).unwrap().plays, 0);
    }
    #[test]
    fn bounded_writer_publishes_repeated_events_in_order_and_clear_is_acknowledged() {
        let (db, path) = event_database();
        drop(db);
        let writer = EventWriter::new(path.clone());
        let locator = MediaLocator::Local {
            uri: "Fixture/Album/track.flac".into(),
        };
        writer.record(event_entry("Same", 10, locator.clone()));
        writer.record(event_entry("Same", 20, locator));
        let summary = writer.summary(0, 100, None).unwrap();
        assert_eq!(summary.plays, 2);
        assert_eq!(summary.distinct_tracks, 1);
        writer.clear().unwrap();
        assert_eq!(writer.summary(0, 100, None).unwrap().plays, 0);
        drop(writer);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
    #[test]
    fn indexed_aggregates_remain_bounded_at_one_hundred_thousand_and_one_million_events() {
        let (mut db, path) = event_database();
        let tx = db.connection.transaction().unwrap();
        let mut snapshots=tx.prepare("INSERT INTO track_snapshots(track_id,source,library_id,album_id,title,artist,album,track_json) VALUES(?1,'local','library','album','Fixture track','Fixture artist','Fixture album',?2)").unwrap();
        let json = r#"{"title":"Fixture track","artist":"Fixture artist","album":"Fixture album","thumb":null,"plex_image":null,"media_locator":{"kind":"local","uri":"Fixture/Album/track.flac"},"uri":"","duration":null}"#;
        let started = std::time::Instant::now();
        for index in 0..10_000_i64 {
            snapshots
                .execute(params![format!("track-{index}"), json])
                .unwrap();
        }
        drop(snapshots);
        let mut statement = tx
            .prepare("INSERT INTO play_events(played_at,track_id) VALUES(?1,?2)")
            .unwrap();
        for index in 0..100_000_i64 {
            statement
                .execute(params![
                    1_700_000_000_000_i64 + index * 60_000,
                    format!("track-{}", index % 10_000)
                ])
                .unwrap();
        }
        drop(statement);
        tx.commit().unwrap();
        let query_100k_started = std::time::Instant::now();
        let hundred_k = db.summary(0, i64::MAX as u64, None).unwrap();
        let query_100k = query_100k_started.elapsed();
        assert_eq!(hundred_k.plays, 100_000);
        assert_eq!(hundred_k.distinct_tracks, 10_000);
        let tx = db.connection.transaction().unwrap();
        let mut statement = tx
            .prepare("INSERT INTO play_events(played_at,track_id) VALUES(?1,?2)")
            .unwrap();
        for index in 100_000..1_000_000_i64 {
            statement
                .execute(params![
                    1_700_000_000_000_i64 + index * 60_000,
                    format!("track-{}", index % 10_000)
                ])
                .unwrap();
        }
        drop(statement);
        tx.commit().unwrap();
        let query_1m_started = std::time::Instant::now();
        let million = db.summary(0, i64::MAX as u64, None).unwrap();
        let query_1m = query_1m_started.elapsed();
        assert_eq!(million.plays, 1_000_000);
        assert_eq!(million.distinct_tracks, 10_000);
        let bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0)
            + std::fs::metadata(path.with_extension("sqlite-wal"))
                .map(|meta| meta.len())
                .unwrap_or(0);
        eprintln!("history-event-fixture rows=100k elapsed={:?} query={:?}; rows=1m query={:?}; db_plus_wal_bytes={bytes}",started.elapsed(),query_100k,query_1m);
        assert!(query_100k.as_secs() < 10 && query_1m.as_secs() < 10);
        drop(db);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
