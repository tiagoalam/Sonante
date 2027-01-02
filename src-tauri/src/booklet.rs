//! The booklet of a local record: the PDFs and the images of its folder besides the cover.
//! Read only, inside the library's folder, and never through a link.
use serde::Serialize;
use std::{io::Read, os::unix::fs::OpenOptionsExt, path::{Component, Path, PathBuf}};

/// Scans are large, but a file past these is not a page of a booklet.
pub(crate) const MAX_IMAGE_BYTES: usize = 24 * 1024 * 1024;
const MAX_PDF_BYTES: u64 = 200 * 1024 * 1024;
const MAX_FILES: usize = 200;
const SUBFOLDERS: &[&str] = &["art", "artwork", "booklet", "covers", "encarte", "scans"];
const UNAVAILABLE: &str = "BOOKLET_UNAVAILABLE";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BookletFile {
    /// Relative to the record's folder; the only thing the interface sends back.
    pub(crate) name: String,
    pub(crate) kind: &'static str,
}

/// The folder, only when no part of the way down from the library's folder is a link.
fn folder(root: &Path, directory: &Path) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    for part in directory.components() {
        let Component::Normal(part) = part else { return None };
        path.push(part);
        if !std::fs::symlink_metadata(&path).ok()?.is_dir() { return None; }
    }
    Some(path)
}

fn kind(name: &str, size: u64) -> Option<&'static str> {
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" | "png" | "webp" if size <= MAX_IMAGE_BYTES as u64 => Some("image"),
        "pdf" if size <= MAX_PDF_BYTES => Some("pdf"),
        _ => None,
    }
}

fn read(path: &Path, prefix: &str, found: &mut Vec<BookletFile>, folders: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(path) else { return };
    // `file_type` and `metadata` of an entry describe a link itself, not what it points to.
    for entry in entries.take(5_000).flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue };
        let Ok(metadata) = entry.metadata() else { continue };
        if name.starts_with('.') { continue; }
        if metadata.is_dir() {
            if SUBFOLDERS.contains(&name.to_ascii_lowercase().as_str()) { folders.push(name); }
        } else if metadata.is_file() {
            if let Some(kind) = kind(&name, metadata.len()) { found.push(BookletFile { name: format!("{prefix}{name}"), kind }); }
        }
    }
}

/// `covers` are the names the cover is taken from, in order: the one in use is not repeated here.
pub(crate) fn list(root: &Path, directory: &Path, covers: &[&str]) -> Vec<BookletFile> {
    let Some(path) = folder(root, directory) else { return Vec::new() };
    let (mut found, mut folders) = (Vec::new(), Vec::new());
    read(&path, "", &mut found, &mut folders);
    if let Some(cover) = covers.iter().find(|cover| found.iter().any(|file| file.name == **cover)) {
        found.retain(|file| file.name != **cover);
    }
    folders.sort();
    for name in folders {
        read(&path.join(&name), &format!("{name}/"), &mut found, &mut Vec::new());
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found.truncate(MAX_FILES);
    found
}

/// The file to hand to the system's reader: one of the listed PDFs that really is one.
pub(crate) fn pdf(root: &Path, directory: &Path, name: &str) -> Result<PathBuf, String> {
    if !list(root, directory, &[]).iter().any(|file| file.kind == "pdf" && file.name == name) {
        return Err(UNAVAILABLE.into());
    }
    let path = folder(root, directory).ok_or(UNAVAILABLE)?.join(name);
    let mut start = [0u8; 5];
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path)
        .and_then(|mut file| file.read_exact(&mut start)).map_err(|_| UNAVAILABLE)?;
    if &start != b"%PDF-" { return Err(UNAVAILABLE.into()); }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn names(files: Vec<BookletFile>) -> Vec<String> { files.into_iter().map(|file| file.name).collect() }

    #[test]
    fn the_booklet_is_what_the_folder_holds_besides_the_cover_and_no_link() {
        let temp = tempfile::tempdir().unwrap();
        let (root, outside) = (temp.path().join("music"), temp.path().join("outside"));
        let record = root.join("Record");
        std::fs::create_dir_all(record.join("Scans")).unwrap();
        std::fs::create_dir_all(record.join("Other")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        for file in ["cover.jpg", "back.PNG", "booklet.pdf", "notes.txt", "01.flac", "Scans/p1.jpg", "Other/no.jpg", ".hidden.jpg"] {
            std::fs::write(record.join(file), b"%PDF-1.4 synthetic").unwrap();
        }
        std::fs::write(outside.join("secret.pdf"), b"%PDF-1.4").unwrap();
        symlink(outside.join("secret.pdf"), record.join("link.pdf")).unwrap();
        symlink(&outside, record.join("Artwork")).unwrap();
        symlink(&outside, root.join("Linked")).unwrap();
        let huge = std::fs::File::create(record.join("huge.jpg")).unwrap();
        huge.set_len(MAX_IMAGE_BYTES as u64 + 1).unwrap();

        let listed = list(&root, Path::new("Record"), &["cover.jpg"]);
        assert_eq!(names(listed), ["back.PNG", "booklet.pdf", "Scans/p1.jpg"]);
        assert_eq!(pdf(&root, Path::new("Record"), "booklet.pdf").unwrap(), record.join("booklet.pdf"));
        for refused in ["link.pdf", "../Record/booklet.pdf", "/etc/passwd", "back.PNG", "Artwork/secret.pdf"] {
            assert!(pdf(&root, Path::new("Record"), refused).is_err(), "{refused}");
        }
        assert!(list(&root, Path::new("Linked"), &[]).is_empty());
        assert!(list(&root, Path::new("../outside"), &[]).is_empty());
        std::fs::write(record.join("fake.pdf"), b"not one").unwrap();
        assert!(pdf(&root, Path::new("Record"), "fake.pdf").is_err());
    }
}
