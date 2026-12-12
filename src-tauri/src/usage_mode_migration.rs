//! One-time, offline conversion of the old global network preferences.
use crate::{config::AppConfig, persistence, remote, upnp};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

const CONFIG: &str = "config.json";
const REMOTE: &str = "remote-control.json";
const CLIENTS: &str = "remote-clients.json";
const UPNP: &str = "upnp-receiver.json";
const COMPLETE: &str = "usage-mode-network-migration-v1";
const COMPLETE_BYTES: &[u8] = b"complete\n";

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    disable_remote: bool,
    disable_upnp: bool,
    revoke_remote_clients: bool,
}

fn plan(config: &AppConfig, remote_enabled: bool, upnp_enabled: bool) -> Plan {
    // first_run and profile admission are independent runtime protections.
    // Operational failures never enter the migration decision.
    Plan {
        disable_remote: remote_enabled && (!config.full_mode() || !config.experimental_features),
        disable_upnp: upnp_enabled && !config.full_mode(),
        // A previously persisted beta-off setting may have outlived its
        // asynchronous credential cleanup, even if the profile is now Simple.
        revoke_remote_clients: !config.experimental_features,
    }
}

fn read(profile: &Path, name: &str, limit: usize) -> Result<Option<Vec<u8>>, String> {
    let path = profile.join(name);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{name}: {error}")),
        Ok(_) => {}
    }
    persistence::prepare_private_file_for_load(&path, name)?;
    let mut bytes = Vec::new();
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&path)
        .and_then(|file| {
            file.take((limit as u64).saturating_add(1))
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("{name}: {error}"))?;
    if bytes.len() > limit {
        return Err(format!("{name}: arquivo acima do limite"));
    }
    Ok(Some(bytes))
}

fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8], name: &str) -> Result<T, String> {
    // Diagnostics must not echo credential contents.
    serde_json::from_slice(bytes).map_err(|_| format!("{name}: configuração inválida"))
}

fn disabled(bytes: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let mut value: serde_json::Value = parse(bytes, name)?;
    value["enabled"] = serde_json::Value::Bool(false);
    serde_json::to_vec(&value).map_err(|_| format!("{name}: falha ao serializar"))
}

/// Call only after profile ownership and config recovery, with exclusive access
/// before either network service can restore or change its preferences. An error
/// leaves network admission closed. Backups are retained for manual recovery
/// and are never read as active credentials.
pub(crate) fn migrate(profile: &Path) -> Result<(), String> {
    migrate_with(profile, |name, bytes| {
        persistence::atomic_write_private_synced(&profile.join(name), bytes, name)
            .map_err(|error| error.into_cause())
    })
}

fn migrate_with(
    profile: &Path,
    mut write: impl FnMut(&str, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(marker) = read(profile, COMPLETE, COMPLETE_BYTES.len())? {
        if marker != COMPLETE_BYTES {
            return Err("Marcador de migração inválido".into());
        }
        // Also handles a previous rename followed by a directory sync error.
        let directory = persistence::open_sync_directory(profile)?;
        persistence::validate_sync_directory(profile, &directory)?;
        directory.sync_all().map_err(|error| error.to_string())?;
        return persistence::validate_sync_directory(profile, &directory);
    }
    let config_bytes = read(profile, CONFIG, usize::MAX)?;
    let config = config_bytes
        .as_deref()
        .map(|bytes| parse::<AppConfig>(bytes, CONFIG))
        .transpose()?
        .unwrap_or_default();

    let remote_bytes = read(profile, REMOTE, 4096)?;
    let remote_prefs = remote_bytes
        .as_deref()
        .map(|bytes| parse::<remote::Preferences>(bytes, REMOTE))
        .transpose()?;
    if remote_prefs.as_ref().is_some_and(|prefs| {
        prefs.port < 1024
            || prefs
                .instance_id
                .as_deref()
                .is_some_and(|id| !remote::valid_id(id))
    }) {
        return Err(format!("{REMOTE}: configuração inválida"));
    }
    let upnp_bytes = read(profile, UPNP, 4096)?;
    let upnp_prefs = upnp_bytes
        .as_deref()
        .map(|bytes| parse::<upnp::Preferences>(bytes, UPNP))
        .transpose()?;
    if upnp_prefs.as_ref().is_some_and(|prefs| {
        prefs.name.trim().is_empty()
            || prefs.name.trim().chars().count() > 64
            || prefs.name.trim().chars().any(char::is_control)
            || prefs.id.len() != 36
            || !prefs.id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    }) {
        return Err(format!("{UPNP}: configuração inválida"));
    }
    let plan = plan(
        &config,
        remote_prefs.is_some_and(|prefs| prefs.enabled),
        upnp_prefs.is_some_and(|prefs| prefs.enabled),
    );
    let client_bytes = read(profile, CLIENTS, 16384)?;
    let clients = client_bytes
        .as_deref()
        .map(|bytes| remote::migration_client_replacement(bytes, plan.revoke_remote_clients))
        .transpose()?
        .flatten();
    let remote = remote_bytes
        .as_deref()
        .filter(|_| plan.disable_remote)
        .map(|bytes| disabled(bytes, REMOTE))
        .transpose()?;
    let upnp = upnp_bytes
        .as_deref()
        .filter(|_| plan.disable_upnp)
        .map(|bytes| disabled(bytes, UPNP))
        .transpose()?;

    let changes = [(CLIENTS, clients), (REMOTE, remote), (UPNP, upnp)];
    if changes.iter().any(|(_, bytes)| bytes.is_some()) {
        let backup = serde_json::to_vec(&[
            (CONFIG, config_bytes),
            (REMOTE, remote_bytes),
            (CLIENTS, client_bytes),
            (UPNP, upnp_bytes),
        ])
        .map_err(|_| "Falha ao serializar o backup da migração")?;
        let backup_name = format!("{COMPLETE}-backup-{}.json", remote::digest(&backup));
        write(&backup_name, &backup)?;

        // Revoke grants first, then write only disabled preferences. A retry
        // reads the current files and cannot copy a grant back from the backup.
        for (name, bytes) in changes {
            if let Some(bytes) = bytes {
                write(name, &bytes)?;
            }
        }
    }
    write(COMPLETE, COMPLETE_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::UsageMode, managed_save_intent::recovery_config_hash};
    use serde_json::{json, Value};
    use std::{
        os::unix::fs::PermissionsExt,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn put(profile: &Path, name: &str, value: &Value) {
        fs::write(profile.join(name), serde_json::to_vec(value).unwrap()).unwrap();
    }

    fn get(profile: &Path, name: &str) -> Value {
        serde_json::from_slice(&fs::read(profile.join(name)).unwrap()).unwrap()
    }

    fn fixture(profile: &Path, full: bool, beta: bool, first_run: bool, remote: bool, upnp: bool) {
        let config = AppConfig {
            usage_mode: if full {
                UsageMode::Full
            } else {
                UsageMode::Simple
            },
            experimental_features: beta,
            first_run,
            audio_output_type: "alsa".into(),
            alsa_device: "hw:3,0".into(),
            direct_muted: true,
            ..AppConfig::default()
        };
        put(profile, CONFIG, &serde_json::to_value(config).unwrap());
        put(
            profile,
            REMOTE,
            &json!({"enabled": remote, "port": 8222, "instance_id": "a".repeat(32)}),
        );
        put(
            profile,
            UPNP,
            &json!({"enabled": upnp, "name": "Fixture", "id": "550e8400-e29b-41d4-a716-446655440000", "extra": 42}),
        );
    }

    fn paired(profile: &Path) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        put(
            profile,
            CLIENTS,
            &json!({"schema": 1, "clients": [
                {"client_id": "b".repeat(32), "token_hash": "c".repeat(64), "name": "Fixture", "expires_at": now + 3600},
                {"client_id": "d".repeat(32), "token_hash": "e".repeat(64), "name": "Expired", "expires_at": now - 60}
            ]}),
        );
    }

    #[test]
    fn usage_mode_migration_matrix_preserves_preferences_and_config_fingerprint() {
        for full in [false, true] {
            for beta in [false, true] {
                for first_run in [false, true] {
                    for remote in [false, true] {
                        for upnp in [false, true] {
                            let dir = tempfile::tempdir().unwrap();
                            let profile = dir.path();
                            fixture(profile, full, beta, first_run, remote, upnp);
                            paired(profile);
                            let config = fs::read(profile.join(CONFIG)).unwrap();
                            let clients = fs::read(profile.join(CLIENTS)).unwrap();
                            let mut expected_remote = get(profile, REMOTE);
                            let mut expected_upnp = get(profile, UPNP);
                            expected_remote["enabled"] = json!(remote && full && beta);
                            expected_upnp["enabled"] = json!(upnp && full);
                            migrate(profile).unwrap();
                            assert_eq!(get(profile, REMOTE), expected_remote);
                            assert_eq!(get(profile, UPNP), expected_upnp);
                            let migrated = fs::read(profile.join(CONFIG)).unwrap();
                            assert_eq!(migrated, config);
                            assert_eq!(
                                recovery_config_hash(&migrated).unwrap(),
                                recovery_config_hash(&config).unwrap()
                            );
                            if beta {
                                assert_eq!(fs::read(profile.join(CLIENTS)).unwrap(), clients);
                            } else {
                                assert_eq!(
                                    get(profile, CLIENTS),
                                    json!({"schema": 1, "clients": []})
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn usage_mode_migration_handles_legacy_omissions_and_never_creates_service_files() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        migrate(profile).unwrap();
        for file in [CONFIG, REMOTE, UPNP, CLIENTS] {
            assert!(!profile.join(file).exists());
        }

        let legacy = tempfile::tempdir().unwrap();
        fixture(legacy.path(), true, false, false, true, true);
        let config = get(legacy.path(), CONFIG);
        assert!(config.get("usage_mode").is_none());
        assert!(config.get("experimental_features").is_none());
        migrate(legacy.path()).unwrap();
        assert_eq!(get(legacy.path(), REMOTE)["enabled"], false);
        assert_eq!(get(legacy.path(), UPNP)["enabled"], true);
        assert!(!legacy.path().join(CLIENTS).exists());
    }

    #[test]
    fn usage_mode_migration_preserves_explicit_reactivation_and_does_not_restore_revoked_grants() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        fixture(profile, false, false, false, true, true);
        paired(profile);
        migrate(profile).unwrap();
        let mut remote = get(profile, REMOTE);
        let mut upnp = get(profile, UPNP);
        remote["enabled"] = json!(true);
        upnp["enabled"] = json!(true);
        put(profile, REMOTE, &remote);
        put(profile, UPNP, &upnp);
        migrate_with(profile, |_, _| panic!("completed migration must not write")).unwrap();
        assert_eq!(get(profile, REMOTE), remote);
        assert_eq!(get(profile, UPNP), upnp);
        assert_eq!(get(profile, CLIENTS)["clients"], json!([]));
    }

    #[test]
    fn usage_mode_migration_retries_after_each_partial_write_and_keeps_private_backup() {
        for failed in ["backup", CLIENTS, REMOTE, UPNP, COMPLETE] {
            let dir = tempfile::tempdir().unwrap();
            let profile = dir.path();
            fixture(profile, false, false, false, true, true);
            paired(profile);
            let original = fs::read(profile.join(CLIENTS)).unwrap();
            let mut order = Vec::new();
            let result = migrate_with(profile, |name, bytes| {
                let step = if name.contains("-backup-") {
                    "backup"
                } else {
                    name
                };
                order.push(step.to_owned());
                if step == failed {
                    return Err("injected persistence failure".into());
                }
                persistence::atomic_write_private_synced(&profile.join(name), bytes, name)
                    .map_err(|error| error.into_cause())
            });
            assert!(result.is_err());
            assert!(!profile.join(COMPLETE).exists());
            let expected = ["backup", CLIENTS, REMOTE, UPNP, COMPLETE];
            assert_eq!(
                order,
                expected[..=expected.iter().position(|step| *step == failed).unwrap()]
            );
            if failed == "backup" || failed == CLIENTS {
                assert_eq!(fs::read(profile.join(CLIENTS)).unwrap(), original);
            } else {
                assert_eq!(get(profile, CLIENTS)["clients"], json!([]));
            }
            if failed == UPNP || failed == COMPLETE {
                assert_eq!(get(profile, REMOTE)["enabled"], false);
            }
            migrate(profile).unwrap();
            assert_eq!(get(profile, REMOTE)["enabled"], false);
            assert_eq!(get(profile, UPNP)["enabled"], false);
            assert_eq!(get(profile, CLIENTS)["clients"], json!([]));
            let backups: Vec<_> = fs::read_dir(profile)
                .unwrap()
                .map(|entry| entry.unwrap())
                .filter(|entry| entry.file_name().to_string_lossy().contains("-backup-"))
                .collect();
            assert!(!backups.is_empty());
            for entry in backups {
                assert_eq!(
                    entry.metadata().unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
        }
    }

    #[test]
    fn usage_mode_migration_rejects_invalid_files_before_writing_anything() {
        for name in [CONFIG, REMOTE, UPNP, CLIENTS, COMPLETE] {
            let dir = tempfile::tempdir().unwrap();
            let profile = dir.path();
            fixture(profile, false, false, false, true, true);
            fs::write(profile.join(name), b"{broken").unwrap();
            assert!(migrate_with(profile, |_, _| panic!(
                "invalid input must not be overwritten"
            ))
            .is_err());
            assert_eq!(fs::read(profile.join(name)).unwrap(), b"{broken");
        }
    }

    #[test]
    fn usage_mode_migration_rechecks_a_visible_marker_after_sync_error() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        fixture(profile, false, true, false, true, true);
        paired(profile);
        let clients = fs::read(profile.join(CLIENTS)).unwrap();
        let result = migrate_with(profile, |name, bytes| {
            persistence::atomic_write_private_synced(&profile.join(name), bytes, name)
                .map_err(|error| error.into_cause())?;
            if name == COMPLETE {
                return Err("injected error after marker became visible".into());
            }
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(get(profile, REMOTE)["enabled"], false);
        assert_eq!(get(profile, UPNP)["enabled"], false);
        migrate_with(profile, |_, _| panic!("durable changes already applied")).unwrap();
        assert_eq!(fs::read(profile.join(CLIENTS)).unwrap(), clients);
    }

    #[test]
    fn usage_mode_migration_only_uses_file_writes_even_for_enabled_services() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        fixture(profile, true, true, false, true, true);
        paired(profile);
        let remote = get(profile, REMOTE);
        migrate_with(profile, |name, _| {
            assert_eq!(name, COMPLETE);
            Ok(())
        })
        .unwrap();
        assert_eq!(get(profile, REMOTE), remote);
    }
}
