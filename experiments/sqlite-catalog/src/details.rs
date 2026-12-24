//! Facts read from the files that the first scans did not keep: bit depth and
//! composers. They live in tables of their own, so filling them for a library
//! that is already indexed never touches a track, its identity, its favorites
//! or the date it was added.
use super::{metadata, mounts, path_codec, scanner, Catalog, Connection, Result, Transaction};
use rusqlite::{params, OptionalExtension};
use std::path::{Path, PathBuf};

pub(crate) const SCHEMA: &str = "CREATE TABLE track_details(\
    source_id INTEGER NOT NULL, relative_path BLOB NOT NULL,\
    reader_version INTEGER NOT NULL CHECK(reader_version >= 1),\
    size INTEGER NOT NULL CHECK(size >= 0), mtime_ns INTEGER NOT NULL,\
    bit_depth INTEGER CHECK(bit_depth IS NULL OR bit_depth BETWEEN 1 AND 64),\
    PRIMARY KEY(source_id,relative_path),\
    FOREIGN KEY(source_id,relative_path) REFERENCES tracks(source_id,relative_path) ON DELETE CASCADE);\
    CREATE TABLE track_composers(\
    source_id INTEGER NOT NULL, relative_path BLOB NOT NULL,\
    ordinal INTEGER NOT NULL CHECK(ordinal >= 1), value TEXT NOT NULL CHECK(length(value)>0),\
    PRIMARY KEY(source_id,relative_path,ordinal),\
    FOREIGN KEY(source_id,relative_path) REFERENCES track_details(source_id,relative_path) ON DELETE CASCADE);";

/// Raised when the reader learns something new; older rows are then read again.
const READER_VERSION: i64 = 1;
const MAX_COMPOSERS: usize = 64;
const MAX_COMPOSER_BYTES: usize = 1024;
/// Joins composers in one column; it never appears inside a stored name.
pub(crate) const SEPARATOR: char = '\u{1f}';

pub(crate) fn validate_schema(connection: &Connection) -> Result<()> {
    super::validate_table_columns(connection, "track_details", &[
        ("source_id", "INTEGER", 1, 1), ("relative_path", "BLOB", 1, 2),
        ("reader_version", "INTEGER", 1, 0), ("size", "INTEGER", 1, 0),
        ("mtime_ns", "INTEGER", 1, 0), ("bit_depth", "INTEGER", 0, 0),
    ])?;
    super::validate_table_columns(connection, "track_composers", &[
        ("source_id", "INTEGER", 1, 1), ("relative_path", "BLOB", 1, 2),
        ("ordinal", "INTEGER", 1, 3), ("value", "TEXT", 1, 0),
    ])?;
    for (table, parent) in [("track_details", "tracks"), ("track_composers", "track_details")] {
        let found: i64 = connection.query_row(
            &format!("SELECT count(*) FROM pragma_foreign_key_list('{table}') WHERE \"table\"=?1 AND on_delete='CASCADE'"),
            [parent], |row| row.get(0),
        ).map_err(|error| format!("track details schema: {error}"))?;
        if found != 2 { return Err(format!("{table} is missing its cascade foreign key")); }
    }
    Ok(())
}

/// Several values of the tag stay several; one value is never divided here.
fn composers(values: &[String]) -> Vec<String> {
    let mut found = Vec::<String>::new();
    for value in values {
        let value = value.split(char::is_control).collect::<Vec<_>>().join(" ");
        let value = value.trim();
        if value.is_empty() || value.len() > MAX_COMPOSER_BYTES || found.iter().any(|known| known == value) { continue; }
        found.push(value.to_owned());
        if found.len() == MAX_COMPOSERS { break; }
    }
    found
}

pub(crate) fn split(joined: Option<String>) -> Vec<String> {
    joined.map(|value| value.split(SEPARATOR).map(str::to_owned).collect()).unwrap_or_default()
}

/// Writes nothing unless the catalog still holds the same file.
pub(crate) fn write(
    transaction: &Transaction<'_>, source_id: i64, relative: &[u8], size: i64, mtime_ns: i64,
    values: Option<&metadata::Values>,
) -> Result<bool> {
    let failed = |error: rusqlite::Error| format!("write track details: {error}");
    let current: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM tracks WHERE source_id=?1 AND relative_path=?2 AND size=?3 AND mtime_ns=?4)",
        params![source_id, relative, size, mtime_ns], |row| row.get(0),
    ).map_err(failed)?;
    if !current { return Ok(false); }
    let bits = values.and_then(|values| values.bit_depth).filter(|bits| (1..=64).contains(bits));
    transaction.execute("DELETE FROM track_composers WHERE source_id=?1 AND relative_path=?2", params![source_id, relative]).map_err(failed)?;
    transaction.execute(
        "INSERT INTO track_details(source_id,relative_path,reader_version,size,mtime_ns,bit_depth) VALUES(?1,?2,?3,?4,?5,?6) \
         ON CONFLICT(source_id,relative_path) DO UPDATE SET reader_version=excluded.reader_version,size=excluded.size,\
            mtime_ns=excluded.mtime_ns,bit_depth=excluded.bit_depth",
        params![source_id, relative, READER_VERSION, size, mtime_ns, bits],
    ).map_err(failed)?;
    for (index, composer) in composers(values.map(|values| values.composers.as_slice()).unwrap_or_default()).iter().enumerate() {
        transaction.execute(
            "INSERT INTO track_composers(source_id,relative_path,ordinal,value) VALUES(?1,?2,?3,?4)",
            params![source_id, relative, index as i64 + 1, composer],
        ).map_err(failed)?;
    }
    Ok(true)
}

/// One indexed file whose details were not read yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingDetails {
    pub source_id: i64,
    pub relative_path: PathBuf,
    size: i64,
    mtime_ns: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DetailsProgress {
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DetailsRead {
    pub written: usize,
    /// Files that could not be opened now. They stay pending.
    pub unreadable: usize,
    /// Sources whose folder is not there. Their files stay pending and none of them is tried.
    pub away: Vec<i64>,
}

// Files that the tag reader refuses have no details to read, and must not be
// offered again and again.
const READABLE: &str = "FROM tracks t JOIN sources s ON s.id=t.source_id \
    JOIN track_metadata m ON m.source_id=t.source_id AND m.relative_path=t.relative_path \
        AND m.attempt_status IN (1,2) AND m.success_size=t.size AND m.success_mtime_ns=t.mtime_ns";
const MISSING: &str = "NOT EXISTS(SELECT 1 FROM track_details d WHERE d.source_id=t.source_id AND d.relative_path=t.relative_path \
        AND d.size=t.size AND d.mtime_ns=t.mtime_ns AND d.reader_version>=?1)";

impl Catalog {
    pub fn details_progress(&self) -> Result<DetailsProgress> {
        let (total, missing): (i64, i64) = self.db.connection.query_row(
            &format!("SELECT count(*), coalesce(sum({MISSING}),0) {READABLE}"), [READER_VERSION],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).map_err(|error| format!("read track details progress: {error}"))?;
        let total = usize::try_from(total).unwrap_or(0);
        Ok(DetailsProgress { done: total.saturating_sub(usize::try_from(missing).unwrap_or(0)), total })
    }

    pub fn pending_details(&self) -> Result<Vec<PendingDetails>> {
        let mut statement = self.db.connection.prepare(&format!(
            "SELECT t.source_id,s.path_format,t.relative_path,t.size,t.mtime_ns {READABLE} WHERE {MISSING} ORDER BY t.source_id,t.relative_path"
        )).map_err(|error| format!("read pending track details: {error}"))?;
        let rows = statement.query_map([READER_VERSION], |row| Ok((
            row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, Vec<u8>>(2)?, row.get::<_, i64>(3)?, row.get::<_, i64>(4)?,
        ))).map_err(|error| format!("read pending track details: {error}"))?;
        rows.map(|row| {
            let (source_id, format, relative, size, mtime_ns) = row.map_err(|error| format!("read pending track details: {error}"))?;
            Ok(PendingDetails { source_id, relative_path: path_codec::decode_relative(format, &relative)?, size, mtime_ns })
        }).collect()
    }

    /// Reads a few files, then writes them in one short transaction. The write
    /// lock is never held while a file is being read. `keep_going` is asked
    /// before every file; what was already read is still written.
    pub fn read_pending_details(&mut self, items: &[PendingDetails], keep_going: &dyn Fn() -> bool) -> Result<DetailsRead> {
        let mut read = Vec::new();
        let mut result = DetailsRead::default();
        for item in items {
            if !keep_going() { break; }
            if result.away.contains(&item.source_id) { continue; }
            let Some(root) = self.details_root(item.source_id)? else { continue };
            // This reading is never worth a mount. One failure is enough to look at the folder,
            // and the other files of a folder that is not there are not tried.
            let values = mounts::quietly(|| {
                if mounts::asleep(&root) { return None; }
                read_file(&root, item).map(Some).or_else(|error| if mounts::asleep(&root) || root_away(&root) { Ok(None) } else { Err(error) }).transpose()
            });
            match values {
                Some(Ok(values)) => read.push((item, values)),
                Some(Err(_)) => result.unreadable += 1,
                None => result.away.push(item.source_id),
            }
        }
        if read.is_empty() { return Ok(result); }
        let transaction = self.db.connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|error| format!("begin track details: {error}"))?;
        for (item, values) in &read {
            let relative = path_codec::encode_relative(&item.relative_path)?;
            if write(&transaction, item.source_id, &relative, item.size, item.mtime_ns, values.as_ref())? { result.written += 1; }
        }
        transaction.commit().map_err(|error| format!("commit track details: {error}"))?;
        Ok(result)
    }

    /// Whether a source that was away can be read now, without asking for its mount.
    pub fn details_source_back(&self, source_id: i64) -> Result<bool> {
        Ok(self.details_root(source_id)?.is_some_and(|root| mounts::quietly(|| !mounts::asleep(&root) && !root_away(&root))))
    }

    fn details_root(&self, source_id: i64) -> Result<Option<PathBuf>> {
        let row: Option<(i64, Vec<u8>)> = self.db.connection.query_row(
            "SELECT path_format,canonical_path FROM sources WHERE id=?1", [source_id], |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional().map_err(|error| format!("read track details source: {error}"))?;
        row.map(|(format, path)| path_codec::decode_root(format, &path)).transpose()
    }
}

/// `Ok(None)` means that the file was read and has nothing to keep.
fn read_file(root: &Path, item: &PendingDetails) -> Result<Option<metadata::Values>> {
    let Some(parser) = super::parser_for(&item.relative_path) else { return Ok(None) };
    scanner::with_verified_file(root, &item.relative_path, item.size, item.mtime_ns, |reader, _| parser(reader).values)
}

/// Gone, unreadable, or the empty folder that stays where a disk or a server is mounted.
fn root_away(root: &Path) -> bool {
    std::fs::read_dir(root).map_or(true, |mut entries| entries.next().is_none())
}
