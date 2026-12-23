//! M3U/M3U8 playlist import and export. Only items of the local library are
//! matched or written: nothing is invented and no URL is ever stored or written.

use crate::audio::MediaLocator;
use crate::playlists::{NewPlaylistItem, Playlist, PlaylistItemMetadata};
use serde::Serialize;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub(crate) const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// A local library track that has its own file.
pub(crate) struct LibraryFile {
    pub path: PathBuf,
    pub item: NewPlaylistItem,
}

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct ImportReport {
    /// Absent when nothing matched: no empty playlist is created.
    pub playlist: Option<Playlist>,
    pub matched: usize,
    pub not_found: Vec<String>,
    pub urls: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct ExportReport {
    pub exported: usize,
    pub not_exported: Vec<String>,
}

/// Reads a regular file up to the size limit.
pub(crate) fn read(path: &Path) -> Result<Vec<u8>, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK | libc::O_CLOEXEC);
    let file = options.open(path).map_err(|_| "M3U_READ_FAILED")?;
    let meta = file.metadata().map_err(|_| "M3U_READ_FAILED")?;
    if !meta.is_file() { return Err("M3U_READ_FAILED".into()); }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| "M3U_READ_FAILED")?;
    if bytes.len() as u64 > MAX_BYTES { return Err("M3U_TOO_LARGE".into()); }
    Ok(bytes)
}

/// UTF-8 with or without BOM, otherwise Latin-1.
fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

/// The entries of the file; comments, #EXTINF included, are not entries.
pub(crate) fn entries(bytes: &[u8]) -> Vec<String> {
    decode(bytes).split(['\n', '\r']).map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned).collect()
}

fn is_url(entry: &str) -> bool {
    entry.split_once("://").is_some_and(|(scheme, _)| !scheme.is_empty()
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
}

/// What is shown for a URL: never its credentials or query.
fn redact(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    let host = authority.rsplit('@').next().unwrap_or_default();
    format!("{scheme}://{host}{path}")
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => { out.pop(); }
            other => out.push(other),
        }
    }
    out
}

pub(crate) struct Matched {
    pub items: Vec<NewPlaylistItem>,
    pub not_found: Vec<String>,
    pub urls: Vec<String>,
}

/// Matches entries against the library. Relative paths start at the playlist's folder.
pub(crate) fn matching(bytes: &[u8], folder: &Path, library: &[LibraryFile]) -> Matched {
    let by_path: HashMap<&Path, &LibraryFile> = library.iter().map(|file| (file.path.as_path(), file)).collect();
    let find = |entry: &str| -> Option<&LibraryFile> {
        let path = folder.join(entry);
        by_path.get(normalize(&path).as_path())
            // A folder reached through a link names the same file.
            .or_else(|| std::fs::canonicalize(&path).ok().and_then(|real| by_path.get(real.as_path())))
            .copied()
    };
    let mut result = Matched { items: Vec::new(), not_found: Vec::new(), urls: Vec::new() };
    for entry in entries(bytes) {
        if is_url(&entry) { result.urls.push(redact(&entry)); continue; }
        // Playlists written on Windows separate folders with a backslash.
        match find(&entry).or_else(|| find(&entry.replace('\\', "/"))) {
            Some(file) => result.items.push(file.item.clone()),
            None => result.not_found.push(entry),
        }
    }
    result
}

/// The file's name, numbered when a playlist already has it.
pub(crate) fn free_name(path: &Path, taken: &[String]) -> String {
    let stem = path.file_stem().map(|stem| stem.to_string_lossy().trim().to_owned())
        .filter(|stem| !stem.is_empty()).unwrap_or_else(|| "Playlist".to_owned());
    let used = |name: &str| taken.iter().any(|other| other.trim().to_lowercase() == name.to_lowercase());
    let mut name = stem.clone();
    let mut number = 2;
    while used(&name) {
        name = format!("{stem} ({number})");
        number += 1;
    }
    name
}

/// M3U8 text for the items that have their own file; the rest are listed.
pub(crate) fn render(
    items: &[(MediaLocator, PlaylistItemMetadata)],
    folder: &Path,
    library: &[LibraryFile],
) -> (String, ExportReport) {
    let paths: HashMap<&str, &Path> = library.iter().filter_map(|file| match &file.item.media_locator {
        MediaLocator::Local { uri } => Some((uri.as_str(), file.path.as_path())),
        _ => None,
    }).collect();
    let mut text = String::from("#EXTM3U\n");
    let mut report = ExportReport { exported: 0, not_exported: Vec::new() };
    let line = |value: &str| value.replace(['\n', '\r'], " ");
    for (locator, metadata) in items {
        let path = match locator {
            MediaLocator::Local { uri } => paths.get(uri.as_str()).copied(),
            _ => None,
        };
        let written = path.map(|path| path.strip_prefix(folder).unwrap_or(path))
            .and_then(Path::to_str)
            .filter(|path| !path.contains(['\n', '\r', '\0']) && *path == path.trim() && !is_url(path));
        let title = if metadata.artist.trim().is_empty() { line(&metadata.title) }
            else { format!("{} - {}", line(&metadata.artist), line(&metadata.title)) };
        let Some(written) = written else { report.not_exported.push(title); continue };
        let seconds = metadata.duration.map_or(-1, |duration| duration.round() as i64);
        let prefix = if written.starts_with('#') { "./" } else { "" };
        text.push_str(&format!("#EXTINF:{seconds},{title}\n{prefix}{written}\n"));
        report.exported += 1;
    }
    (text, report)
}

#[cfg(test)]
#[path = "m3u_tests.rs"]
mod tests;
