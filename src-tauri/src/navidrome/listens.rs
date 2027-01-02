//! `scrobble`: the only thing Sonante writes on a Subsonic server, and only with its key on.
use super::{api, Connection};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Reporter(pub(super) Arc<Connection>);

impl Reporter {
    pub(crate) fn account(&self) -> String { super::favorites::scope(&self.0.credentials) }
    /// `listened` false is "now playing", which the server forgets by itself.
    pub(crate) async fn report(&self, song_id: &str, started_at: u64, listened: bool) -> Result<(), String> {
        if !api::id(song_id) { return Err(super::INVALID.into()); }
        let mut params = vec![("id", song_id.to_owned()), ("submission", listened.to_string())];
        if listened { params.push(("time", started_at.saturating_mul(1000).to_string())); }
        api::request(&self.0.client, &self.0.credentials, "scrobble", &params).await.map(|_| ())
    }
}
