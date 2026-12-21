//! What the user is told when the music catalog cannot be opened at startup.
//!
//! The catalog is never touched here: this module only maps the error that
//! `Catalog::open` already returned (it refuses before changing anything) to
//! the text that `src/locales` already carries, and to a non-zero exit code.

#[cfg(test)]
use std::path::Path;

#[cfg(test)]
use crate::sqlite_library::SqliteLibraryState;

const EN: &str = include_str!("../../src/locales/en.json");
const PT_BR: &str = include_str!("../../src/locales/pt-BR.json");

pub(crate) const EXIT_CODE: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Language {
    English,
    Portuguese,
}

impl Language {
    /// Same order and rule as the tray menu: the first non-empty of
    /// `LC_ALL`, `LC_MESSAGES`, `LANG`; a `pt` prefix selects Portuguese.
    pub(crate) fn from_environment() -> Self {
        let value = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
            .unwrap_or_default();
        Self::from_locale(&value)
    }

    pub(crate) fn from_locale(value: &str) -> Self {
        if value.to_ascii_lowercase().starts_with("pt") {
            Self::Portuguese
        } else {
            Self::English
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Reason {
    CatalogNewer,
    Space { missing_mib: u64 },
    Other,
}

fn classify(error: &str) -> Reason {
    if let Some(at) = error.find("unsupported future catalog schema version ") {
        let digits = &error[at + "unsupported future catalog schema version ".len()..];
        if digits.starts_with(|c: char| c.is_ascii_digit()) {
            return Reason::CatalogNewer;
        }
    }
    if let Some(at) = error.find("not enough free disk space to back up the music catalog") {
        let rest = &error[at..];
        let numbers = |marker: &str| -> Option<u64> {
            let end = rest.find(marker)?;
            let before = rest[..end].trim_end();
            let start = before.rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + 1);
            before[start..].parse().ok()
        };
        if let (Some(needed), Some(free)) = (numbers(" MiB are needed"), numbers(" MiB are free")) {
            return Reason::Space { missing_mib: needed.saturating_sub(free).max(1) };
        }
    }
    Reason::Other
}

fn text(language: Language, key: &str) -> String {
    let source = match language {
        Language::English => EN,
        Language::Portuguese => PT_BR,
    };
    serde_json::from_str::<serde_json::Value>(source)
        .ok()
        .and_then(|value| value["sqliteLibrary"]["errors"][key].as_str().map(str::to_owned))
        .unwrap_or_else(|| key.to_owned())
}

/// The sentence shown for a failed catalog open. Never contains the raw error.
pub(crate) fn catalog_open_message(error: &str, language: Language) -> String {
    match classify(error) {
        Reason::CatalogNewer => text(language, "catalogNewer"),
        Reason::Space { missing_mib } => {
            text(language, "catalogSpace").replace("{{missing}}", &missing_mib.to_string())
        }
        Reason::Other => text(language, "catalogOpenFailed"),
    }
}

pub(crate) struct StartupFailure {
    pub(crate) message: String,
    pub(crate) exit_code: i32,
}

/// Builds the failure and writes the full sentence, in the user's language, to
/// stderr as well, for when the native window cannot appear (no display, no
/// dialog backend). The raw error code is logged before it.
fn failure(raw_line: String, message: String) -> StartupFailure {
    for line in stderr_lines(&raw_line, &message) {
        eprintln!("{line}");
    }
    StartupFailure { message, exit_code: EXIT_CODE }
}

fn stderr_lines(raw_line: &str, message: &str) -> [String; 2] {
    [format!("[Startup] {raw_line}"), format!("[Startup] {message}")]
}

pub(crate) fn describe_failure(error: &str, language: Language) -> StartupFailure {
    failure(
        format!("The music catalog could not be opened: {}", crate::diagnostics::error_summary(error)),
        catalog_open_message(error, language),
    )
}

/// The sentence shown when the profile folder cannot be prepared at startup.
/// Never contains the raw error.
pub(crate) fn profile_message(error: &str, language: Language) -> String {
    if error == crate::recovery_fs::UNSAFE || error == "PROFILE_DIRECTORY_UNSAFE" {
        text(language, "profileUnsafe")
    } else if matches!(error, CATALOG_DIRECTORY_UNSAFE | CATALOG_DATABASE_UNSAFE) {
        text(language, "catalogFolderUnsafe")
    } else if matches!(error, CATALOG_DIRECTORY_PROTECTION_FAILED | CATALOG_DATABASE_PROTECTION_FAILED) {
        // The permission change was refused: the folder or file belongs to someone else.
        text(language, "catalogFolderNotOwned")
    } else {
        text(language, "profileOpenFailed")
    }
}

pub(crate) fn describe_profile_failure(error: &str, language: Language) -> StartupFailure {
    failure(format!("The profile folder could not be prepared: {error}"), profile_message(error, language))
}

/// Another instance holds the profile. The window keeps its two-language
/// text; stderr gets the sentence in the user's language.
pub(crate) fn describe_busy_failure(language: Language) -> StartupFailure {
    let both = format!("{}\n\n{}", text(Language::Portuguese, "profileBusy"), text(Language::English, "profileBusy"));
    eprintln!("[Startup] {}", crate::profile_lease::BUSY);
    eprintln!("[Startup] {}", text(language, "profileBusy"));
    StartupFailure { message: both, exit_code: EXIT_CODE }
}

/// A restoration of a backup was interrupted and could not be finished. Opening
/// stays refused (it protects the data); the refusal is now explained.
pub(crate) fn describe_backup_failure(error: &str, language: Language) -> StartupFailure {
    failure(format!("Backup restoration needs recovery: {error}"), text(language, "backupRecoveryRequired"))
}

/// There is no graphical session, so no window is possible: the sentence goes to stderr only.
pub(crate) fn describe_display_failure(language: Language) -> StartupFailure {
    failure("No graphical session: neither DISPLAY nor WAYLAND_DISPLAY is set".to_owned(), text(language, "displayMissing"))
}

pub(crate) fn describe_window_failure(error: &str, language: Language) -> StartupFailure {
    failure(format!("The application window could not be created: {error}"), text(language, "windowStartFailed"))
}

/// True when a display server can be reached (X11 or Wayland).
pub(crate) fn display_available(variable: impl Fn(&str) -> Option<String>) -> bool {
    ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|name| variable(name).is_some_and(|value| !value.is_empty()))
}

pub(crate) const CATALOG_DIRECTORY_UNSAFE: &str = "CATALOG_DIRECTORY_UNSAFE";
pub(crate) const CATALOG_DATABASE_UNSAFE: &str = "CATALOG_DATABASE_UNSAFE";
pub(crate) const CATALOG_DIRECTORY_PROTECTION_FAILED: &str = "CATALOG_DIRECTORY_PROTECTION_FAILED";
pub(crate) const CATALOG_DATABASE_PROTECTION_FAILED: &str = "CATALOG_DATABASE_PROTECTION_FAILED";

/// Prepares `data/catalog` inside the profile and returns the catalog database
/// path. Every failure is an error code, never a panic: an unsafe entry (not a
/// real directory or file), a folder that cannot be created or inspected, or a
/// permission that cannot be applied.
pub(crate) fn prepare_catalog_storage(profile_root: &std::path::Path) -> Result<std::path::PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let directory = profile_root.join("data").join("catalog");
    match std::fs::symlink_metadata(&directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err(CATALOG_DIRECTORY_UNSAFE.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&directory).map_err(|_| "CATALOG_DIRECTORY_CREATE_FAILED")?;
        }
        Err(_) => return Err("CATALOG_DIRECTORY_UNAVAILABLE".into()),
    }
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
        .map_err(|error| if error.kind() == std::io::ErrorKind::PermissionDenied { CATALOG_DIRECTORY_PROTECTION_FAILED } else { "CATALOG_DIRECTORY_UNAVAILABLE" })?;
    let database = directory.join("catalog.sqlite3");
    match std::fs::symlink_metadata(&database) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err(CATALOG_DATABASE_UNSAFE.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("CATALOG_DATABASE_UNAVAILABLE".into()),
    }
    Ok(database)
}

/// Applies 0600 to the catalog database after it was opened.
pub(crate) fn protect_catalog_database(database: &std::path::Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(database, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| (if error.kind() == std::io::ErrorKind::PermissionDenied { CATALOG_DATABASE_PROTECTION_FAILED } else { "CATALOG_DATABASE_UNAVAILABLE" }).to_owned())
}

/// Opens the catalog. On failure nothing was changed by the open and nothing is
/// changed here; the caller shows the message and exits with the code.
#[cfg(test)]
pub(crate) fn open_catalog(
    database: &Path,
    language: Language,
) -> Result<SqliteLibraryState, StartupFailure> {
    SqliteLibraryState::open(database).map_err(|error| describe_failure(&error, language))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SPACE: &str = "not enough free disk space to back up the music catalog before updating it: 120 MiB are needed in the catalog folder and 45 MiB are free. Free at least 75 MiB there and open Sonante again. Your catalog was not changed.";
    const NEWER: &str = "unsupported future catalog schema version 16: this music catalog was saved by a newer version of Sonante (this version understands catalog schema up to 15). Your catalog was not changed. Update Sonante to open it.";

    fn directory_state(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut files = fs::read_dir(dir).unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                (path.file_name().unwrap().to_string_lossy().into_owned(), fs::read(&path).unwrap())
            })
            .collect::<Vec<_>>();
        files.sort();
        files
    }

    #[test]
    fn locale_selects_portuguese_only_for_pt() {
        assert_eq!(Language::from_locale("pt_BR.UTF-8"), Language::Portuguese);
        assert_eq!(Language::from_locale("PT"), Language::Portuguese);
        assert_eq!(Language::from_locale("en_US.UTF-8"), Language::English);
        assert_eq!(Language::from_locale("C"), Language::English);
        assert_eq!(Language::from_locale(""), Language::English);
    }

    #[test]
    fn each_error_maps_to_its_own_text_in_both_languages() {
        for (language, newer, other) in [
            (Language::English, "newer version of Sonante", "could not open its music catalog"),
            (Language::Portuguese, "versão mais nova do Sonante", "não conseguiu abrir o catálogo"),
        ] {
            let shown = catalog_open_message(NEWER, language);
            assert!(shown.contains(newer), "{shown}");
            let shown = catalog_open_message(SPACE, language);
            assert!(shown.contains("75 MiB"), "{shown}");
            assert!(!shown.contains("{{"), "{shown}");
            let shown = catalog_open_message("sqlite open: file is not a database", language);
            assert!(shown.contains(other), "{shown}");
        }
        assert_ne!(catalog_open_message(NEWER, Language::English), catalog_open_message(NEWER, Language::Portuguese));
    }

    #[test]
    fn shown_text_never_leaks_the_raw_error_or_a_missing_key() {
        for error in [NEWER, SPACE, "sqlite open: unable to open database file /home/someone/catalog.sqlite3"] {
            for language in [Language::English, Language::Portuguese] {
                let shown = catalog_open_message(error, language);
                assert!(!shown.contains("schema version") && !shown.contains("sqlite") && !shown.contains("/home/"), "{shown}");
                assert!(!shown.starts_with("catalog") && !shown.contains("sqliteLibrary"), "{shown}");
            }
        }
    }

    #[test]
    fn the_mapped_sentences_still_come_from_the_catalog_crate() {
        let crate_source = include_str!("../../experiments/sqlite-catalog/src/lib.rs");
        assert!(crate_source.contains("unsupported future catalog schema version {version}"));
        assert!(crate_source.contains("not enough free disk space to back up the music catalog before updating it:"));
        assert!(crate_source.contains("{} MiB are needed in the catalog folder and {} MiB are free"));
    }

    #[test]
    fn a_newer_catalog_is_refused_with_text_and_exit_code_and_stays_byte_identical() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("catalog.sqlite3");
        {
            let connection = rusqlite::Connection::open(&database).unwrap();
            connection.execute_batch("CREATE TABLE future_data(value TEXT); INSERT INTO future_data VALUES('keep'); PRAGMA user_version=42;").unwrap();
        }
        let before = directory_state(dir.path());
        let Err(failure) = open_catalog(&database, Language::Portuguese) else { panic!("a newer catalog must be refused") };
        assert_eq!(failure.exit_code, 1);
        assert!(failure.message.contains("versão mais nova do Sonante"), "{}", failure.message);
        assert_eq!(directory_state(dir.path()), before, "no file changed, none was added (no backup, no lock)");
    }

    #[test]
    fn a_file_that_is_not_a_database_gets_the_generic_text_and_stays_byte_identical() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("catalog.sqlite3");
        fs::write(&database, b"this is not a sqlite database, only bytes to protect").unwrap();
        let before = directory_state(dir.path());
        let Err(failure) = open_catalog(&database, Language::English) else { panic!("garbage must be refused") };
        assert_eq!(failure.exit_code, 1);
        assert!(failure.message.contains("could not open its music catalog"), "{}", failure.message);
        assert_eq!(directory_state(dir.path()), before);
    }

    #[test]
    fn a_readable_current_catalog_still_opens() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("catalog.sqlite3");
        assert!(open_catalog(&database, Language::English).is_ok());
    }

    #[test]
    fn a_refused_profile_folder_is_explained_in_both_languages_with_exit_code_1() {
        for (language, unsafe_text, other_text) in [
            (Language::English, "not safe to use", "could not prepare its profile folder"),
            (Language::Portuguese, "não é segura para uso", "não conseguiu preparar a pasta do seu perfil"),
        ] {
            for code in [crate::recovery_fs::UNSAFE, "PROFILE_DIRECTORY_UNSAFE"] {
                let failure = describe_profile_failure(code, language);
                assert_eq!(failure.exit_code, 1);
                assert!(failure.message.contains(unsafe_text), "{}", failure.message);
                assert!(failure.message.contains("~/.config/sonante"), "{}", failure.message);
            }
            let failure = describe_profile_failure("PROFILE_DIRECTORY_CREATE_FAILED", language);
            assert!(failure.message.contains(other_text), "{}", failure.message);
            for code in [crate::recovery_fs::UNSAFE, "HOME_UNAVAILABLE"] {
                let shown = profile_message(code, language);
                assert!(!shown.contains("LIBRARY_RECOVERY") && !shown.contains("HOME_UNAVAILABLE"), "raw code is for stderr only: {shown}");
                assert!(!shown.starts_with("profile") && !shown.contains("{{"), "{shown}");
            }
        }
        assert_ne!(profile_message(crate::recovery_fs::UNSAFE, Language::English), profile_message(crate::recovery_fs::UNSAFE, Language::Portuguese));
    }

    #[test]
    fn the_real_refusal_of_a_foreign_directory_produces_that_message() {
        let usr = std::path::Path::new("/usr");
        if std::os::unix::fs::MetadataExt::uid(&fs::metadata(usr).unwrap()) == unsafe { libc::geteuid() } { return; }
        let error = crate::profile_lease::Lease::acquire(usr).err().expect("a foreign directory is refused");
        assert!(profile_message(&error, Language::Portuguese).contains("não é segura para uso"));
    }

    fn mode_of(path: &Path) -> u32 {
        std::os::unix::fs::MetadataExt::mode(&fs::symlink_metadata(path).unwrap()) & 0o7777
    }

    fn folder_state(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut files = fs::read_dir(dir).unwrap()
            .map(|entry| { let path = entry.unwrap().path(); (path.file_name().unwrap().to_string_lossy().into_owned(), fs::read(&path).unwrap_or_default()) })
            .collect::<Vec<_>>();
        files.sort();
        files
    }

    #[test]
    fn an_interrupted_backup_restoration_is_refused_with_text_in_both_languages_and_exit_code_1() {
        for (language, expected) in [(Language::English, "backup restoration was interrupted"), (Language::Portuguese, "restauração de backup foi interrompida")] {
            let failure = describe_backup_failure("BACKUP_RESTORE_RECOVERY_REQUIRED", language);
            assert_eq!(failure.exit_code, 1);
            assert!(failure.message.contains(expected), "{}", failure.message);
            assert!(failure.message.contains("~/.config/sonante/backup-restore-v1"), "{}", failure.message);
            assert!(!failure.message.contains("BACKUP_RESTORE") && !failure.message.starts_with("backup") && !failure.message.contains("{{"));
        }
        assert_ne!(describe_backup_failure("x", Language::English).message, describe_backup_failure("x", Language::Portuguese).message);
    }

    #[test]
    fn the_real_startup_restore_refusal_reaches_that_message_and_changes_nothing() {
        for (label, journal_mode) in [("no recovery file", 0o600), ("journal open to others", 0o644)] {
            let dir = tempfile::tempdir().unwrap();
            let database = dir.path().join("catalog.sqlite3");
            let catalog = SqliteLibraryState::open(&database).unwrap();
            let state = dir.path().join("backup-restore-v1");
            fs::create_dir(&state).unwrap();
            fs::set_permissions(&state, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
            let journal = state.join("restore-journal.json");
            fs::write(&journal, br#"{"version":1,"state":"applying","target_digest":"aa","recovery_digest":"bb"}"#).unwrap();
            fs::set_permissions(&journal, std::os::unix::fs::PermissionsExt::from_mode(journal_mode)).unwrap();
            let before = folder_state(&state);
            let mut config = crate::config::AppConfig::default();
            let error = crate::portable_backup::startup_restore(dir.path(), &catalog, &mut config).unwrap_err();
            assert_eq!(error, "BACKUP_RESTORE_RECOVERY_REQUIRED", "{label}");
            let failure = describe_backup_failure(&error, Language::Portuguese);
            assert!(failure.message.contains("restauração de backup foi interrompida"), "{label}");
            assert_eq!(folder_state(&state), before, "{label}: the journal and everything beside it are untouched");
        }
    }

    #[test]
    fn every_failure_path_writes_the_full_sentence_in_the_language_to_stderr_too() {
        let lines = stderr_lines("CODE", "Full sentence.");
        assert_eq!(lines, ["[Startup] CODE".to_owned(), "[Startup] Full sentence.".to_owned()]);
        let source = include_str!("startup_failure.rs");
        let production = &source[..source.find("#[cfg(test)]\nmod tests").unwrap()];
        for function in ["describe_failure", "describe_profile_failure", "describe_backup_failure", "describe_display_failure", "describe_window_failure"] {
            let start = production.find(&format!("fn {function}(")).unwrap();
            let body = &production[start..production[start..].find("\n}\n").map(|end| start + end).unwrap()];
            assert!(body.contains("failure("), "{function} writes through failure()");
        }
        let busy = production.find("fn describe_busy_failure").unwrap();
        assert!(production[busy..busy + 600].contains("eprintln!(\"[Startup] {}\", text(language, \"profileBusy\"))"));
    }

    #[test]
    fn without_a_display_server_the_reason_is_explained_and_no_window_is_attempted() {
        assert!(!display_available(|_| None));
        assert!(!display_available(|_| Some(String::new())));
        assert!(display_available(|name| (name == "DISPLAY").then(|| ":0".to_owned())));
        assert!(display_available(|name| (name == "WAYLAND_DISPLAY").then(|| "wayland-0".to_owned())));
        for (language, expected) in [(Language::English, "needs a graphical session"), (Language::Portuguese, "precisa de uma sessão gráfica")] {
            let failure = describe_display_failure(language);
            assert_eq!(failure.exit_code, 1);
            assert!(failure.message.contains(expected) && failure.message.contains("WAYLAND_DISPLAY"), "{}", failure.message);
        }
        let lib = include_str!("lib.rs");
        let check = lib.find("startup_failure::display_available(").unwrap();
        let profile = lib.find("|| prepare_application_profile(null_output_test)").unwrap();
        let build = lib.find("tauri::Builder::default()").unwrap();
        assert!(check < profile && profile < build, "the display is checked before anything is started");
        let window = describe_window_failure("webview init failed", Language::English);
        assert!(window.message.contains("could not create its window") && !window.message.contains("webview init"));
    }

    #[test]
    fn the_catalog_storage_failures_are_codes_mapped_to_text_and_never_panics() {
        // Success: creates a private folder and returns the database path.
        let profile = tempfile::tempdir().unwrap();
        fs::create_dir(profile.path().join("data")).unwrap();
        let database = prepare_catalog_storage(profile.path()).unwrap();
        assert_eq!(database, profile.path().join("data/catalog/catalog.sqlite3"));
        assert_eq!(mode_of(&profile.path().join("data/catalog")), 0o700);
        // An existing folder open to others is tightened, an existing database is left alone.
        fs::set_permissions(profile.path().join("data/catalog"), std::os::unix::fs::PermissionsExt::from_mode(0o775)).unwrap();
        fs::write(&database, b"existing catalog bytes").unwrap();
        assert_eq!(prepare_catalog_storage(profile.path()).unwrap(), database);
        assert_eq!(mode_of(&profile.path().join("data/catalog")), 0o700);
        assert_eq!(fs::read(&database).unwrap(), b"existing catalog bytes");
        // The folder is a file or a link: unsafe, nothing changed.
        let file_case = tempfile::tempdir().unwrap();
        fs::create_dir(file_case.path().join("data")).unwrap();
        fs::write(file_case.path().join("data/catalog"), b"not a folder").unwrap();
        assert_eq!(prepare_catalog_storage(file_case.path()).unwrap_err(), CATALOG_DIRECTORY_UNSAFE);
        assert_eq!(fs::read(file_case.path().join("data/catalog")).unwrap(), b"not a folder");
        let link_case = tempfile::tempdir().unwrap();
        fs::create_dir_all(link_case.path().join("data")).unwrap();
        fs::create_dir(link_case.path().join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(link_case.path().join("elsewhere"), link_case.path().join("data/catalog")).unwrap();
        assert_eq!(prepare_catalog_storage(link_case.path()).unwrap_err(), CATALOG_DIRECTORY_UNSAFE);
        // The database is a link or a folder: unsafe.
        for make in [0, 1] {
            let case = tempfile::tempdir().unwrap();
            fs::create_dir_all(case.path().join("data/catalog")).unwrap();
            let target = case.path().join("data/catalog/catalog.sqlite3");
            if make == 0 { fs::create_dir(&target).unwrap(); } else { fs::write(case.path().join("real"), b"x").unwrap(); std::os::unix::fs::symlink(case.path().join("real"), &target).unwrap(); }
            assert_eq!(prepare_catalog_storage(case.path()).unwrap_err(), CATALOG_DATABASE_UNSAFE);
        }
        // The folder cannot be created (its parent is missing).
        let missing = tempfile::tempdir().unwrap();
        assert_eq!(prepare_catalog_storage(missing.path()).unwrap_err(), "CATALOG_DIRECTORY_CREATE_FAILED");
        // Protecting a database that is not there is an error, not a panic.
        assert_eq!(protect_catalog_database(&profile.path().join("nowhere")).unwrap_err(), "CATALOG_DATABASE_UNAVAILABLE", "a missing file is not an ownership problem");
        // A refused chmod (EPERM, another owner) is the ownership case. The kernel check is used directly:
        // /proc entries belong to root and refuse a mode change for us.
        assert_eq!(protect_catalog_database(std::path::Path::new("/proc/self/environ")).unwrap_err(), "CATALOG_DATABASE_PROTECTION_FAILED");
        fs::set_permissions(&database, std::os::unix::fs::PermissionsExt::from_mode(0o666)).unwrap();
        protect_catalog_database(&database).unwrap();
        assert_eq!(mode_of(&database), 0o600);
        // Text: the two unsafe codes get the catalog-folder sentence, the others the generic one, never the raw code.
        for language in [Language::English, Language::Portuguese] {
            let unsafe_text = profile_message(CATALOG_DIRECTORY_UNSAFE, language);
            assert_eq!(unsafe_text, profile_message(CATALOG_DATABASE_UNSAFE, language));
            assert!(unsafe_text.contains("~/.local/share/sonante/data/catalog"));
            // A refused permission change means another owner: its own sentence, with the way out, never "free space".
            let not_owned = profile_message(CATALOG_DIRECTORY_PROTECTION_FAILED, language);
            assert_eq!(not_owned, profile_message(CATALOG_DATABASE_PROTECTION_FAILED, language));
            assert_ne!(not_owned, text(language, "profileOpenFailed"));
            assert_ne!(not_owned, unsafe_text);
            assert!(not_owned.contains("chown") && not_owned.contains("~/.local/share/sonante"), "{not_owned}");
            assert!(!not_owned.to_lowercase().contains("free space") && !not_owned.contains("espaço livre") && !not_owned.contains("CATALOG_"));
            for code in ["CATALOG_DIRECTORY_CREATE_FAILED", "CATALOG_DIRECTORY_UNAVAILABLE", "CATALOG_DATABASE_UNAVAILABLE"] {
                let shown = profile_message(code, language);
                assert_eq!(shown, text(language, "profileOpenFailed"), "{code}");
                assert!(!shown.contains("CATALOG_"));
            }
            assert_ne!(unsafe_text, text(language, "profileOpenFailed"));
        }
    }

    #[test]
    fn the_start_up_function_has_no_panic_left_for_these_failures_and_the_window_helper_is_used() {
        let lib = include_str!("lib.rs");
        let run = &lib[lib.find("pub fn run() {").unwrap()..lib.find("fn prepare_application_profile").map(|_| lib.len()).unwrap()];
        for gone in ["backup restoration recovery must complete", "isolated SQLite catalog path is unsafe", "could not create isolated SQLite catalog directory",
            "could not inspect isolated SQLite catalog directory", "could not protect isolated SQLite catalog directory", "isolated SQLite database path is unsafe",
            "could not inspect isolated SQLite database path", "could not protect isolated SQLite database", "Erro ao compilar o contexto do Tauri"] {
            assert!(!run.contains(gone), "{gone}");
        }
        assert!(lib.matches("exit_startup_failure(").count() >= 8, "every startup refusal goes through one helper");
        assert!(!lib.contains("Outra instância do Sonante ainda está usando este perfil. Feche-a"), "the busy text now comes from the locale files");
    }
}
