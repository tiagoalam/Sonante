//! Read-only view of the catalog's pre-migration backups.
//!
//! Nothing here creates, moves or deletes a file. The catalog crate makes the
//! backups (`<db>.pre-migration-v<N>-<ns>.bak`); this only lists them so the
//! settings page can say how many exist, how large they are and where.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// Policy approved by the maintainer: the newest and the two before it are kept.
pub(crate) const KEEP: usize = 3;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MigrationBackups {
    pub(crate) count: usize,
    pub(crate) total_bytes: u64,
    pub(crate) folder: String,
    /// Backups beyond the three most recent ones.
    pub(crate) beyond_kept: usize,
}

/// `(stamp, size)` when `name` is exactly `<database>.pre-migration-v<digits>-<digits>.bak`.
fn parse(database_name: &str, name: &str) -> Option<u128> {
    let rest = name.strip_prefix(database_name)?.strip_prefix(".pre-migration-v")?;
    let rest = rest.strip_suffix(".bak")?;
    let (version, stamp) = rest.split_once('-')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if !digits(version) || !digits(stamp) {
        return None;
    }
    stamp.parse().ok()
}

pub(crate) fn list(database: &Path) -> Result<MigrationBackups, String> {
    let folder: PathBuf = database.parent().ok_or("CATALOG_BACKUPS_FOLDER_UNKNOWN")?.to_path_buf();
    let database_name = database
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("CATALOG_BACKUPS_NAME_UNKNOWN")?;
    let mut found = Vec::<(u128, u64)>::new();
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(MigrationBackups { count: 0, total_bytes: 0, folder: folder.to_string_lossy().into_owned(), beyond_kept: 0 });
        }
        Err(_) => return Err("CATALOG_BACKUPS_UNREADABLE".into()),
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(stamp) = name.to_str().and_then(|name| parse(database_name, name)) else { continue };
        // A link or a directory with this name is not a backup this app made.
        let Ok(metadata) = std::fs::symlink_metadata(entry.path()) else { continue };
        if metadata.is_file() {
            found.push((stamp, metadata.len()));
        }
    }
    Ok(MigrationBackups {
        count: found.len(),
        total_bytes: found.iter().map(|(_, size)| *size).sum(),
        folder: folder.to_string_lossy().into_owned(),
        beyond_kept: found.len().saturating_sub(KEEP),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn state(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut all = fs::read_dir(dir).unwrap()
            .map(|e| { let p = e.unwrap().path(); (p.file_name().unwrap().to_string_lossy().into_owned(), fs::read(&p).unwrap_or_default()) })
            .collect::<Vec<_>>();
        all.sort();
        all
    }

    #[test]
    fn only_exact_backup_names_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("catalog.sqlite3");
        fs::write(&db, b"db").unwrap();
        fs::write(dir.path().join("catalog.sqlite3.pre-migration-v14-1000.bak"), vec![0u8; 10]).unwrap();
        fs::write(dir.path().join("catalog.sqlite3.pre-migration-v13-2000.bak"), vec![0u8; 20]).unwrap();
        for other in ["catalog.sqlite3.pre-migration-v14-1000.bak.tmp", "catalog.sqlite3.pre-migration-vX-1.bak",
                      "catalog.sqlite3.pre-migration-v14-.bak", "other.sqlite3.pre-migration-v14-1.bak",
                      "catalog.sqlite3-wal", "catalog.sqlite3.migration.lock", "notes.bak"] {
            fs::write(dir.path().join(other), b"x").unwrap();
        }
        fs::create_dir(dir.path().join("catalog.sqlite3.pre-migration-v9-3000.bak")).unwrap();
        let found = list(&db).unwrap();
        assert_eq!((found.count, found.total_bytes, found.beyond_kept), (2, 30, 0));
        assert_eq!(found.folder, dir.path().to_string_lossy());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_with_a_backup_name_is_not_counted() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("catalog.sqlite3");
        let outside = dir.path().join("outside");
        fs::write(&outside, vec![0u8; 50]).unwrap();
        std::os::unix::fs::symlink(&outside, dir.path().join("catalog.sqlite3.pre-migration-v14-1.bak")).unwrap();
        assert_eq!(list(&db).unwrap().count, 0);
    }

    #[test]
    fn more_than_three_report_how_many_exceed_the_kept_ones() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("catalog.sqlite3");
        for stamp in 1..=5 {
            fs::write(dir.path().join(format!("catalog.sqlite3.pre-migration-v14-{stamp}.bak")), b"b").unwrap();
        }
        let found = list(&db).unwrap();
        assert_eq!((found.count, found.beyond_kept), (5, 2));
        assert_eq!(list(&dir.path().join("empty-nowhere").join("catalog.sqlite3")).unwrap().count, 0);
    }

    #[test]
    fn listing_never_changes_anything_and_the_module_has_no_way_to_delete() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("catalog.sqlite3");
        fs::write(&db, b"catalog").unwrap();
        for stamp in 1..=6 {
            fs::write(dir.path().join(format!("catalog.sqlite3.pre-migration-v13-{stamp}.bak")), vec![stamp as u8; 8]).unwrap();
        }
        let before = state(dir.path());
        for _ in 0..3 { list(&db).unwrap(); }
        assert_eq!(state(dir.path()), before, "six backups, more than the kept three, all still there and unmodified");
        let source = include_str!("catalog_backups.rs");
        let production = &source[..source.find("#[cfg(test)]").unwrap()];
        for forbidden in ["remove_file", "remove_dir", "rename(", "fs::write", "File::create", "OpenOptions", "set_permissions"] {
            assert!(!production.contains(forbidden), "{forbidden}");
        }
    }

    #[test]
    fn a_real_migration_leaves_exactly_the_backup_the_list_reports() {
        // The catalog crate names the file; this keeps the two spellings in step.
        let crate_source = include_str!("../../experiments/sqlite-catalog/src/lib.rs");
        assert!(crate_source.contains(r#".pre-migration-v{version}-{stamp}.bak"#));
    }
}
