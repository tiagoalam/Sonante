//! `/:/scrobble` and `/:/timeline`: what Sonante tells a Plex server, and only with its key on.
use super::*;
use crate::server_listens::presence::{Phase, Report};

/// The server marks an item as played from the timeline, by its own rule, around 90%.
/// The timeline stays short of it, so that only `mark_played` counts.
const SHOWN_AT_MOST: f64 = 0.89;

/// A player of its own for each computer, so that two do not share one activity.
fn player() -> &'static str {
    static PLAYER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PLAYER.get_or_init(|| {
        use sha2::Digest;
        let machine = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
        let mark = sha2::Sha256::digest(format!("sonante-timeline:{}", machine.trim()).as_bytes());
        format!("{PLEX_CLIENT_ID}-{}", mark.iter().take(6).map(|byte| format!("{byte:02x}")).collect::<String>())
    })
}

impl PlexClient {
    pub(crate) async fn timeline(&self, report: &Report) -> Result<(), String> {
        if !navigation_rating_key(&report.item) { return Err("PLEX_INVALID".into()); }
        let manager = &self.connection_manager;
        let connection = manager.resolve().await.map_err(|_| "PLEX_OFFLINE")?;
        manager.validate_source_connection(&connection).map_err(|_| "PLEX_CONTEXT_CHANGED")?;
        let state = match report.phase {
            Phase::Stop => "stopped",
            _ if report.paused => "paused",
            _ => "playing",
        };
        let duration = report.duration.max(0.0);
        let position = if duration > 0.0 { report.position.clamp(0.0, duration * SHOWN_AT_MOST) } else { 0.0 };
        let key = &report.item;
        let path = format!("/:/timeline?ratingKey={key}&key=%2Flibrary%2Fmetadata%2F{key}&state={state}&time={}&duration={}",
            (position * 1000.0) as u64, (duration * 1000.0) as u64);
        let response = manager.http.get(authenticated_plex_url(&connection.base_url, &path, &connection.token))
            .header("X-Plex-Client-Identifier", player())
            .header("X-Plex-Product", "Sonante")
            .header("X-Plex-Version", env!("CARGO_PKG_VERSION"))
            .header("X-Plex-Platform", "Linux")
            .header("X-Plex-Device-Name", "Sonante")
            .header("X-Plex-Session-Identifier", &report.session)
            .timeout(std::time::Duration::from_secs(5))
            .send().await.map_err(|_| "PLEX_OFFLINE")?;
        if response.status().is_success() { Ok(()) } else { Err("PLEX_UNAVAILABLE".into()) }
    }
    pub(crate) async fn mark_played(&self, rating_key: &str) -> Result<(), String> {
        if !navigation_rating_key(rating_key) { return Err("PLEX_INVALID".into()); }
        let manager = &self.connection_manager;
        let connection = manager.resolve().await.map_err(|_| "PLEX_OFFLINE")?;
        manager.validate_source_connection(&connection).map_err(|_| "PLEX_CONTEXT_CHANGED")?;
        let path = format!("/:/scrobble?identifier=com.plexapp.plugins.library&key={rating_key}");
        let response = manager.http.put(authenticated_plex_url(&connection.base_url, &path, &connection.token))
            .send().await.map_err(|_| "PLEX_OFFLINE")?;
        match response.status().as_u16() {
            200..=299 => Ok(()),
            401 => Err("PLEX_SESSION".into()),
            403 => Err("PLEX_PERMISSION".into()),
            404 => Err("PLEX_DATA_NOT_FOUND".into()),
            _ => Err("PLEX_UNAVAILABLE".into()),
        }
    }
}
