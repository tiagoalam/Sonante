//! Persistent, source-scoped Local album thumbnails.
//!
//! The artwork database is deliberately separate from the catalog schema. A
//! single background worker resolves cache misses; UI commands only read one
//! BLOB or enqueue a bounded, deduplicated request.

use crate::sqlite_library::SqliteLibraryState;
use crate::ConfigState;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, State};

const MAX_PENDING: i64 = 512;
const MAX_CACHED_ROWS: i64 = 100_000;
const MAX_CACHED_BLOB_BYTES: i64 = 512 * 1024 * 1024;
const RETRY_AFTER_SECS: i64 = 60;
const WORKER_POLL: Duration = Duration::from_secs(1);
const THUMBNAIL_EDGE: u32 = 512;
const WORKER_EVENT: &str = "sonante-sqlite-artwork-ready";
const STATUS_RETRYABLE_NETWORK: i64 = 6;
const STATUS_RETRYABLE_READ: i64 = 7;
const STATUS_RETRYABLE_STORAGE: i64 = 8;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ThumbnailStatus {
    Ready,
    Pending,
    Missing,
    Invalid,
    Retryable,
    Deferred,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ThumbnailReply {
    status: ThumbnailStatus,
    data_uri: Option<String>,
}

impl ThumbnailReply {
    fn new(status: ThumbnailStatus) -> Self {
        Self {
            status,
            data_uri: None,
        }
    }
    fn ready(bytes: &[u8], mime: &str) -> Self {
        Self {
            status: ThumbnailStatus::Ready,
            data_uri: Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes))),
        }
    }
}

#[derive(Clone)]
pub(crate) struct SqliteArtworkState {
    inner: Arc<Inner>,
}

struct Inner {
    store: Option<Arc<ArtworkStore>>,
    requests: Mutex<ActiveRequests>,
    wake: (Mutex<bool>, Condvar),
    stopping: AtomicBool,
    worker_available: AtomicBool,
    worker: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Default)]
struct ActiveRequests {
    by_key: HashMap<String, HashSet<String>>,
    by_request: HashMap<String, String>,
}

struct ArtworkStore {
    connection: Mutex<Connection>,
}

#[derive(Debug)]
struct ArtworkJob {
    album_id: String,
    fingerprint: Vec<u8>,
}

#[derive(Debug)]
pub(crate) enum PreparedThumbnail {
    Found { bytes: Vec<u8> },
    Missing,
    Invalid,
    Stale,
}

impl ArtworkStore {
    fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
            let metadata =
                std::fs::symlink_metadata(parent).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err("ARTWORK_STORE_UNAVAILABLE".into());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                    .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
            }
        }
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {}
            Ok(_) => return Err("ARTWORK_STORE_UNAVAILABLE".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("ARTWORK_STORE_UNAVAILABLE".into()),
        }
        let connection = Connection::open(&path).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        connection
            .busy_timeout(Duration::from_secs(2))
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        connection
            .pragma_update(None, "synchronous", "NORMAL")
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let page_size: i64 = connection
            .pragma_query_value(None, "page_size", |row| row.get(0))
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        connection
            .pragma_update(
                None,
                "max_page_count",
                (MAX_CACHED_BLOB_BYTES / page_size.max(1)).max(1),
            )
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS artwork (
                album_id TEXT PRIMARY KEY NOT NULL,
                fingerprint BLOB NOT NULL,
                status INTEGER NOT NULL,
                mime TEXT,
                content BLOB,
                content_hash BLOB,
                origin INTEGER NOT NULL DEFAULT 0,
                retry_after INTEGER NOT NULL DEFAULT 0,
                priority INTEGER NOT NULL DEFAULT 0,
                requested_at INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS artwork_pending_order
                ON artwork(status, priority DESC, requested_at, album_id);",
            )
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        }
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn recover_interrupted(&self) -> Result<(), String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        connection
            .execute(
                "UPDATE artwork SET status=1,priority=0,updated_at=?1 WHERE status=2",
                params![unix_now()],
            )
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        connection
            .execute("UPDATE artwork SET priority=0 WHERE status=1", [])
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        Ok(())
    }

    fn request(&self, album_id: &str, fingerprint: &[u8]) -> Result<ThumbnailReply, String> {
        let now = unix_now();
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let found: Option<(Vec<u8>, i64, Option<String>, Option<Vec<u8>>, Option<Vec<u8>>, i64, i64)> = connection
            .query_row(
                "SELECT fingerprint,status,mime,content,content_hash,retry_after,origin FROM artwork WHERE album_id=?1",
                params![album_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)),
            ).optional().map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;

        if let Some((saved_fingerprint, status, mime, bytes, content_hash, retry_after, _origin)) =
            found
        {
            if saved_fingerprint == fingerprint {
                match status {
                    1 | 2 => {
                        connection.execute("UPDATE artwork SET priority=2,requested_at=?2 WHERE album_id=?1 AND status=1", params![album_id, now])
                            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
                        return Ok(ThumbnailReply::new(ThumbnailStatus::Pending));
                    }
                    3 => {
                        if let (Some(mime), Some(bytes)) = (mime, bytes) {
                            let digest = Sha256::digest(&bytes);
                            if content_hash.as_deref() == Some(digest.as_slice()) {
                                connection.execute(
                                    "UPDATE artwork SET requested_at=?2 WHERE album_id=?1 AND status=3",
                                    params![album_id, now],
                                ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
                                return Ok(ThumbnailReply::ready(&bytes, &mime));
                            }
                            connection
                                .execute(
                                    "DELETE FROM artwork WHERE album_id=?1 AND fingerprint=?2",
                                    params![album_id, fingerprint],
                                )
                                .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
                        }
                    }
                    4 | 5 => {
                        connection.execute(
                            "UPDATE artwork SET requested_at=?2 WHERE album_id=?1 AND status=?3",
                            params![album_id, now, status],
                        ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
                        return Ok(ThumbnailReply::new(if status == 4 {
                            ThumbnailStatus::Missing
                        } else {
                            ThumbnailStatus::Invalid
                        }));
                    }
                    6 | 7 | 8 if retry_after > now => {
                        return Ok(ThumbnailReply::new(ThumbnailStatus::Retryable))
                    }
                    _ => {}
                }
            }
        }

        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let queued: i64 = tx
            .query_row("SELECT COUNT(*) FROM artwork WHERE status=1", [], |row| {
                row.get(0)
            })
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        if queued >= MAX_PENDING {
            return Ok(ThumbnailReply::new(ThumbnailStatus::Deferred));
        }
        tx.execute(
            "INSERT INTO artwork(album_id,fingerprint,status,mime,content,content_hash,origin,retry_after,priority,requested_at,updated_at)
             VALUES(?1,?2,1,NULL,NULL,NULL,0,0,2,?3,?3)
             ON CONFLICT(album_id) DO UPDATE SET fingerprint=excluded.fingerprint,status=1,mime=NULL,content=NULL,content_hash=NULL,
               origin=0,retry_after=0,priority=2,requested_at=excluded.requested_at,updated_at=excluded.updated_at",
            params![album_id, fingerprint, now],
        ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        tx.commit().map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        Ok(ThumbnailReply::new(ThumbnailStatus::Pending))
    }

    fn peek(&self, album_id: &str, fingerprint: &[u8]) -> Result<ThumbnailReply, String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let found: Option<(Vec<u8>, i64, Option<String>, Option<Vec<u8>>, Option<Vec<u8>>)> = connection
            .query_row(
                "SELECT fingerprint,status,mime,content,content_hash FROM artwork WHERE album_id=?1",
                params![album_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .optional()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let Some((saved_fingerprint, status, mime, bytes, content_hash)) = found else {
            return Ok(ThumbnailReply::new(ThumbnailStatus::Missing));
        };
        if saved_fingerprint != fingerprint {
            return Ok(ThumbnailReply::new(ThumbnailStatus::Missing));
        }
        match status {
            1 | 2 => Ok(ThumbnailReply::new(ThumbnailStatus::Pending)),
            3 => match (mime.as_deref(), bytes.as_deref(), content_hash.as_deref()) {
                (Some("image/jpeg"), Some(bytes), Some(expected))
                    if expected == Sha256::digest(bytes).as_slice() =>
                {
                    Ok(ThumbnailReply::ready(bytes, "image/jpeg"))
                }
                _ => Ok(ThumbnailReply::new(ThumbnailStatus::Invalid)),
            },
            4 => Ok(ThumbnailReply::new(ThumbnailStatus::Missing)),
            5 => Ok(ThumbnailReply::new(ThumbnailStatus::Invalid)),
            6 | 7 | 8 => Ok(ThumbnailReply::new(ThumbnailStatus::Retryable)),
            _ => Ok(ThumbnailReply::new(ThumbnailStatus::Missing)),
        }
    }

    fn claim_next(&self) -> Result<Option<ArtworkJob>, String> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let job = tx.query_row(
            "SELECT album_id,fingerprint FROM artwork WHERE status=1 ORDER BY priority DESC,requested_at ASC,album_id ASC LIMIT 1",
            [], |row| Ok(ArtworkJob { album_id: row.get(0)?, fingerprint: row.get(1)? }),
        ).optional().map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        if let Some(job) = &job {
            tx.execute(
                "UPDATE artwork SET status=2,updated_at=?2 WHERE album_id=?1 AND status=1",
                params![job.album_id, unix_now()],
            )
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        }
        tx.commit().map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        Ok(job)
    }

    fn complete(
        &self,
        job: &ArtworkJob,
        status: i64,
        mime: Option<&str>,
        bytes: Option<&[u8]>,
        retry_after: i64,
    ) -> Result<(), String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        // A valid online image already present is not downgraded by a later
        // local miss; a verified local image may replace that online result.
        if matches!(status, 4 | 5) {
            let online: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM artwork WHERE album_id=?1 AND fingerprint=?2 AND status=3 AND origin=1)",
                params![job.album_id, job.fingerprint], |row| row.get(0),
            ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
            if online {
                return Ok(());
            }
        }
        let content_hash = bytes.map(|bytes| Sha256::digest(bytes).to_vec());
        let changed = connection.execute(
            "UPDATE artwork SET status=?3,mime=?4,content=?5,content_hash=?6,origin=0,retry_after=?7,updated_at=?8
             WHERE album_id=?1 AND fingerprint=?2 AND (status=2 OR (status=3 AND origin=1 AND ?3=3))",
            params![job.album_id, job.fingerprint, status, mime, bytes, content_hash, retry_after, unix_now()],
        ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        if changed > 0 {
            trim_completed_cache(&connection, Some(&job.album_id))?;
        }
        Ok(())
    }

    fn cancel_queued(&self, album_id: &str) {
        if let Ok(connection) = self.connection.lock() {
            let _ = connection.execute(
                "DELETE FROM artwork WHERE album_id=?1 AND status=1",
                params![album_id],
            );
        }
    }

    fn discard_processing(&self, job: &ArtworkJob) {
        if let Ok(connection) = self.connection.lock() {
            let _ = connection.execute(
                "DELETE FROM artwork WHERE album_id=?1 AND fingerprint=?2 AND status=2",
                params![job.album_id, job.fingerprint],
            );
        }
    }

    fn mark_storage_retryable(&self, job: &ArtworkJob) -> bool {
        let Ok(connection) = self.connection.lock() else {
            return false;
        };
        connection.execute(
            "UPDATE artwork SET status=?3,retry_after=?4,priority=0,updated_at=?5 WHERE album_id=?1 AND fingerprint=?2 AND status=2",
            params![job.album_id, job.fingerprint, STATUS_RETRYABLE_STORAGE, unix_now() + RETRY_AFTER_SECS, unix_now()],
        ).is_ok_and(|changed| changed == 1)
    }

    fn prune_source(&self, source_id: i64, current_ids: &[String]) -> Result<(), String> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        tx.execute_batch("CREATE TEMP TABLE IF NOT EXISTS artwork_current_ids(album_id TEXT PRIMARY KEY); DELETE FROM artwork_current_ids;")
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        {
            let mut insert = tx
                .prepare("INSERT OR IGNORE INTO artwork_current_ids(album_id) VALUES(?1)")
                .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
            for album_id in current_ids {
                insert
                    .execute(params![album_id])
                    .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
            }
        }
        let prefix = format!("sqlite:{source_id}:");
        tx.execute(
            "DELETE FROM artwork WHERE substr(album_id,1,length(?1))=?1 AND album_id NOT IN (SELECT album_id FROM artwork_current_ids)",
            params![prefix],
        ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        tx.commit().map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        Ok(())
    }

    fn remove_source(&self, source_id: i64) -> Result<(), String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let prefix = format!("sqlite:{source_id}:");
        connection
            .execute(
                "DELETE FROM artwork WHERE substr(album_id,1,length(?1))=?1",
                params![prefix],
            )
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        Ok(())
    }

    fn invalidate_negative_source(&self, source_id: i64) -> Result<(), String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let prefix = format!("sqlite:{source_id}:");
        connection.execute(
            "DELETE FROM artwork WHERE substr(album_id,1,length(?1))=?1 AND status IN (4,5,6,7)",
            params![prefix],
        ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        Ok(())
    }

    fn store_online(
        &self,
        album_id: &str,
        fingerprint: &[u8],
        bytes: &[u8],
    ) -> Result<bool, String> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let local_ready: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM artwork WHERE album_id=?1 AND fingerprint=?2 AND status=3 AND origin=0)",
            params![album_id, fingerprint], |row| row.get(0),
        ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        if local_ready {
            tx.commit().map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO artwork(album_id,fingerprint,status,mime,content,content_hash,origin,retry_after,requested_at,updated_at)
             VALUES(?1,?2,3,'image/jpeg',?3,?4,1,0,?5,?5)
             ON CONFLICT(album_id) DO UPDATE SET fingerprint=excluded.fingerprint,status=3,mime=excluded.mime,
               content=excluded.content,content_hash=excluded.content_hash,origin=1,retry_after=0,updated_at=excluded.updated_at",
            params![album_id, fingerprint, bytes, Sha256::digest(bytes).to_vec(), unix_now()],
        ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        tx.commit().map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        trim_completed_cache(&connection, Some(album_id))?;
        Ok(true)
    }

    fn counts(&self) -> Result<(i64, i64, i64), String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        connection.query_row(
            "SELECT COUNT(*),COALESCE(SUM(CASE WHEN status=1 THEN 1 ELSE 0 END),0),
             COALESCE(SUM(CASE WHEN status=2 THEN 1 ELSE 0 END),0) FROM artwork WHERE status IN (1,2,3,4,5,6,7,8)",
            [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE".into())
    }
}

/// Keep the persistent artwork database bounded while retaining the most
/// recently used completed entries. Pending and processing work is protected;
/// originals remain in the library and can regenerate an evicted thumbnail.
fn trim_completed_cache(
    connection: &Connection,
    protected_album: Option<&str>,
) -> Result<(), String> {
    trim_completed_cache_with_limits(
        connection,
        protected_album,
        MAX_CACHED_ROWS,
        MAX_CACHED_BLOB_BYTES,
    )
}

fn trim_completed_cache_with_limits(
    connection: &Connection,
    protected_album: Option<&str>,
    max_rows: i64,
    max_bytes: i64,
) -> Result<(), String> {
    let (rows, bytes): (i64, i64) = connection.query_row(
        "SELECT COUNT(*),COALESCE(SUM(length(content)),0) FROM artwork WHERE status IN (3,4,5,6,7,8)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
    let mut remaining_rows = rows;
    let mut remaining_bytes = bytes;
    let mut evict = Vec::new();
    if remaining_rows > max_rows || remaining_bytes > max_bytes {
        let mut statement = connection
            .prepare(
                "SELECT album_id,length(content) FROM artwork
             WHERE status IN (3,4,5,6,7,8) AND (?1 IS NULL OR album_id<>?1)
             ORDER BY requested_at ASC,updated_at ASC,album_id ASC",
            )
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        let candidates = statement
            .query_map(params![protected_album], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
        for candidate in candidates {
            if remaining_rows <= max_rows && remaining_bytes <= max_bytes {
                break;
            }
            let (album_id, content_bytes) = candidate.map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
            evict.push(album_id);
            remaining_rows -= 1;
            remaining_bytes -= content_bytes;
        }
    }
    if evict.is_empty() {
        // A single unusually large protected item can exceed the soft content
        // budget; retaining it avoids evicting everything else before the
        // current request gets a chance to display it.
        return Ok(());
    }
    for album_id in evict {
        connection
            .execute(
                "DELETE FROM artwork WHERE album_id=?1 AND status IN (3,4,5,6,7,8)",
                params![album_id],
            )
            .map_err(|_| "ARTWORK_STORE_UNAVAILABLE")?;
    }
    Ok(())
}

impl SqliteArtworkState {
    pub(crate) fn open(path: impl AsRef<Path>) -> Self {
        let store = match ArtworkStore::open(path) {
            Ok(store) => {
                let store = Arc::new(store);
                if store.recover_interrupted().is_ok() {
                    Some(store)
                } else {
                    None
                }
            }
            Err(_) => None,
        };
        Self {
            inner: Arc::new(Inner {
                store,
                requests: Mutex::new(ActiveRequests::default()),
                wake: (Mutex::new(false), Condvar::new()),
                stopping: AtomicBool::new(false),
                worker_available: AtomicBool::new(false),
                worker: Mutex::new(None),
            }),
        }
    }

    pub(crate) fn start_worker(&self, app: AppHandle, library: SqliteLibraryState) -> bool {
        let Ok(mut worker) = self.inner.worker.lock() else {
            return false;
        };
        if worker.is_some() {
            return true;
        }
        let inner = self.inner.clone();
        match thread::Builder::new()
            .name("sonante-artwork".into())
            .spawn(move || {
                worker_loop(inner, app, library);
            }) {
            Ok(handle) => {
                *worker = Some(handle);
                self.inner.worker_available.store(true, Ordering::Release);
                true
            }
            Err(_) => false,
        }
    }

    pub(crate) fn shutdown(&self) {
        self.inner.stopping.store(true, Ordering::Release);
        self.inner.wake.1.notify_all();
    }

    pub(crate) fn diagnostics(&self) -> Result<(i64, i64, i64), String> {
        self.inner
            .store
            .as_ref()
            .ok_or("ARTWORK_STORE_UNAVAILABLE")?
            .counts()
    }

    pub(crate) fn is_available(&self) -> bool {
        self.inner.store.is_some()
    }

    pub(crate) fn prune_source(&self, source_id: i64, album_ids: &[String]) -> Result<(), String> {
        self.inner
            .store
            .as_ref()
            .ok_or("ARTWORK_STORE_UNAVAILABLE")?
            .prune_source(source_id, album_ids)
    }

    pub(crate) fn remove_source(&self, source_id: i64) -> Result<(), String> {
        self.inner
            .store
            .as_ref()
            .ok_or("ARTWORK_STORE_UNAVAILABLE")?
            .remove_source(source_id)
    }

    pub(crate) fn invalidate_negative_source(&self, source_id: i64) -> Result<(), String> {
        self.inner
            .store
            .as_ref()
            .ok_or("ARTWORK_STORE_UNAVAILABLE")?
            .invalidate_negative_source(source_id)
    }

    fn request(
        &self,
        album_id: String,
        request_id: String,
        library: &SqliteLibraryState,
    ) -> Result<ThumbnailReply, String> {
        if request_id.is_empty() || request_id.len() > 128 {
            return Err("ARTWORK_REQUEST_INVALID".into());
        }
        if !self.inner.worker_available.load(Ordering::Acquire) {
            return Err("ARTWORK_WORKER_UNAVAILABLE".into());
        }
        let (canonical_id, fingerprint) = library.artwork_thumbnail_identity(&album_id)?;
        if canonical_id != album_id {
            return Err("SQLITE_ALBUM_ID_INVALID".into());
        }
        {
            let mut requests = self
                .inner
                .requests
                .lock()
                .map_err(|_| "ARTWORK_WORKER_UNAVAILABLE")?;
            requests
                .by_key
                .entry(album_id.clone())
                .or_default()
                .insert(request_id.clone());
            requests
                .by_request
                .insert(request_id.clone(), album_id.clone());
        }
        let Some(store) = self.inner.store.as_ref() else {
            self.remove_request(&request_id, false);
            return Err("ARTWORK_STORE_UNAVAILABLE".into());
        };
        let result = store.request(&album_id, &fingerprint);
        match result {
            Ok(reply) if reply.status == ThumbnailStatus::Pending => {
                let mut wake = self
                    .inner
                    .wake
                    .0
                    .lock()
                    .map_err(|_| "ARTWORK_WORKER_UNAVAILABLE")?;
                *wake = true;
                self.inner.wake.1.notify_one();
                Ok(reply)
            }
            Ok(reply) => {
                self.remove_request(&request_id, false);
                Ok(reply)
            }
            Err(error) => {
                self.remove_request(&request_id, false);
                Err(error)
            }
        }
    }

    fn peek(
        &self,
        album_id: String,
        library: &SqliteLibraryState,
    ) -> Result<ThumbnailReply, String> {
        let (canonical_id, fingerprint) = library.artwork_thumbnail_identity(&album_id)?;
        if canonical_id != album_id {
            return Err("SQLITE_ALBUM_ID_INVALID".into());
        }
        self.inner
            .store
            .as_ref()
            .ok_or("ARTWORK_STORE_UNAVAILABLE")?
            .peek(&album_id, &fingerprint)
    }

    pub(crate) fn cached_thumbnail_bytes(
        &self,
        album_id: &str,
        library: &SqliteLibraryState,
    ) -> Result<(ThumbnailStatus, Option<Vec<u8>>), String> {
        let reply = self.peek(album_id.to_owned(), library)?;
        if reply.status != ThumbnailStatus::Ready { return Ok((reply.status, None)); }
        let Some(data_uri) = reply.data_uri else { return Ok((ThumbnailStatus::Invalid, None)); };
        let Some(encoded) = data_uri.strip_prefix("data:image/jpeg;base64,") else { return Ok((ThumbnailStatus::Invalid, None)); };
        let bytes = STANDARD.decode(encoded).map_err(|_| "ARTWORK_IMAGE_INVALID")?;
        if bytes.len() > 2 * 1024 * 1024 || !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            return Err("ARTWORK_IMAGE_INVALID".into());
        }
        Ok((ThumbnailStatus::Ready, Some(bytes)))
    }

    fn cancel(&self, request_id: &str) {
        self.remove_request(request_id, true);
    }

    fn remove_request(&self, request_id: &str, cancel_job: bool) {
        let Ok(mut requests) = self.inner.requests.lock() else {
            return;
        };
        let Some(key) = requests.by_request.remove(request_id) else {
            return;
        };
        if let Some(consumers) = requests.by_key.get_mut(&key) {
            consumers.remove(request_id);
            if consumers.is_empty() {
                requests.by_key.remove(&key);
                if cancel_job {
                    if let Some(store) = &self.inner.store {
                        store.cancel_queued(&key);
                    }
                }
            }
        }
    }

    fn store_online(
        &self,
        album_id: &str,
        data_uri: &str,
        library: &SqliteLibraryState,
    ) -> Result<bool, String> {
        if data_uri.len() > 24 * 1024 * 1024 {
            return Err("ARTWORK_IMAGE_INVALID".into());
        }
        let (mime, encoded) = data_uri
            .strip_prefix("data:image/")
            .and_then(|body| body.split_once(","))
            .ok_or_else(|| "ARTWORK_IMAGE_INVALID".to_owned())?;
        let mime = mime
            .strip_suffix(";base64")
            .ok_or_else(|| "ARTWORK_IMAGE_INVALID".to_owned())?;
        if !matches!(mime, "jpeg" | "jpg" | "png" | "webp") {
            return Err("ARTWORK_IMAGE_INVALID".into());
        }
        let original = STANDARD
            .decode(encoded)
            .map_err(|_| "ARTWORK_IMAGE_INVALID")?;
        if original.len() > 16 * 1024 * 1024 {
            return Err("ARTWORK_IMAGE_INVALID".into());
        }
        let image = crate::local_import_artwork::thumbnail_jpeg_bytes(&original, THUMBNAIL_EDGE)
            .ok_or_else(|| "ARTWORK_IMAGE_INVALID".to_owned())?;
        let (canonical_id, fingerprint) = library.artwork_thumbnail_identity(album_id)?;
        if canonical_id != album_id {
            return Err("SQLITE_ALBUM_ID_INVALID".into());
        }
        let store = self
            .inner
            .store
            .as_ref()
            .ok_or("ARTWORK_STORE_UNAVAILABLE")?;
        store.store_online(album_id, &fingerprint, &image)
    }
}

fn worker_loop(inner: Arc<Inner>, app: AppHandle, library: SqliteLibraryState) {
    let Some(store) = inner.store.clone() else {
        return;
    };
    loop {
        if inner.stopping.load(Ordering::Acquire) {
            break;
        }
        match store.claim_next() {
            Ok(Some(job)) => {
                let prepared =
                    library.prepare_album_artwork_thumbnail(&job.album_id, &job.fingerprint);
                let (status, mime, bytes, retry_after) = match prepared {
                    Ok(PreparedThumbnail::Found { bytes }) => {
                        match crate::local_import_artwork::thumbnail_jpeg_bytes(
                            &bytes,
                            THUMBNAIL_EDGE,
                        ) {
                            Some(thumbnail) => (3, Some("image/jpeg"), Some(thumbnail), 0),
                            None => (5, None, None, 0),
                        }
                    }
                    Ok(PreparedThumbnail::Missing) => (4, None, None, 0),
                    Ok(PreparedThumbnail::Invalid) => (5, None, None, 0),
                    Err(error) if invalid_artwork_failure(&error) => (5, None, None, 0),
                    Err(error) => (
                        if network_failure(&error) {
                            STATUS_RETRYABLE_NETWORK
                        } else {
                            STATUS_RETRYABLE_READ
                        },
                        None,
                        None,
                        unix_now() + RETRY_AFTER_SECS,
                    ),
                    Ok(PreparedThumbnail::Stale) => (0, None, None, 0),
                };
                let publish_ready = if status != 0 {
                    match store.complete(&job, status, mime, bytes.as_deref(), retry_after) {
                        Ok(()) => true,
                        Err(_) => store.mark_storage_retryable(&job),
                    }
                } else {
                    store.discard_processing(&job);
                    false
                };
                if publish_ready
                    && !inner.stopping.load(Ordering::Acquire)
                    && inner
                        .requests
                        .lock()
                        .ok()
                        .is_some_and(|requests| requests.by_key.contains_key(&job.album_id))
                {
                    let _ = app.emit(WORKER_EVENT, job.album_id.clone());
                }
            }
            Ok(None) => {
                let mut pending = match inner.wake.0.lock() {
                    Ok(value) => value,
                    Err(_) => break,
                };
                if !*pending && !inner.stopping.load(Ordering::Acquire) {
                    pending = match inner.wake.1.wait(pending) {
                        Ok(guard) => guard,
                        Err(_) => break,
                    };
                }
                *pending = false;
            }
            Err(_) => {
                let mut pending = match inner.wake.0.lock() {
                    Ok(value) => value,
                    Err(_) => break,
                };
                let result = inner.wake.1.wait_timeout(pending, WORKER_POLL);
                match result {
                    Ok((guard, _)) => pending = guard,
                    Err(_) => break,
                }
                *pending = false;
            }
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .min(i64::MAX as u64) as i64
}

fn network_failure(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    [
        "network is unreachable",
        "network is down",
        "no route to host",
        "host unreachable",
        "host is down",
        "connection timed out",
        "stale file handle",
        "transport endpoint is not connected",
    ]
    .iter()
    .any(|hint| lower.contains(hint))
}

fn invalid_artwork_failure(error: &str) -> bool {
    [
        "cover entry is a symlink",
        "cover entry is not a regular file",
        "cover file exceeds size limit",
        "cover path changed or contains a symlink",
    ]
    .iter()
    .any(|hint| error.contains(hint))
}

#[tauri::command]
pub(crate) async fn sqlite_library_artwork_thumbnail(
    album_id: String,
    request_id: String,
    artwork: State<'_, SqliteArtworkState>,
    library: State<'_, SqliteLibraryState>,
) -> Result<ThumbnailReply, String> {
    let artwork = artwork.inner().clone();
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || artwork.request(album_id, request_id, &library))
        .await
        .map_err(|_| "ARTWORK_WORKER_UNAVAILABLE".to_owned())?
}

/// Development-only, read-only lookup for isolating grid behavior. It only
/// reads a verified BLOB from the artwork database and never enqueues work.
#[tauri::command]
pub(crate) async fn sqlite_library_artwork_thumbnail_cached(
    album_id: String,
    artwork: State<'_, SqliteArtworkState>,
    library: State<'_, SqliteLibraryState>,
) -> Result<ThumbnailReply, String> {
    if !cfg!(debug_assertions) {
        return Err("GRID_DIAGNOSTIC_UNAVAILABLE".into());
    }
    let artwork = artwork.inner().clone();
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || artwork.peek(album_id, &library))
        .await
        .map_err(|_| "ARTWORK_STORE_UNAVAILABLE".to_owned())?
}

#[tauri::command]
pub(crate) async fn sqlite_library_artwork_cancel(
    request_id: String,
    artwork: State<'_, SqliteArtworkState>,
) -> Result<(), String> {
    artwork.cancel(&request_id);
    Ok(())
}

#[tauri::command]
pub(crate) async fn sqlite_library_store_online_artwork_thumbnail(
    app: AppHandle,
    album_id: String,
    data_uri: String,
    artwork: State<'_, SqliteArtworkState>,
    library: State<'_, SqliteLibraryState>,
    config: State<'_, ConfigState>,
) -> Result<(), String> {
    let online_enabled = config
        .0
        .lock()
        .map_err(|_| "CONFIG_UNAVAILABLE")?
        .online_artwork_enabled;
    if !online_enabled {
        return Err("ONLINE_ARTWORK_DISABLED".into());
    }
    let artwork = artwork.inner().clone();
    let library = library.inner().clone();
    let event_id = album_id.clone();
    let changed = tauri::async_runtime::spawn_blocking(move || {
        artwork.store_online(&album_id, &data_uri, &library)
    })
    .await
    .map_err(|_| "ARTWORK_WORKER_UNAVAILABLE".to_owned())??;
    if changed {
        let _ = app.emit(WORKER_EVENT, event_id);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn sqlite_library_artwork_diagnostics(
    artwork: State<'_, SqliteArtworkState>,
) -> Result<(i64, i64, i64), String> {
    artwork.diagnostics()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(path: &Path) -> ArtworkStore {
        ArtworkStore::open(path).unwrap()
    }

    #[test]
    fn persistent_blob_lookup_is_one_row_and_fingerprint_change_invalidates_it() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("artwork.sqlite3");
        let fingerprint = [7u8; 32];
        let sample: [u8; 6] = [0xff, 0xd8, 0xff, 0x01, 0xff, 0xd9];
        {
            let cache = store(&path);
            let connection = cache.connection.lock().unwrap();
            let tx = connection.unchecked_transaction().unwrap();
            for index in 0..10_000 {
                tx.execute(
                    "INSERT INTO artwork(album_id,fingerprint,status,mime,content,content_hash,origin) VALUES(?1,?2,3,'image/jpeg',?3,?4,0)",
                    params![format!("sqlite:1:{index}"), fingerprint.as_slice(), sample.as_slice(), Sha256::digest(sample).to_vec()],
                ).unwrap();
            }
            tx.commit().unwrap();
        }
        let cache = store(&path);
        let hit = cache.request("sqlite:1:9999", &fingerprint).unwrap();
        assert_eq!(hit.status, ThumbnailStatus::Ready);
        assert_eq!(
            hit.data_uri.as_deref(),
            Some("data:image/jpeg;base64,/9j/Af/Z")
        );
        let changed = cache.request("sqlite:1:9999", &[8u8; 32]).unwrap();
        assert_eq!(changed.status, ThumbnailStatus::Pending);
        let connection = cache.connection.lock().unwrap();
        let (status, blob): (i64, Option<Vec<u8>>) = connection
            .query_row(
                "SELECT status,content FROM artwork WHERE album_id='sqlite:1:9999'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, 1);
        assert_eq!(blob, None);
        drop(connection);
        drop(cache);
        let bytes = std::fs::metadata(&path).unwrap().len();
        eprintln!(
            "synthetic 10,000-row artwork SQLite file: {bytes} bytes with six-byte test payloads"
        );
    }

    #[test]
    fn ready_and_confirmed_missing_records_survive_reopen_without_source_reads() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("artwork.sqlite3");
        let fingerprint = [2u8; 32];
        {
            let cache = store(&path);
            let connection = cache.connection.lock().unwrap();
            connection.execute(
                "INSERT INTO artwork(album_id,fingerprint,status,mime,content,content_hash,origin) VALUES('sqlite:2:YQ',?1,3,'image/jpeg',x'ffd8ffd9',?2,0)",
                params![fingerprint.as_slice(), Sha256::digest([0xff,0xd8,0xff,0xd9]).to_vec()],
            ).unwrap();
            connection
                .execute(
                    "INSERT INTO artwork(album_id,fingerprint,status) VALUES('sqlite:2:Yg',?1,4)",
                    params![fingerprint.as_slice()],
                )
                .unwrap();
        }
        let cache = store(&path);
        assert_eq!(
            cache.request("sqlite:2:YQ", &fingerprint).unwrap().status,
            ThumbnailStatus::Ready
        );
        assert_eq!(
            cache.request("sqlite:2:Yg", &fingerprint).unwrap().status,
            ThumbnailStatus::Missing
        );
        assert!(
            cache.claim_next().unwrap().is_none(),
            "cache hits and negative hits do not enqueue filesystem work"
        );
    }

    #[test]
    fn diagnostic_peek_reads_only_persisted_rows_without_enqueuing_or_mutating() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let fingerprint = [3u8; 32];
        let bytes = [0xff, 0xd8, 0xff, 0xd9];
        let connection = cache.connection.lock().unwrap();
        connection.execute(
            "INSERT INTO artwork(album_id,fingerprint,status,mime,content,content_hash) VALUES('sqlite:3:ready',?1,3,'image/jpeg',?2,?3)",
            params![fingerprint.as_slice(), bytes.as_slice(), Sha256::digest(bytes).to_vec()],
        ).unwrap();
        connection
            .execute(
                "INSERT INTO artwork(album_id,fingerprint,status) VALUES('sqlite:3:missing',?1,4)",
                params![fingerprint.as_slice()],
            )
            .unwrap();
        drop(connection);

        let ready = cache.peek("sqlite:3:ready", &fingerprint).unwrap();
        assert_eq!(ready.status, ThumbnailStatus::Ready);
        assert_eq!(
            ready.data_uri.as_deref(),
            Some("data:image/jpeg;base64,/9j/2Q==")
        );
        assert_eq!(
            cache.peek("sqlite:3:missing", &fingerprint).unwrap().status,
            ThumbnailStatus::Missing
        );
        assert_eq!(
            cache.peek("sqlite:3:ready", &[4u8; 32]).unwrap().status,
            ThumbnailStatus::Missing
        );
        assert_eq!(cache.counts().unwrap(), (2, 0, 0));
        assert!(
            cache.claim_next().unwrap().is_none(),
            "a cache-only peek never schedules local artwork work"
        );
        let connection = cache.connection.lock().unwrap();
        let status: i64 = connection
            .query_row(
                "SELECT status FROM artwork WHERE album_id='sqlite:3:ready'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            status, 3,
            "a stale fingerprint observation does not invalidate or rewrite the stored row"
        );
    }

    #[test]
    fn corrupt_persistent_thumbnail_is_invalidated_and_queued_for_recovery() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let fingerprint = [5u8; 32];
        let bytes = [0xffu8, 0xd8, 0xff, 0xd9];
        let connection = cache.connection.lock().unwrap();
        connection.execute(
            "INSERT INTO artwork(album_id,fingerprint,status,mime,content,content_hash) VALUES('sqlite:9:YQ',?1,3,'image/jpeg',?2,x'00000000')",
            params![fingerprint.as_slice(), bytes.as_slice()],
        ).unwrap();
        drop(connection);
        assert_eq!(
            cache.request("sqlite:9:YQ", &fingerprint).unwrap().status,
            ThumbnailStatus::Pending
        );
        assert_eq!(cache.claim_next().unwrap().unwrap().album_id, "sqlite:9:YQ");
    }

    #[test]
    fn online_previews_persist_but_verified_local_artwork_keeps_precedence() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let fingerprint = [3u8; 32];
        let online = [0xff, 0xd8, 0xff, 0x01, 0xff, 0xd9];
        let local = [0xff, 0xd8, 0xff, 0x02, 0xff, 0xd9];
        assert!(cache
            .store_online("sqlite:6:YQ", &fingerprint, &online)
            .unwrap());
        let job = ArtworkJob {
            album_id: "sqlite:6:YQ".into(),
            fingerprint: fingerprint.to_vec(),
        };
        cache
            .complete(&job, 3, Some("image/jpeg"), Some(&local), 0)
            .unwrap();
        let result = cache.request("sqlite:6:YQ", &fingerprint).unwrap();
        let expected = format!("data:image/jpeg;base64,{}", STANDARD.encode(local));
        assert_eq!(result.data_uri.as_deref(), Some(expected.as_str()));
        assert!(
            !cache
                .store_online("sqlite:6:YQ", &fingerprint, &online)
                .unwrap(),
            "online data never overwrites an already verified local preview"
        );
    }

    #[test]
    fn work_queue_is_bounded_and_cancelled_visibility_does_not_remain_queued() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let fingerprint = [9u8; 32];
        for index in 0..MAX_PENDING {
            assert_eq!(
                cache
                    .request(&format!("sqlite:3:{index}"), &fingerprint)
                    .unwrap()
                    .status,
                ThumbnailStatus::Pending
            );
        }
        assert_eq!(
            cache
                .request("sqlite:3:overflow", &fingerprint)
                .unwrap()
                .status,
            ThumbnailStatus::Deferred
        );
        cache.cancel_queued("sqlite:3:1");
        assert_eq!(
            cache
                .request("sqlite:3:overflow", &fingerprint)
                .unwrap()
                .status,
            ThumbnailStatus::Pending
        );
        assert_eq!(cache.counts().unwrap().1, MAX_PENDING);
    }

    #[test]
    fn identical_album_jobs_are_deduplicated_and_interrupted_work_resumes_after_reopen() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("artwork.sqlite3");
        let fingerprint = [6u8; 32];
        {
            let cache = store(&path);
            assert_eq!(
                cache
                    .request("sqlite:3:deduplicated", &fingerprint)
                    .unwrap()
                    .status,
                ThumbnailStatus::Pending
            );
            assert_eq!(
                cache
                    .request("sqlite:3:deduplicated", &fingerprint)
                    .unwrap()
                    .status,
                ThumbnailStatus::Pending
            );
            assert_eq!(
                cache.counts().unwrap().1,
                1,
                "one canonical album retains one preparation row"
            );
        }
        let cache = store(&path);
        cache.recover_interrupted().unwrap();
        assert_eq!(
            cache.claim_next().unwrap().unwrap().album_id,
            "sqlite:3:deduplicated"
        );
    }

    #[test]
    fn storage_write_failure_backoff_is_read_as_retryable() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let fingerprint = [7u8; 32];
        cache.request("sqlite:3:storage", &fingerprint).unwrap();
        let job = cache.claim_next().unwrap().unwrap();
        assert!(cache.mark_storage_retryable(&job));
        assert_eq!(
            cache
                .request("sqlite:3:storage", &fingerprint)
                .unwrap()
                .status,
            ThumbnailStatus::Retryable
        );
    }

    #[test]
    fn currently_visible_artwork_is_claimed_before_resumed_background_work() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let connection = cache.connection.lock().unwrap();
        connection.execute("INSERT INTO artwork(album_id,fingerprint,status,priority,requested_at) VALUES('sqlite:1:old',x'01',1,0,1)", []).unwrap();
        connection.execute("INSERT INTO artwork(album_id,fingerprint,status,priority,requested_at) VALUES('sqlite:1:visible',x'02',1,2,9)", []).unwrap();
        drop(connection);
        assert_eq!(
            cache.claim_next().unwrap().unwrap().album_id,
            "sqlite:1:visible"
        );
    }

    #[test]
    fn unavailable_or_corrupt_path_fails_closed_without_rewriting_it() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("not-a-database");
        std::fs::create_dir(&directory).unwrap();
        assert!(ArtworkStore::open(&directory).is_err());
        assert!(directory.is_dir());
    }

    #[test]
    fn filesystem_failure_classes_remain_distinct_without_exposing_errors_to_the_ui() {
        assert!(network_failure("cannot open root directory: Host is down"));
        assert!(!network_failure(
            "cannot read validated cover file: Input/output error"
        ));
        assert!(!network_failure(
            "cannot read validated cover file: Permission denied"
        ));
        assert!(!network_failure("cover entry is a symlink"));
        assert!(invalid_artwork_failure("cover entry is a symlink"));
        assert!(!invalid_artwork_failure(
            "cannot read validated cover file: Permission denied"
        ));
    }

    #[test]
    fn pruning_deletes_only_orphans_for_one_source() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let fingerprint = [4u8; 32];
        let connection = cache.connection.lock().unwrap();
        for id in ["sqlite:4:YQ", "sqlite:4:Yg", "sqlite:5:Yw"] {
            connection
                .execute(
                    "INSERT INTO artwork(album_id,fingerprint,status) VALUES(?1,?2,4)",
                    params![id, fingerprint.as_slice()],
                )
                .unwrap();
        }
        drop(connection);
        cache.prune_source(4, &["sqlite:4:YQ".into()]).unwrap();
        let connection = cache.connection.lock().unwrap();
        let rows: Vec<String> = connection
            .prepare("SELECT album_id FROM artwork ORDER BY album_id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows, ["sqlite:4:YQ", "sqlite:5:Yw"]);
    }

    #[test]
    fn persistent_cache_evicts_oldest_completed_entries_with_row_and_blob_limits() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let connection = cache.connection.lock().unwrap();
        for (id, requested_at, bytes) in [
            ("sqlite:7:old", 1, Some(vec![1u8; 4])),
            ("sqlite:7:recent", 9, Some(vec![2u8; 4])),
            ("sqlite:7:protected", 10, Some(vec![3u8; 4])),
            ("sqlite:7:missing", 2, None),
            ("sqlite:7:pending", 0, None),
        ] {
            connection.execute(
                "INSERT INTO artwork(album_id,fingerprint,status,mime,content,requested_at,updated_at)
                 VALUES(?1,x'01',?2,?3,?4,?5,?5)",
                params![
                    id,
                    if id.ends_with("pending") { 1 } else if id.ends_with("missing") { 4 } else { 3 },
                    if bytes.is_some() { Some("image/jpeg") } else { None },
                    bytes,
                    requested_at,
                ],
            ).unwrap();
        }
        trim_completed_cache_with_limits(&connection, Some("sqlite:7:protected"), 3, 8).unwrap();
        let remaining: Vec<String> = connection
            .prepare("SELECT album_id FROM artwork ORDER BY album_id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            remaining,
            [
                "sqlite:7:missing",
                "sqlite:7:pending",
                "sqlite:7:protected",
                "sqlite:7:recent",
            ]
        );
    }

    #[test]
    fn source_verification_invalidates_negative_rows_without_reprocessing_valid_images() {
        let root = tempfile::tempdir().unwrap();
        let cache = store(&root.path().join("artwork.sqlite3"));
        let fingerprint = [4u8; 32];
        let bytes = [0xff, 0xd8, 0xff, 0xd9];
        let connection = cache.connection.lock().unwrap();
        connection.execute("INSERT INTO artwork(album_id,fingerprint,status,mime,content,content_hash) VALUES('sqlite:8:ready',?1,3,'image/jpeg',?2,?3)",
            params![fingerprint.as_slice(), bytes.as_slice(), Sha256::digest(bytes).to_vec()]).unwrap();
        connection
            .execute(
                "INSERT INTO artwork(album_id,fingerprint,status) VALUES('sqlite:8:missing',?1,4)",
                params![fingerprint.as_slice()],
            )
            .unwrap();
        drop(connection);
        cache.invalidate_negative_source(8).unwrap();
        let connection = cache.connection.lock().unwrap();
        let rows: Vec<(String, i64)> = connection
            .prepare("SELECT album_id,status FROM artwork ORDER BY album_id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows, [("sqlite:8:ready".into(), 3)]);
    }
}
