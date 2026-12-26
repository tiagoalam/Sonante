//! Passive, bounded measurements. No config, media, paths or credentials.
use serde::Serialize;
#[cfg(target_os = "linux")]
use std::collections::HashSet;
use std::{
    cell::Cell,
    collections::VecDeque,
    sync::{atomic::{AtomicU64, Ordering}, Mutex, OnceLock},
    time::{Duration, Instant},
};
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stage {
    StartupProcessEntry,
    StartupProfilePreparation,
    StartupCatalogOpen,
    StartupArtworkStore,
    StartupLyricsStore,
    StartupTauriBuild,
    StartupTauriSetup,
    StartupWindowAvailable,
    StartupPlaybackControl,
    StartupConfig,
    StartupEngine,
    StartupSourceSnapshot,
    StartupSourceCapture,
    StartupSourceWatch,
    StartupSourceVerify,
    StartupSourceOrigins,
    StartupSourceAdmission,
    StartupEngineResolve,
    StartupEngineConfig,
    StartupEngineRuntime,
    StartupEngineVerify,
    StartupEngineWait,
    StartupEngineCompatibilityProbe,
    StartupEngineCompatibilityRetry,
    QueueResolve,
    QueueResolveContext,
    QueueResolveNavidromeStatus,
    QueueResolveNavidromeBinding,
    QueueResolveSacdPreparation,
    QueueResolvePlaybackUris,
    QueueResolveSourceGenerations,
    QueueApply,
    QueueApplySqliteValidation,
    StartupReady,
    QueueRestoreAttempt,
    PreferencesSave,
    WizardPreparation,
    WizardPreparationManagedMode,
    WizardPreparationSqliteMode,
    WizardPreparationProfile,
    WizardPreparationStartupGuard,
    WizardPreparationConfig,
    WizardPreparationValidation,
    WizardPreparationSqliteSources,
    WizardPreparationMpd,
    WizardPreparationPersist,
    WizardPreparationCleanup,
    WizardSourceAdmission,
    WizardWatch,
    WizardLibraryPrepare,
    WizardLibraryPublish,
    WizardEngine,
    WizardPreferences,
    WizardBackground,
}
#[derive(Clone, Serialize)]
pub(crate) struct Entry {
    sequence: u64,
    stage: Stage,
    elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    elapsed_us: Option<u64>,
    start_since_process_entry_us: u64,
    end_since_process_entry_us: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    span_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_span_id: Option<u64>,
    outcome: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<&'static str>,
    error_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_observation: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cleanup_outcome: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cleanup_error_summary: Option<String>,
}
static ENTRIES: OnceLock<Mutex<VecDeque<Entry>>> = OnceLock::new();
static PROCESS_ENTRY: OnceLock<Instant> = OnceLock::new();
static NEXT_SEQUENCE: AtomicU64 = AtomicU64::new(1);
static NEXT_SPAN: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static ACTIVE_SPAN: Cell<Option<u64>> = const { Cell::new(None) };
}

#[derive(Debug, Clone, Serialize, Default)]
pub(crate) struct StartupSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    mirror: Option<MirrorSummary>,
    identity_ledger: IdentityLedgerSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    playback_control_result: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    queue_restore_result: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_observation: Option<OriginObservationSummary>,
}

#[derive(Debug, Clone, Serialize, Default)]
struct OriginObservationSummary {
    sources_observed: u64,
    root_metadata_checks: u64,
    root_metadata_elapsed_us: u64,
    root_directory_checks: u64,
    root_directory_elapsed_us: u64,
    origin_captures: u64,
    origin_capture_elapsed_us: u64,
    canonical_path_checks: u64,
    canonical_path_elapsed_us: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub(crate) struct MirrorSummary {
    pub(crate) source_count: u64,
    pub(crate) entry_count: u64,
    pub(crate) directory_count: u64,
    pub(crate) symlink_count: u64,
    pub(crate) capture_metadata_observations: u64,
    pub(crate) capture_link_checks: u64,
    pub(crate) capture_directory_listings: u64,
    pub(crate) capture_directory_revalidations: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) watcher_result: Option<&'static str>,
    pub(crate) watch_paths_attempted: u64,
    pub(crate) watch_paths_registered: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) full_scan_fallback: Option<bool>,
    pub(crate) verification_checks: u64,
    pub(crate) verification_elapsed_us: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub(crate) struct IdentityLedgerSummary {
    read_attempts: u64,
    bytes_read_successfully: u64,
    elapsed_us: u64,
}

static STARTUP_SUMMARY: OnceLock<Mutex<StartupSummary>> = OnceLock::new();

#[derive(Debug, Clone, Copy)]
pub(crate) enum OriginObservationOperation {
    RootMetadata,
    RootDirectory,
    OriginCapture,
    CanonicalPath,
}

pub(crate) struct OriginObservationMeter {
    summary: OriginObservationSummary,
}

impl OriginObservationMeter {
    pub(crate) fn new() -> Self {
        Self { summary: OriginObservationSummary::default() }
    }

    pub(crate) fn record(&mut self, operation: OriginObservationOperation, elapsed: Duration) {
        let elapsed_us = elapsed.as_micros().min(u128::from(u64::MAX)) as u64;
        let (count, total) = match operation {
            OriginObservationOperation::RootMetadata => (
                &mut self.summary.root_metadata_checks,
                &mut self.summary.root_metadata_elapsed_us,
            ),
            OriginObservationOperation::RootDirectory => (
                &mut self.summary.root_directory_checks,
                &mut self.summary.root_directory_elapsed_us,
            ),
            OriginObservationOperation::OriginCapture => (
                &mut self.summary.origin_captures,
                &mut self.summary.origin_capture_elapsed_us,
            ),
            OriginObservationOperation::CanonicalPath => (
                &mut self.summary.canonical_path_checks,
                &mut self.summary.canonical_path_elapsed_us,
            ),
        };
        *count = count.saturating_add(1);
        *total = total.saturating_add(elapsed_us);
    }

    pub(crate) fn source_observed(&mut self) {
        self.summary.sources_observed = self.summary.sources_observed.saturating_add(1);
    }
}

impl Drop for OriginObservationMeter {
    fn drop(&mut self) {
        if let Ok(mut current) = STARTUP_SUMMARY.get_or_init(Default::default).lock() {
            current.origin_observation = Some(self.summary.clone());
        }
    }
}

fn process_entry() -> Instant {
    *PROCESS_ENTRY.get_or_init(Instant::now)
}

fn offset_us(at: Instant) -> u64 {
    at.saturating_duration_since(process_entry())
        .as_micros()
        .min(u128::from(u64::MAX)) as u64
}

/// Captures the earliest Rust entry point. Calling it again from run() is safe
/// for mobile/test entry paths and does not reset the process clock.
pub(crate) fn initialize_process_clock() {
    let started = Instant::now();
    if PROCESS_ENTRY.set(started).is_ok() {
        push_entry(entry_at(
            Stage::StartupProcessEntry,
            started,
            started,
            None,
            None,
            None,
        ));
    }
}

fn entry_at(
    stage: Stage,
    started: Instant,
    ended: Instant,
    error: Option<&str>,
    result: Option<&'static str>,
    span: Option<(u64, Option<u64>)>,
) -> Entry {
    let elapsed = ended.saturating_duration_since(started);
    Entry {
        sequence: 0,
        stage,
        elapsed_ms: elapsed.as_millis().min(u128::from(u64::MAX)) as u64,
        elapsed_us: Some(elapsed.as_micros().min(u128::from(u64::MAX)) as u64),
        start_since_process_entry_us: offset_us(started),
        end_since_process_entry_us: offset_us(ended),
        span_id: span.map(|(id, _)| id),
        parent_span_id: span.and_then(|(_, parent)| parent),
        outcome: if error.is_some() {
            "error"
        } else {
            "completed"
        },
        result,
        error_summary: error.map(crate::diagnostics::error_summary),
        failure_reason: None,
        last_observation: None,
        cleanup_outcome: None,
        cleanup_error_summary: None,
    }
}

#[cfg(test)]
fn entry(stage: Stage, elapsed: Duration, error: Option<&str>) -> Entry {
    let ended = Instant::now();
    let started = ended.checked_sub(elapsed).unwrap_or(ended);
    entry_at(stage, started, ended, error, None, None)
}

/// Startup stages after this are engine restarts, not the opening of Sonante.
const OPENING_LIMIT_US: u64 = 180_000_000;

/// One journal line per startup stage: when it ended and how long it took.
/// Only fixed words and numbers, never a path, a name, an address or an error text.
fn startup_line(entry: &Entry) -> Option<String> {
    let stage = serde_json::to_value(entry.stage).ok()?;
    let step = stage.as_str()?.strip_prefix("startup_")?;
    (entry.end_since_process_entry_us <= OPENING_LIMIT_US).then(|| format!(
        "[Startup] step={step} at_ms={} took_ms={} outcome={}",
        entry.end_since_process_entry_us / 1000, entry.elapsed_ms, entry.outcome))
}

/// A moment of the opening that has no duration of its own.
pub(crate) fn startup_moment(step: &'static str) {
    eprintln!("[Startup] step={step} at_ms={}", offset_us(Instant::now()) / 1000);
}

fn push_entry(mut entry: Entry) {
    #[cfg(not(test))]
    if let Some(line) = startup_line(&entry) { eprintln!("{line}"); }
    if let Ok(mut entries) = ENTRIES.get_or_init(|| Mutex::new(VecDeque::new())).lock() {
        entry.sequence = NEXT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        if entries.len() == 32 {
            entries.pop_front();
        }
        entries.push_back(entry);
    }
}

struct ActiveSpan {
    previous: Option<u64>,
}

impl ActiveSpan {
    fn enter(id: u64) -> (Self, Option<u64>) {
        let previous = ACTIVE_SPAN.with(|active| {
            let previous = active.get();
            active.set(Some(id));
            previous
        });
        (Self { previous }, previous)
    }
}

impl Drop for ActiveSpan {
    fn drop(&mut self) {
        ACTIVE_SPAN.with(|active| active.set(self.previous));
    }
}

pub(crate) struct Span {
    stage: Stage,
    started: Instant,
    id: u64,
    parent: Option<u64>,
    active: Option<ActiveSpan>,
}

pub(crate) fn begin_span(stage: Stage) -> Span {
    let started = Instant::now();
    let id = NEXT_SPAN.fetch_add(1, Ordering::Relaxed);
    let (active, parent) = ActiveSpan::enter(id);
    Span { stage, started, id, parent, active: Some(active) }
}

impl Span {
    pub(crate) fn finish(mut self, error: Option<&str>, result: Option<&'static str>) {
        let ended = Instant::now();
        self.active.take();
        push_entry(entry_at(
            self.stage,
            self.started,
            ended,
            error,
            result,
            Some((self.id, self.parent)),
        ));
    }
}

pub(crate) fn record(stage: Stage, elapsed: Duration, error: Option<&str>) {
    record_result(stage, elapsed, error, None);
}

pub(crate) fn record_result(
    stage: Stage,
    elapsed: Duration,
    error: Option<&str>,
    result: Option<&'static str>,
) {
    let ended = Instant::now();
    let started = ended.checked_sub(elapsed).unwrap_or(ended);
    let parent = ACTIVE_SPAN.with(Cell::get);
    push_entry(entry_at(stage, started, ended, error, result, None).with_parent(parent));
}

/// Records an async substage without inheriting thread-local span state, which
/// may refer to another task after an await yields to the runtime.
pub(crate) fn record_unparented_result(
    stage: Stage,
    elapsed: Duration,
    error: Option<&str>,
    result: Option<&'static str>,
) {
    let ended = Instant::now();
    let started = ended.checked_sub(elapsed).unwrap_or(ended);
    push_entry(entry_at(stage, started, ended, error, result, None));
}

impl Entry {
    fn with_parent(mut self, parent: Option<u64>) -> Self {
        self.parent_span_id = parent;
        self
    }
}

pub(crate) fn timed<T>(stage: Stage, run: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let span = begin_span(stage);
    let result = run();
    span.finish(result.as_ref().err().map(String::as_str), None);
    result
}

/// Records one terminal MPD readiness result, without adding per-poll events.
/// Optional fields keep older diagnostic consumers and records compatible.
pub(crate) fn record_startup_wait(
    elapsed: Duration,
    error: Option<&str>,
    failure_reason: Option<&'static str>,
    last_observation: Option<&'static str>,
    cleanup_outcome: Option<&'static str>,
    cleanup_error: Option<&str>,
) {
    let entry = startup_wait_entry(
        elapsed,
        error,
        failure_reason,
        last_observation,
        cleanup_outcome,
        cleanup_error,
    );
    push_entry(entry);
}

fn startup_wait_entry(
    elapsed: Duration,
    error: Option<&str>,
    failure_reason: Option<&'static str>,
    last_observation: Option<&'static str>,
    cleanup_outcome: Option<&'static str>,
    cleanup_error: Option<&str>,
) -> Entry {
    let ended = Instant::now();
    let started = ended.checked_sub(elapsed).unwrap_or(ended);
    let parent = ACTIVE_SPAN.with(Cell::get);
    let mut entry = entry_at(Stage::StartupEngineWait, started, ended, error, None, None)
        .with_parent(parent);
    entry.failure_reason = failure_reason;
    entry.last_observation = last_observation;
    entry.cleanup_outcome = cleanup_outcome;
    entry.cleanup_error_summary = cleanup_error.map(crate::diagnostics::error_summary);
    entry
}
/// Same result and call count as the operation; diagnostics never retain the raw error.
/// These fixed enum labels are also useful before Settings becomes accessible.
pub(crate) fn wizard_step<T>(stage: Stage, run: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let started = Instant::now();
    let result = run();
    observe(stage, started.elapsed(), &result);
    result
}

pub(crate) fn observe<T>(stage: Stage, elapsed: Duration, result: &Result<T, String>) {
    record(stage, elapsed, result.as_ref().err().map(String::as_str));
    if let Err(error) = result {
        use std::io::Write;
        // A closed or broken diagnostic stream must never replace the actual failure.
        let _ = writeln!(std::io::stderr(), "[Preferences] stage={stage:?} {}", crate::diagnostics::error_summary(error));
    }
}

pub(crate) fn set_startup_mirror_summary(
    mut summary: MirrorSummary,
) {
    summary.full_scan_fallback = summary.watcher_result.map(|result| result != "installed");
    if let Ok(mut current) = STARTUP_SUMMARY.get_or_init(Default::default).lock() {
        current.mirror = Some(summary);
    }
}

pub(crate) fn add_startup_mirror_verification(checks: u64, elapsed: Duration) {
    if let Ok(mut summary) = STARTUP_SUMMARY.get_or_init(Default::default).lock() {
        if let Some(mirror) = summary.mirror.as_mut() {
            mirror.verification_checks = mirror.verification_checks.saturating_add(checks);
            mirror.verification_elapsed_us = mirror.verification_elapsed_us
                .saturating_add(elapsed.as_micros().min(u128::from(u64::MAX)) as u64);
        }
    }
}

pub(crate) struct LedgerReadMeter {
    attempts: u64,
    bytes: u64,
    elapsed_us: u64,
}

impl LedgerReadMeter {
    pub(crate) fn new() -> Self {
        Self { attempts: 0, bytes: 0, elapsed_us: 0 }
    }

    pub(crate) fn record(&mut self, elapsed: Duration, bytes: Option<usize>) {
        self.attempts = self.attempts.saturating_add(1);
        if let Some(bytes) = bytes {
            self.bytes = self.bytes.saturating_add(bytes as u64);
        }
        self.elapsed_us = self.elapsed_us.saturating_add(
            elapsed.as_micros().min(u128::from(u64::MAX)) as u64,
        );
    }
}

impl Drop for LedgerReadMeter {
    fn drop(&mut self) {
        if let Ok(mut summary) = STARTUP_SUMMARY.get_or_init(Default::default).lock() {
            summary.identity_ledger.read_attempts = summary.identity_ledger.read_attempts
                .saturating_add(self.attempts);
            summary.identity_ledger.bytes_read_successfully = summary.identity_ledger.bytes_read_successfully
                .saturating_add(self.bytes);
            summary.identity_ledger.elapsed_us = summary.identity_ledger.elapsed_us
                .saturating_add(self.elapsed_us);
        }
    }
}

pub(crate) fn set_startup_playback_control(result: &'static str) {
    if let Ok(mut summary) = STARTUP_SUMMARY.get_or_init(Default::default).lock() {
        summary.playback_control_result = Some(result);
    }
}

pub(crate) fn set_startup_queue_restore(result: &'static str) {
    if let Ok(mut summary) = STARTUP_SUMMARY.get_or_init(Default::default).lock() {
        summary.queue_restore_result = Some(result);
    }
}

#[derive(Serialize)]
pub(crate) struct Report {
    schema: u32,
    version: &'static str,
    clock_domain: &'static str,
    report_generated_since_process_entry_us: u64,
    #[cfg(target_os = "linux")]
    process_resources: ProcessResources,
    entries: Vec<Entry>,
    startup: StartupSummary,
}

/// On-demand Linux process snapshot. RSS includes shared mappings and is not
/// an estimate of memory physically owned exclusively by this process.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Serialize)]
struct ProcessResources {
    resident_memory_kib: Option<u64>,
    /// Proportional set size accounts for shared pages by fraction; it is not
    /// a claim that the process owns those physical pages exclusively.
    proportional_memory_kib: Option<u64>,
    cpu_user_ticks: Option<u64>,
    cpu_system_ticks: Option<u64>,
    threads: Option<u64>,
    open_descriptors: Option<u64>,
    child_processes: Option<u64>,
    /// Aggregate of direct children only; no PIDs or executable paths escape.
    child_process_resources: Option<ChildProcessResources>,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Serialize, Default)]
struct ChildProcessResources {
    mpd: ProcessGroupResources,
    webkit: ProcessGroupResources,
    camilla_dsp: ProcessGroupResources,
    other: ProcessGroupResources,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Serialize, Default)]
struct ProcessGroupResources {
    process_count: u64,
    pss_samples: u64,
    pss_kib: Option<u64>,
    cpu_samples: u64,
    cpu_user_ticks: Option<u64>,
    cpu_system_ticks: Option<u64>,
    thread_samples: u64,
    threads: Option<u64>,
    descriptor_samples: u64,
    open_descriptors: Option<u64>,
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct ChildProcessSample {
    pss_kib: Option<u64>,
    cpu_ticks: Option<(u64, u64)>,
    threads: Option<u64>,
    open_descriptors: Option<u64>,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChildRole {
    Mpd,
    WebKit,
    CamillaDsp,
    Other,
}

#[cfg(target_os = "linux")]
impl ChildProcessResources {
    fn record(&mut self, role: ChildRole, sample: ChildProcessSample) {
        let group = match role {
            ChildRole::Mpd => &mut self.mpd,
            ChildRole::WebKit => &mut self.webkit,
            ChildRole::CamillaDsp => &mut self.camilla_dsp,
            ChildRole::Other => &mut self.other,
        };
        group.process_count = group.process_count.saturating_add(1);
        if let Some(pss_kib) = sample.pss_kib {
            group.pss_samples = group.pss_samples.saturating_add(1);
            group.pss_kib = Some(group.pss_kib.unwrap_or_default().saturating_add(pss_kib));
        }
        if let Some((user, system)) = sample.cpu_ticks {
            group.cpu_samples = group.cpu_samples.saturating_add(1);
            group.cpu_user_ticks = Some(group.cpu_user_ticks.unwrap_or_default().saturating_add(user));
            group.cpu_system_ticks = Some(group.cpu_system_ticks.unwrap_or_default().saturating_add(system));
        }
        if let Some(threads) = sample.threads {
            group.thread_samples = group.thread_samples.saturating_add(1);
            group.threads = Some(group.threads.unwrap_or_default().saturating_add(threads));
        }
        if let Some(open_descriptors) = sample.open_descriptors {
            group.descriptor_samples = group.descriptor_samples.saturating_add(1);
            group.open_descriptors = Some(group.open_descriptors.unwrap_or_default().saturating_add(open_descriptors));
        }
    }
}

#[cfg(target_os = "linux")]
fn parse_status_value<'a>(contents: &'a str, name: &str) -> Option<(&'a str, Option<&'a str>)> {
    contents.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key != name {
            return None;
        }
        let mut parts = value.split_whitespace();
        Some((parts.next()?, parts.next()))
    })
}

#[cfg(target_os = "linux")]
fn parse_status_number(contents: &str, name: &str) -> Option<u64> {
    let (value, _) = parse_status_value(contents, name)?;
    value.parse().ok()
}

#[cfg(target_os = "linux")]
fn parse_kib_metric(contents: &str, name: &str) -> Option<u64> {
    let (value, unit) = parse_status_value(contents, name)?;
    if unit == Some("kB") { value.parse().ok() } else { None }
}

#[cfg(target_os = "linux")]
fn process_pss_kib(pid: u32) -> Option<u64> {
    let contents = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
    parse_kib_metric(&contents, "Pss")
}

#[cfg(target_os = "linux")]
fn process_cpu_ticks(contents: &str) -> Option<(u64, u64)> {
    // comm is parenthesized and may contain spaces or parentheses.
    let fields = contents.rsplit_once(')')?.1.split_whitespace().collect::<Vec<_>>();
    Some((fields.get(11)?.parse().ok()?, fields.get(12)?.parse().ok()?))
}

#[cfg(target_os = "linux")]
fn process_stat(pid: u32) -> Option<(u64, u64)> {
    let contents = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    process_cpu_ticks(&contents)
}

#[cfg(target_os = "linux")]
fn process_thread_count(pid: u32) -> Option<u64> {
    let contents = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    parse_status_number(&contents, "Threads")
}

#[cfg(target_os = "linux")]
fn process_open_descriptors(pid: u32) -> Option<u64> {
    std::fs::read_dir(format!("/proc/{pid}/fd"))
        .ok()
        .map(|entries| entries.filter_map(Result::ok).count() as u64)
}

#[cfg(target_os = "linux")]
fn child_role(executable: &std::path::Path) -> ChildRole {
    match executable.file_name().and_then(std::ffi::OsStr::to_str) {
        // These are the package-owned runtime names; arbitrary overrides are
        // deliberately left in `other` rather than guessed to be MPD.
        Some("mpd-direct" | "mpd-eq") => ChildRole::Mpd,
        Some("WebKitWebProcess" | "WebKitNetworkProcess" | "WebKitGPUProcess") => {
            ChildRole::WebKit
        }
        Some("camilladsp") => ChildRole::CamillaDsp,
        _ => ChildRole::Other,
    }
}

#[cfg(target_os = "linux")]
fn direct_child_pids(pid: u32) -> Option<HashSet<u32>> {
    let tasks = std::fs::read_dir(format!("/proc/{pid}/task")).ok()?;
    let mut children = HashSet::new();
    for task in tasks.filter_map(Result::ok) {
        if let Ok(contents) = std::fs::read_to_string(task.path().join("children")) {
            children.extend(contents.split_whitespace().filter_map(|value| value.parse::<u32>().ok()));
        }
    };
    Some(children)
}

#[cfg(target_os = "linux")]
fn child_process_resources(children: &HashSet<u32>) -> ChildProcessResources {
    let mut resources = ChildProcessResources::default();
    for pid in children {
        let executable = std::fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_default();
        resources.record(child_role(&executable), ChildProcessSample {
            pss_kib: process_pss_kib(*pid),
            cpu_ticks: process_stat(*pid),
            threads: process_thread_count(*pid),
            open_descriptors: process_open_descriptors(*pid),
        });
    }
    resources
}

#[cfg(target_os = "linux")]
fn process_resources() -> ProcessResources {
    let status = std::fs::read_to_string("/proc/self/status").ok();
    let status_value = |name: &str| -> Option<u64> {
        parse_status_number(status.as_deref()?, name)
    };
    let stat = std::fs::read_to_string("/proc/self/stat").ok();
    let (pid, cpu_ticks) = stat.as_deref().and_then(|line| {
        Some((line.split_whitespace().next()?.parse::<u32>().ok()?, process_cpu_ticks(line)?))
    }).map_or((None, None), |(pid, ticks)| (Some(pid), Some(ticks)));
    let open_descriptors = std::fs::read_dir("/proc/self/fd").ok().map(|entries| {
        entries.filter_map(Result::ok).count() as u64
    });
    let children = pid.and_then(direct_child_pids);
    ProcessResources {
        resident_memory_kib: status_value("VmRSS"),
        proportional_memory_kib: pid.and_then(process_pss_kib),
        cpu_user_ticks: cpu_ticks.map(|ticks| ticks.0),
        cpu_system_ticks: cpu_ticks.map(|ticks| ticks.1),
        threads: status_value("Threads"),
        open_descriptors,
        child_processes: children.as_ref().map(|children| children.len() as u64),
        child_process_resources: children.as_ref().map(child_process_resources),
    }
}

#[tauri::command]
pub(crate) fn get_local_diagnostics() -> Report {
    Report {
        schema: 1,
        version: env!("CARGO_PKG_VERSION"),
        clock_domain: "native_monotonic_since_rust_process_entry",
        report_generated_since_process_entry_us: offset_us(Instant::now()),
        #[cfg(target_os = "linux")]
        process_resources: process_resources(),
        entries: ENTRIES
            .get()
            .and_then(|entries| {
                entries
                    .lock()
                    .ok()
                    .map(|entries| entries.iter().cloned().collect())
            })
            .unwrap_or_default(),
        startup: STARTUP_SUMMARY.get_or_init(Default::default).lock()
            .map(|summary| summary.clone()).unwrap_or_default(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    #[test]
    fn a_startup_stage_becomes_a_journal_line_without_private_text() {
        let ended = Instant::now();
        let started = ended.checked_sub(Duration::from_millis(5500)).unwrap();
        let line = |stage, error| startup_line(&entry_at(stage, started, ended, error, None, None));
        let text = line(Stage::StartupTauriBuild, Some("PRIVATE /home/person/Music http://192.0.2.1")).unwrap();
        assert!(text.starts_with("[Startup] step=tauri_build at_ms="), "{text}");
        assert!(text.ends_with(" took_ms=5500 outcome=error"), "{text}");
        assert!(!text.contains("PRIVATE") && !text.contains('/'));
        assert!(line(Stage::QueueApply, None).is_none(), "only the opening");
        let mut late = entry_at(Stage::StartupEngine, started, ended, None, None, None);
        late.end_since_process_entry_us = OPENING_LIMIT_US + 1;
        assert!(startup_line(&late).is_none(), "an engine restart is not the opening");
    }

    #[test]
    fn on_demand_linux_resources_report_only_aggregate_process_counters() {
        let resources = process_resources();
        assert!(resources.resident_memory_kib.is_some());
        assert!(resources.threads.is_some());
        assert!(resources.open_descriptors.is_some());
        assert!(resources.cpu_user_ticks.is_some());
        assert!(resources.cpu_system_ticks.is_some());
        let encoded = serde_json::to_string(&resources).unwrap();
        assert!(encoded.contains("resident_memory_kib"));
        for private in ["/proc", "pid", "command", "path"] {
            assert!(!encoded.contains(private));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_resource_parsers_and_child_aggregates_are_bounded_and_path_free() {
        assert_eq!(parse_status_number("Threads: 57\n", "Threads"), Some(57));
        assert_eq!(parse_status_number("Threads: malformed\n", "Threads"), None);
        assert_eq!(parse_kib_metric("VmRSS: 12 kB\nPss: 7 kB\n", "Pss"), Some(7));
        assert_eq!(parse_kib_metric("VmRSS: 12 kB\n", "Pss"), None);
        assert_eq!(parse_kib_metric("Pss: unknown kB\n", "Pss"), None);
        assert_eq!(parse_kib_metric("Pss: 7 MB\n", "Pss"), None);
        assert_eq!(process_cpu_ticks("321 (task name (with parens)) S 0 0 0 0 0 0 0 0 0 0 13 17"), Some((13,17)));

        assert_eq!(child_role(std::path::Path::new("/bundle/runtimes/v1/mpd-direct")), ChildRole::Mpd);
        assert_eq!(child_role(std::path::Path::new("/usr/libexec/WebKitWebProcess")), ChildRole::WebKit);
        assert_eq!(child_role(std::path::Path::new("/bundle/runtimes/v1/camilladsp")), ChildRole::CamillaDsp);
        assert_eq!(child_role(std::path::Path::new("/private/user/override")), ChildRole::Other);

        let mut children = ChildProcessResources::default();
        children.record(ChildRole::Mpd, ChildProcessSample {
            pss_kib: Some(1_024), cpu_ticks: Some((10,2)), threads: Some(4), open_descriptors: Some(12),
        });
        children.record(ChildRole::WebKit, ChildProcessSample {
            pss_kib: Some(256), cpu_ticks: Some((3,1)), threads: Some(2), open_descriptors: Some(7),
        });
        children.record(ChildRole::WebKit, ChildProcessSample::default());
        children.record(ChildRole::Other, ChildProcessSample::default());
        let value = serde_json::to_value(children).unwrap();
        assert_eq!(value["mpd"]["process_count"], 1);
        assert_eq!(value["mpd"]["pss_samples"], 1);
        assert_eq!(value["mpd"]["pss_kib"], 1_024);
        assert_eq!(value["mpd"]["cpu_user_ticks"], 10);
        assert_eq!(value["mpd"]["threads"], 4);
        assert_eq!(value["mpd"]["open_descriptors"], 12);
        assert_eq!(value["webkit"]["process_count"], 2);
        assert_eq!(value["webkit"]["pss_samples"], 1);
        assert_eq!(value["webkit"]["pss_kib"], 256);
        assert_eq!(value["webkit"]["cpu_user_ticks"], 3);
        assert_eq!(value["webkit"]["threads"], 2);
        assert_eq!(value["webkit"]["open_descriptors"], 7);
        assert_eq!(value["other"]["process_count"], 1);
        assert_eq!(value["other"]["pss_kib"], serde_json::Value::Null);
        let encoded = value.to_string();
        for private in ["/private/", "override", "/bundle/"] {
            assert!(!encoded.contains(private));
        }
    }

    #[test]
    fn origin_observation_meter_aggregates_operation_time_without_paths() {
        let mut meter = OriginObservationMeter::new();
        meter.source_observed();
        meter.record(OriginObservationOperation::RootMetadata, Duration::from_micros(11));
        meter.record(OriginObservationOperation::RootDirectory, Duration::from_micros(120));
        meter.record(OriginObservationOperation::OriginCapture, Duration::from_micros(29));
        meter.record(OriginObservationOperation::OriginCapture, Duration::from_micros(31));
        meter.record(OriginObservationOperation::CanonicalPath, Duration::from_micros(7));
        let encoded = serde_json::to_string(&meter.summary).unwrap();
        assert!(encoded.contains("\"sources_observed\":1"));
        assert!(encoded.contains("\"root_directory_elapsed_us\":120"));
        assert!(encoded.contains("\"origin_captures\":2"));
        assert!(encoded.contains("\"origin_capture_elapsed_us\":60"));
        assert!(!encoded.contains("/tmp/"));
    }

    #[test]
    fn passive_measurements_preserve_result_and_never_store_private_error_text() {
        let mut calls = 0;
        let result: Result<(), String> = timed(Stage::StartupConfig, || {
            calls += 1;
            Err("https://secret/?password=private (os error 2)".into())
        });
        assert_eq!(calls, 1);
        assert!(result.unwrap_err().contains("password"));
        for _ in 0..100 {
            record(Stage::StartupReady, Duration::from_millis(12), None);
        }
        record(
            Stage::StartupEngine,
            Duration::from_millis(7),
            Some("https://secret/?password=private (os error 2)"),
        );
        let serialized = serde_json::to_string(&get_local_diagnostics()).unwrap();
        assert_eq!(get_local_diagnostics().entries.len(), 32);
        assert!(serialized.contains("os_code=2"));
        for value in ["https", "secret", "password", "private"] {
            assert!(!serialized.contains(value));
        }
    }
    #[test]
    fn wizard_steps_preserve_results_and_report_only_fixed_labels_and_safe_errors() {
        let mut calls = 0;
        let failure = "SONANTE_RUNTIME_MISSING: /home/private https://host/?token=secret (os error 2)";
        let result: Result<(), String> = wizard_step(Stage::WizardEngine, || {
            calls += 1;
            Err(failure.into())
        });
        assert_eq!(calls, 1);
        assert_eq!(result.unwrap_err(), failure);
        assert_eq!(wizard_step(Stage::WizardPreferences, || Ok(42)).unwrap(), 42);
        // Test the actual sanitizer independently of the bounded process-wide
        // queue: parallel tests may legitimately append or evict its entries.
        let entries = [entry(Stage::WizardEngine, Duration::ZERO, Some(failure)),
            entry(Stage::WizardPreferences, Duration::ZERO, None)];
        let encoded = serde_json::to_string(&entries).unwrap();
        for secret in ["/home", "private", "https://", "token", "secret"] {
            assert!(!encoded.contains(secret), "{encoded}");
        }
        assert!(encoded.contains("wizard_engine"));
        assert!(encoded.contains("wizard_preferences"));
        assert!(encoded.contains("SONANTE_RUNTIME_MISSING"));
        assert!(encoded.contains("os_code=2"));
    }

    #[test]
    fn wizard_preparation_substages_are_stable_and_sanitize_original_errors() {
        let stages = [
            Stage::WizardPreparationManagedMode,
            Stage::WizardPreparationSqliteMode,
            Stage::WizardPreparationProfile,
            Stage::WizardPreparationStartupGuard,
            Stage::WizardPreparationConfig,
            Stage::WizardPreparationValidation,
            Stage::WizardPreparationSqliteSources,
            Stage::WizardPreparationMpd,
            Stage::WizardPreparationPersist,
            Stage::WizardPreparationCleanup,
        ];
        let entries = stages.map(|stage| entry(stage, Duration::from_micros(9),
            Some("private failure /home/user/music token=secret")));
        let encoded = serde_json::to_string(&entries).unwrap();
        for stage in ["wizard_preparation_managed_mode", "wizard_preparation_sqlite_mode",
            "wizard_preparation_profile", "wizard_preparation_startup_guard",
            "wizard_preparation_config", "wizard_preparation_validation",
            "wizard_preparation_sqlite_sources", "wizard_preparation_mpd",
            "wizard_preparation_persist", "wizard_preparation_cleanup"] {
            assert!(encoded.contains(stage), "missing {stage}: {encoded}");
        }
        for private in ["/home", "music", "token", "secret"] {
            assert!(!encoded.contains(private));
        }
        assert!(encoded.contains("error_hint=unclassified"));
    }

    #[test]
    fn startup_wait_diagnostic_keeps_submillisecond_precision_and_only_safe_categories() {
        let failure = "MPD exited with private path /home/user/music";
        let entry = startup_wait_entry(
            Duration::from_micros(723),
            Some(failure),
            Some("process_exited"),
            None,
            Some("failed"),
            Some("Permission denied /home/user/private"),
        );
        let encoded = serde_json::to_string(&entry).unwrap();
        assert!(encoded.contains("\"elapsed_ms\":0"));
        assert!(encoded.contains("\"elapsed_us\":723"));
        assert!(encoded.contains("\"failure_reason\":\"process_exited\""));
        assert!(encoded.contains("\"cleanup_outcome\":\"failed\""));
        assert!(encoded.contains("\"cleanup_error_summary\":\"error_hint=permission_denied\""));
        assert!(!encoded.contains("/home/user/music"));
        assert!(encoded.contains("\"error_summary\":\"error_hint=unclassified\""));
    }

    #[test]
    fn startup_metrics_timeline_distinguishes_duration_offsets_and_nested_spans() {
        let process = process_entry();
        let parent_start = process + Duration::from_millis(1);
        let parent_end = parent_start + Duration::from_millis(10);
        let child_start = parent_start + Duration::from_millis(2);
        let child_end = child_start + Duration::from_micros(500);
        let parent = entry_at(
            Stage::StartupEngine,
            parent_start,
            parent_end,
            None,
            None,
            Some((10, None)),
        );
        let child = entry_at(
            Stage::StartupSourceCapture,
            child_start,
            child_end,
            None,
            None,
            Some((11, Some(10))),
        );
        assert_eq!(parent.elapsed_us, Some(10_000));
        assert_eq!(child.elapsed_us, Some(500));
        assert_eq!(child.parent_span_id, Some(10));
        assert!(child.start_since_process_entry_us > parent.start_since_process_entry_us);
        assert!(child.end_since_process_entry_us < parent.end_since_process_entry_us);
        let encoded = serde_json::to_string(&[parent, child]).unwrap();
        assert!(encoded.contains("start_since_process_entry_us"));
        assert!(encoded.contains("parent_span_id"));
    }

    #[test]
    fn startup_metrics_summary_serializes_aggregate_counts_and_sanitized_results() {
        set_startup_mirror_summary(MirrorSummary {
            source_count: 2,
            entry_count: 7,
            directory_count: 3,
            symlink_count: 4,
            capture_metadata_observations: 11,
            capture_link_checks: 4,
            capture_directory_listings: 4,
            capture_directory_revalidations: 5,
            watcher_result: Some("unavailable"),
            watch_paths_attempted: 3,
            watch_paths_registered: 2,
            full_scan_fallback: None,
            verification_checks: 0,
            verification_elapsed_us: 0,
        });
        add_startup_mirror_verification(9, Duration::from_micros(80));
        let mut meter = LedgerReadMeter::new();
        meter.record(Duration::from_micros(30), Some(128));
        meter.record(Duration::from_micros(40), None);
        drop(meter);
        set_startup_playback_control("available");
        set_startup_queue_restore("not_pending");

        let report = serde_json::to_value(get_local_diagnostics()).unwrap();
        assert_eq!(report["startup"]["mirror"]["source_count"], 2);
        assert_eq!(report["startup"]["mirror"]["entry_count"], 7);
        assert_eq!(report["startup"]["mirror"]["directory_count"], 3);
        assert_eq!(report["startup"]["mirror"]["symlink_count"], 4);
        assert_eq!(report["startup"]["mirror"]["watcher_result"], "unavailable");
        assert_eq!(report["startup"]["mirror"]["watch_paths_attempted"], 3);
        assert_eq!(report["startup"]["mirror"]["watch_paths_registered"], 2);
        assert_eq!(report["startup"]["mirror"]["full_scan_fallback"], true);
        assert_eq!(report["startup"]["mirror"]["verification_checks"], 9);
        assert_eq!(report["startup"]["mirror"]["verification_elapsed_us"], 80);
        assert_eq!(report["startup"]["identity_ledger"]["read_attempts"], 2);
        assert_eq!(report["startup"]["identity_ledger"]["bytes_read_successfully"], 128);
        assert_eq!(report["startup"]["identity_ledger"]["elapsed_us"], 70);
        assert_eq!(report["startup"]["playback_control_result"], "available");
        assert_eq!(report["startup"]["queue_restore_result"], "not_pending");
        assert_eq!(report["schema"], 1);
        assert_eq!(report["clock_domain"], "native_monotonic_since_rust_process_entry");
        assert!(report["report_generated_since_process_entry_us"].as_u64().is_some());
        assert!(report["entries"].is_array());
        let encoded = report.to_string();
        for private in ["/home/", "password", "token=", "secret"] {
            assert!(!encoded.contains(private));
        }
    }

}
