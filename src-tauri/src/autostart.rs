//! "Open Sonante when the system starts": one file in the user's XDG autostart
//! folder, for any Linux desktop. Sonante only removes the file that it wrote;
//! a file that someone changed is reported and left alone.
use serde::Serialize;
use std::{fs, io::{Read, Write}, os::unix::fs::{MetadataExt, OpenOptionsExt}, path::{Path, PathBuf}};

/// A second Sonante opened this way leaves without a window.
pub(crate) const ARGUMENT: &str = "--autostart";
const INSTALLED: &str = "/usr/bin/sonante";
const FILE: &str = "sonante.desktop";
const ENTRY: &str = "[Desktop Entry]
Type=Application
Name=Sonante
Comment=Opens Sonante when the session starts
Exec=/usr/bin/sonante --autostart
Icon=sonante
Terminal=false
X-GNOME-Autostart-enabled=true
X-Sonante-Autostart=1
";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Entry { Off, On, Changed }

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Status { entry: Entry, path: String, installed: bool }

pub(crate) fn requested() -> bool { std::env::args_os().any(|argument| argument == ARGUMENT) }

fn folder(config_home: Option<PathBuf>, home: Option<PathBuf>) -> Result<PathBuf, String> {
    config_home.filter(|path| path.is_absolute()).or_else(|| home.filter(|path| path.is_absolute()).map(|home| home.join(".config")))
        .map(|config| config.join("autostart")).ok_or_else(|| "AUTOSTART_UNAVAILABLE".into())
}

/// Only the package puts Sonante there, and only the administrator can change it.
fn is_installed(executable: &Path) -> bool {
    executable == Path::new(INSTALLED) && fs::symlink_metadata(executable)
        .is_ok_and(|meta| meta.is_file() && meta.uid() == 0 && meta.mode() & 0o022 == 0)
}

fn read(folder: &Path) -> Result<Entry, String> {
    let path = folder.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Entry::Off),
        Err(_) => return Err("AUTOSTART_UNAVAILABLE".into()),
        Ok(meta) if !meta.is_file() => return Ok(Entry::Changed),
        Ok(_) => {}
    }
    let mut bytes = Vec::new();
    fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(&path)
        .and_then(|file| file.take(65_536).read_to_end(&mut bytes)).map_err(|_| "AUTOSTART_UNAVAILABLE")?;
    Ok(if bytes == ENTRY.as_bytes() { Entry::On } else { Entry::Changed })
}

fn change(folder: &Path, installed: bool, enabled: bool) -> Result<Entry, String> {
    if !installed { return Err("AUTOSTART_NOT_INSTALLED".into()); }
    let path = folder.join(FILE);
    match (read(folder)?, enabled) {
        (Entry::Changed, _) => return Err("AUTOSTART_CHANGED".into()),
        (Entry::On, false) => fs::remove_file(&path).map_err(|_| "AUTOSTART_UNAVAILABLE")?,
        (Entry::Off, true) => {
            fs::create_dir_all(folder).map_err(|_| "AUTOSTART_UNAVAILABLE")?;
            // Never over a file that appeared meanwhile.
            let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o644)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(&path).map_err(|_| "AUTOSTART_UNAVAILABLE")?;
            if file.write_all(ENTRY.as_bytes()).and_then(|()| file.sync_all()).is_err() {
                let _ = fs::remove_file(&path);
                return Err("AUTOSTART_UNAVAILABLE".into());
            }
        }
        (Entry::On, true) | (Entry::Off, false) => {}
    }
    read(folder)
}

fn place() -> Result<PathBuf, String> {
    folder(std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from), std::env::var_os("HOME").map(PathBuf::from))
}
pub(crate) fn installed() -> bool { std::env::current_exe().is_ok_and(|path| is_installed(&path)) }

#[tauri::command]
pub(crate) async fn get_autostart() -> Result<Status, String> {
    let folder = place()?;
    Ok(Status { entry: read(&folder)?, path: folder.join(FILE).to_string_lossy().into_owned(), installed: installed() })
}
#[tauri::command]
pub(crate) async fn set_autostart(enabled: bool) -> Result<Status, String> {
    let folder = place()?;
    let entry = change(&folder, installed(), enabled)?;
    Ok(Status { entry, path: folder.join(FILE).to_string_lossy().into_owned(), installed: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_option_writes_and_removes_only_the_file_of_sonante() {
        let home = tempfile::tempdir().unwrap();
        let folder = folder(None, Some(home.path().into())).unwrap();
        assert_eq!(folder, home.path().join(".config/autostart"));
        assert_eq!(read(&folder), Ok(Entry::Off), "off by default");
        assert_eq!(change(&folder, true, false), Ok(Entry::Off));
        assert!(!folder.exists(), "turning off what is off creates nothing");
        assert_eq!(change(&folder, true, true), Ok(Entry::On));
        assert_eq!(change(&folder, true, true), Ok(Entry::On));
        fs::write(folder.join("other.desktop"), b"[Desktop Entry]\n").unwrap();
        assert_eq!(change(&folder, true, false), Ok(Entry::Off));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "the files of other programs stay");
        assert_eq!(super::folder(Some(home.path().join("xdg")), None).unwrap(), home.path().join("xdg/autostart"));
        assert!(super::folder(Some("relative".into()), None).is_err());
    }

    #[test]
    fn a_file_that_someone_changed_is_never_written_or_removed() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("autostart");
        change(&folder, true, true).unwrap();
        let path = folder.join(FILE);
        let edited = format!("{ENTRY}Hidden=true\n");
        fs::write(&path, &edited).unwrap();
        assert_eq!(read(&folder), Ok(Entry::Changed));
        for enabled in [true, false] { assert_eq!(change(&folder, true, enabled).unwrap_err(), "AUTOSTART_CHANGED"); }
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        // A link is not the file of Sonante, even to the same text.
        let elsewhere = home.path().join("mine.desktop");
        fs::write(&elsewhere, ENTRY).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert_eq!(change(&folder, true, false).unwrap_err(), "AUTOSTART_CHANGED");
        assert!(path.is_symlink() && elsewhere.exists());
    }

    #[test]
    fn a_test_folder_is_refused_and_the_entry_opens_the_installed_program() {
        let home = tempfile::tempdir().unwrap();
        let copy = home.path().join("sonante");
        fs::write(&copy, b"").unwrap();
        assert!(!is_installed(&copy) && !is_installed(&std::env::current_exe().unwrap()));
        assert_eq!(change(&home.path().join("autostart"), false, true).unwrap_err(), "AUTOSTART_NOT_INSTALLED");
        assert!(!home.path().join("autostart").exists());
        assert!(ENTRY.contains(&format!("\nExec={INSTALLED} {ARGUMENT}\n")));
    }
}
