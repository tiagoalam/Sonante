use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::config::AppConfig;
use crate::plex::{contains_plex_token, legacy_plex_image_ref, PlexImageRef};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FavoriteAlbum {
    pub id: String,
    pub source: String,
    pub title: String,
    pub artist: String,
    #[serde(default, deserialize_with = "deserialize_flexible_string")]
    pub year: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plex_image: Option<PlexImageRef>,
    pub path_or_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Written by 0.8.8 only; kept so those files load. Never used to block an item.
    pub local_proof: Option<String>,
    #[serde(default = "default_exists")]
    pub exists: bool,
}

fn default_exists() -> bool {
    true
}

fn deserialize_flexible_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<serde_json::Value>::deserialize(deserializer)?;
    match opt {
        Some(serde_json::Value::String(s)) => {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                Ok(Some(s))
            }
        }
        Some(serde_json::Value::Number(n)) => Ok(Some(n.to_string())),
        _ => Ok(None),
    }
}

fn check_local_path_exists(path_str: &str, config: &AppConfig) -> Result<bool, String> {
    check_local_path_exists_in(
        &crate::supervisor::MpdSupervisor::library_dir(),
        path_str,
        config,
    )
}

fn check_local_path_exists_in(
    library_dir: &Path,
    path_str: &str,
    config: &AppConfig,
) -> Result<bool, String> {
    let mut diagnostic = crate::diagnostics::DevSpan::new("favorites.local_exists");
    diagnostic.phase("filesystem.resolve");
    let result = match crate::local_media::resolve_local_path(
        library_dir,
        path_str,
        &config.local_folders,
    ) {
        Ok(resolved) => {
            diagnostic.phase("filesystem.metadata");
            Ok(resolved.physical_path.is_dir())
        }
        Err(
            crate::local_media::LocalPathResolveError::InvalidPath
            | crate::local_media::LocalPathResolveError::SourceNotFound
            | crate::local_media::LocalPathResolveError::NotFound
            | crate::local_media::LocalPathResolveError::OutsideRoot,
        ) => Ok(false),
        Err(error @ crate::local_media::LocalPathResolveError::Unavailable(_)) => {
            Err(error.to_string())
        }
    };
    diagnostic.result(&result);
    result
}

fn is_sqlite_local_favorite(album: &FavoriteAlbum) -> bool {
    album.source == "local" && album.path_or_key.starts_with("sqlite-album://")
}

fn local_favorite_exists(album: &FavoriteAlbum, config: &AppConfig) -> Result<bool, String> {
    if is_sqlite_local_favorite(album) {
        // SQLite favorite paths are opaque catalog references, not filesystem
        // paths in the MPD mirror. Their exact identity is checked by the
        // SQLite-aware consumer when it resolves the favorite's tracks.
        Ok(true)
    } else {
        check_local_path_exists(&album.path_or_key, config)
    }
}

impl FavoriteAlbum {
    fn favorites_file_path() -> PathBuf {
        crate::persistence::sonante_config_dir().join("favorites.json")
    }

    fn sanitize_artwork(&mut self, selected_server_id: Option<&str>) -> bool {
        if self.source != "plex" {
            let mut changed = self.plex_image.take().is_some();
            if self.thumb.as_deref().is_some_and(contains_plex_token) {
                self.thumb = None;
                changed = true;
            }
            return changed;
        }

        let mut changed = false;
        if self.plex_image.as_ref().is_some_and(|image| {
            !image.is_valid()
                || selected_server_id.is_some_and(|server_id| image.server_id != server_id)
        }) {
            self.plex_image = None;
            changed = true;
        }
        if let Some(legacy_thumb) = self.thumb.take() {
            if self.plex_image.is_none() && contains_plex_token(&legacy_thumb) {
                self.plex_image = legacy_plex_image_ref(&legacy_thumb, selected_server_id);
            }
            changed = true;
        }
        changed
    }

    pub fn load_all(config: Option<&AppConfig>) -> Result<Vec<FavoriteAlbum>, String> {
        Self::load_all_from_path(&Self::favorites_file_path(), config)
    }

    /// The favorites for the portable backup and how many could not go in.
    pub(crate) fn portable_snapshot(path: &Path) -> Result<(Vec<u8>, u64), String> {
        let mut values = Self::load_all_from_path(path, None)?;
        let before = values.len();
        for value in &mut values {
            value.thumb = None; // Artwork URLs/caches are reconstructible and may contain legacy tokens.
        }
        values.retain(|value| value.is_portable() && !crate::portable_backup::is_sensitive(value));
        let omitted = (before - values.len()) as u64;
        serde_json::to_vec(&values).map(|bytes| (bytes, omitted)).map_err(|_| "FAVORITES_UNAVAILABLE".into())
    }

    fn is_portable(&self) -> bool {
        !self.id.trim().is_empty() && self.id.len() <= 4096 && !self.source.trim().is_empty() && self.source.len() <= 64
            && !contains_plex_token(&self.id) && !contains_plex_token(&self.path_or_key)
            && !self.path_or_key.contains(['\0', '\r', '\n'])
            // `?` and `#` are ordinary characters in a folder name, but start parameters in an address.
            && (self.source == "local" || !self.path_or_key.contains(['?', '#']))
    }

    pub(crate) fn validate_portable(bytes:&[u8])->Result<(),String>{
        let values:Vec<FavoriteAlbum>=serde_json::from_slice(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?;
        if values.len()>100_000 || !values.iter().all(Self::is_portable) {return Err("BACKUP_COMPONENT_INVALID".into());}
        Ok(())
    }

    pub(crate) fn canonical_portable(bytes:&[u8])->Result<Vec<u8>,String>{
        Self::validate_portable(bytes)?;
        let mut values:Vec<FavoriteAlbum>=serde_json::from_slice(bytes).map_err(|_|"BACKUP_COMPONENT_INVALID")?;
        for value in &mut values { value.thumb=None; }
        serde_json::to_vec(&values).map_err(|_|"BACKUP_COMPONENT_INVALID".into())
    }

    /// Rewrites the identities that `change` answers for. Two favorites that become the same album are one.
    pub(crate) fn remap(bytes: &[u8], change: &dyn Fn(&FavoriteAlbum, &str) -> Option<String>) -> Result<Vec<u8>, String> {
        let mut values: Vec<FavoriteAlbum> = serde_json::from_slice(bytes).map_err(|_| "BACKUP_COMPONENT_INVALID")?;
        for value in &mut values {
            let (id, path) = (change(value, &value.id), change(value, &value.path_or_key));
            if id.is_none() && path.is_none() { continue; }
            if let Some(id) = id { value.id = id; }
            if let Some(path) = path { value.path_or_key = path; }
            value.exists = !value.is_unresolved();
        }
        let mut seen = std::collections::HashSet::new();
        values.retain(|value| seen.insert((value.source.clone(), value.id.clone())));
        serde_json::to_vec(&values).map_err(|_| "BACKUP_COMPONENT_INVALID".into())
    }

    /// Came from a backup and nothing here proves which album it is.
    pub(crate) fn is_unresolved(&self) -> bool {
        self.path_or_key.starts_with(crate::portable_backup::UNRESOLVED_LOCAL) || self.path_or_key.starts_with(crate::portable_backup::UNRESOLVED_PLEX)
    }

    fn load_all_from_path(path: &Path, config: Option<&AppConfig>) -> Result<Vec<FavoriteAlbum>, String> {
        crate::persistence::prepare_private_file_for_load(path, "favorites.json")?;
        let content = match fs::read(path) {
            Ok(content) => content,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("Falha ao ler favorites.json: {error}")),
        };
        let mut list: Vec<FavoriteAlbum> = serde_json::from_slice(&content)
            .map_err(|error| format!("favorites.json contém dados inválidos e foi preservado: {error}"))?;
        if list.iter().any(|fav| fav.id.trim().is_empty() || fav.source.trim().is_empty()) {
            return Err("favorites.json contém favoritos sem identidade válida e foi preservado.".to_string());
        }

        let mut changed = false;
        for fav in &mut list {
            if fav.source == "local" {
                if let Some(config) = config.filter(|c| c.sources.unwrap_or_default().local) {
                    let exists = local_favorite_exists(fav, config)?;
                    if is_sqlite_local_favorite(fav) && fav.exists != exists {
                        // Normalize rows written by builds that treated the
                        // virtual locator as a missing physical directory.
                        changed = true;
                    }
                    fav.exists = exists;
                }
            } else {
                fav.exists = !fav.is_unresolved();
            }
        }

        // Sem configuração confiável, proteger a resposta em memória sem gravar migrações.
        let changed = list.iter_mut().fold(changed, |changed, fav| {
            fav.sanitize_artwork(config.and_then(|config| config.plex_server_id.as_deref()))
                || changed
        });
        if config.is_some() && changed {
            Self::save_all_to_path(path, &list)?;
        }

        Ok(list)
    }

    fn save_all_to_path(path: &Path, list: &[FavoriteAlbum]) -> Result<(), String> {
        let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
        crate::persistence::atomic_write_private(path, json.as_bytes(), "favorites.json")
    }

    pub fn toggle(
        album: FavoriteAlbum,
        config: &AppConfig,
    ) -> Result<bool, String> {
        Self::toggle_at_path_guarded(&Self::favorites_file_path(), album, config, || true)
    }

    pub(crate) fn set_guarded(
        album: FavoriteAlbum,
        enabled: bool,
        config: &AppConfig,
        current: impl Fn() -> bool,
    ) -> Result<bool, String> {
        Self::set_at_path_guarded(&Self::favorites_file_path(), album, enabled, config, current)
    }

    fn set_at_path_guarded(
        path: &Path,
        mut album: FavoriteAlbum,
        enabled: bool,
        config: &AppConfig,
        current: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let clean_id = album.id.trim().to_string();
        if clean_id.is_empty() {
            return Err("ID do álbum inválido".to_string());
        }
        album.sanitize_artwork(config.plex_server_id.as_deref());
        let mut list = Self::load_all_from_path(path, Some(config))?;
        let existing = list.iter().position(|item| item.id == clean_id && item.source == album.source);
        if enabled {
            if existing.is_some() {
                return if current() { Ok(true) } else { Err("REMOTE_CHANGED".into()) };
            }
            album.id = clean_id;
            if album.source == "local" {
                album.exists = local_favorite_exists(&album, config)?;
            }
            list.push(album);
        } else if let Some(index) = existing {
            list.remove(index);
        } else {
            return if current() { Ok(false) } else { Err("REMOTE_CHANGED".into()) };
        }
        if !current() { return Err("REMOTE_CHANGED".into()); }
        Self::save_all_to_path(path, &list)?;
        Ok(enabled)
    }

    #[cfg(test)]
    fn toggle_at_path(
        path: &Path,
        album: FavoriteAlbum,
        config: &AppConfig,
    ) -> Result<bool, String> {
        Self::toggle_at_path_guarded(path, album, config, || true)
    }

    fn toggle_at_path_guarded(
        path: &Path,
        mut album: FavoriteAlbum,
        config: &AppConfig,
        current: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let clean_id = album.id.trim().to_string();
        if clean_id.is_empty() {
            return Err("ID do álbum inválido".to_string());
        }

        album.sanitize_artwork(config.plex_server_id.as_deref());
        let mut list = Self::load_all_from_path(path, Some(config))?;
        let exists_index = list.iter().position(|item| item.id == clean_id && item.source == album.source);

        if let Some(idx) = exists_index {
            list.remove(idx);
            if !current() { return Err("REMOTE_CHANGED".into()); }
            Self::save_all_to_path(path, &list)?;
            Ok(false)
        } else {
            let mut new_fav = album;
            new_fav.id = clean_id;
            if new_fav.source == "local" {
                new_fav.exists = local_favorite_exists(&new_fav, config)?;
            }
            list.push(new_fav);
            if !current() { return Err("REMOTE_CHANGED".into()); }
            Self::save_all_to_path(path, &list)?;
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

    fn test_path() -> PathBuf {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sonante-favorites-{}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir.join("favorites.json")
    }

    fn remove_test_path(path: &Path) {
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    fn plain_favorite() -> FavoriteAlbum {
        FavoriteAlbum {
            thumb: None,
            ..legacy_favorite()
        }
    }

    fn config_with_server() -> AppConfig {
        AppConfig {
            plex_server_id: Some("server-1".into()),
            ..AppConfig::default()
        }
    }

    fn favorite_with_artwork() -> FavoriteAlbum {
        FavoriteAlbum {
            thumb: None,
            plex_image: Some(PlexImageRef {
                server_id: "server-1".into(),
                path: "/library/metadata/42/thumb/1".into(),
            }),
            ..plain_favorite()
        }
    }

    #[test]
    fn absent_file_is_an_empty_list() {
        let path = test_path();
        assert!(FavoriteAlbum::load_all_from_path(&path, None).unwrap().is_empty());
        remove_test_path(&path);
    }

    #[test]
    fn valid_json_loads_and_normal_toggle_preserves_other_favorites() {
        let path = test_path();
        let config = config_with_server();
        let first = plain_favorite();
        fs::write(&path, serde_json::to_vec(&vec![first.clone()]).unwrap()).unwrap();
        let loaded = FavoriteAlbum::load_all_from_path(&path, Some(&config)).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, first.id);

        let mut second = plain_favorite();
        second.id = "43".into();
        assert!(FavoriteAlbum::toggle_at_path(&path, second.clone(), &config).unwrap());
        assert_eq!(FavoriteAlbum::load_all_from_path(&path, Some(&config)).unwrap().len(), 2);
        assert!(!FavoriteAlbum::toggle_at_path(&path, second, &config).unwrap());
        assert_eq!(FavoriteAlbum::load_all_from_path(&path, Some(&config)).unwrap().len(), 1);
        remove_test_path(&path);
    }

    #[test]
    fn guarded_set_is_idempotent_and_refuses_revoked_write() {
        let path = test_path();
        let config = config_with_server();
        let favorite = plain_favorite();
        assert!(FavoriteAlbum::set_at_path_guarded(&path, favorite.clone(), true, &config, || true).unwrap());
        let after_add = fs::read(&path).unwrap();
        assert!(FavoriteAlbum::set_at_path_guarded(&path, favorite.clone(), true, &config, || true).unwrap());
        assert_eq!(fs::read(&path).unwrap(), after_add);
        assert!(!FavoriteAlbum::set_at_path_guarded(&path, favorite.clone(), false, &config, || true).unwrap());
        let empty = fs::read(&path).unwrap();
        assert!(FavoriteAlbum::set_at_path_guarded(&path, favorite, true, &config, || false).is_err());
        assert_eq!(fs::read(&path).unwrap(), empty);
        remove_test_path(&path);
    }

    #[test]
    fn local_existence_uses_legacy_and_managed_source_mapping() {
        let path = test_path();
        let base = path.parent().unwrap();
        let library = base.join("library");
        let root = base.join("Music");
        fs::create_dir(&library).unwrap();
        fs::create_dir_all(root.join("Album")).unwrap();
        symlink(&root, library.join("Music")).unwrap();
        let config = AppConfig {
            local_folders: vec![root.to_string_lossy().into_owned()],
            ..AppConfig::default()
        };

        assert!(check_local_path_exists_in(&library, "Music/Album", &config).unwrap());
        assert!(!check_local_path_exists_in(&library, "Unknown/Album", &config).unwrap());

        let staging = base.join("library.next");
        crate::local_media::mirror::build_filtered_staging(
            &staging,
            &library,
            std::slice::from_ref(&root),
            "favorites-managed",
        )
        .unwrap();
        fs::remove_file(library.join("Music")).unwrap();
        fs::remove_dir(&library).unwrap();
        fs::rename(staging, &library).unwrap();
        assert!(check_local_path_exists_in(&library, "Music/Album", &config).unwrap());

        let removed_config = AppConfig::default();
        assert!(!check_local_path_exists_in(
            &library,
            "Music/Album",
            &removed_config,
        )
        .unwrap());
        remove_test_path(&path);
    }

    #[test]
    fn sqlite_local_favorites_are_not_misclassified_as_missing_disk_and_keep_source_identity() {
        let path = test_path();
        let config = AppConfig {
            sources: Some(crate::config::EnabledSources {
                local: true,
                plex: true,
                navidrome: true,
                jellyfin: false,
            }),
            ..AppConfig::default()
        };
        let local = FavoriteAlbum {
            id: "sqlite:42:YWxidW0".into(),
            source: "local".into(),
            title: "Synthetic Album".into(),
            artist: "Fixture Artist".into(),
            year: None,
            thumb: None,
            plex_image: None,
            path_or_key: "sqlite-album://sqlite:42:YWxidW0".into(), local_proof: None,
            exists: false,
        };

        assert!(FavoriteAlbum::toggle_at_path(&path, local.clone(), &config).unwrap());
        let loaded = FavoriteAlbum::load_all_from_path(&path, Some(&config)).unwrap();
        assert_eq!(loaded.len(), 1);
        assert!(
            loaded[0].exists,
            "an opaque SQLite locator is not evidence of a missing disk"
        );

        let mut stale_legacy_result = local.clone();
        stale_legacy_result.exists = false;
        fs::write(
            &path,
            serde_json::to_vec(&vec![stale_legacy_result]).unwrap(),
        )
        .unwrap();
        let loaded = FavoriteAlbum::load_all_from_path(&path, Some(&config)).unwrap();
        assert!(loaded[0].exists);
        let persisted: Vec<FavoriteAlbum> =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(
            persisted[0].exists,
            "the corrected state survives later app restarts"
        );

        let same_id_plex = FavoriteAlbum {
            source: "plex".into(),
            path_or_key: "plex-rating-key".into(),
            ..local.clone()
        };
        assert!(FavoriteAlbum::toggle_at_path(&path, same_id_plex, &config).unwrap());
        let loaded = FavoriteAlbum::load_all_from_path(&path, Some(&config)).unwrap();
        assert_eq!(loaded.len(), 2);
        assert!(loaded
            .iter()
            .any(|fav| fav.source == "local" && fav.id == local.id && fav.exists));
        assert!(loaded
            .iter()
            .any(|fav| fav.source == "plex" && fav.id == local.id));

        assert!(!FavoriteAlbum::toggle_at_path(&path, local.clone(), &config).unwrap());
        let remaining = FavoriteAlbum::load_all_from_path(&path, Some(&config)).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].source, "plex");

        let legacy = FavoriteAlbum {
            id: "sqlite:legacy-folder-name".into(),
            path_or_key: "Music/Album".into(),
            ..local
        };
        assert!(
            !is_sqlite_local_favorite(&legacy),
            "legacy filesystem identity is determined by its path, not an ID prefix"
        );
        remove_test_path(&path);
    }

    #[test]
    fn local_operational_failure_is_not_reported_as_absence() {
        let path = test_path();
        let base = path.parent().unwrap();
        let library = base.join("library");
        let root = base.join("Music");
        fs::create_dir(&library).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(library.join(".sonante-mirror.json"), b"invalid").unwrap();
        let config = AppConfig {
            local_folders: vec![root.to_string_lossy().into_owned()],
            ..AppConfig::default()
        };

        assert!(check_local_path_exists_in(&library, "Music", &config).is_err());
        remove_test_path(&path);
    }

    #[test]
    fn valid_config_keeps_matching_plex_artwork_without_rewriting_file() {
        let path = test_path();
        let original = serde_json::to_vec(&vec![favorite_with_artwork()]).unwrap();
        fs::write(&path, &original).unwrap();
        let list = FavoriteAlbum::load_all_from_path(&path, Some(&config_with_server())).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].plex_image.is_some());
        assert_eq!(fs::read(&path).unwrap(), original);
        remove_test_path(&path);
    }

    #[test]
    fn valid_config_without_server_preserves_stable_artwork() {
        let path = test_path();
        let original = serde_json::to_vec(&vec![favorite_with_artwork()]).unwrap();
        fs::write(&path, &original).unwrap();
        let list = FavoriteAlbum::load_all_from_path(&path, Some(&AppConfig::default())).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].plex_image.is_some());
        assert_eq!(fs::read(&path).unwrap(), original);
        remove_test_path(&path);
    }

    #[test]
    fn valid_config_with_different_server_removes_stale_artwork() {
        let path = test_path();
        fs::write(&path, serde_json::to_vec(&vec![favorite_with_artwork()]).unwrap()).unwrap();
        let config = AppConfig {
            plex_server_id: Some("server-2".into()),
            ..AppConfig::default()
        };
        let list = FavoriteAlbum::load_all_from_path(&path, Some(&config)).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].plex_image.is_none());
        assert_eq!(fs::read(&path).unwrap(), serde_json::to_vec_pretty(&list).unwrap());
        remove_test_path(&path);
    }

    #[test]
    fn invalid_config_does_not_change_valid_favorites_or_artwork() {
        let path = test_path();
        let config_path = path.parent().unwrap().join("config.json");
        fs::write(&config_path, b"{invalid config").unwrap();
        let original = serde_json::to_vec(&vec![favorite_with_artwork()]).unwrap();
        fs::write(&path, &original).unwrap();

        let config = AppConfig::load_from_path(&config_path).ok();
        assert!(config.is_none());
        let list = FavoriteAlbum::load_all_from_path(&path, config.as_ref()).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].plex_image.is_some());
        assert_eq!(fs::read(&path).unwrap(), original);
        remove_test_path(&path);
    }

    #[test]
    fn unavailable_config_keeps_legacy_file_but_omits_authenticated_thumb_from_response() {
        let path = test_path();
        let original = serde_json::to_vec(&vec![legacy_favorite()]).unwrap();
        fs::write(&path, &original).unwrap();
        let list = FavoriteAlbum::load_all_from_path(&path, None).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].thumb.is_none());
        assert_eq!(fs::read(&path).unwrap(), original);
        remove_test_path(&path);
    }

    #[test]
    fn unavailable_config_does_not_remove_or_mark_a_local_favorite_missing() {
        let path = test_path();
        let favorite = FavoriteAlbum {
            id: "local-album".to_string(),
            source: "local".to_string(),
            title: "Album".to_string(),
            artist: "Artist".to_string(),
            year: None,
            thumb: None,
            plex_image: None,
            path_or_key: "Music/Album".to_string(), local_proof: None,
            exists: true,
        };
        let original = serde_json::to_vec(&vec![favorite]).unwrap();
        fs::write(&path, &original).unwrap();

        let list = FavoriteAlbum::load_all_from_path(&path, None).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].exists);
        assert_eq!(fs::read(&path).unwrap(), original);
        remove_test_path(&path);
    }

    #[test]
    fn invalid_json_blocks_toggle_without_changing_original_bytes() {
        let path = test_path();
        let original = b"{invalid favorites bytes";
        fs::write(&path, original).unwrap();
        assert!(FavoriteAlbum::load_all_from_path(&path, None).is_err());
        assert!(FavoriteAlbum::toggle_at_path(&path, plain_favorite(), &AppConfig::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        remove_test_path(&path);
    }

    #[test]
    fn existing_unreadable_favorites_is_an_error() {
        let path = test_path();
        fs::create_dir(&path).unwrap();
        assert!(FavoriteAlbum::load_all_from_path(&path, None).is_err());
        assert!(FavoriteAlbum::toggle_at_path(&path, plain_favorite(), &AppConfig::default()).is_err());
        remove_test_path(&path);
    }

    fn legacy_favorite() -> FavoriteAlbum {
        FavoriteAlbum {
            id: "42".to_string(),
            source: "plex".to_string(),
            title: "Album".to_string(),
            artist: "Artist".to_string(),
            year: None,
            thumb: Some(
                "https://old.invalid/library/metadata/42/thumb/1?X-Plex-Token=SECRET"
                    .to_string(),
            ),
            plex_image: None,
            path_or_key: "42".to_string(), local_proof: None,
            exists: true,
        }
    }

    #[test]
    fn legacy_authenticated_thumb_becomes_stable_reference() {
        let mut favorite = legacy_favorite();
        assert!(favorite.sanitize_artwork(Some("server-1")));
        assert_eq!(favorite.thumb, None);
        assert_eq!(
            favorite.plex_image,
            Some(PlexImageRef {
                server_id: "server-1".to_string(),
                path: "/library/metadata/42/thumb/1".to_string(),
            })
        );
        assert!(!serde_json::to_string(&favorite)
            .unwrap()
            .contains("X-Plex-Token"));
    }

    #[test]
    fn legacy_favorite_without_server_identity_is_preserved_without_artwork() {
        let mut favorite = legacy_favorite();
        assert!(favorite.sanitize_artwork(None));
        assert_eq!(favorite.id, "42");
        assert_eq!(favorite.thumb, None);
        assert_eq!(favorite.plex_image, None);
    }
}
