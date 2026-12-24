//! Personal collection references. References are opaque and are not resolved here.
use super::{Catalog, Connection};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Schema 9 to 15. Kept as it was written: the migration to 16 rebuilds the members.
pub(crate) const SCHEMA_V9: &str = "CREATE TABLE personal_collections(\
 id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 256),\
 created_ns INTEGER NOT NULL CHECK(created_ns>=0), updated_ns INTEGER NOT NULL CHECK(updated_ns>=0));\
 CREATE TABLE personal_collection_members(\
 id INTEGER PRIMARY KEY AUTOINCREMENT, collection_id INTEGER NOT NULL REFERENCES personal_collections(id) ON DELETE CASCADE,\
 source TEXT NOT NULL CHECK(source IN ('local','plex','subsonic')), scope TEXT NOT NULL CHECK(length(scope) BETWEEN 1 AND 1024),\
 reference TEXT NOT NULL CHECK(length(reference) BETWEEN 1 AND 4096), title TEXT NOT NULL CHECK(length(trim(title)) BETWEEN 1 AND 1024),\
 artist TEXT, position INTEGER NOT NULL CHECK(position>=0),\
 UNIQUE(collection_id,source,scope,reference), UNIQUE(collection_id,position));";

/// Schema 16: an album of any of the four sources can be a member.
const MEMBER_COLUMNS: &str = "(\
 id INTEGER PRIMARY KEY AUTOINCREMENT, collection_id INTEGER NOT NULL REFERENCES personal_collections(id) ON DELETE CASCADE,\
 source TEXT NOT NULL CHECK(source IN ('local','plex','subsonic','jellyfin')), scope TEXT NOT NULL CHECK(length(scope) BETWEEN 1 AND 1024),\
 reference TEXT NOT NULL CHECK(length(reference) BETWEEN 1 AND 4096), title TEXT NOT NULL CHECK(length(trim(title)) BETWEEN 1 AND 1024),\
 artist TEXT, position INTEGER NOT NULL CHECK(position>=0),\
 UNIQUE(collection_id,source,scope,reference), UNIQUE(collection_id,position));";
const MEMBER_FIELDS: &str = "id,collection_id,source,scope,reference,title,artist,position";

pub(crate) fn schema() -> String {
    let (collections, _) = SCHEMA_V9.split_once("CREATE TABLE personal_collection_members").expect("the collections come first");
    format!("{collections}CREATE TABLE personal_collection_members{MEMBER_COLUMNS}")
}

fn count(db: &Connection, sql: &str) -> Result<i64, String> {
    db.query_row(sql, [], |row| row.get(0)).map_err(|error| error.to_string())
}

/// Rebuilds the members so that they accept Jellyfin; SQLite cannot change a
/// CHECK in place. Dropping the old table with foreign keys on would delete
/// the evidence of every local album through its cascade, so this refuses to
/// run that way. `stage` is called after each step (tests cut the power there).
pub(crate) fn rebuild_members(
    tx: &rusqlite::Transaction<'_>, stage: &mut dyn FnMut(&'static str) -> Result<(), String>,
) -> Result<(), String> {
    if count(tx, "PRAGMA foreign_keys")? != 0 { return Err("collection members cannot be rebuilt with foreign keys on".into()); }
    let sequence = tx.query_row(
        "SELECT seq FROM sqlite_sequence WHERE name='personal_collection_members'", [], |row| row.get::<_, Option<i64>>(0),
    ).optional().map_err(|error| error.to_string())?.flatten();
    tx.execute_batch(&format!(
        "CREATE TABLE personal_collection_members_v16{MEMBER_COLUMNS}\
         INSERT INTO personal_collection_members_v16({MEMBER_FIELDS}) SELECT {MEMBER_FIELDS} FROM personal_collection_members;"
    )).map_err(|error| format!("copy collection members: {error}"))?;
    stage("members copied")?;
    for (left, right) in [("personal_collection_members", "personal_collection_members_v16"), ("personal_collection_members_v16", "personal_collection_members")] {
        if count(tx, &format!("SELECT count(*) FROM (SELECT {MEMBER_FIELDS} FROM {left} EXCEPT SELECT {MEMBER_FIELDS} FROM {right})"))? != 0 {
            return Err("copied collection members do not match".into());
        }
    }
    tx.execute_batch("DROP TABLE personal_collection_members;").map_err(|error| format!("replace collection members: {error}"))?;
    stage("old members dropped")?;
    tx.execute_batch("ALTER TABLE personal_collection_members_v16 RENAME TO personal_collection_members;")
        .map_err(|error| format!("rename collection members: {error}"))?;
    // A member id that was used and removed must never come back.
    tx.execute("DELETE FROM sqlite_sequence WHERE name IN ('personal_collection_members','personal_collection_members_v16')", [])
        .map_err(|error| error.to_string())?;
    if let Some(sequence) = sequence {
        tx.execute("INSERT INTO sqlite_sequence(name,seq) VALUES('personal_collection_members',?1)", [sequence])
            .map_err(|error| error.to_string())?;
    }
    stage("members renamed")
}

pub(crate) fn validate_sources(db: &Connection) -> Result<(), String> {
    let sql = super::normalize_schema_sql(&super::schema_table_sql(db, "personal_collection_members")?);
    if !sql.contains("check(sourcein('local','plex','subsonic','jellyfin'))") {
        return Err("collection members do not accept every source".into());
    }
    Ok(())
}

// Paths are raw relative path bytes, preserving non-UTF-8 Linux names. The future
// capture layer must validate that each path stays within its authorized root.
// Unsigned CUE fields use eight-byte big-endian blobs to preserve the full u64 range.
pub(crate) const EVIDENCE_SCHEMA: &str = "
 CREATE TABLE collection_local_snapshots(
 member_id INTEGER PRIMARY KEY REFERENCES personal_collection_members(id) ON DELETE CASCADE,
 version INTEGER NOT NULL CHECK(version=2), album_locator TEXT NOT NULL CHECK(length(album_locator) BETWEEN 1 AND 16384));
 CREATE TABLE collection_local_files(
 member_id INTEGER NOT NULL REFERENCES collection_local_snapshots(member_id) ON DELETE CASCADE,
 position INTEGER NOT NULL CHECK(position>=0), path BLOB NOT NULL CHECK(typeof(path)='blob' AND length(path) BETWEEN 1 AND 16384),
 size INTEGER NOT NULL CHECK(size>=0), mtime_ns INTEGER NOT NULL,
 sample_sha256 BLOB NOT NULL CHECK(typeof(sample_sha256)='blob' AND length(sample_sha256)=32),
 PRIMARY KEY(member_id,position), UNIQUE(member_id,path));
 CREATE TABLE collection_cue_segments(
 member_id INTEGER NOT NULL REFERENCES collection_local_snapshots(member_id) ON DELETE CASCADE,
 position INTEGER NOT NULL CHECK(position>=0), cue_path BLOB NOT NULL CHECK(typeof(cue_path)='blob' AND length(cue_path) BETWEEN 1 AND 16384),
 audio_path BLOB NOT NULL CHECK(typeof(audio_path)='blob' AND length(audio_path) BETWEEN 1 AND 16384),
 track INTEGER NOT NULL CHECK(track>0), start_frame BLOB NOT NULL CHECK(typeof(start_frame)='blob' AND length(start_frame)=8),
 end_frame BLOB CHECK(end_frame IS NULL OR (typeof(end_frame)='blob' AND length(end_frame)=8)),
 cue_size INTEGER NOT NULL CHECK(cue_size>=0), cue_mtime_ns INTEGER NOT NULL,
 cue_device BLOB NOT NULL CHECK(typeof(cue_device)='blob' AND length(cue_device)=8),
 cue_inode BLOB NOT NULL CHECK(typeof(cue_inode)='blob' AND length(cue_inode)=8), cue_ctime_ns INTEGER NOT NULL,
 PRIMARY KEY(member_id,position), FOREIGN KEY(member_id,audio_path) REFERENCES collection_local_files(member_id,path) ON DELETE CASCADE);
";

pub(crate) fn validate_evidence_schema(db: &Connection) -> Result<(), String> {
    for (table, expected) in [("collection_local_snapshots", 1), ("collection_local_files", 1), ("collection_cue_segments", 3)] {
        let count: i64 = db.query_row(&format!("SELECT count(*) FROM pragma_foreign_key_list('{table}') WHERE on_delete='CASCADE'"), [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if count != expected { return Err(format!("invalid {table} foreign keys")); }
    }
    Ok(())
}

pub(crate) fn validate_schema(db: &Connection) -> Result<(), String> {
    super::validate_table_columns(
        db,
        "personal_collections",
        &[
            ("id", "INTEGER", 0, 1),
            ("name", "TEXT", 1, 0),
            ("created_ns", "INTEGER", 1, 0),
            ("updated_ns", "INTEGER", 1, 0),
        ],
    )?;
    super::validate_table_columns(
        db,
        "personal_collection_members",
        &[
            ("id", "INTEGER", 0, 1),
            ("collection_id", "INTEGER", 1, 0),
            ("source", "TEXT", 1, 0),
            ("scope", "TEXT", 1, 0),
            ("reference", "TEXT", 1, 0),
            ("title", "TEXT", 1, 0),
            ("artist", "TEXT", 0, 0),
            ("position", "INTEGER", 1, 0),
        ],
    )?;
    let fk: i64 = db.query_row("SELECT count(*) FROM pragma_foreign_key_list('personal_collection_members') WHERE \"table\"='personal_collections' AND \"from\"='collection_id' AND on_delete='CASCADE'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let indexes: i64 = db.query_row("SELECT count(*) FROM pragma_index_list('personal_collection_members') WHERE \"unique\"=1", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let index_columns: i64 = db.query_row("SELECT count(*) FROM pragma_index_list('personal_collection_members') AS i WHERE i.\"unique\"=1 AND (SELECT group_concat(name, ',') FROM pragma_index_info(i.name)) IN ('collection_id,source,scope,reference','collection_id,position')", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if fk != 1 || indexes != 2 || index_columns != 2 {
        return Err("invalid collections constraints".into());
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub created_ns: i64,
    pub updated_ns: i64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: i64,
    pub collection_id: i64,
    pub source: String,
    pub scope: String,
    pub reference: String,
    pub title: String,
    pub artist: Option<String>,
    pub position: i64,
}
#[derive(Debug, Clone)]
pub struct NewMember {
    pub source: String,
    pub scope: String,
    pub reference: String,
    pub title: String,
    pub artist: Option<String>,
}
// These values are evidence, not proof of full file contents. Paths are raw
// relative bytes; the source-specific caller must validate them against its root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalEvidenceFile {
    pub path: Vec<u8>, pub size: i64, pub mtime_ns: i64, pub sample_sha256: Vec<u8>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalEvidenceSegment {
    pub cue_path: Vec<u8>, pub audio_path: Vec<u8>, pub track: u32,
    pub start_frame: u64, pub end_frame: Option<u64>, pub cue_size: i64,
    pub cue_mtime_ns: i64, pub cue_device: u64, pub cue_inode: u64, pub cue_ctime_ns: i64,
}

/// Logical snapshot of the five personal-collection tables only. Catalog rows,
/// paths outside collection evidence and all reconstructed indexes are excluded.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortableCollections {
    pub version: u32,
    pub collections: Vec<PortableCollection>,
    pub members: Vec<PortableMember>,
    pub snapshots: Vec<PortableSnapshot>,
    pub files: Vec<PortableFileEvidence>,
    pub segments: Vec<PortableCueSegment>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortableCollection { pub id:i64, pub name:String, pub created_ns:i64, pub updated_ns:i64 }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortableMember { pub id:i64, pub collection_id:i64, pub source:String, pub scope:String, pub reference:String, pub title:String, pub artist:Option<String>, pub position:i64 }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortableSnapshot { pub member_id:i64, pub version:i64, pub album_locator:String }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortableFileEvidence { pub member_id:i64, pub position:i64, pub path:Vec<u8>, pub size:i64, pub mtime_ns:i64, pub sample_sha256:Vec<u8> }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortableCueSegment { pub member_id:i64, pub position:i64, pub cue_path:Vec<u8>, pub audio_path:Vec<u8>, pub track:i64, pub start_frame:Vec<u8>, pub end_frame:Option<Vec<u8>>, pub cue_size:i64, pub cue_mtime_ns:i64, pub cue_device:Vec<u8>, pub cue_inode:Vec<u8>, pub cue_ctime_ns:i64 }

impl PortableCollections {
    pub fn empty() -> Self { Self { version:1,collections:vec![],members:vec![],snapshots:vec![],files:vec![],segments:vec![] } }
    pub fn validate(&self) -> Result<(),String> {
        if self.version!=1 || self.collections.len()>100_000 || self.members.len()>500_000 || self.snapshots.len()>500_000 || self.files.len()>500_000 || self.segments.len()>500_000 { return Err("COLLECTION_PORTABLE_INVALID".into()); }
        let ids:std::collections::HashSet<_>=self.collections.iter().map(|c|c.id).collect();
        if ids.len()!=self.collections.len() || self.collections.iter().any(|c|c.id<0||c.name.trim().is_empty()||c.name.len()>256||c.created_ns<0||c.updated_ns<0) { return Err("COLLECTION_PORTABLE_INVALID".into()); }
        let member_ids:std::collections::HashSet<_>=self.members.iter().map(|m|m.id).collect();
        if member_ids.len()!=self.members.len() || self.members.iter().any(|m|m.id<0||!ids.contains(&m.collection_id)||!matches!(m.source.as_str(),"local"|"plex"|"subsonic"|"jellyfin")||m.scope.is_empty()||m.scope.len()>1024||m.reference.is_empty()||m.reference.len()>4096||m.title.trim().is_empty()||m.title.len()>1024||m.position<0||m.artist.as_ref().is_some_and(|v|v.len()>1024)) { return Err("COLLECTION_PORTABLE_INVALID".into()); }
        if self.snapshots.iter().any(|r|!member_ids.contains(&r.member_id)||r.version!=2||r.album_locator.is_empty()||r.album_locator.len()>16384)
            || self.files.iter().any(|r|!member_ids.contains(&r.member_id)||r.position<0||r.path.is_empty()||r.path.len()>16384||r.size<0||r.sample_sha256.len()!=32)
            || self.segments.iter().any(|r|!member_ids.contains(&r.member_id)||r.position<0||r.cue_path.is_empty()||r.cue_path.len()>16384||r.audio_path.is_empty()||r.audio_path.len()>16384||r.track<=0||r.start_frame.len()!=8||r.end_frame.as_ref().is_some_and(|v|v.len()!=8)||r.cue_size<0||r.cue_device.len()!=8||r.cue_inode.len()!=8) { return Err("COLLECTION_PORTABLE_INVALID".into()); }
        Ok(())
    }
}

impl Catalog {
    pub fn export_personal_collections(&self) -> Result<PortableCollections,String> {
        let tx=self.db.connection.unchecked_transaction().map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?;
        let mut data=PortableCollections::empty();
        { let mut q=tx.prepare("SELECT id,name,created_ns,updated_ns FROM personal_collections ORDER BY id").map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?;
          data.collections=q.query_map([],|r|Ok(PortableCollection{id:r.get(0)?,name:r.get(1)?,created_ns:r.get(2)?,updated_ns:r.get(3)?})).map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?.collect::<rusqlite::Result<_>>().map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?; }
        { let mut q=tx.prepare("SELECT id,collection_id,source,scope,reference,title,artist,position FROM personal_collection_members ORDER BY collection_id,position,id").map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?;
          data.members=q.query_map([],|r|Ok(PortableMember{id:r.get(0)?,collection_id:r.get(1)?,source:r.get(2)?,scope:r.get(3)?,reference:r.get(4)?,title:r.get(5)?,artist:r.get(6)?,position:r.get(7)?})).map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?.collect::<rusqlite::Result<_>>().map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?; }
        { let mut q=tx.prepare("SELECT member_id,version,album_locator FROM collection_local_snapshots ORDER BY member_id").map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?;
          data.snapshots=q.query_map([],|r|Ok(PortableSnapshot{member_id:r.get(0)?,version:r.get(1)?,album_locator:r.get(2)?})).map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?.collect::<rusqlite::Result<_>>().map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?; }
        { let mut q=tx.prepare("SELECT member_id,position,path,size,mtime_ns,sample_sha256 FROM collection_local_files ORDER BY member_id,position").map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?;
          data.files=q.query_map([],|r|Ok(PortableFileEvidence{member_id:r.get(0)?,position:r.get(1)?,path:r.get(2)?,size:r.get(3)?,mtime_ns:r.get(4)?,sample_sha256:r.get(5)?})).map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?.collect::<rusqlite::Result<_>>().map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?; }
        { let mut q=tx.prepare("SELECT member_id,position,cue_path,audio_path,track,start_frame,end_frame,cue_size,cue_mtime_ns,cue_device,cue_inode,cue_ctime_ns FROM collection_cue_segments ORDER BY member_id,position").map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?;
          data.segments=q.query_map([],|r|Ok(PortableCueSegment{member_id:r.get(0)?,position:r.get(1)?,cue_path:r.get(2)?,audio_path:r.get(3)?,track:r.get(4)?,start_frame:r.get(5)?,end_frame:r.get(6)?,cue_size:r.get(7)?,cue_mtime_ns:r.get(8)?,cue_device:r.get(9)?,cue_inode:r.get(10)?,cue_ctime_ns:r.get(11)?})).map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?.collect::<rusqlite::Result<_>>().map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?; }
        data.validate()?; tx.commit().map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?; Ok(data)
    }
    pub fn replace_personal_collections(&mut self,data:&PortableCollections)->Result<(),String> {
        data.validate()?;
        let tx=self.db.connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?;
        tx.execute_batch("DELETE FROM personal_collections;").map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE")?;
        for c in &data.collections {tx.execute("INSERT INTO personal_collections(id,name,created_ns,updated_ns) VALUES(?,?,?,?)",params![c.id,c.name,c.created_ns,c.updated_ns]).map_err(|_|"COLLECTION_PORTABLE_INVALID")?;}
        for m in &data.members {tx.execute("INSERT INTO personal_collection_members(id,collection_id,source,scope,reference,title,artist,position) VALUES(?,?,?,?,?,?,?,?)",params![m.id,m.collection_id,m.source,m.scope,m.reference,m.title,m.artist,m.position]).map_err(|_|"COLLECTION_PORTABLE_INVALID")?;}
        for s in &data.snapshots {tx.execute("INSERT INTO collection_local_snapshots(member_id,version,album_locator) VALUES(?,?,?)",params![s.member_id,s.version,s.album_locator]).map_err(|_|"COLLECTION_PORTABLE_INVALID")?;}
        for f in &data.files {tx.execute("INSERT INTO collection_local_files(member_id,position,path,size,mtime_ns,sample_sha256) VALUES(?,?,?,?,?,?)",params![f.member_id,f.position,f.path,f.size,f.mtime_ns,f.sample_sha256]).map_err(|_|"COLLECTION_PORTABLE_INVALID")?;}
        for s in &data.segments {tx.execute("INSERT INTO collection_cue_segments(member_id,position,cue_path,audio_path,track,start_frame,end_frame,cue_size,cue_mtime_ns,cue_device,cue_inode,cue_ctime_ns) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",params![s.member_id,s.position,s.cue_path,s.audio_path,s.track,s.start_frame,s.end_frame,s.cue_size,s.cue_mtime_ns,s.cue_device,s.cue_inode,s.cue_ctime_ns]).map_err(|_|"COLLECTION_PORTABLE_INVALID")?;}
        let fk:i64=tx.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get(0)).map_err(|_|"COLLECTION_PORTABLE_INVALID")?;
        if fk!=0 {return Err("COLLECTION_PORTABLE_INVALID".into());}
        tx.commit().map_err(|_|"COLLECTION_PORTABLE_UNAVAILABLE".into())
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalEvidence {
    pub album_locator: String, pub files: Vec<LocalEvidenceFile>, pub segments: Vec<LocalEvidenceSegment>,
}
// Prevent unbounded allocations on a damaged database, while allowing very large albums.
const MAX_EVIDENCE_ROWS: usize = 100_000;
const MAX_EVIDENCE_PATH_BYTES: usize = 64 * 1024 * 1024;
fn parse_u64_blob(value: Vec<u8>) -> rusqlite::Result<u64> {
    let bytes: [u8; 8] = value.try_into().map_err(|_| rusqlite::Error::InvalidQuery)?;
    Ok(u64::from_be_bytes(bytes))
}

fn field(value: &str, max: usize) -> Result<(), String> {
    if value.trim().is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err("COLLECTION_INVALID_INPUT".into());
    }
    Ok(())
}
fn identity(value: &str, max: usize) -> Result<(), String> {
    field(value, max)?;
    let lower = value.to_ascii_lowercase();
    if lower.contains("://")
        || lower.contains('?')
        || lower.contains('#')
        || lower.contains('@')
        || lower.contains("token=")
        || lower.contains("password=")
        || lower.contains("apikey=")
    {
        return Err("COLLECTION_INVALID_REFERENCE".into());
    }
    Ok(())
}
fn exists(db: &Connection, id: i64) -> Result<(), String> {
    let present: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM personal_collections WHERE id=?)",
            [id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !present {
        return Err("COLLECTION_NOT_FOUND".into());
    }
    Ok(())
}
impl Catalog {
    pub fn collection_create(&mut self, name: &str) -> Result<i64, String> {
        field(name, 256)?;
        let now = super::now_ns();
        self.db
            .connection
            .execute(
                "INSERT INTO personal_collections(name,created_ns,updated_ns) VALUES(?,?,?)",
                params![name.trim(), now, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(self.db.connection.last_insert_rowid())
    }
    pub fn collection_rename(&mut self, id: i64, name: &str) -> Result<(), String> {
        field(name, 256)?;
        let n = self
            .db
            .connection
            .execute(
                "UPDATE personal_collections SET name=?,updated_ns=? WHERE id=?",
                params![name.trim(), super::now_ns(), id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("COLLECTION_NOT_FOUND".into());
        }
        Ok(())
    }
    pub fn collection_delete(&mut self, id: i64) -> Result<(), String> {
        let n = self
            .db
            .connection
            .execute("DELETE FROM personal_collections WHERE id=?", [id])
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("COLLECTION_NOT_FOUND".into());
        }
        Ok(())
    }
    pub fn collections(&self) -> Result<Vec<Collection>, String> {
        let mut q = self
            .db
            .connection
            .prepare("SELECT id,name,created_ns,updated_ns FROM personal_collections ORDER BY id")
            .map_err(|e| e.to_string())?;
        let result = q
            .query_map([], |r| {
                Ok(Collection {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_ns: r.get(2)?,
                    updated_ns: r.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| e.to_string());
        result
    }
    pub fn collection_add(&mut self, id: i64, item: NewMember) -> Result<i64, String> {
        self.collection_add_with_evidence(id, item, None, None)
    }
    pub fn collection_add_local_evidence(&mut self, id: i64, item: NewMember, evidence: &LocalEvidence, legacy_reference: Option<&str>) -> Result<i64, String> {
        if item.source != "local" || !item.reference.starts_with("local2:") || evidence.files.is_empty()
            || evidence.files.len() > MAX_EVIDENCE_ROWS || evidence.segments.len() > MAX_EVIDENCE_ROWS {
            return Err("COLLECTION_LOCAL_INVALID".into());
        }
        let path_bytes = evidence.files.iter().map(|f| f.path.len()).chain(
            evidence.segments.iter().flat_map(|s| [s.cue_path.len(), s.audio_path.len()])
        ).try_fold(0usize, |sum, len| sum.checked_add(len)).ok_or("COLLECTION_LOCAL_INVALID")?;
        if path_bytes > MAX_EVIDENCE_PATH_BYTES { return Err("COLLECTION_LOCAL_INVALID".into()); }
        self.collection_add_with_evidence(id, item, Some(evidence), legacy_reference)
    }
    fn collection_add_with_evidence(&mut self, id: i64, item: NewMember, evidence: Option<&LocalEvidence>, legacy_reference: Option<&str>) -> Result<i64, String> {
        if !matches!(item.source.as_str(), "local" | "plex" | "subsonic" | "jellyfin") {
            return Err("COLLECTION_INVALID_SOURCE".into());
        }
        identity(&item.scope, 1024)?;
        identity(&item.reference, 4096)?;
        field(&item.title, 1024)?;
        if let Some(artist) = &item.artist {
            field(artist, 1024)?;
        }
        let tx = self
            .db
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        exists(&tx, id)?;
        let duplicate: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM personal_collection_members WHERE collection_id=? AND source=? AND scope=? AND reference=?)",params![id,item.source,item.scope,item.reference],|r|r.get(0)).map_err(|e|e.to_string())?;
        let legacy_duplicate: bool = if let Some(legacy) = legacy_reference {
            identity(legacy, 4096)?;
            tx.query_row("SELECT EXISTS(SELECT 1 FROM personal_collection_members WHERE collection_id=?1 AND source='local' AND scope=?2 AND reference=?3)", params![id, item.scope, legacy], |r| r.get(0)).map_err(|e| e.to_string())?
        } else { false };
        if duplicate || legacy_duplicate {
            return Err("COLLECTION_DUPLICATE_MEMBER".into());
        }
        let position:i64=tx.query_row("SELECT COALESCE(MAX(position)+1,0) FROM personal_collection_members WHERE collection_id=?",[id],|r|r.get(0)).map_err(|e|e.to_string())?;
        tx.execute("INSERT INTO personal_collection_members(collection_id,source,scope,reference,title,artist,position) VALUES(?,?,?,?,?,?,?)",params![id,item.source,item.scope,item.reference,item.title,item.artist,position]).map_err(|e|e.to_string())?;
        let member = tx.last_insert_rowid();
        if let Some(evidence) = evidence {
            tx.execute("INSERT INTO collection_local_snapshots(member_id,version,album_locator) VALUES(?1,2,?2)", params![member, evidence.album_locator]).map_err(|e| e.to_string())?;
            for (position, f) in evidence.files.iter().enumerate() {
                tx.execute("INSERT INTO collection_local_files(member_id,position,path,size,mtime_ns,sample_sha256) VALUES(?1,?2,?3,?4,?5,?6)", params![member, position as i64, f.path, f.size, f.mtime_ns, f.sample_sha256]).map_err(|e| e.to_string())?;
            }
            for (position, c) in evidence.segments.iter().enumerate() {
                tx.execute("INSERT INTO collection_cue_segments(member_id,position,cue_path,audio_path,track,start_frame,end_frame,cue_size,cue_mtime_ns,cue_device,cue_inode,cue_ctime_ns) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)", params![member, position as i64, c.cue_path, c.audio_path, c.track, c.start_frame.to_be_bytes().as_slice(), c.end_frame.map(|v| v.to_be_bytes().to_vec()), c.cue_size, c.cue_mtime_ns, c.cue_device.to_be_bytes().as_slice(), c.cue_inode.to_be_bytes().as_slice(), c.cue_ctime_ns]).map_err(|e| e.to_string())?;
            }
        }
        tx.execute(
            "UPDATE personal_collections SET updated_ns=? WHERE id=?",
            params![super::now_ns(), id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(member)
    }
    pub fn collection_local_evidence(&mut self, collection: i64, member: i64) -> Result<LocalEvidence, String> {
        let tx = self.db.connection.transaction().map_err(|e| e.to_string())?;
        let locator: String = tx.query_row("SELECT s.album_locator FROM collection_local_snapshots s JOIN personal_collection_members m ON m.id=s.member_id WHERE m.id=?1 AND m.collection_id=?2 AND m.source='local' AND s.version=2", params![member, collection], |r| r.get(0)).map_err(|e| e.to_string())?;
        let mut files = Vec::new();
        let mut path_bytes = 0usize;
        {
            let mut q = tx.prepare("SELECT path,size,mtime_ns,sample_sha256 FROM collection_local_files WHERE member_id=?1 ORDER BY position LIMIT 100001").map_err(|e| e.to_string())?;
            let rows = q.query_map([member], |r| Ok(LocalEvidenceFile { path:r.get(0)?,size:r.get(1)?,mtime_ns:r.get(2)?,sample_sha256:r.get(3)? })).map_err(|e| e.to_string())?;
            for row in rows {
                let file = row.map_err(|e| e.to_string())?;
                path_bytes = path_bytes.checked_add(file.path.len()).ok_or("COLLECTION_LOCAL_INVALID")?;
                if path_bytes > MAX_EVIDENCE_PATH_BYTES { return Err("COLLECTION_LOCAL_INVALID".into()); }
                files.push(file);
            }
        }
        let mut segments = Vec::new();
        {
            let mut q = tx.prepare("SELECT cue_path,audio_path,track,start_frame,end_frame,cue_size,cue_mtime_ns,cue_device,cue_inode,cue_ctime_ns FROM collection_cue_segments WHERE member_id=?1 ORDER BY position LIMIT 100001").map_err(|e| e.to_string())?;
            let rows = q.query_map([member], |r| Ok(LocalEvidenceSegment { cue_path:r.get(0)?,audio_path:r.get(1)?,track:r.get(2)?,start_frame:parse_u64_blob(r.get(3)?)?,end_frame:r.get::<_,Option<Vec<u8>>>(4)?.map(parse_u64_blob).transpose()?,cue_size:r.get(5)?,cue_mtime_ns:r.get(6)?,cue_device:parse_u64_blob(r.get(7)?)?,cue_inode:parse_u64_blob(r.get(8)?)?,cue_ctime_ns:r.get(9)? })).map_err(|e| e.to_string())?;
            for row in rows {
                let segment = row.map_err(|e| e.to_string())?;
                path_bytes = path_bytes.checked_add(segment.cue_path.len()).and_then(|n| n.checked_add(segment.audio_path.len())).ok_or("COLLECTION_LOCAL_INVALID")?;
                if path_bytes > MAX_EVIDENCE_PATH_BYTES { return Err("COLLECTION_LOCAL_INVALID".into()); }
                segments.push(segment);
            }
        }
        if files.is_empty() || files.len() > MAX_EVIDENCE_ROWS || segments.len() > MAX_EVIDENCE_ROWS { return Err("COLLECTION_LOCAL_INVALID".into()); }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(LocalEvidence { album_locator: locator, files, segments })
    }
    pub fn collection_remove(&mut self, id: i64, member: i64) -> Result<(), String> {
        let tx = self
            .db
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        exists(&tx, id)?;
        let n = tx
            .execute(
                "DELETE FROM personal_collection_members WHERE collection_id=? AND id=?",
                params![id, member],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("COLLECTION_MEMBER_NOT_FOUND".into());
        }
        tx.execute(
            "UPDATE personal_collections SET updated_ns=? WHERE id=?",
            params![super::now_ns(), id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }
    /// Puts one member before another, or at the end. The positions are unique in
    /// the table, so all of them first move out of the way.
    pub fn collection_move(&mut self, id: i64, member: i64, before: Option<i64>) -> Result<(), String> {
        if before == Some(member) { return Ok(()); }
        let tx = self.db.connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
        exists(&tx, id)?;
        let current = {
            let mut q = tx.prepare("SELECT id FROM personal_collection_members WHERE collection_id=? ORDER BY position,id").map_err(|e| e.to_string())?;
            let rows = q.query_map([id], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(|e| e.to_string())?
        };
        if !current.contains(&member) { return Err("COLLECTION_MEMBER_NOT_FOUND".into()); }
        let mut order = current.iter().copied().filter(|other| *other != member).collect::<Vec<_>>();
        let index = match before {
            Some(before) => order.iter().position(|other| *other == before).ok_or("COLLECTION_MEMBER_NOT_FOUND")?,
            None => order.len(),
        };
        order.insert(index, member);
        if order == current { return Ok(()); }
        tx.execute("UPDATE personal_collection_members SET position=position+(SELECT MAX(position)+1 FROM personal_collection_members WHERE collection_id=?1) WHERE collection_id=?1", [id]).map_err(|e| e.to_string())?;
        for (position, member) in order.iter().enumerate() {
            tx.execute("UPDATE personal_collection_members SET position=?1 WHERE id=?2", params![position as i64, member]).map_err(|e| e.to_string())?;
        }
        tx.execute("UPDATE personal_collections SET updated_ns=? WHERE id=?", params![super::now_ns(), id]).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }
    pub fn collection_member(&self, id: i64, member_id: i64) -> Result<Member, String> {
        exists(&self.db.connection, id)?;
        self.db.connection.query_row(
            "SELECT id,collection_id,source,scope,reference,title,artist,position FROM personal_collection_members WHERE id=? AND collection_id=?",
            params![member_id,id],
            |r| Ok(Member { id:r.get(0)?, collection_id:r.get(1)?, source:r.get(2)?, scope:r.get(3)?, reference:r.get(4)?, title:r.get(5)?, artist:r.get(6)?, position:r.get(7)? }),
        ).optional().map_err(|e|e.to_string())?.ok_or_else(|| "COLLECTION_MEMBER_NOT_FOUND".into())
    }
    pub fn collection_members(&self, id: i64) -> Result<Vec<Member>, String> {
        exists(&self.db.connection, id)?;
        let mut q=self.db.connection.prepare("SELECT id,collection_id,source,scope,reference,title,artist,position FROM personal_collection_members WHERE collection_id=? ORDER BY position,id").map_err(|e|e.to_string())?;
        let result = q
            .query_map([id], |r| {
                Ok(Member {
                    id: r.get(0)?,
                    collection_id: r.get(1)?,
                    source: r.get(2)?,
                    scope: r.get(3)?,
                    reference: r.get(4)?,
                    title: r.get(5)?,
                    artist: r.get(6)?,
                    position: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| e.to_string());
        result
    }
}
