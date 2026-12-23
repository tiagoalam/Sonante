//! `jellyfin.json`: private, owned by the user, never followed through a link.
use super::{api::Credentials, STORAGE};
use serde::{Deserialize, Serialize};
use std::{io::Read, os::unix::fs::{MetadataExt, OpenOptionsExt}, path::Path};

const MAX_BYTES: u64 = 16_384;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Store { version: u32, connection: Option<Credentials> }

pub(super) fn load(path: &Path) -> Result<Option<Credentials>, String> {
    let file = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(STORAGE.into()),
    };
    let meta = file.metadata().map_err(|_| STORAGE)?;
    if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } || meta.nlink() != 1 || meta.mode() & 0o077 != 0 || meta.len() > MAX_BYTES {
        return Err(STORAGE.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| STORAGE)?;
    let store: Store = serde_json::from_slice(&bytes).map_err(|_| STORAGE)?;
    if store.version != 1 { return Err(STORAGE.into()); }
    if let Some(c) = &store.connection { c.validate().map_err(|_| STORAGE)?; }
    Ok(store.connection)
}
pub(super) fn save(path: &Path, connection: Option<Credentials>) -> Result<(), String> {
    let bytes = serde_json::to_vec(&Store { version: 1, connection }).map_err(|_| STORAGE)?;
    crate::persistence::atomic_write_private(path, &bytes, "jellyfin.json").map_err(|_| STORAGE.into())
}
