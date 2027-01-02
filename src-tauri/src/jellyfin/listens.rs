//! `UserPlayedItems`: the only thing Sonante writes on a Jellyfin server, and only with
//! its key on. A date is what makes the server count the play.
use super::{api, Connection};
use crate::server_listens::presence::{Phase, Report};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Reporter(pub(super) Arc<Connection>);
use chrono::{Datelike, Timelike};

impl Reporter {
    pub(crate) fn account(&self) -> String { super::scope(&self.0.credentials) }
    /// The playback session of the activity screen. It is always closed as "failed": the
    /// server removes the activity and leaves the counts alone, which `report` keeps.
    pub(crate) async fn playing(&self, report: &Report) -> Result<(), String> {
        if !api::id(&report.item) { return Err(super::INVALID.into()); }
        let mut body = serde_json::json!({
            "ItemId": report.item, "PlaySessionId": report.session,
            "PositionTicks": (report.position.max(0.0) * 10_000_000.0) as u64,
        });
        let path = match report.phase {
            Phase::Start => "Sessions/Playing",
            Phase::Progress => "Sessions/Playing/Progress",
            Phase::Stop => "Sessions/Playing/Stopped",
        };
        if report.phase == Phase::Stop {
            body["Failed"] = true.into();
        } else {
            api::still(self.0.active())?;
            body["IsPaused"] = report.paused.into();
            body["CanSeek"] = true.into();
            body["PlayMethod"] = "DirectPlay".into();
        }
        api::post_json(&self.0.client, &self.0.credentials, path, &body).await
    }
    pub(crate) async fn report(&self, song_id: &str, started_at: u64) -> Result<(), String> {
        if !api::id(song_id) { return Err(super::INVALID.into()); }
        api::still(self.0.active())?;
        let date = i64::try_from(started_at).ok().and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0)).ok_or(super::INVALID)?;
        let params = [("userId", self.0.credentials.user_id.clone()), ("datePlayed", format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", date.year(), date.month(), date.day(), date.hour(), date.minute(), date.second()))];
        api::post(&self.0.client, &self.0.credentials, &format!("UserPlayedItems/{song_id}"), &params).await
    }
}
