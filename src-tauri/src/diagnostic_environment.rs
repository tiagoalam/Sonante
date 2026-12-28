//! What "Copy diagnostics" says about the computer and how Sonante is set up on it.
//! Every value is either from a fixed list or reduced to digits and known words: no path,
//! user name, host name, address, password or token can be part of the answer.
use serde::Serialize;
use tauri::{AppHandle, Manager};

#[derive(Debug, Default)]
pub(crate) struct Facts {
    os_release: String,
    kernel: String,
    /// Name, what `--version` printed and the hash in the installed manifest.
    engines: Vec<(&'static str, String, String)>,
    running_sha: Option<String>,
    shared: bool,
    equalizer: bool,
    /// The configured ALSA device.
    endpoint: String,
    device_name: Option<String>,
    sources: [bool; 4],
    local_folders: usize,
    folder_problems: Vec<crate::folder_recovery::Cause>,
    network_folders_missing: bool,
    plex_server: bool,
    jellyfin: Option<(Option<String>, Option<String>)>,
    subsonic: Option<(Option<String>, Option<String>)>,
    /// User name, host name, home: removed from free text even if a device carries them.
    private: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Environment {
    distribution: String,
    distribution_version: String,
    kernel: String,
    architecture: &'static str,
    engines: Vec<Engine>,
    running_engine: Option<&'static str>,
    audio_mode: &'static str,
    output: &'static str,
    output_device: Option<String>,
    route: String,
    sources: Vec<Source>,
}
#[derive(Debug, Serialize)]
struct Engine { name: &'static str, version: Option<String>, sha256: String }
#[derive(Debug, Serialize)]
struct Source {
    source: &'static str,
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    folders: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    folder_problems: Vec<crate::folder_recovery::Cause>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    network_folders_missing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    server_configured: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    server_type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    server_version: Option<String>,
}

/// The first run of digits and dots, such as 0.24.15.
fn number(text: &str) -> Option<String> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let run: String = text[start..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').take(24).collect();
    Some(run.trim_end_matches('.').to_owned())
}

/// A distribution identifier: os-release allows only lower case, digits, `.`, `_` and `-`.
fn identifier(text: &str, private: &[String]) -> String {
    let text = text.trim().trim_matches(['"', '\'']);
    let safe = !text.is_empty() && text.len() <= 32
        && text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
        && !private.iter().any(|word| text.contains(&word.to_lowercase()));
    if safe { text.to_owned() } else { "unknown".to_owned() }
}

/// Version numbers and known flavours of a kernel release; anything a builder named it is dropped.
fn kernel(release: &str) -> String {
    const FLAVOURS: [&str; 17] = ["lts", "zen", "hardened", "rt", "arch", "cachyos", "manjaro", "generic", "lowlatency",
        "amd64", "arm64", "x86_64", "aarch64", "rpi", "rockchip", "current", "cloud"];
    let kept: Vec<&str> = release.trim().split(['-', '+']).filter(|part| {
        !part.is_empty() && part.len() <= 16 && (FLAVOURS.contains(part)
            || part.chars().all(|c| c.is_ascii_digit() || c == '.')
            || part.split('.').all(|piece| piece.chars().all(|c| c.is_ascii_digit())
                || FLAVOURS.contains(&piece)
                || piece.strip_prefix("fc").or_else(|| piece.strip_prefix("el"))
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))))
    }).collect();
    if kept.is_empty() { "unknown".to_owned() } else { kept.join("-") }
}

/// The product name of a sound card, without the address in parentheses.
fn device(name: &str, private: &[String]) -> Option<String> {
    let name = name.split('(').next()?.trim();
    let lower = name.to_lowercase();
    let safe = !name.is_empty() && !name.contains(['/', '\\', '@', ':', '=', '\'', '"'])
        && !private.iter().any(|word| lower.contains(&word.to_lowercase()))
        && lower.split_whitespace().all(|word| word.matches('.').count() < 3);
    safe.then(|| name.chars().take(64).collect())
}

fn server_type(text: &str) -> &'static str {
    let lower = text.to_ascii_lowercase();
    ["navidrome", "gonic", "airsonic", "ampache", "jellyfin", "subsonic"].into_iter()
        .find(|known| lower.starts_with(known)).unwrap_or("other")
}

pub(crate) fn build(facts: Facts) -> Environment {
    let private: Vec<String> = facts.private.iter().filter(|word| word.len() >= 3).cloned().collect();
    let field = |key: &str| facts.os_release.lines().find_map(|line| line.strip_prefix(key)).unwrap_or("");
    let physical = facts.endpoint.starts_with("hw:") || facts.endpoint.starts_with("plughw:");
    let output = if facts.endpoint == "default" { "system_default" } else if facts.endpoint.starts_with("hw:") { "alsa_hw" }
        else if facts.endpoint.starts_with("plughw:") { "alsa_plughw" } else { "other" };
    let audio_mode = if facts.equalizer { "equalizer" } else if facts.shared { "shared" } else { "direct" };
    let engines: Vec<Engine> = facts.engines.iter().map(|(name, version, sha)| Engine {
        name,
        version: number(version),
        sha256: sha.chars().filter(char::is_ascii_hexdigit).take(12).collect(),
    }).collect();
    let running_engine = facts.running_sha.as_ref()
        .and_then(|sha| facts.engines.iter().find(|(_, _, known)| known == sha).map(|(name, ..)| *name));
    let route = format!("{audio_mode} -> {} -> {output}", running_engine.unwrap_or("engine not identified"));
    let server = |source, enabled, state: &Option<(Option<String>, Option<String>)>| Source {
        source, enabled, folders: None, folder_problems: Vec::new(), network_folders_missing: false,
        server_configured: Some(state.is_some()),
        server_type: state.as_ref().and_then(|(kind, _)| kind.as_deref()).map(server_type),
        server_version: state.as_ref().and_then(|(_, version)| version.as_deref()).and_then(number),
    };
    let [local, plex, subsonic, jellyfin] = facts.sources;
    let sources = vec![
        Source { source: "local", enabled: local, folders: Some(facts.local_folders), folder_problems: facts.folder_problems.clone(),
            network_folders_missing: facts.network_folders_missing, server_configured: None, server_type: None, server_version: None },
        Source { server_configured: Some(facts.plex_server), ..server("plex", plex, &None) },
        server("subsonic", subsonic, &facts.subsonic),
        server("jellyfin", jellyfin, &facts.jellyfin),
    ];
    Environment {
        distribution: identifier(field("ID="), &private),
        distribution_version: identifier(field("VERSION_ID="), &private),
        kernel: kernel(&facts.kernel),
        architecture: std::env::consts::ARCH,
        engines,
        running_engine,
        audio_mode,
        output,
        output_device: facts.device_name.as_deref().filter(|_| physical).and_then(|name| device(name, &private)),
        route,
        sources,
    }
}

/// `--version` prints and exits; no configuration, device or network is touched.
fn version_line(program: &std::path::Path, libraries: Option<&std::path::Path>) -> String {
    let mut command = std::process::Command::new(program);
    command.arg("--version").env_clear().stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Some(path) = libraries { command.env("LD_LIBRARY_PATH", path); }
    command.output().ok().filter(|output| output.status.success())
        .and_then(|output| String::from_utf8_lossy(&output.stdout).lines().next().map(str::to_owned))
        .unwrap_or_default()
}

fn engines() -> Vec<(&'static str, String, String)> {
    let root = std::path::Path::new("/usr/lib/sonante/runtimes/v1");
    let manifest: serde_json::Value = std::fs::read(root.join("manifest.json")).ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    [("mpd-direct", None), ("mpd-eq", None), ("camilladsp", Some("lib/camilla"))].into_iter()
        .filter_map(|(name, libraries)| {
            let sha = manifest["binaries"][name].as_str()?.to_owned();
            let libraries = libraries.map(|path| root.join(path));
            Some((name, version_line(&root.join(name), libraries.as_deref()), sha))
        }).collect()
}

/// Only what is already in memory, plus three small system files: no server is contacted.
/// A part that is busy or not ready yet is simply left out.
fn gather(app: &AppHandle) -> Facts {
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let mut facts = Facts {
        os_release: read("/etc/os-release"),
        kernel: read("/proc/sys/kernel/osrelease"),
        engines: engines(),
        private: ["USER", "LOGNAME", "HOME"].into_iter().filter_map(|key| std::env::var(key).ok())
            .flat_map(|value| [value.rsplit('/').next().unwrap_or_default().to_owned(), value])
            .chain([read("/etc/hostname").trim().to_owned()]).collect(),
        sources: [crate::music_sources::local(), crate::music_sources::plex(),
            crate::music_sources::navidrome(), crate::music_sources::jellyfin()],
        jellyfin: crate::jellyfin::diagnostic(),
        subsonic: crate::navidrome::diagnostic(),
        ..Facts::default()
    };
    if let Some(config) = app.try_state::<crate::ConfigState>() {
        if let Ok(config) = config.0.try_lock() {
            facts.endpoint = config.alsa_device.clone();
            facts.local_folders = config.local_folders.len();
            facts.shared = crate::audio_route::interpret_legacy_route(&config.audio_output_type, &config.alsa_device)
                .route.access == crate::audio_route::AudioAccess::Shared;
        }
    }
    if !facts.shared {
        facts.device_name = crate::list_audio_devices().into_iter().find(|device| device.id == facts.endpoint)
            .map(|device| device.name);
    }
    if let Some(supervisor) = app.try_state::<crate::SupervisorState>() {
        if let Ok(supervisor) = supervisor.0.try_lock() {
            facts.equalizer = supervisor.shared_eq_pipe().is_some();
            facts.running_sha = supervisor.observed_process_pid().and_then(|pid| supervisor.verified_engine_sha_for_pid(pid));
        }
    }
    if let Some(plex) = app.try_state::<crate::PlexState>() {
        facts.plex_server = plex.0.lock().ok().and_then(|client| client.selected_server_id()).is_some();
    }
    if facts.sources[0] {
        facts.folder_problems = crate::local_folder_problems_now(app).unwrap_or_default().into_iter().map(|p| p.cause).collect();
    }
    if let Some(network) = app.try_state::<crate::network_folders::State>() {
        facts.network_folders_missing = network.missing();
    }
    facts
}

#[tauri::command]
pub(crate) async fn get_diagnostic_environment(app: AppHandle) -> Result<Environment, String> {
    tauri::async_runtime::spawn_blocking(move || build(gather(&app))).await.map_err(|_| "DIAGNOSTIC_UNAVAILABLE".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hostile() -> Facts {
        let secret = |text: &str| text.to_owned();
        Facts {
            os_release: secret("NAME=\"Alice box\"\nID=cachyos\nVERSION_ID=alice-/home/alice\nPRETTY_NAME=token=s3cr3t\n"),
            kernel: secret("6.18.8-1-alice-nas-lts+http://192.168.1.9"),
            engines: vec![("mpd-direct", secret("Music Player Daemon 0.24.15 /home/alice"), "ab".repeat(32))],
            running_sha: Some("ab".repeat(32)),
            endpoint: secret("hw:CARD=alice,DEV=0"),
            device_name: Some(secret("Caixa de alice http://192.168.1.9 (hw:CARD=alice)")),
            sources: [true, true, true, true],
            local_folders: 2,
            folder_problems: vec![crate::folder_recovery::Cause::NotMounted],
            plex_server: true,
            jellyfin: Some((Some(secret("jellyfin http://192.168.1.9 token=s3cr3t")), Some(secret("10.11.2 /home/alice")))),
            subsonic: Some((Some(secret("s3cr3t@192.168.1.9")), Some(secret("0.55 password=s3cr3t")))),
            private: vec![secret("alice"), secret("/home/alice"), secret("nas")],
            ..Facts::default()
        }
    }

    #[test]
    fn nothing_private_survives_whatever_the_inputs_carry() {
        let text = serde_json::to_string(&build(hostile())).unwrap();
        for forbidden in ["alice", "Alice", "/home", "192.168", "http", "s3cr3t", "token", "password", "CARD=", "@", "nas-"] {
            assert!(!text.contains(forbidden), "{forbidden} in {text}");
        }
    }

    #[test]
    fn what_helps_a_report_is_there() {
        let value = serde_json::to_value(build(Facts { device_name: Some("FIIO K17 (hw:CARD=K17,DEV=0)".into()),
            endpoint: "hw:CARD=K17,DEV=0".into(), kernel: "6.18.68-1-cachyos-lts".into(), ..hostile() })).unwrap();
        assert_eq!(value["distribution"], "cachyos");
        assert_eq!(value["kernel"], "6.18.68-1-cachyos-lts");
        assert_eq!(value["engines"][0]["version"], "0.24.15");
        assert_eq!(value["route"], "direct -> mpd-direct -> alsa_hw");
        assert_eq!(value["output_device"], "FIIO K17");
        assert_eq!(value["sources"][0]["folders"], 2);
        assert_eq!(value["sources"][0]["folder_problems"][0], "not_mounted");
        assert_eq!(value["sources"][3]["server_type"], "jellyfin");
        assert_eq!(value["sources"][3]["server_version"], "10.11.2");
        assert_eq!(kernel("6.12.5-200.fc41.x86_64"), "6.12.5-200.fc41.x86_64");
        assert_eq!(kernel("6.1.0-42-arm64"), "6.1.0-42-arm64");
    }
}
