use reqwest::{header, redirect::Policy, Client};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const API_URL: &str = "https://api.github.com/repos/tiagoalam/Sonante/releases/latest";
const RELEASE_PREFIX: &str = "https://github.com/tiagoalam/Sonante/releases/tag/";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;
const FAILURE_RETRY_SECS: i64 = 60 * 60;
const RATE_LIMIT_RETRY_SECS: i64 = 6 * 60 * 60;
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const MAX_CACHE_BYTES: usize = 16 * 1024;

type FetchFuture<'a> = Pin<Box<dyn Future<Output = Result<ApiResponse, FetchFailure>> + Send + 'a>>;

trait ReleaseFetcher: Send + Sync {
    fn fetch<'a>(&'a self, etag: Option<&'a str>) -> FetchFuture<'a>;
}

struct GithubFetcher {
    client: Option<Client>,
}

impl GithubFetcher {
    fn new() -> Self {
        let client = Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .redirect(Policy::none())
            .user_agent("Sonante update checker")
            .build()
            .ok();
        Self { client }
    }
}

impl ReleaseFetcher for GithubFetcher {
    fn fetch<'a>(&'a self, etag: Option<&'a str>) -> FetchFuture<'a> {
        Box::pin(async move {
            let Some(client) = &self.client else {
                return Err(FetchFailure::Connection);
            };
            let mut request = client
                .get(API_URL)
                .header(header::ACCEPT, "application/vnd.github+json")
                .header(header::USER_AGENT, "Sonante update checker")
                .header("X-GitHub-Api-Version", "2022-11-28");
            if let Some(etag) = etag {
                request = request.header(header::IF_NONE_MATCH, etag);
            }
            let mut response = request.send().await.map_err(|error| {
                if error.is_timeout() {
                    FetchFailure::Timeout
                } else {
                    FetchFailure::Connection
                }
            })?;
            let status = response.status().as_u16();
            let response_etag = response
                .headers()
                .get(header::ETAG)
                .and_then(|value| value.to_str().ok())
                .filter(|value| valid_etag(value))
                .map(str::to_owned);
            if !matches!(status, 200 | 304) {
                return Ok(ApiResponse { status, etag: response_etag, body: Vec::new() });
            }
            if response.content_length().is_some_and(|length| length > MAX_RESPONSE_BYTES as u64) {
                return Err(FetchFailure::InvalidResponse);
            }
            let mut body = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| FetchFailure::Connection)? {
                if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                    return Err(FetchFailure::InvalidResponse);
                }
                body.extend_from_slice(&chunk);
            }
            Ok(ApiResponse { status, etag: response_etag, body })
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ApiResponse {
    status: u16,
    etag: Option<String>,
    body: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FetchFailure {
    Timeout,
    Connection,
    InvalidResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckFailure {
    RateLimited,
    HttpStatus,
    InvalidResponse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ReleaseInfo {
    version: String,
    tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    schema_version: u8,
    auto_check_enabled: bool,
    last_attempt_unix: Option<i64>,
    last_success_unix: Option<i64>,
    last_attempt_succeeded: Option<bool>,
    last_attempt_rate_limited: bool,
    latest: Option<ReleaseInfo>,
    dismissed_version: Option<String>,
    etag: Option<String>,
}

impl Default for Cache {
    fn default() -> Self {
        Self {
            schema_version: 1,
            auto_check_enabled: true,
            last_attempt_unix: None,
            last_success_unix: None,
            last_attempt_succeeded: None,
            last_attempt_rate_limited: false,
            latest: None,
            dismissed_version: None,
            etag: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CheckStatus {
    UpdateAvailable,
    UpToDate,
    Unavailable,
    Disabled,
    NotChecked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct CheckResult {
    pub status: CheckStatus,
    pub installed_version: String,
    pub latest_version: Option<String>,
    pub release_tag: Option<String>,
    pub notification_available: bool,
    pub checked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct UpdateSettings {
    pub auto_check_enabled: bool,
}

pub(crate) struct UpdateChecker {
    path: PathBuf,
    cache: Mutex<Cache>,
    flight: tokio::sync::Mutex<()>,
    fetcher: Arc<dyn ReleaseFetcher>,
    storage_available: bool,
    shutdown: tokio::sync::watch::Sender<bool>,
}

impl UpdateChecker {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self::with_fetcher(path, Arc::new(GithubFetcher::new()))
    }

    fn with_fetcher(path: PathBuf, fetcher: Arc<dyn ReleaseFetcher>) -> Self {
        let (cache, storage_available) = load_cache(&path);
        let (shutdown, _) = tokio::sync::watch::channel(false);
        Self { path, cache: Mutex::new(cache), flight: tokio::sync::Mutex::new(()), fetcher, storage_available, shutdown }
    }

    pub(crate) fn shutdown(&self) {
        self.shutdown.send_replace(true);
    }

    pub(crate) fn settings(&self) -> UpdateSettings {
        let cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        UpdateSettings { auto_check_enabled: cache.auto_check_enabled }
    }

    pub(crate) fn set_enabled(&self, enabled: bool) -> Result<UpdateSettings, String> {
        let mut cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        cache.auto_check_enabled = enabled;
        persist_cache(&self.path, &cache, self.storage_available)?;
        Ok(UpdateSettings { auto_check_enabled: enabled })
    }

    pub(crate) fn dismiss(&self, version: &str) -> Result<bool, String> {
        let mut cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(latest) = cache.latest.as_ref() else { return Ok(false); };
        if latest.version != version { return Ok(false); }
        cache.dismissed_version = Some(version.to_owned());
        persist_cache(&self.path, &cache, self.storage_available)?;
        Ok(true)
    }

    pub(crate) async fn check(
        &self,
        installed_version: &str,
        manual: bool,
        allow_automatic: bool,
    ) -> CheckResult {
        self.check_at(installed_version, manual, allow_automatic, unix_now()).await
    }

    async fn check_at(&self, installed_version: &str, manual: bool, allow_automatic: bool, now: i64) -> CheckResult {
        let (flight, waited) = match self.flight.try_lock() {
            Ok(flight) => (flight, false),
            Err(_) => (self.flight.lock().await, true),
        };
        if waited {
            let cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            let checked = cache.last_attempt_succeeded == Some(true)
                && cache.last_attempt_unix == cache.last_success_unix;
            return result_for(&cache, installed_version, None, checked);
        }

        let etag;
        {
            let mut cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !manual && (!allow_automatic || !cache.auto_check_enabled) {
                return result_for(&cache, installed_version, Some(CheckStatus::Disabled), false);
            }
            if !manual && !auto_check_due(&cache, now) {
                let status = if cache.last_attempt_succeeded == Some(false) {
                    Some(CheckStatus::Unavailable)
                } else { None };
                return result_for(&cache, installed_version, status, cache.last_attempt_succeeded == Some(true));
            }
            if parse_installed_version(installed_version).is_none() {
                return result_for(&cache, installed_version, Some(CheckStatus::Unavailable), false);
            }
            cache.last_attempt_unix = Some(now);
            cache.last_attempt_succeeded = None;
            cache.last_attempt_rate_limited = false;
            etag = cache.etag.clone();
            let _ = persist_cache(&self.path, &cache, self.storage_available);
        }

        let mut shutdown = self.shutdown.subscribe();
        let fetched = tokio::select! {
            fetched = self.fetcher.fetch(etag.as_deref()) => fetched,
            _ = wait_for_shutdown(&mut shutdown) => {
                let mut cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                cache.last_attempt_succeeded = Some(false);
                let _ = persist_cache(&self.path, &cache, self.storage_available);
                drop(flight);
                return result_for(&cache, installed_version, Some(CheckStatus::Unavailable), false);
            }
        };
        let mut cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match fetched {
            Err(error) => {
                cache.last_attempt_succeeded = Some(false);
                cache.last_attempt_rate_limited = false;
                let _ = persist_cache(&self.path, &cache, self.storage_available);
                let status = match error {
                    FetchFailure::Timeout => CheckStatus::Unavailable,
                    FetchFailure::Connection | FetchFailure::InvalidResponse => CheckStatus::Unavailable,
                };
                drop(flight);
                result_for(&cache, installed_version, Some(status), false)
            }
            Ok(response) => {
                let parsed = match response.status {
                    200 => parse_release(&response.body).map(Some),
                    304 if cache.latest.is_some() => Ok(None),
                    403 | 429 => Err(CheckFailure::RateLimited),
                    304 => Err(CheckFailure::InvalidResponse),
                    _ => Err(CheckFailure::HttpStatus),
                };
                match parsed {
                    Ok(Some(release)) => {
                        let stale = cache.latest.as_ref().is_some_and(|previous| {
                            compare_versions(&release.version, &previous.version) == Some(Ordering::Less)
                        });
                        if !stale {
                            cache.latest = Some(release);
                            cache.etag = response.etag;
                        }
                        cache.last_success_unix = Some(now);
                        cache.last_attempt_succeeded = Some(true);
                        cache.last_attempt_rate_limited = false;
                        let _ = persist_cache(&self.path, &cache, self.storage_available);
                        drop(flight);
                        result_for(&cache, installed_version, None, true)
                    }
                    Ok(None) => {
                        if let Some(etag) = response.etag { cache.etag = Some(etag); }
                        cache.last_success_unix = Some(now);
                        cache.last_attempt_succeeded = Some(true);
                        cache.last_attempt_rate_limited = false;
                        let _ = persist_cache(&self.path, &cache, self.storage_available);
                        drop(flight);
                        result_for(&cache, installed_version, None, true)
                    }
                    Err(error) => {
                        cache.last_attempt_succeeded = Some(false);
                        cache.last_attempt_rate_limited = error == CheckFailure::RateLimited;
                        let _ = persist_cache(&self.path, &cache, self.storage_available);
                        drop(flight);
                        result_for(&cache, installed_version, Some(CheckStatus::Unavailable), false)
                    }
                }
            }
        }
    }
}

async fn wait_for_shutdown(receiver: &mut tokio::sync::watch::Receiver<bool>) {
    if *receiver.borrow() { return; }
    let _ = receiver.changed().await;
}

#[tauri::command]
pub(crate) fn get_app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub(crate) fn get_update_check_settings(checker: tauri::State<'_, UpdateChecker>) -> UpdateSettings {
    checker.settings()
}

#[tauri::command]
pub(crate) fn set_update_check_enabled(
    checker: tauri::State<'_, UpdateChecker>,
    enabled: bool,
) -> Result<UpdateSettings, String> {
    checker.set_enabled(enabled)
}

#[tauri::command]
pub(crate) async fn check_for_updates(
    app: tauri::AppHandle,
    checker: tauri::State<'_, UpdateChecker>,
    manual: bool,
) -> Result<CheckResult, String> {
    Ok(checker.check(
        &app.package_info().version.to_string(),
        manual,
        !cfg!(debug_assertions),
    ).await)
}

#[tauri::command]
pub(crate) fn dismiss_update_version(
    checker: tauri::State<'_, UpdateChecker>,
    version: String,
) -> Result<bool, String> {
    checker.dismiss(&version)
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
}

fn parse_release(body: &[u8]) -> Result<ReleaseInfo, CheckFailure> {
    let release: GithubRelease = serde_json::from_slice(body).map_err(|_| CheckFailure::InvalidResponse)?;
    if release.draft || release.prerelease {
        return Err(CheckFailure::InvalidResponse);
    }
    let version = parse_stable_tag(&release.tag_name).ok_or(CheckFailure::InvalidResponse)?;
    let canonical_url = canonical_release_url(&release.tag_name).ok_or(CheckFailure::InvalidResponse)?;
    if release.html_url != canonical_url {
        return Err(CheckFailure::InvalidResponse);
    }
    Ok(ReleaseInfo { version, tag: release.tag_name })
}

fn canonical_release_url(tag: &str) -> Option<String> {
    parse_stable_tag(tag)?;
    Some(format!("{RELEASE_PREFIX}{tag}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SemVersion {
    major: String,
    minor: String,
    patch: String,
    prerelease: Vec<Identifier>,
    display: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Identifier {
    Numeric(String),
    Alpha(String),
}

fn parse_stable_tag(tag: &str) -> Option<String> {
    let version = parse_semver(tag)?;
    if !version.prerelease.is_empty() { return None; }
    Some(version.display)
}

fn parse_installed_version(version: &str) -> Option<SemVersion> {
    let unprefixed = version.strip_prefix('v').unwrap_or(version);
    // Distribution package revisions such as 0.7.2-1 are not app prereleases.
    if let Some((base, revision)) = unprefixed.rsplit_once('-') {
        if !base.contains('-') && base.matches('.').count() == 2
            && !revision.is_empty() && revision.bytes().all(|byte| byte.is_ascii_digit())
        {
            return parse_semver(base);
        }
    }
    parse_semver(version)
}

fn parse_semver(input: &str) -> Option<SemVersion> {
    if input.is_empty() || input.trim() != input { return None; }
    let unprefixed = input.strip_prefix('v').unwrap_or(input);
    let (version_and_pre, build) = match unprefixed.split_once('+') {
        Some((left, right)) => {
            if right.is_empty() || !valid_identifiers(right, false) { return None; }
            (left, Some(right))
        }
        None => (unprefixed, None),
    };
    let (core, pre) = match version_and_pre.split_once('-') {
        Some((left, right)) => (left, Some(right)),
        None => (version_and_pre, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?;
    let minor = parts.next()?;
    let patch = parts.next()?;
    if parts.next().is_some() || !valid_number(major) || !valid_number(minor) || !valid_number(patch) {
        return None;
    }
    let prerelease = match pre {
        None => Vec::new(),
        Some(pre) if valid_identifiers(pre, true) => pre.split('.').map(|part| {
            if part.bytes().all(|byte| byte.is_ascii_digit()) {
                Identifier::Numeric(part.to_owned())
            } else {
                Identifier::Alpha(part.to_owned())
            }
        }).collect(),
        Some(_) => return None,
    };
    let _ = build;
    Some(SemVersion {
        major: major.to_owned(), minor: minor.to_owned(), patch: patch.to_owned(), prerelease,
        display: unprefixed.to_owned(),
    })
}

fn valid_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
        && (value == "0" || !value.starts_with('0'))
}

fn valid_identifiers(value: &str, prerelease: bool) -> bool {
    value.split('.').all(|identifier| {
        !identifier.is_empty()
            && identifier.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && (!prerelease || !identifier.bytes().all(|byte| byte.is_ascii_digit())
                || identifier == "0" || !identifier.starts_with('0'))
    })
}

fn compare_numeric(left: &str, right: &str) -> Ordering {
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

fn compare_versions(left: &str, right: &str) -> Option<Ordering> {
    let left = parse_installed_version(left)?;
    let right = parse_installed_version(right)?;
    let core = compare_numeric(&left.major, &right.major)
        .then_with(|| compare_numeric(&left.minor, &right.minor))
        .then_with(|| compare_numeric(&left.patch, &right.patch));
    if core != Ordering::Equal { return Some(core); }
    match (left.prerelease.is_empty(), right.prerelease.is_empty()) {
        (true, true) => Some(Ordering::Equal),
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (false, false) => {
            for (left, right) in left.prerelease.iter().zip(&right.prerelease) {
                let order = match (left, right) {
                    (Identifier::Numeric(a), Identifier::Numeric(b)) => compare_numeric(a, b),
                    (Identifier::Numeric(_), Identifier::Alpha(_)) => Ordering::Less,
                    (Identifier::Alpha(_), Identifier::Numeric(_)) => Ordering::Greater,
                    (Identifier::Alpha(a), Identifier::Alpha(b)) => a.cmp(b),
                };
                if order != Ordering::Equal { return Some(order); }
            }
            Some(left.prerelease.len().cmp(&right.prerelease.len()))
        }
    }
}

fn result_for(cache: &Cache, installed: &str, override_status: Option<CheckStatus>, checked: bool) -> CheckResult {
    let latest_version = cache.latest.as_ref().map(|release| release.version.clone());
    let release_tag = cache.latest.as_ref().map(|release| release.tag.clone());
    let has_update = latest_version.as_deref()
        .and_then(|latest| compare_versions(latest, installed))
        .is_some_and(|order| order == Ordering::Greater);
    let notification_available = has_update
        && latest_version.as_deref() != cache.dismissed_version.as_deref()
        && override_status != Some(CheckStatus::Disabled);
    let status = override_status.unwrap_or_else(|| {
        if has_update { CheckStatus::UpdateAvailable }
        else if cache.latest.is_some() { CheckStatus::UpToDate }
        else { CheckStatus::NotChecked }
    });
    CheckResult { status, installed_version: installed.to_owned(), latest_version, release_tag, notification_available, checked }
}

fn auto_check_due(cache: &Cache, now: i64) -> bool {
    let Some(last_attempt) = cache.last_attempt_unix else { return true; };
    if now < last_attempt { return false; }
    let interval = if cache.last_attempt_succeeded == Some(true) {
        CHECK_INTERVAL_SECS
    } else if cache.last_attempt_rate_limited {
        RATE_LIMIT_RETRY_SECS
    } else {
        FAILURE_RETRY_SECS
    };
    now.saturating_sub(last_attempt) >= interval
}

fn load_cache(path: &std::path::Path) -> (Cache, bool) {
    if crate::persistence::prepare_private_file_for_load(path, "update-check.json").is_err() {
        return (Cache::default(), false);
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) if bytes.len() <= MAX_CACHE_BYTES => bytes,
        Ok(_) => return (Cache::default(), true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (Cache::default(), true),
        Err(_) => return (Cache::default(), false),
    };
    let Ok(mut cache) = serde_json::from_slice::<Cache>(&bytes) else {
        return (Cache::default(), true);
    };
    if cache.schema_version != 1 { return (Cache::default(), true); }
    cache.latest = cache.latest.filter(|release| {
        parse_stable_tag(&release.tag).as_deref() == Some(release.version.as_str())
    });
    cache.dismissed_version = cache.dismissed_version.filter(|version| parse_installed_version(version).is_some());
    cache.etag = cache.etag.filter(|etag| valid_etag(etag));
    (cache, true)
}

fn persist_cache(path: &std::path::Path, cache: &Cache, storage_available: bool) -> Result<(), String> {
    if !storage_available { return Err("UPDATE_CACHE_UNAVAILABLE".into()); }
    let bytes = serde_json::to_vec_pretty(cache).map_err(|_| "UPDATE_CACHE_UNAVAILABLE".to_owned())?;
    crate::persistence::atomic_write_private_synced(path, &bytes, "update-check.json")
        .map_err(|_| "UPDATE_CACHE_UNAVAILABLE".to_owned())
}

fn valid_etag(etag: &str) -> bool {
    !etag.is_empty() && etag.len() <= 512 && etag.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs().min(i64::MAX as u64) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, sync::atomic::{AtomicU64, AtomicUsize, Ordering as AtomicOrdering}};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct FixtureFetcher {
        replies: Mutex<VecDeque<Result<ApiResponse, FetchFailure>>>,
        seen_etags: Mutex<Vec<Option<String>>>,
        calls: AtomicUsize,
        delay: Duration,
    }

    impl FixtureFetcher {
        fn new(replies: impl IntoIterator<Item = Result<ApiResponse, FetchFailure>>) -> Self {
            Self { replies: Mutex::new(replies.into_iter().collect()), seen_etags: Mutex::new(Vec::new()), calls: AtomicUsize::new(0), delay: Duration::ZERO }
        }
        fn delayed(mut self, delay: Duration) -> Self { self.delay = delay; self }
    }

    impl ReleaseFetcher for FixtureFetcher {
        fn fetch<'a>(&'a self, etag: Option<&'a str>) -> FetchFuture<'a> {
            self.calls.fetch_add(1, AtomicOrdering::SeqCst);
            self.seen_etags.lock().unwrap().push(etag.map(str::to_owned));
            Box::pin(async move {
                if !self.delay.is_zero() { tokio::time::sleep(self.delay).await; }
                self.replies.lock().unwrap().pop_front().unwrap_or(Err(FetchFailure::Connection))
            })
        }
    }

    fn response(tag: &str) -> Result<ApiResponse, FetchFailure> {
        let url = canonical_release_url(tag).unwrap();
        Ok(ApiResponse {
            status: 200,
            etag: Some("W/\"release-etag\"".into()),
            body: serde_json::to_vec(&serde_json::json!({
                "tag_name": tag, "html_url": url, "draft": false, "prerelease": false,
            })).unwrap(),
        })
    }

    fn checker(fetcher: Arc<FixtureFetcher>) -> UpdateChecker {
        let id = NEXT.fetch_add(1, AtomicOrdering::Relaxed);
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("sonante-update-check-{}-{nonce}-{id}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        UpdateChecker::with_fetcher(root.join("update-check.json"), fetcher)
    }

    #[test]
    fn semantic_comparison_covers_stability_prefixes_numeric_components_and_package_revisions() {
        for (installed, latest, expected) in [
            ("0.7.2", "0.7.3", Ordering::Greater),
            ("0.7.3", "0.7.3", Ordering::Equal),
            ("0.7.4", "0.7.3", Ordering::Less),
            ("0.7.3-dev", "0.7.2", Ordering::Less),
            ("0.7.3-rc.1", "0.7.3", Ordering::Greater),
            ("0.7.3", "0.7.3-rc.1", Ordering::Less),
            ("0.7.9", "0.7.10", Ordering::Greater),
            ("0.7.2-1", "v0.7.2", Ordering::Equal),
        ] {
            assert_eq!(compare_versions(latest, installed), Some(expected), "{installed} versus {latest}");
        }
        assert_eq!(parse_stable_tag("v0.7.3").as_deref(), Some("0.7.3"));
    }

    #[test]
    fn release_parser_rejects_missing_fields_invalid_json_prereleases_drafts_and_foreign_urls() {
        let valid = serde_json::json!({
            "tag_name":"v0.7.3", "html_url":"https://github.com/tiagoalam/Sonante/releases/tag/v0.7.3",
            "draft":false, "prerelease":false,
        });
        assert!(parse_release(&serde_json::to_vec(&valid).unwrap()).is_ok());
        for value in [
            serde_json::json!({"tag_name":"v0.7.3","html_url":"https://github.com/tiagoalam/Sonante/releases/tag/v0.7.3","draft":false}),
            serde_json::json!({"tag_name":"v0.7.3-rc.1","html_url":"https://github.com/tiagoalam/Sonante/releases/tag/v0.7.3-rc.1","draft":false,"prerelease":false}),
            serde_json::json!({"tag_name":"v0.7.3","html_url":"https://github.com/tiagoalam/Sonante/releases/tag/v0.7.3","draft":true,"prerelease":false}),
            serde_json::json!({"tag_name":"v0.7.3","html_url":"https://github.com/tiagoalam/Sonante/releases/tag/v0.7.3","draft":false,"prerelease":true}),
            serde_json::json!({"tag_name":"v0.7.3","html_url":"https://evil.example/releases/tag/v0.7.3","draft":false,"prerelease":false}),
            serde_json::json!({"tag_name":"../../evil","html_url":"https://github.com/tiagoalam/Sonante/releases/tag/../../evil","draft":false,"prerelease":false}),
        ] {
            assert_eq!(parse_release(&serde_json::to_vec(&value).unwrap()), Err(CheckFailure::InvalidResponse));
        }
        assert_eq!(parse_release(b"not json"), Err(CheckFailure::InvalidResponse));
    }

    #[test]
    fn api_destination_and_client_policy_are_fixed_to_github_https_without_credentials() {
        assert_eq!(API_URL, "https://api.github.com/repos/tiagoalam/Sonante/releases/latest");
        assert_eq!(canonical_release_url("v0.7.3").as_deref(), Some("https://github.com/tiagoalam/Sonante/releases/tag/v0.7.3"));
        assert!(canonical_release_url("https://evil.example").is_none());
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(5));
        assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024);
    }

    #[tokio::test]
    async fn check_reports_new_equal_and_installed_ahead_versions_from_fixture_replies() {
        let fetcher = Arc::new(FixtureFetcher::new([response("v0.7.3"), response("v0.7.3"), response("v0.7.3")]));
        let checker = checker(fetcher);
        let update = checker.check_at("0.7.2", true, true, 1_000).await;
        assert_eq!(update.status, CheckStatus::UpdateAvailable);
        assert!(update.notification_available);
        let equal = checker.check_at("0.7.3", true, true, 2_000).await;
        assert_eq!(equal.status, CheckStatus::UpToDate);
        let ahead = checker.check_at("0.7.4", true, true, 3_000).await;
        assert_eq!(ahead.status, CheckStatus::UpToDate);
    }

    #[tokio::test]
    async fn etag_304_is_successful_and_manual_check_bypasses_the_24_hour_window() {
        let fetcher = Arc::new(FixtureFetcher::new([
            response("v0.7.3"),
            Ok(ApiResponse { status: 304, etag: None, body: Vec::new() }),
            Ok(ApiResponse { status: 304, etag: None, body: Vec::new() }),
        ]));
        let checker = checker(fetcher.clone());
        checker.check_at("0.7.2", false, true, 1_000).await;
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 1);
        let not_due = checker.check_at("0.7.2", false, true, 1_001).await;
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 1);
        assert!(not_due.notification_available);
        let manual = checker.check_at("0.7.2", true, true, 1_002).await;
        assert!(manual.checked);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 2);
        let before_due = checker.check_at("0.7.2", false, true, 1_002 + CHECK_INTERVAL_SECS - 1).await;
        assert!(before_due.checked);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 2);
        let due = checker.check_at("0.7.2", false, true, 1_002 + CHECK_INTERVAL_SECS).await;
        assert!(due.checked);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 3);
        assert_eq!(fetcher.seen_etags.lock().unwrap().as_slice(), [
            None, Some("W/\"release-etag\"".into()), Some("W/\"release-etag\"".into()),
        ]);
    }

    #[tokio::test]
    async fn automatic_policy_disables_network_and_uses_recovery_backoff() {
        let fetcher = Arc::new(FixtureFetcher::new([
            Err(FetchFailure::Connection),
            Ok(ApiResponse { status: 429, etag: None, body: Vec::new() }),
            Ok(ApiResponse { status: 403, etag: None, body: Vec::new() }),
            Ok(ApiResponse { status: 404, etag: None, body: Vec::new() }),
        ]));
        let checker = checker(fetcher.clone());
        let disabled = checker.check_at("0.7.2", false, false, 1_000).await;
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(disabled.status, CheckStatus::Disabled);
        checker.set_enabled(false).unwrap();
        assert_eq!(checker.check_at("0.7.2", false, true, 2_000).await.status, CheckStatus::Disabled);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 0);
        checker.set_enabled(true).unwrap();
        assert_eq!(checker.check_at("0.7.2", false, true, 3_000).await.status, CheckStatus::Unavailable);
        assert_eq!(checker.check_at("0.7.2", false, true, 3_001).await.status, CheckStatus::Unavailable);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(checker.check_at("0.7.2", false, true, 3_000 + FAILURE_RETRY_SECS).await.status, CheckStatus::Unavailable);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 2);
        assert_eq!(checker.check_at("0.7.2", false, true, 3_000 + FAILURE_RETRY_SECS + 1).await.status, CheckStatus::Unavailable);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 2);
        assert_eq!(checker.check_at("0.7.2", false, true, 3_000 + FAILURE_RETRY_SECS + RATE_LIMIT_RETRY_SECS).await.status, CheckStatus::Unavailable);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 3);
        assert_eq!(checker.check_at("0.7.2", true, true, 4_000).await.status, CheckStatus::Unavailable);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 4);
    }

    #[tokio::test]
    async fn timeout_connection_failures_and_status_codes_are_silent_unavailable_results() {
        for failure in [FetchFailure::Timeout, FetchFailure::Connection, FetchFailure::InvalidResponse] {
            let checker = checker(Arc::new(FixtureFetcher::new([Err(failure)])));
            let result = checker.check_at("0.7.2", true, true, 10).await;
            assert_eq!(result.status, CheckStatus::Unavailable);
            assert!(!result.checked);
        }
        for status in [403, 404, 429] {
            let checker = checker(Arc::new(FixtureFetcher::new([Ok(ApiResponse { status, etag: None, body: Vec::new() })])));
            assert_eq!(checker.check_at("0.7.2", true, true, 10).await.status, CheckStatus::Unavailable);
        }
    }

    #[tokio::test]
    async fn dismissal_is_persisted_per_release_and_new_versions_can_notify_again_after_restart() {
        let fetcher = Arc::new(FixtureFetcher::new([response("v0.7.3"), response("v0.7.4")]));
        let checker = checker(fetcher);
        assert!(checker.check_at("0.7.2", true, true, 1).await.notification_available);
        assert!(checker.dismiss("0.7.3").unwrap());
        assert!(!checker.check_at("0.7.2", false, true, 2).await.notification_available);
        assert!(!checker.dismiss("0.7.2").unwrap());
        let reopened = UpdateChecker::with_fetcher(checker.path.clone(), Arc::new(FixtureFetcher::new([])));
        assert!(!reopened.check_at("0.7.2", false, true, 3).await.notification_available);
        assert!(checker.check_at("0.7.2", true, true, 3).await.notification_available);
        assert_eq!(checker.settings(), UpdateSettings { auto_check_enabled: true });
    }

    #[tokio::test]
    async fn stale_api_response_never_replaces_a_newer_release_already_in_cache() {
        let initial = checker(Arc::new(FixtureFetcher::new([response("v0.7.4")])));
        initial.check_at("0.7.2", true, true, 1).await;
        let stale_fetcher = Arc::new(FixtureFetcher::new([response("v0.7.3")]));
        let reopened = UpdateChecker::with_fetcher(initial.path.clone(), stale_fetcher);
        let result = reopened.check_at("0.7.2", true, true, 2).await;
        assert_eq!(result.latest_version.as_deref(), Some("0.7.4"));
        assert!(result.notification_available);
    }

    #[tokio::test]
    async fn concurrent_queries_share_one_in_flight_request() {
        let fetcher = Arc::new(FixtureFetcher::new([response("v0.7.3")]).delayed(Duration::from_millis(30)));
        let checker = Arc::new(checker(fetcher.clone()));
        let first = { let checker = checker.clone(); tokio::spawn(async move { checker.check_at("0.7.2", true, true, 1).await }) };
        let second = { let checker = checker.clone(); tokio::spawn(async move { checker.check_at("0.7.2", true, true, 1).await }) };
        assert_eq!(first.await.unwrap().status, CheckStatus::UpdateAvailable);
        assert_eq!(second.await.unwrap().status, CheckStatus::UpdateAvailable);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 1);
    }

    #[test]
    fn dismiss_preference_and_cache_are_stored_in_the_selected_profile_path() {
        let checker = checker(Arc::new(FixtureFetcher::new([])));
        checker.set_enabled(false).unwrap();
        let restored = UpdateChecker::new(checker.path.clone());
        assert_eq!(restored.settings(), UpdateSettings { auto_check_enabled: false });
        assert_ne!(checker.path, crate::persistence::sonante_config_dir().join("update-check.json"));
    }

    #[tokio::test]
    async fn application_shutdown_cancels_a_pending_request() {
        let fetcher = Arc::new(FixtureFetcher::new([response("v0.7.3")]).delayed(Duration::from_secs(60)));
        let checker = Arc::new(checker(fetcher.clone()));
        let task = { let checker = checker.clone(); tokio::spawn(async move { checker.check_at("0.7.2", true, true, 1).await }) };
        tokio::time::sleep(Duration::from_millis(10)).await;
        checker.shutdown();
        assert_eq!(task.await.unwrap().status, CheckStatus::Unavailable);
        assert_eq!(fetcher.calls.load(AtomicOrdering::SeqCst), 1);
    }
}
