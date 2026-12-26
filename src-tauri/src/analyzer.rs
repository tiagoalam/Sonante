use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use crate::draw_delay::{DrawDelay, Timeline, WaitingFrames};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

pub const LEVEL_EVENT: &str = "now-playing://audio-level";
pub const STATUS_EVENT: &str = "now-playing://analyzer-status";

const SAMPLE_RATE: usize = 48_000;
const CHANNELS: usize = 2;
const BYTES_PER_SAMPLE: usize = 2;
const FRAMES_PER_EVENT: usize = SAMPLE_RATE / 30;
const BYTES_PER_SECOND: u64 = (SAMPLE_RATE * CHANNELS * BYTES_PER_SAMPLE) as u64;
const FFT_SIZE: usize = 2048;
/// Long window for the bass only: one bin every 5.9 Hz instead of 23.4 Hz.
const BASS_FFT_SIZE: usize = 8192;
/// Below the first the long window decides alone, above the second the short one.
const BASS_ONLY_HZ: f32 = 170.0;
const BASS_END_HZ: f32 = 340.0;
/// The middle of the long window is this many drawn frames before the short one's.
pub(crate) const BASS_LATE_FRAMES: usize = (BASS_FFT_SIZE - FFT_SIZE) / 2 / FRAMES_PER_EVENT + 1;
const SPECTRUM_BANDS: usize = 48;
const REALIGN_POLL: Duration = Duration::from_millis(50);
/// A slow source may take long to fill the output; the drawing then returns anyway.
const REALIGN_LIMIT: Duration = Duration::from_secs(3);
const SPECTRUM_MIN_HZ: f32 = 40.0;
const SPECTRUM_MAX_HZ: f32 = 20_000.0;
const SPECTRUM_FLOOR_DB: f32 = -90.0;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioLevelFrame {
    pub left_rms: f32,
    pub right_rms: f32,
    pub left_peak: f32,
    pub right_peak: f32,
    pub spectrum: Vec<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pcm_read_at_ms: Option<u64>,
}

/// One Hann-windowed FFT and the bins that belong to each drawn band.
struct SpectrumWindow {
    fft: Arc<dyn Fft<f32>>,
    hann: Vec<f32>,
    hann_sum: f32,
    buffer: Vec<Complex32>,
    band_bin_ranges: Vec<(usize, usize)>,
}

impl SpectrumWindow {
    fn new(size: usize) -> Self {
        let hann: Vec<f32> = (0..size)
            .map(|index| {
                let phase = 2.0 * std::f32::consts::PI * index as f32 / (size - 1) as f32;
                0.5 * (1.0 - phase.cos())
            })
            .collect();
        Self {
            fft: FftPlanner::<f32>::new().plan_fft_forward(size),
            hann_sum: hann.iter().sum(),
            hann,
            buffer: vec![Complex32::new(0.0, 0.0); size],
            band_bin_ranges: (0..SPECTRUM_BANDS).map(|band| band_bin_range(band, size)).collect(),
        }
    }

    /// Transforms the newest samples of the circular history.
    fn transform(&mut self, history: &[f32], write_index: usize) {
        let size = self.buffer.len();
        let first = write_index + history.len() - size;
        for index in 0..size {
            let sample = history[(first + index) % history.len()];
            self.buffer[index] = Complex32::new(sample * self.hann[index], 0.0);
        }
        self.fft.process(&mut self.buffer);
    }

    fn band(&self, band: usize) -> f32 {
        let (start, end) = self.band_bin_ranges[band];
        let loudest = self.buffer[start..end].iter().map(|bin| bin.norm()).fold(0.0, f32::max);
        let dbfs = 20.0 * (2.0 * loudest / self.hann_sum).max(f32::MIN_POSITIVE).log10();
        ((dbfs - SPECTRUM_FLOOR_DB) / -SPECTRUM_FLOOR_DB).clamp(0.0, 1.0)
    }
}

struct SpectrumAnalyzer {
    short: SpectrumWindow,
    long: SpectrumWindow,
    history: Vec<f32>,
    write_index: usize,
    samples_seen: usize,
}

impl SpectrumAnalyzer {
    fn new() -> Self {
        Self {
            short: SpectrumWindow::new(FFT_SIZE),
            long: SpectrumWindow::new(BASS_FFT_SIZE),
            history: vec![0.0; BASS_FFT_SIZE],
            write_index: 0,
            samples_seen: 0,
        }
    }

    fn analyze_pcm(&mut self, bytes: &[u8]) -> Vec<f32> {
        for frame in bytes.chunks_exact(CHANNELS * BYTES_PER_SAMPLE) {
            let left = i16::from_le_bytes([frame[0], frame[1]]) as f32 / 32768.0;
            let right = i16::from_le_bytes([frame[2], frame[3]]) as f32 / 32768.0;
            self.history[self.write_index] = (left + right) * 0.5;
            self.write_index = (self.write_index + 1) % self.history.len();
            self.samples_seen = self.samples_seen.saturating_add(1);
        }
        self.analyze_history()
    }

    fn analyze_history(&mut self) -> Vec<f32> {
        if self.samples_seen < FFT_SIZE {
            return vec![0.0; SPECTRUM_BANDS];
        }
        self.short.transform(&self.history, self.write_index);
        // Until the long window fills, the bass keeps the short one.
        let bass = self.samples_seen >= BASS_FFT_SIZE;
        if bass { self.long.transform(&self.history, self.write_index); }
        (0..SPECTRUM_BANDS).map(|band| {
            let share = if bass { bass_share(band) } else { 0.0 };
            let short = if share < 1.0 { self.short.band(band) } else { 0.0 };
            let long = if share > 0.0 { self.long.band(band) } else { 0.0 };
            short + (long - short) * share
        }).collect()
    }
}

/// How much of a band comes from the long window.
fn bass_share(band: usize) -> f32 {
    let centre = SPECTRUM_MIN_HZ * (SPECTRUM_MAX_HZ / SPECTRUM_MIN_HZ).powf((band as f32 + 0.5) / SPECTRUM_BANDS as f32);
    (1.0 - (centre / BASS_ONLY_HZ).ln() / (BASS_END_HZ / BASS_ONLY_HZ).ln()).clamp(0.0, 1.0)
}

/// Bands drawn only from the long window, which are the ones that can be recentred.
pub(crate) fn bass_only_bands() -> usize {
    (0..SPECTRUM_BANDS).take_while(|band| bass_share(*band) >= 1.0).count()
}

#[cfg(test)]
fn frequency_to_band(frequency: f32) -> Option<usize> {
    if !frequency.is_finite() || !(SPECTRUM_MIN_HZ..=SPECTRUM_MAX_HZ).contains(&frequency) {
        return None;
    }
    let position = (frequency / SPECTRUM_MIN_HZ).ln() / (SPECTRUM_MAX_HZ / SPECTRUM_MIN_HZ).ln();
    Some(((position * SPECTRUM_BANDS as f32).floor() as usize).min(SPECTRUM_BANDS - 1))
}

fn band_bin_range(band: usize, fft_size: usize) -> (usize, usize) {
    let ratio = SPECTRUM_MAX_HZ / SPECTRUM_MIN_HZ;
    let lower = SPECTRUM_MIN_HZ * ratio.powf(band as f32 / SPECTRUM_BANDS as f32);
    let upper = SPECTRUM_MIN_HZ * ratio.powf((band + 1) as f32 / SPECTRUM_BANDS as f32);
    let bin_hz = SAMPLE_RATE as f32 / fft_size as f32;
    let start = ((lower / bin_hz).ceil() as usize).clamp(1, fft_size / 2);
    let end = ((upper / bin_hz).ceil() as usize)
        .max(start + 1)
        .min(fft_size / 2 + 1);
    (start, end)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AnalyzerStatus {
    available: bool,
    reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzerOwner {
    pub host: String,
    pub session_id: String,
    pub generation: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lease_id: Option<String>,
}

#[derive(Default)]
struct AnalyzerOwnership {
    owner: Option<AnalyzerOwner>,
    generation: u64,
}

pub fn authorized_analyzer_host(host: &str) -> bool {
    matches!(host, "main" | "now-playing")
}

impl AnalyzerOwnership {
    fn claim(&mut self, host: &str, session_id: String) -> AnalyzerOwner {
        self.generation += 1;
        let owner = AnalyzerOwner {
            host: host.into(),
            session_id,
            generation: self.generation,
            lease_id: None,
        };
        self.owner = Some(owner.clone());
        owner
    }
    fn clear_if_host(&mut self, host: &str) -> bool {
        if !self.owner.as_ref().is_some_and(|owner| owner.host == host) {
            return false;
        }
        self.owner = None;
        true
    }
    fn matches(&self, host: &str, session_id: &str, generation: u64) -> bool {
        self.owner.as_ref().is_some_and(|owner| {
            owner.host == host && owner.session_id == session_id && owner.generation == generation
        })
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AnalyzerEnvelope<T: Serialize + Clone> {
    owner: AnalyzerOwner,
    data: T,
}

pub struct AnalyzerState(pub std::sync::Mutex<AudioAnalyzer>);

/// One supervisor-owned process, independent of UI ownership and route generation.
pub(crate) struct MpdIdentity {
    pid: u32,
    process: OwnedFd,
    retired: AtomicBool,
    fifo: Option<(u64, u64)>,
}

impl MpdIdentity {
    pub(crate) fn new(pid: u32, fifo: Option<&Path>) -> Result<Arc<Self>, String> {
        let fifo = fifo.map(fs::symlink_metadata).transpose()
            .map_err(|_| "Analyzer: FIFO admitido indisponível.")?
            .map(|metadata| (metadata.dev(), metadata.ino()));
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
        if fd < 0 {
            return Err("Analyzer: identidade MPD indisponível.".into());
        }
        Ok(Arc::new(Self {
            pid,
            process: unsafe { OwnedFd::from_raw_fd(fd as i32) },
            retired: AtomicBool::new(false),
            fifo,
        }))
    }

    pub(crate) fn retire(&self) {
        self.retired.store(true, Ordering::Release);
    }

    fn permits(&self, cleanup: bool) -> bool {
        let mut fd = libc::pollfd { fd: self.process.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        (cleanup || !self.retired.load(Ordering::Acquire))
            && unsafe { libc::poll(&mut fd, 1, 0) == 0 }
    }

    fn validate(&self, cleanup: bool) -> Result<(), String> {
        self.permits(cleanup).then_some(()).ok_or_else(|| "Analyzer: instância MPD retirada.".into())
    }
}

pub struct AudioAnalyzer {
    socket_path: String,
    fifo_path: PathBuf,
    instance: Option<Arc<MpdIdentity>>,
    recovery_suspended: bool,
    ownership: AnalyzerOwnership,
    active_lease: Option<String>,
    controller_stop: Option<Arc<AtomicBool>>,
    reader_stop: Option<Arc<AtomicBool>>,
    reader: Option<JoinHandle<()>>,
    controller: Option<JoinHandle<()>>,
}

impl AudioAnalyzer {
    fn observe_phase(&self, phase: &'static str) {
        crate::diagnostics::now_playing_phase(
            phase,
            self.owner_host(),
            self.ownership.generation,
            self.active_lease.is_some(),
        );
    }

    pub fn new(socket_path: String, fifo_path: PathBuf) -> Self {
        Self {
            socket_path,
            fifo_path,
            instance: None,
            recovery_suspended: false,
            ownership: AnalyzerOwnership::default(),
            active_lease: None,
            controller_stop: None,
            reader_stop: None,
            reader: None,
            controller: None,
        }
    }

    // Only main can reserve a host (checked at IPC). Reservation invalidates all
    // old starts/cleanup before the new host receives its generation.
    pub fn claim_for_host(
        &mut self,
        host: &str,
        session_id: String,
        app: &AppHandle,
    ) -> Result<AnalyzerOwner, String> {
        if !authorized_analyzer_host(host) || session_id.is_empty() || session_id.len() > 128 {
            return Err("Proprietário do analyzer inválido.".into());
        }
        self.observe_phase(if host == "main" {
            "reserve_main_begin"
        } else {
            "reserve_detached_begin"
        });
        self.stop(Some(app))?;
        self.active_lease = None;
        let owner = self.ownership.claim(host, session_id);
        self.observe_phase("reserved");
        Ok(owner)
    }

    pub fn start_for_host(
        &mut self,
        host: &str,
        session_id: &str,
        generation: u64,
        lease_id: String,
        app: AppHandle,
    ) -> Result<(), String> {
        if !self.ownership.matches(host, session_id, generation)
            || lease_id.is_empty()
            || lease_id.len() > 128
        {
            self.observe_phase("start_stale_rejected");
            return Err("Sessão do analyzer obsoleta ou não autorizada.".into());
        }
        if self.recovery_suspended {
            return Err("Analyzer: recuperação MPD em andamento.".into());
        }
        self.observe_phase("start_requested");
        if self.active_lease.as_deref() != Some(&lease_id) {
            self.stop(Some(&app))?;
        }
        self.active_lease = Some(lease_id);
        self.start(app)
    }

    fn capture_matches(
        &self,
        host: &str,
        session_id: &str,
        generation: u64,
        lease_id: &str,
    ) -> bool {
        self.ownership.matches(host, session_id, generation)
            && self.active_lease.as_deref() == Some(lease_id)
    }

    pub fn stop_for_host(
        &mut self,
        host: &str,
        session_id: &str,
        generation: u64,
        lease_id: &str,
        app: &AppHandle,
    ) -> Result<(), String> {
        if !self.capture_matches(host, session_id, generation, lease_id) {
            self.observe_phase("cleanup_stale_ignored");
            return Ok(());
        }
        self.observe_phase("cleanup_current");
        let result = self.stop(Some(app));
        self.active_lease = None;
        result
    }

    fn event_owner(&self) -> Option<AnalyzerOwner> {
        self.ownership.owner.clone().map(|mut owner| {
            owner.lease_id = self.active_lease.clone();
            owner
        })
    }

    pub fn stop_for_host_close(&mut self, host: &str, app: &AppHandle) -> Result<(), String> {
        if self.owner_host() != Some(host) {
            self.observe_phase("close_old_host_ignored");
            return Ok(());
        }
        self.observe_phase("close_current_host");
        let result = self.stop(Some(app));
        self.ownership.clear_if_host(host);
        self.active_lease = None;
        result
    }

    pub fn release_owner(
        &mut self,
        session_id: &str,
        generation: u64,
        app: &AppHandle,
    ) -> Result<(), String> {
        if !self
            .ownership
            .owner
            .as_ref()
            .is_some_and(|owner| owner.session_id == session_id && owner.generation == generation)
        {
            self.observe_phase("release_stale_ignored");
            return Ok(());
        }
        self.observe_phase("release_current");
        let result = self.stop(Some(app));
        self.ownership.owner = None;
        self.active_lease = None;
        result
    }

    pub fn owner_host(&self) -> Option<&str> {
        self.ownership
            .owner
            .as_ref()
            .map(|owner| owner.host.as_str())
    }

    pub fn owner_is_present(&self, exists: impl FnOnce(&str) -> bool) -> bool {
        self.owner_host().is_some_and(exists)
    }

    pub(crate) fn suspend_for_recovery(&mut self, app: &AppHandle) -> (Option<AnalyzerOwner>, Result<(), String>) {
        self.recovery_suspended = true;
        self.suspend_for_output_switch(app)
    }

    pub(crate) fn finish_recovery(&mut self) {
        self.recovery_suspended = false;
    }

    pub fn start(&mut self, app: AppHandle) -> Result<(), String> {
        if self.recovery_suspended { return Err("Analyzer: recuperação MPD em andamento.".into()); }
        if self.controller_stop.is_some() && self.instance.as_ref().is_some_and(|i| i.permits(false)) {
            println!("[Analyzer] Start requested while analyzer is already active.");
            return Ok(());
        }

        if self.controller_stop.is_some() {
            // Retired workers can be joined without acquiring SupervisorState.
            let _ = self.stop(Some(&app));
        }
        let instance = app.state::<crate::SupervisorState>().0.try_lock()
            .map_err(|_| "Analyzer: transição MPD em andamento.")?
            .analyzer_identity().ok_or("Analyzer: MPD não admitido.")?;
        let owner = self
            .event_owner()
            .ok_or("Analyzer sem proprietário autorizado.")?;
        let fifo = open_fifo_reader(&self.fifo_path).map_err(|error| {
            analyzer_failed(&app, &owner, "fifo_open_failed", &error);
            error
        })?;
        let metadata = fifo.metadata().map_err(|_| "Analyzer: identidade do FIFO indisponível.")?;
        if instance.fifo != Some((metadata.dev(), metadata.ino())) {
            return Err("Analyzer: FIFO pertence a outra instância.".into());
        }
        instance.validate(false)?;
        self.observe_phase("reader_opened");
        println!("[Analyzer] Existing supervisor-owned FIFO opened for reading; inode preserved.");
        let controller_stop = Arc::new(AtomicBool::new(false));
        let reader_stop = Arc::new(AtomicBool::new(false));
        let reader_stop_thread = Arc::clone(&reader_stop);
        let reader_controller_stop = Arc::clone(&controller_stop);
        let reader_app = app.clone();
        let reader_socket_path = self.socket_path.clone();
        let reader_owner = owner.clone();
        let reader_instance = instance.clone();
        let delay = DrawDelay::default();
        let reader_delay = delay.clone();
        let mut timeline = Timeline::new(delay, instance.pid);
        self.reader = Some(thread::spawn(move || {
            read_pcm(
                fifo,
                reader_stop_thread,
                reader_controller_stop,
                reader_app,
                reader_socket_path,
                reader_owner,
                reader_instance,
                reader_delay,
            );
        }));
        println!("[Analyzer] FIFO reader thread started.");

        let socket_path = self.socket_path.clone();
        self.observe_phase("initial_reconcile");
        if let Err(error) = reconcile_output(&socket_path, &app, &controller_stop, &owner, &instance, &mut timeline) {
            analyzer_failed(&app, &owner, "initial_reconcile_failed", &error);
            controller_stop.store(true, Ordering::Release);
            reader_stop.store(true, Ordering::Release);
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
            return Err(error);
        }

        let controller_thread_stop = Arc::clone(&controller_stop);
        let controller_app = app.clone();
        self.instance = Some(instance.clone());
        self.controller = Some(thread::spawn(move || {
            monitor_player(socket_path, controller_thread_stop, controller_app, owner, instance, timeline);
        }));
        println!("[Analyzer] Player controller thread started.");
        self.controller_stop = Some(controller_stop);
        self.reader_stop = Some(reader_stop);
        self.observe_phase("capture_started");
        Ok(())
    }

    pub(crate) fn suspend_for_output_switch(
        &mut self,
        app: &AppHandle,
    ) -> (Option<AnalyzerOwner>, Result<(), String>) {
        self.suspend_for_output_switch_with(|analyzer| analyzer.stop(Some(app)))
    }

    fn suspend_for_output_switch_with(
        &mut self,
        stop: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> (Option<AnalyzerOwner>, Result<(), String>) {
        if !self.is_active() {
            return (None, Ok(()));
        }
        let capture = self.event_owner().filter(|owner| {
            owner
                .lease_id
                .as_ref()
                .is_some_and(|lease| !lease.is_empty())
        });
        // stop cleans up threads even when disabling the auxiliary output fails.
        // Retain the exact capture identity, never a generic permission to start.
        (capture, stop(self))
    }

    pub(crate) fn resume_after_output_switch(
        &mut self,
        capture: &AnalyzerOwner,
        app: &AppHandle,
        shutdown_requested: impl FnOnce() -> bool,
    ) -> Result<(), String> {
        self.resume_after_output_switch_with(
            capture,
            |host| app.get_webview_window(host).is_some(),
            shutdown_requested,
            |analyzer| analyzer.start(app.clone()),
        )
    }

    fn resume_after_output_switch_with(
        &mut self,
        capture: &AnalyzerOwner,
        host_exists: impl FnOnce(&str) -> bool,
        shutdown_requested: impl FnOnce() -> bool,
        start: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let Some(lease) = capture
            .lease_id
            .as_deref()
            .filter(|lease| !lease.is_empty())
        else {
            return Ok(());
        };
        if self.is_active()
            || !self.capture_matches(
                &capture.host,
                &capture.session_id,
                capture.generation,
                lease,
            )
            || !self.owner_is_present(host_exists)
            || shutdown_requested()
        {
            return Ok(());
        }
        // Called under AnalyzerState: identity cannot change between validation
        // and start. Existing PCM/DSD reconciliation still decides FIFO enablement.
        start(self)
    }
    pub fn is_active(&self) -> bool {
        self.controller_stop.is_some()
    }

    pub fn stop(&mut self, app: Option<&AppHandle>) -> Result<(), String> {
        let Some(controller_stop) = self.controller_stop.take() else {
            if let Some(app) = app {
                if let Some(owner) = self.event_owner() {
                    emit_status(app, &owner, false, Some("stopped"));
                }
            }
            return Ok(());
        };

        self.observe_phase("stop_requested");
        println!("[Analyzer] Stop requested; disabling MPD output before reader cleanup.");
        // Invalida apenas o controller: o reader continua drenando o FIFO até o
        // MPD confirmar o disable.
        controller_stop.store(true, Ordering::Release);
        let disable_result = self.instance.take().map_or(Ok(()), |instance| {
            set_output_disabled(&self.socket_path, &instance)
        });
        if let Some(app) = app {
            if let Some(owner) = self.event_owner() {
                emit_status(app, &owner, false, Some("stopped"));
            }
        }
        if let Some(controller) = self.controller.take() {
            let _ = controller.join();
        }
        self.observe_phase("stop_controller_joined");
        if let Some(reader_stop) = self.reader_stop.take() {
            reader_stop.store(true, Ordering::Release);
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        self.observe_phase("stop_reader_joined");
        println!(
            "[Analyzer] Controller and reader cleanup completed; supervisor-owned FIFO preserved."
        );

        disable_result
    }
}

impl Drop for AudioAnalyzer {
    fn drop(&mut self) {
        if let Err(error) = self.stop(None) {
            eprintln!(
                "[Analyzer] Final cleanup failed: {}",
                crate::diagnostics::error_summary(&error)
            );
        }
    }
}

fn open_fifo_reader(path: &Path) -> Result<File, String> {
    let path_metadata = fs::symlink_metadata(path).map_err(|error| {
        format!(
            "FIFO do analyzer preparado pelo supervisor não está disponível ({}): {}",
            path.display(),
            error
        )
    })?;
    if !path_metadata.file_type().is_fifo() {
        return Err(format!(
            "O caminho preparado pelo supervisor não é um FIFO: {}",
            path.display()
        ));
    }
    let expected_inode = path_metadata.ino();
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| format!("Falha ao abrir FIFO do analyzer para leitura: {}", error))?;
    let opened_inode = file
        .metadata()
        .map_err(|error| format!("Falha ao validar descritor do FIFO: {}", error))?
        .ino();
    if opened_inode != expected_inode {
        return Err(format!(
            "O inode do FIFO mudou durante a abertura (esperado {}, aberto {}).",
            expected_inode, opened_inode
        ));
    }
    println!(
        "[Analyzer] Opened existing FIFO: inode={}; no unlink/recreate performed.",
        opened_inode
    );
    Ok(file)
}

fn read_pcm(
    mut fifo: File,
    reader_stop: Arc<AtomicBool>,
    controller_stop: Arc<AtomicBool>,
    app: AppHandle,
    socket_path: String,
    owner: AnalyzerOwner,
    instance: Arc<MpdIdentity>,
    delay: DrawDelay,
) {
    let mut waiting = WaitingFrames::default();
    let mut pending = Vec::with_capacity(FRAMES_PER_EVENT * CHANNELS * BYTES_PER_SAMPLE * 2);
    let mut chunk = [0_u8; 8192];
    let window_bytes = FRAMES_PER_EVENT * CHANNELS * BYTES_PER_SAMPLE;
    let mut logged_waiting_for_writer = false;
    let mut logged_first_bytes = false;
    let mut logged_first_frame = false;
    let mut spectrum_analyzer = SpectrumAnalyzer::new();

    while !reader_stop.load(Ordering::Acquire) && instance.permits(false) {
        while let Some(frame) = waiting.due(Instant::now(), &delay) {
            if let Some(window) = app.get_webview_window(&owner.host) {
                match window.emit(
                    LEVEL_EVENT,
                    AnalyzerEnvelope {
                        owner: owner.clone(),
                        data: frame,
                    },
                ) {
                    Ok(()) if !logged_first_frame => {
                        println!(
                            "[Analyzer] First RMS/peak/spectrum frame emitted to window '{}'.",
                            owner.host
                        );
                        logged_first_frame = true;
                    }
                    Ok(()) => {}
                    Err(error) => eprintln!(
                        "[Analyzer] Failed to emit level frame to window '{}': {}",
                        owner.host,
                        crate::diagnostics::error_summary(&error)
                    ),
                }
            } else if !logged_first_frame {
                eprintln!(
                    "[Analyzer] Window '{}' is absent; level frame was not emitted.",
                    owner.host
                );
            }
        }
        match fifo.read(&mut chunk) {
            Ok(0) => {
                // Um FIFO O_NONBLOCK retorna 0 enquanto ainda não há writer. Isso
                // não é EOF definitivo: o MPD só abre o writer após enableoutput.
                if !logged_waiting_for_writer {
                    println!("[Analyzer] FIFO reader is waiting for the MPD writer.");
                    logged_waiting_for_writer = true;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Ok(count) => {
                if !logged_first_bytes {
                    println!("[Analyzer] First PCM bytes received ({} bytes).", count);
                    logged_first_bytes = true;
                }
                let read_at = Instant::now();
                let pcm_read_at_ms = SystemTime::now().duration_since(UNIX_EPOCH).ok()
                    .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok());
                pending.extend_from_slice(&chunk[..count]);
                while pending.len() >= window_bytes {
                    let mut frame = calculate_levels(&pending[..window_bytes]);
                    frame.spectrum = spectrum_analyzer.analyze_pcm(&pending[..window_bytes]);
                    frame.pcm_read_at_ms = pcm_read_at_ms;
                    pending.drain(..window_bytes);
                    let behind = Duration::from_micros(pending.len() as u64 * 1_000_000 / BYTES_PER_SECOND);
                    waiting.push(frame, read_at, behind, &delay);
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => {
                eprintln!(
                    "[Analyzer] Failed to read PCM from FIFO: {}",
                    crate::diagnostics::error_summary(&error)
                );
                reader_stop.store(true, Ordering::Release);
                controller_stop.store(true, Ordering::Release);
                if let Err(disable_error) = set_output_disabled(&socket_path, &instance) {
                    eprintln!(
                        "[Analyzer] Failed to disable output after read error: {}",
                        crate::diagnostics::error_summary(&disable_error)
                    );
                }
                emit_status(&app, &owner, false, Some("reader_error"));
                break;
            }
        }
    }
}

fn calculate_levels(bytes: &[u8]) -> AudioLevelFrame {
    let mut sum_squares = [0.0_f64; 2];
    let mut peaks = [0.0_f32; 2];
    let mut counts = [0_usize; 2];
    for (index, sample) in bytes.chunks_exact(2).enumerate() {
        let channel = index % 2;
        let value = i16::from_le_bytes([sample[0], sample[1]]) as f32 / 32768.0;
        let magnitude = value.abs().min(1.0);
        sum_squares[channel] += f64::from(value) * f64::from(value);
        peaks[channel] = peaks[channel].max(magnitude);
        counts[channel] += 1;
    }
    let rms = |channel: usize| {
        if counts[channel] == 0 {
            0.0
        } else {
            (sum_squares[channel] / counts[channel] as f64)
                .sqrt()
                .min(1.0) as f32
        }
    };
    AudioLevelFrame {
        left_rms: rms(0),
        right_rms: rms(1),
        left_peak: peaks[0],
        right_peak: peaks[1],
        spectrum: Vec::new(),
        pcm_read_at_ms: None,
    }
}

fn monitor_player(
    socket_path: String,
    stop: Arc<AtomicBool>,
    app: AppHandle,
    owner: AnalyzerOwner,
    instance: Arc<MpdIdentity>,
    mut timeline: Timeline,
) {
    let mut needs_reconcile = false;
    while !stop.load(Ordering::Acquire) && instance.permits(false) {
        if timeline.realign_due() {
            match realign_drawing(&socket_path, &stop, &instance, &mut timeline) {
                Ok(()) => crate::diagnostics::now_playing_auxiliary("realigned"),
                Err(error) => eprintln!("[Analyzer] Drawing could not be realigned: {}", crate::diagnostics::error_summary(&error)),
            }
            needs_reconcile = true;
        }
        if needs_reconcile {
            match reconcile_output(&socket_path, &app, &stop, &owner, &instance, &mut timeline) {
                Ok(()) => needs_reconcile = false,
                Err(_) => {
                    emit_status(&app, &owner, false, Some("mpd_unavailable"));
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
            }
        }
        match wait_for_analyzer_change(&socket_path, &instance, &mut timeline) {
            Ok(Some(change)) => {
                if change == AnalyzerChange::Player {
                    crate::diagnostics::now_playing_seek_controller(&owner.host, owner.generation);
                }
                if !stop.load(Ordering::Acquire) {
                    if let Err(error) = reconcile_output(&socket_path, &app, &stop, &owner, &instance, &mut timeline) {
                        eprintln!(
                            "[Analyzer] Failed to reevaluate current track: {}",
                            crate::diagnostics::error_summary(&error)
                        );
                        emit_status(&app, &owner, false, Some("reconcile_failed"));
                    }
                }
            }
            Ok(None) => {}
            Err(_) => {
                emit_status(&app, &owner, false, Some("mpd_unavailable"));
                needs_reconcile = true;
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
    if !stop.load(Ordering::Acquire) {
        emit_status(&app, &owner, false, Some("mpd_unavailable"));
    }
}

fn reconcile_output(
    socket_path: &str,
    app: &AppHandle,
    stop: &AtomicBool,
    owner: &AnalyzerOwner,
    instance: &MpdIdentity,
    timeline: &mut Timeline,
) -> Result<(), String> {
    let reason = reconcile_drawing(socket_path, stop, instance, timeline)?;
    emit_status(app, owner, reason.is_none(), reason);
    Ok(())
}

/// Switches only the drawing output off and waits until the real output is full
/// again; the reconciliation that follows switches it back on. The real output
/// is never commanded. See `draw_delay` for why.
fn realign_drawing(
    socket_path: &str,
    stop: &AtomicBool,
    instance: &MpdIdentity,
    timeline: &mut Timeline,
) -> Result<(), String> {
    let mut connection = AnalyzerConnection::open(socket_path, instance, false)?;
    let deadline = Instant::now() + REALIGN_LIMIT;
    // Even if this fails, the same start must not ask for another round.
    timeline.align();
    ensure_auxiliary_output(false, stop, &mut |command| connection.send(command))?;
    loop {
        timeline.follow("status", &connection.send("status")?);
        if stop.load(Ordering::Acquire) || !timeline.playing() || timeline.filled() || Instant::now() >= deadline {
            timeline.align();
            return Ok(());
        }
        thread::sleep(REALIGN_POLL);
    }
}

fn reconcile_drawing(
    socket_path: &str,
    stop: &AtomicBool,
    instance: &MpdIdentity,
    timeline: &mut Timeline,
) -> Result<Option<&'static str>, String> {
    let mut connection = AnalyzerConnection::open(socket_path, instance, false)?;
    let mut disable_attempted = false;
    let reason = match reconcile_output_with_io(stop, &mut |command| {
        if !connection.poisoned && command.starts_with("disableoutput ") {
            disable_attempted = true;
        }
        let answer = connection.send(command);
        if let Ok(lines) = &answer { timeline.follow(command, lines); }
        answer
    }) {
        Ok(reason) => reason,
        Err(error) if connection.poisoned && !disable_attempted => {
            // The prior stream may still contain an incomplete response. Never
            // interpret that response as acknowledgment of a cleanup command.
            drop(connection);
            return Err(match set_output_disabled(socket_path, instance) {
                Ok(()) => error,
                Err(cleanup) => format!("{error}; cleanup do analyzer: {cleanup}"),
            });
        }
        Err(error) => return Err(error),
    };
    instance.validate(false)?;
    Ok(reason)
}

// A player event includes seek, pause and tags. Re-read compatibility on every
// event, but change only an auxiliary output whose actual state is incorrect.
fn reconcile_output_with_io(
    stop: &AtomicBool,
    send: &mut impl FnMut(&str) -> Result<Vec<String>, String>,
) -> Result<Option<&'static str>, String> {
    let assessment = (|| {
        if stop.load(Ordering::Acquire) {
            Ok((Some("stopped"), false))
        } else {
            let status = send("status")?;
            let song = send("currentsong")?;
            // The active MPD output, not a UI preference or file extension,
            // establishes Shared. A literal DoP stream remains unsupported.
            let shared_dsd = dsd_or_dop_reason(&status, &song).is_some()
                && !reports_dop(&status, &song)
                && shared_pcm_outputs(&send("outputs")?);
            Ok((playback_incompatibility(&status, &song, shared_dsd), shared_dsd))
        }
    })();
    let (mut reason, shared_dsd) = assessment.map_err(|error| disable_after_failure(error, stop, send))?;
    if let Err(error) = ensure_auxiliary_output_with_policy(reason.is_none(), shared_dsd, stop, send) {
        return Err(if reason.is_none() {
            disable_after_failure(error, stop, send)
        } else {
            error // Do not retry a refused disable or obscure its failure.
        });
    }
    if stop.load(Ordering::Acquire) && reason.is_none() {
        // Covers stop/reader failure arriving while enable's ACK is in flight.
        // The old controller is joined before any new owner starts.
        ensure_auxiliary_output(false, stop, send)?;
        reason = Some("stopped");
    }
    Ok(reason)
}

fn disable_after_failure(
    error: String,
    stop: &AtomicBool,
    send: &mut impl FnMut(&str) -> Result<Vec<String>, String>,
) -> String {
    // Fail closed after failed reads/enable, while preserving the original
    // failure. This is a disable, never another attempt to enable or seek.
    match ensure_auxiliary_output(false, stop, send) {
        Ok(()) => error,
        Err(cleanup) => format!("{}; falha ao desativar analyzer: {}", error, cleanup),
    }
}

fn ensure_auxiliary_output(
    requested: bool,
    stop: &AtomicBool,
    send: &mut impl FnMut(&str) -> Result<Vec<String>, String>,
) -> Result<(), String> {
    ensure_auxiliary_output_with_policy(requested, false, stop, send)
}

fn ensure_auxiliary_output_with_policy(
    requested: bool,
    shared_dsd: bool,
    stop: &AtomicBool,
    send: &mut impl FnMut(&str) -> Result<Vec<String>, String>,
) -> Result<(), String> {
    let name = crate::supervisor::MpdSupervisor::ANALYZER_OUTPUT_NAME;
    let outputs = send("outputs")?;
    let (id, actual) = auxiliary_output_state(&outputs, name)?;
    let desired = requested && !stop.load(Ordering::Acquire);
    if desired && shared_dsd && !shared_pcm_outputs(&outputs) {
        return Err("Saída Shared do analyzer mudou antes da confirmação.".into());
    }
    if actual == desired {
        return Ok(());
    }
    crate::diagnostics::now_playing_auxiliary(if desired {
        "enable_begin"
    } else {
        "disable_begin"
    });
    let result = send(&format!(
        "{} {}",
        if desired {
            "enableoutput"
        } else {
            "disableoutput"
        },
        id
    ));
    crate::diagnostics::now_playing_auxiliary(match (desired, result.is_ok()) {
        (true, true) => "enable_accepted",
        (true, false) => "enable_failed",
        (false, true) => "disable_accepted",
        (false, false) => "disable_failed",
    });
    result?;
    let outputs = send("outputs")?;
    let (_, confirmed) = auxiliary_output_state(&outputs, name)?;
    if desired && shared_dsd && !shared_pcm_outputs(&outputs) {
        return Err("Saída Shared do analyzer mudou durante a confirmação.".into());
    }
    if confirmed != desired && !(desired && !confirmed && stop.load(Ordering::Acquire)) {
        return Err("Estado da saída auxiliar não confirmou a transição aceita pelo MPD.".into());
    }
    Ok(())
}

fn auxiliary_output_state(lines: &[String], name: &str) -> Result<(u32, bool), String> {
    let mut matches = lines
        .split(|line| line.starts_with("outputid: "))
        .skip(1)
        .zip(
            lines
                .iter()
                .filter_map(|line| line.strip_prefix("outputid: ")),
        )
        .filter(|(block, _)| {
            block
                .iter()
                .any(|line| line.strip_prefix("outputname: ") == Some(name))
        });
    let (block, id) = matches.next().ok_or("Saída auxiliar MPD não encontrada.")?;
    if matches.next().is_some() {
        return Err("Identidade da saída auxiliar MPD ambígua.".into());
    }
    let id = id
        .parse()
        .map_err(|_| "Identificador inválido da saída auxiliar MPD.")?;
    if block
        .iter()
        .filter(|line| line.starts_with("outputname: "))
        .count()
        != 1
        || lines
            .iter()
            .filter_map(|line| line.strip_prefix("outputid: "))
            .filter(|value| value.parse::<u32>().ok() == Some(id))
            .count()
            != 1
    {
        return Err("Identidade da saída auxiliar MPD ambígua.".into());
    }
    let mut states = block
        .iter()
        .filter_map(|line| line.strip_prefix("outputenabled: "));
    let enabled = match states.next() {
        Some("0") => false,
        Some("1") => true,
        _ => return Err("Estado da saída auxiliar MPD ausente ou inválido.".into()),
    };
    if states.next().is_some() {
        return Err("Estado da saída auxiliar MPD ambíguo.".into());
    }
    Ok((id, enabled))
}

fn emit_status(app: &AppHandle, owner: &AnalyzerOwner, available: bool, reason: Option<&str>) {
    if let Some(window) = app.get_webview_window(&owner.host) {
        let status = AnalyzerStatus {
            available,
            reason: reason.map(str::to_string),
        };
        if let Err(error) = window.emit(
            STATUS_EVENT,
            AnalyzerEnvelope {
                owner: owner.clone(),
                data: status,
            },
        ) {
            eprintln!(
                "[Analyzer] Failed to emit status to window '{}': {}",
                owner.host,
                crate::diagnostics::error_summary(&error)
            );
        }
    } else {
        eprintln!(
            "[Analyzer] Window '{}' is absent; status available={} reason={:?} was not emitted.",
            owner.host, available, reason
        );
    }
}

fn analyzer_failed(app: &AppHandle, owner: &AnalyzerOwner, reason: &str, error: &str) {
    eprintln!(
        "[Analyzer] Analyzer inactive: reason={}: {}",
        reason,
        crate::diagnostics::error_summary(&error)
    );
    emit_status(app, owner, false, Some(reason));
}

fn unique_value<'a>(lines: &'a [String], prefix: &str) -> Option<&'a str> {
    let mut values = lines.iter().filter_map(|line| line.strip_prefix(prefix));
    let value = values.next()?;
    (values.next().is_none() && !value.is_empty()).then_some(value)
}

fn playback_incompatibility(status: &[String], song: &[String], shared_dsd: bool) -> Option<&'static str> {
    if let Some(reason) = dsd_or_dop_reason(status, song) {
        if !shared_dsd { return Some(reason); }
    }
    if unique_value(status, "state: ") == Some("stop") {
        return Some("stopped");
    }
    // Do not mistake missing/contradictory metadata for evidence of PCM. IDs
    // also detect a real track change between the two separate MPD queries.
    let status_id = unique_value(status, "songid: ").and_then(|id| id.parse::<u32>().ok());
    let song_id = unique_value(song, "Id: ").and_then(|id| id.parse::<u32>().ok());
    if !matches!(unique_value(status, "state: "), Some("play" | "pause"))
        || status_id.is_none()
        || status_id != song_id
        || unique_value(song, "file: ").is_none()
        || status.iter().any(|line| line.starts_with("error: "))
        || !unique_value(status, "audio: ").is_some_and(|format|
            is_pcm_format(format) || (shared_dsd && is_dsd_format(format)))
    {
        return Some("reconcile_failed");
    }
    None
}

fn is_pcm_format(value: &str) -> bool {
    let fields: Vec<_> = value.split(':').collect();
    fields.len() == 3
        && fields[0].parse::<u32>().is_ok_and(|rate| rate > 0)
        && matches!(fields[1], "8" | "16" | "24" | "32" | "f")
        && fields[2].parse::<u8>().is_ok_and(|channels| channels > 0)
}

// Only a supervisor-owned shared PCM route plus the analyzer FIFO is accepted.
// Shared without EQ uses the named ALSA output; Shared with EQ uses the
// supervisor's private CamillaDSP FIFO. Unknown, disabled, duplicate or extra
// outputs cannot grant permission to analyze DSD.
fn shared_pcm_outputs(lines: &[String]) -> bool {
    let auxiliary = crate::supervisor::MpdSupervisor::ANALYZER_OUTPUT_NAME;
    let blocks: Vec<_> = lines
        .split(|line| line.starts_with("outputid: "))
        .skip(1)
        .collect();
    if blocks.len() != 2 || lines.iter().filter(|line| line.starts_with("outputid: ")).count() != 2 {
        return false;
    }
    // MPD's outputid line is the separator passed to `split`, so collect IDs
    // from the original response and pair them with their corresponding blocks.
    let Some(ids) = lines
        .iter()
        .filter_map(|line| line.strip_prefix("outputid: "))
        .map(|id| id.parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    if ids[0] == ids[1] {
        return false;
    }
    let Ok((aux_id, _)) = auxiliary_output_state(lines, auxiliary) else { return false; };
    let Some(aux_index) = blocks.iter().position(|block| unique_value(block, "outputname: ") == Some(auxiliary)) else {
        return false;
    };
    if ids[aux_index] != aux_id { return false; }
    let aux_block = blocks[aux_index];
    if unique_value(aux_block, "outputname: ") != Some(auxiliary)
        || unique_value(aux_block, "plugin: ") != Some("fifo")
    {
        return false;
    }

    let Some(primary_index) = (0..blocks.len()).find(|index| *index != aux_index) else {
        return false;
    };
    let primary = blocks[primary_index];
    let primary_name = unique_value(primary, "outputname: ");
    let expected_plugin = match primary_name {
        Some("Sonante Shared") => "alsa",
        // This output is generated only for the Shared route and feeds the
        // private CamillaDSP runtime. Its fixed PCM FIFO is a valid source for
        // the separate analyzer output even though no ALSA output is active.
        Some(name) if name == crate::supervisor::MpdSupervisor::SHARED_EQ_OUTPUT_NAME => "fifo",
        _ => return false,
    };
    unique_value(primary, "plugin: ") == Some(expected_plugin)
        && unique_value(primary, "outputenabled: ") == Some("1")
        && ids[primary_index] != aux_id
}

fn is_dsd_format(value: &str) -> bool {
    let fields: Vec<_> = value.split(':').collect();
    let channels = |value: &str| value.parse::<u8>().is_ok_and(|n| n > 0);
    match fields.as_slice() {
        [level, ch] => level.strip_prefix("dsd").is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 0)) && channels(ch),
        [rate, "dsd", ch] => rate.parse::<u32>().is_ok_and(|n| n > 0) && channels(ch),
        _ => false,
    }
}

fn reports_dop(status: &[String], song: &[String]) -> bool {
    status.iter().filter_map(|line| line.strip_prefix("audio: "))
        .chain(song.iter().filter_map(|line| line.strip_prefix("Format: ")))
        .any(|format| format.to_ascii_lowercase().contains("dop"))
}

fn dsd_or_dop_reason(status: &[String], current_song: &[String]) -> Option<&'static str> {
    let format_is_dsd = status
        .iter()
        .any(|line| line.strip_prefix("audio: ").is_some_and(is_dsd_or_dop))
        || current_song
            .iter()
            .any(|line| line.strip_prefix("Format: ").is_some_and(is_dsd_or_dop));
    let file_is_dsd = current_song.iter().any(|line| {
        line.strip_prefix("file: ").is_some_and(|value| {
            let clean = value.split(['?', '#']).next().unwrap_or(value);
            matches!(
                clean
                    .rsplit('.')
                    .next()
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("dsf" | "dff" | "dsd")
            )
        })
    });
    if format_is_dsd {
        Some("current_audio_format_is_dsd")
    } else if file_is_dsd {
        Some("current_file_is_dsd")
    } else {
        None
    }
}

fn is_dsd_or_dop(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    value.contains("dsd") || value.contains("dop")
}

#[derive(Debug, PartialEq, Eq)]
enum AnalyzerChange {
    Player,
    Output,
}

fn analyzer_change(lines: &[String]) -> Option<AnalyzerChange> {
    if lines.iter().any(|line| line == "changed: player") {
        Some(AnalyzerChange::Player)
    } else if lines.iter().any(|line| line == "changed: output") {
        Some(AnalyzerChange::Output)
    } else {
        None
    }
}

fn wait_for_analyzer_change(socket_path: &str, instance: &MpdIdentity, timeline: &mut Timeline) -> Result<Option<AnalyzerChange>, String> {
    let mut connection = AnalyzerConnection::open(socket_path, instance, false)?;
    // A seek between two waits is not announced to this new connection.
    timeline.follow("status", &connection.send("status")?);
    if timeline.realign_due() { return Ok(None); }
    let response = connection.send("idle player output");
    match response {
        Ok(lines) => Ok(analyzer_change(&lines)),
        Err(error) if error.contains("temporariamente indisponível") => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn set_output_disabled(socket_path: &str, instance: &MpdIdentity) -> Result<(), String> {
    if !instance.permits(true) { return Ok(()); }
    let mut connection = AnalyzerConnection::open(socket_path, instance, true)?;
    ensure_auxiliary_output(false, &AtomicBool::new(true), &mut |command| connection.send(command))
}

#[cfg(test)]
fn find_output_id(lines: &[String], target_name: &str) -> Option<u32> {
    let mut id = None;
    for line in lines {
        if let Some(value) = line.strip_prefix("outputid: ") {
            id = value.parse().ok();
        } else if line.strip_prefix("outputname: ") == Some(target_name) {
            return id;
        }
    }
    None
}

struct AnalyzerConnection<'a> {
    reader: BufReader<UnixStream>,
    instance: &'a MpdIdentity,
    cleanup: bool,
    poisoned: bool,
}

impl<'a> AnalyzerConnection<'a> {
    fn open(socket_path: &str, instance: &'a MpdIdentity, cleanup: bool) -> Result<Self, String> {
        instance.validate(cleanup)?;
        let timeout = Duration::from_millis(500);
        let stream = crate::signal_processing::connect(Path::new(socket_path), instance.pid, Instant::now() + timeout)
            .map_err(|_| "Analyzer: peer MPD incompatível ou indisponível.")?;
        instance.validate(cleanup)?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| format!("Falha ao configurar timeout do analyzer: {}", error))?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|error| format!("Falha ao configurar timeout do analyzer: {}", error))?;
        let mut reader = BufReader::new(stream);
        let mut greeting = String::new();
        reader
            .read_line(&mut greeting)
            .map_err(|error| format!("Falha no handshake MPD do analyzer: {}", error))?;
        if !greeting.starts_with("OK MPD ") {
            return Err("Handshake MPD inválido no analyzer.".to_string());
        }
        Ok(Self { reader, instance, cleanup, poisoned: false })
    }

    fn send(&mut self, command: &str) -> Result<Vec<String>, String> {
        if self.poisoned { return Err("Analyzer: conexão MPD indeterminada.".into()); }
        let result = self.exchange(command);
        if result.as_ref().is_err_and(|error| !error.starts_with("MPD recusou comando")) {
            self.poisoned = true;
        }
        result
    }

    fn exchange(&mut self, command: &str) -> Result<Vec<String>, String> {
        self.instance.validate(self.cleanup)?;
        if self.cleanup && command != "outputs" && !command.strip_prefix("disableoutput ")
            .is_some_and(|id| id.parse::<u32>().is_ok()) {
            return Err("Analyzer: comando proibido durante cleanup.".into());
        }
        let stream = self.reader.get_mut();
        stream
            .write_all(format!("{}\n", command).as_bytes())
            .map_err(|error| format!("Falha ao enviar comando do analyzer: {}", error))?;
        stream
            .flush()
            .map_err(|error| format!("Falha ao concluir comando do analyzer: {}", error))?;

        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => return Err("EOF antes da confirmação MPD do analyzer.".to_string()),
                Ok(_) => {}
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return Err("Resposta MPD do analyzer temporariamente indisponível.".to_string())
                }
                Err(error) => return Err(format!("Falha ao ler resposta MPD do analyzer: {}", error)),
            }
            let line = line.trim_end_matches(['\r', '\n']).to_string();
            if line == "OK" {
                self.instance.validate(self.cleanup)?;
                return Ok(lines);
            }
            if line.starts_with("ACK") {
                return Err(format!("MPD recusou comando do analyzer: {}", line));
            }
            lines.push(line);
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn bound_output_transaction_ignores_socket_replacement() {
        use std::os::unix::net::UnixListener;

        for replace_after in [0, 1] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("mpd.sock");
            let original = UnixListener::bind(&path).unwrap();
            let replacement_path = path.clone();
            let server = thread::spawn(move || {
                let (stream, _) = original.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut stream = BufReader::new(stream);
                stream.get_mut().write_all(b"OK MPD 0.24.0\n").unwrap();
                let mut replacement = None;
                for (index, (command, response)) in [
                    ("outputs", "outputid: 12\noutputname: Sonante Analyzer\noutputenabled: 1\nOK\n"),
                    ("disableoutput 12", "OK\n"),
                    ("outputs", "outputid: 12\noutputname: Sonante Analyzer\noutputenabled: 0\nOK\n"),
                ].into_iter().enumerate() {
                    let mut line = String::new();
                    stream.read_line(&mut line).unwrap();
                    assert_eq!(line.trim_end(), command);
                    if index == replace_after {
                        fs::remove_file(&replacement_path).unwrap();
                        replacement = Some(UnixListener::bind(&replacement_path).unwrap());
                    }
                    stream.get_mut().write_all(response.as_bytes()).unwrap();
                }
                let replacement = replacement.unwrap();
                replacement.set_nonblocking(true).unwrap();
                assert_eq!(replacement.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
            });
            let identity = MpdIdentity::new(std::process::id(), None).unwrap();
            if replace_after == 1 { identity.retire(); }
            set_output_disabled(path.to_str().unwrap(), &identity).unwrap();
            server.join().unwrap();
        }
    }

    #[test]
    fn retired_capture_cannot_write_and_retains_limited_cleanup_identity() {
        use std::os::unix::net::UnixListener;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("mpd.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut stream = BufReader::new(stream);
            stream.get_mut().write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut command = String::new();
            stream.read_line(&mut command).unwrap();
            assert!(command.is_empty(), "Retired capture wrote {command}");
        });
        let identity = MpdIdentity::new(std::process::id(), None).unwrap();
        let mut connection = AnalyzerConnection::open(path.to_str().unwrap(), &identity, false).unwrap();
        identity.retire();
        assert!(connection.send("enableoutput 12").is_err());
        assert!(identity.permits(true));
        drop(connection);
        server.join().unwrap();
    }

    #[test]
    fn invalidation_during_ack_does_not_confirm_retired_work() {
        use std::os::unix::net::UnixListener;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("mpd.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let identity = MpdIdentity::new(std::process::id(), None).unwrap();
        let server_identity = identity.clone();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut stream = BufReader::new(stream);
            stream.get_mut().write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut command = String::new();
            stream.read_line(&mut command).unwrap();
            assert_eq!(command, "enableoutput 12\n");
            server_identity.retire();
            stream.get_mut().write_all(b"OK\n").unwrap();
            command.clear();
            stream.read_line(&mut command).unwrap();
            assert!(command.is_empty());
        });
        let mut connection = AnalyzerConnection::open(path.to_str().unwrap(), &identity, false).unwrap();
        assert!(connection.send("enableoutput 12").unwrap_err().contains("retirada"));
        drop(connection);
        server.join().unwrap();
    }

    #[test]
    fn retired_cleanup_does_not_write_to_different_peer() {
        use std::os::unix::net::UnixListener;
        use std::process::Command;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("mpd.sock");
        let replacement = UnixListener::bind(&path).unwrap();
        // A is alive, but B (the test process) owns the listening socket.
        let mut original = Command::new("sleep").arg("10").spawn().unwrap();
        let result = (|| {
            let identity = MpdIdentity::new(original.id(), None)?;
            identity.retire();
            set_output_disabled(path.to_str().unwrap(), &identity)
        })();
        let _ = original.kill();
        original.wait().unwrap();
        assert!(result.unwrap_err().contains("peer MPD incompatível"));
        replacement.set_nonblocking(true).unwrap();
        let (mut stream, _) = replacement.accept().unwrap();
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    }

    static NEXT_FIFO_TEST_ID: AtomicU64 = AtomicU64::new(0);

    struct ReconcileIo {
        status: Vec<String>,
        song: Vec<String>,
        enabled: bool,
        commands: Vec<String>,
        fail: Option<&'static str>,
        ignore_enable: bool,
        primary_shared: bool,
        primary_shared_eq: bool,
    }

    impl ReconcileIo {
        fn pcm(enabled: bool) -> Self {
            Self {
                status: vec![
                    "state: play".into(),
                    "songid: 42".into(),
                    "song: 0".into(),
                    "audio: 44100:16:2".into(),
                    "elapsed: 192.976".into(),
                    "duration: 445.215".into(),
                ],
                song: vec!["file: fixture/track.flac".into(), "Id: 42".into()],
                enabled,
                commands: Vec::new(),
                fail: None,
                ignore_enable: false,
                primary_shared: false,
                primary_shared_eq: false,
            }
        }

        fn send(&mut self, command: &str) -> Result<Vec<String>, String> {
            self.commands.push(command.into());
            if self.fail == Some(command) {
                self.fail = None;
                return Err("ACK [5@0] {fixture} injected failure".into());
            }
            match command {
                "status" => Ok(self.status.clone()),
                "currentsong" => Ok(self.song.clone()),
                "outputs" => Ok(vec![
                    "outputid: 7".into(),
                    format!("outputname: {}", if self.primary_shared_eq { "Sonante Shared EQ" } else if self.primary_shared { "Sonante Shared" } else { "Sonante Output" }),
                    if self.primary_shared_eq { "plugin: fifo".into() } else { "plugin: alsa".into() },
                    "outputenabled: 1".into(),
                    "outputid: 12".into(),
                    "outputname: Sonante Analyzer".into(),
                    "plugin: fifo".into(),
                    format!("outputenabled: {}", u8::from(self.enabled)),
                ]),
                "enableoutput 12" => {
                    self.enabled = !self.ignore_enable;
                    Ok(vec![])
                }
                "disableoutput 12" => {
                    self.enabled = false;
                    Ok(vec![])
                }
                other => panic!("Unexpected transport or primary-output command: {other}"),
            }
        }

        fn reconcile(&mut self, stop: &AtomicBool) -> Result<Option<&'static str>, String> {
            reconcile_output_with_io(stop, &mut |command| self.send(command))
        }

        fn transitions(&self) -> Vec<&str> {
            self.commands
                .iter()
                .filter(|command| command.ends_with("output 12"))
                .map(String::as_str)
                .collect()
        }
    }

    #[test]
    fn shared_dsd_enables_only_auxiliary_pcm_and_direct_dop_remain_blocked() {
        let stop=AtomicBool::new(false);
        for format in ["dsd64:2", "dsd128:2", "dsd256:2", "352800:dsd:2", "48000:24:2"] {
            let mut io=ReconcileIo::pcm(false);io.primary_shared=true;
            io.status[3]=format!("audio: {format}");io.song[0]="file: fixture/tone.dsf".into();
            assert_eq!(io.reconcile(&stop).unwrap(),None,"{format}");
            for state in ["pause","play","pause","play"] {
                io.status[0]=format!("state: {state}");assert_eq!(io.reconcile(&stop).unwrap(),None);
            }
            assert_eq!(io.transitions(),["enableoutput 12"]);
            io.primary_shared=false;
            assert!(io.reconcile(&stop).unwrap().is_some());assert!(!io.enabled);
            io.primary_shared=true;assert_eq!(io.reconcile(&stop).unwrap(),None);
            io.song.push("Format: DoP:2".into());
            assert_eq!(io.reconcile(&stop).unwrap(),Some("current_audio_format_is_dsd"));
            assert!(!io.enabled);
            assert_eq!(io.transitions(),["enableoutput 12","disableoutput 12","enableoutput 12","disableoutput 12"]);
        }
    }

    #[test]
    fn shared_eq_dsd_with_pcm_output_enables_only_analyzer_fifo() {
        let stop = AtomicBool::new(false);
        let mut io = ReconcileIo::pcm(false);
        io.primary_shared_eq = true;
        io.status[3] = "audio: 48000:24:2".into();
        io.song[0] = "file: fixture/tone.dsf".into();
        let outputs = io.send("outputs").unwrap();
        assert!(shared_pcm_outputs(&outputs), "{outputs:?}");

        assert_eq!(io.reconcile(&stop).unwrap(), None);
        assert!(io.enabled);
        assert_eq!(io.transitions(), ["enableoutput 12"]);

        // The same DSF over an unselected, wrong, or ambiguous primary route
        // remains rejected; only the supervisor's recognized Shared/EQ FIFO
        // paired with the analyzer output can authorize PCM observation.
        io.primary_shared_eq = false;
        assert_eq!(io.reconcile(&stop).unwrap(), Some("current_file_is_dsd"));
        assert!(!io.enabled);
        assert_eq!(io.transitions(), ["enableoutput 12", "disableoutput 12"]);
    }

    #[test]
    fn shared_dsd_still_requires_consistent_track_and_valid_audio_metadata() {
        let stop=AtomicBool::new(false);
        for format in ["", "dsdsecret:2", "dsd64:0", "dsd64:2:1", "0:dsd:2", "352800:dsd:0"] {
            let mut io=ReconcileIo::pcm(true);io.primary_shared=true;
            io.status[3]=format!("audio: {format}");io.song[0]="file: fixture/tone.dsf".into();
            assert_eq!(io.reconcile(&stop).unwrap(),Some("reconcile_failed"));assert!(!io.enabled);
        }
        let mut io=ReconcileIo::pcm(true);io.primary_shared=true;io.status[3]="audio: dsd64:2".into();
        io.song[1]="Id: 43".into();assert_eq!(io.reconcile(&stop).unwrap(),Some("reconcile_failed"));assert!(!io.enabled);
    }

    #[test]
    fn shared_dsd_permission_rejects_ambiguous_or_non_shared_outputs() {
        let mut io=ReconcileIo::pcm(false);io.primary_shared=true;
        let outputs=io.send("outputs").unwrap();assert!(shared_pcm_outputs(&outputs));
        for (old,new) in [("Sonante Shared","Sonante Output"),("outputenabled: 1","outputenabled: 0"),
            ("plugin: alsa","plugin: null"),("plugin: fifo","plugin: alsa"),("outputid: 7","outputid: 12")] {
            let bad:Vec<_>=outputs.iter().map(|line|line.replace(old,new)).collect();assert!(!shared_pcm_outputs(&bad),"{old} -> {new}");
        }
        let mut bad=outputs.clone();bad.extend(outputs[..4].iter().cloned());assert!(!shared_pcm_outputs(&bad));
        let mut bad=outputs.clone();bad.push("outputenabled: 1".into());assert!(!shared_pcm_outputs(&bad));
        let mut bad=outputs.clone();bad.push("plugin: fifo".into());assert!(!shared_pcm_outputs(&bad));
        assert!(!shared_pcm_outputs(&[]));

        let mut eq=ReconcileIo::pcm(false);eq.primary_shared_eq=true;
        let eq_outputs=eq.send("outputs").unwrap();assert!(shared_pcm_outputs(&eq_outputs));
        for (old,new) in [("Sonante Shared EQ","Sonante Output"),("outputenabled: 1","outputenabled: 0"),
            ("plugin: fifo","plugin: alsa")] {
            let bad:Vec<_>=eq_outputs.iter().map(|line|line.replacen(old,new,1)).collect();
            assert!(!shared_pcm_outputs(&bad),"EQ topology {old} -> {new}");
        }
        let mut bad=eq_outputs.clone();bad.extend(eq_outputs[..4].iter().cloned());
        assert!(!shared_pcm_outputs(&bad));
    }

    #[test]
    fn shared_dsd_route_change_during_enable_fails_closed_without_primary_commands() {
        let stop=AtomicBool::new(false);
        for change_at in [2,3] {
            let mut io=ReconcileIo::pcm(false);io.primary_shared=true;io.status[3]="audio: dsd128:2".into();
            let mut reads=0;
            let result=reconcile_output_with_io(&stop,&mut |command|{
                if command=="outputs" { reads+=1;if reads==change_at { io.primary_shared=false; } }
                io.send(command)
            });
            assert!(result.is_err());assert!(!io.enabled);
            assert!(!io.commands.iter().any(|c|c=="enableoutput 7"||c=="disableoutput 7"));
        }
    }

    #[test]
    fn observed_seek_events_and_frozen_tail_do_not_cycle_compatible_auxiliary_output() {
        let stop = AtomicBool::new(false);
        let mut io = ReconcileIo::pcm(false);
        assert_eq!(io.reconcile(&stop).unwrap(), None);
        // Seek 1 occurred before analyzer reservation. These are the received
        // seek 2-5 samples, with synthetic PCM format/IDs (absent from that log).
        // Repeated player events deliberately include pause-recovery/tag events.
        // They test output reconciliation, not audible or sustained progress.
        for samples in [
            &[198.982, 198.982, 199.788, 200.103, 200.847, 201.853][..],
            &[35.073, 35.157, 35.482][..],
            &[97.573, 97.657, 97.982, 97.982][..],
            &[210.573, 210.657, 210.982, 210.982][..],
        ] {
            for elapsed in samples {
                io.status[4] = format!("elapsed: {elapsed:.3}");
                let snapshot = (io.status.clone(), io.song.clone());
                assert_eq!(
                    analyzer_change(&["changed: player".into()]),
                    Some(AnalyzerChange::Player)
                );
                assert_eq!(io.reconcile(&stop).unwrap(), None);
                assert_eq!((io.status.clone(), io.song.clone()), snapshot);
            }
        }
        assert!(io.enabled);
        assert_eq!(io.status[4], "elapsed: 210.982");
        assert_eq!(io.transitions(), ["enableoutput 12"]);
    }

    /// The production loop without the window; the closing test of docs/VU-ESPECTRO-0.9.3.md.
    #[test]
    #[ignore = "needs an MPD on a silent sink in SONANTE_TEST_MPD_SOCKET, _PID and SONANTE_TEST_FIFO"]
    fn keeps_a_real_engine_drawing() {
        let value = |name: &str| std::env::var(name).unwrap();
        let (socket, stop) = (value("SONANTE_TEST_MPD_SOCKET"), AtomicBool::new(false));
        let instance = MpdIdentity::new(value("SONANTE_TEST_MPD_PID").parse().unwrap(),
            Some(Path::new(&value("SONANTE_TEST_FIFO")))).unwrap();
        let mut timeline = Timeline::new(DrawDelay::default(), 0);
        // The test controls playback; it says each command here, as Sonante does by itself.
        thread::spawn(|| for command in std::io::stdin().lines().map_while(Result::ok) { crate::draw_delay::command_accepted(&command) });
        println!("[Test] START {:?}", reconcile_drawing(&socket, &stop, &instance, &mut timeline));
        loop {
            if timeline.realign_due() {
                let started = Instant::now();
                println!("[Test] REALIGN {:?} {} ms", realign_drawing(&socket, &stop, &instance, &mut timeline), started.elapsed().as_millis());
                if reconcile_drawing(&socket, &stop, &instance, &mut timeline).is_err() { break }
            }
            match wait_for_analyzer_change(&socket, &instance, &mut timeline) {
                Ok(Some(_)) => {
                    if reconcile_drawing(&socket, &stop, &instance, &mut timeline).is_err() { break }
                }
                Ok(None) => {}
                Err(_) => break,
            }
        }
    }

    #[test]
    fn pause_resume_tags_and_new_compatible_pcm_do_not_cycle_output() {
        let stop = AtomicBool::new(false);
        let mut io = ReconcileIo::pcm(true);
        for state in ["pause", "play", "pause", "play"] {
            io.status[0] = format!("state: {state}");
            assert_eq!(io.reconcile(&stop).unwrap(), None);
        }
        io.song.push("Title: synthetic changed tag".into());
        assert_eq!(io.reconcile(&stop).unwrap(), None);
        io.status[1] = "songid: 43".into();
        io.status[3] = "audio: 192000:24:2".into();
        io.song = vec![
            "file: https://fixture.invalid/stream".into(),
            "Id: 43".into(),
        ];
        assert_eq!(io.reconcile(&stop).unwrap(), None);
        assert!(io.transitions().is_empty());
    }

    #[test]
    fn real_pcm_dsd_dop_and_stopped_changes_apply_only_needed_transitions() {
        let stop = AtomicBool::new(false);
        let mut io = ReconcileIo::pcm(true);
        io.status[3] = "audio: dsd64:2".into();
        assert_eq!(
            io.reconcile(&stop).unwrap(),
            Some("current_audio_format_is_dsd")
        );
        assert_eq!(
            io.reconcile(&stop).unwrap(),
            Some("current_audio_format_is_dsd")
        );
        io.status[3] = "audio: 48000:24:2".into();
        io.song[0] = "file: fixture/track.DSF?redacted".into();
        assert_eq!(io.reconcile(&stop).unwrap(), Some("current_file_is_dsd"));
        io.song[0] = "file: fixture/track.flac".into();
        assert_eq!(io.reconcile(&stop).unwrap(), None);
        io.song.push("Format: DoP:2".into());
        assert_eq!(
            io.reconcile(&stop).unwrap(),
            Some("current_audio_format_is_dsd")
        );
        io.song.pop();
        assert_eq!(io.reconcile(&stop).unwrap(), None);
        io.status[0] = "state: stop".into();
        assert_eq!(io.reconcile(&stop).unwrap(), Some("stopped"));
        assert_eq!(io.reconcile(&stop).unwrap(), Some("stopped"));
        assert_eq!(
            io.transitions(),
            [
                "disableoutput 12",
                "enableoutput 12",
                "disableoutput 12",
                "enableoutput 12",
                "disableoutput 12"
            ]
        );
    }

    #[test]
    fn missing_malformed_or_incoherent_metadata_is_not_assumed_pcm() {
        let stop = AtomicBool::new(false);
        for field in [
            "audio",
            "state",
            "songid",
            "file",
            "Id",
            "mismatch",
            "invalid",
            "error",
            "duplicate",
        ] {
            let mut io = ReconcileIo::pcm(true);
            match field {
                "audio" | "state" | "songid" => io
                    .status
                    .retain(|line| !line.starts_with(&format!("{field}: "))),
                "file" | "Id" => io
                    .song
                    .retain(|line| !line.starts_with(&format!("{field}: "))),
                "mismatch" => io.song[1] = "Id: 99".into(),
                "invalid" => io.status[3] = "audio: 48000:*:2".into(),
                "error" => io.status.push("error: synthetic playback failure".into()),
                "duplicate" => io.status.push("audio: 96000:24:2".into()),
                _ => unreachable!(),
            }
            assert_eq!(
                io.reconcile(&stop).unwrap(),
                Some("reconcile_failed"),
                "{field}"
            );
            assert_eq!(io.reconcile(&stop).unwrap(), Some("reconcile_failed"));
            assert!(!io.enabled);
            assert_eq!(io.transitions(), ["disableoutput 12"]);
        }
        for format in ["44100:16:2", "192000:24:2", "48000:f:2"] {
            assert!(is_pcm_format(format));
        }
        for format in [
            "",
            "dsd64:2",
            "48000:dop:2",
            "0:16:2",
            "48000:16:0",
            "48000:16:2:1",
        ] {
            assert!(!is_pcm_format(format));
        }
    }

    #[test]
    fn external_output_changes_are_reconciled_by_actual_state_and_name() {
        let stop = AtomicBool::new(false);
        let mut io = ReconcileIo::pcm(true);
        assert_eq!(io.reconcile(&stop).unwrap(), None);
        assert_eq!(
            analyzer_change(&["changed: output".into()]),
            Some(AnalyzerChange::Output)
        );
        io.enabled = false;
        assert_eq!(io.reconcile(&stop).unwrap(), None);
        assert_eq!(io.reconcile(&stop).unwrap(), None); // our own output event
        io.status[3] = "audio: dsd128:2".into();
        io.enabled = true; // external enable while incompatible
        assert_eq!(
            io.reconcile(&stop).unwrap(),
            Some("current_audio_format_is_dsd")
        );
        assert_eq!(io.transitions(), ["enableoutput 12", "disableoutput 12"]);
        assert_eq!(analyzer_change(&["changed: mixer".into()]), None);
    }

    #[test]
    fn read_and_enable_failures_fail_closed_without_retrying_enable_or_transport() {
        let stop = AtomicBool::new(false);
        for command in ["status", "currentsong", "outputs"] {
            let mut io = ReconcileIo::pcm(true);
            io.fail = Some(command);
            let error = io.reconcile(&stop).unwrap_err();
            assert!(error.contains("ACK [5@0]"));
            assert!(!io.enabled);
            assert_eq!(io.transitions(), ["disableoutput 12"]);
        }
        let mut io = ReconcileIo::pcm(false);
        io.fail = Some("enableoutput 12");
        assert!(io.reconcile(&stop).unwrap_err().contains("ACK [5@0]"));
        assert!(!io.enabled);
        assert_eq!(io.transitions(), ["enableoutput 12"]);
        io.ignore_enable = true;
        assert!(io.reconcile(&stop).unwrap_err().contains("não confirmou"));
        assert!(!io.enabled);
    }

    #[test]
    fn refused_disable_remains_explicit_and_is_not_retried_as_success() {
        let stop = AtomicBool::new(false);
        let mut io = ReconcileIo::pcm(true);
        io.status[3] = "audio: dsd64:2".into();
        io.fail = Some("disableoutput 12");
        assert!(io.reconcile(&stop).unwrap_err().contains("ACK [5@0]"));
        assert!(io.enabled);
        assert_eq!(io.transitions(), ["disableoutput 12"]);
    }

    #[test]
    fn failure_to_confirm_enable_disables_it_and_preserves_transport_failure() {
        let stop = AtomicBool::new(false);
        let mut io = ReconcileIo::pcm(false);
        let mut output_reads = 0;
        let error = reconcile_output_with_io(&stop, &mut |command| {
            if command == "outputs" {
                output_reads += 1;
                if output_reads == 2 {
                    return Err("EOF before confirmation fixture".into());
                }
            }
            io.send(command)
        })
        .unwrap_err();
        assert!(error.contains("EOF before confirmation"));
        assert!(!io.enabled);
        assert_eq!(io.transitions(), ["enableoutput 12", "disableoutput 12"]);
    }

    #[test]
    fn persistent_unavailable_or_ambiguous_output_does_not_issue_guessed_commands() {
        let stop = AtomicBool::new(false);
        for unavailable in [true, false] {
            let mut io = ReconcileIo::pcm(true);
            let error = reconcile_output_with_io(&stop, &mut |command| {
                if command == "outputs" {
                    if unavailable {
                        return Err("timeout fixture".into());
                    }
                    return Ok(vec![
                        "outputid: 7".into(),
                        "outputname: Sonante Output".into(),
                        "outputenabled: 1".into(),
                    ]);
                }
                io.send(command)
            })
            .unwrap_err();
            assert!(error.contains("falha ao desativar analyzer"));
            assert!(io.transitions().is_empty());
        }
    }

    #[test]
    fn concurrent_stop_disable_is_not_mistaken_for_failed_enable_confirmation() {
        let stop = AtomicBool::new(false);
        let mut io = ReconcileIo::pcm(false);
        let result = reconcile_output_with_io(&stop, &mut |command| {
            let result = io.send(command);
            if command == "enableoutput 12" {
                // Model the explicit stop's disable completing before the
                // controller reads back its in-flight enable acknowledgement.
                stop.store(true, Ordering::Release);
                io.send("disableoutput 12").unwrap();
            }
            result
        })
        .unwrap();
        assert_eq!(result, Some("stopped"));
        assert!(!io.enabled);
        assert_eq!(io.transitions(), ["enableoutput 12", "disableoutput 12"]);
    }

    #[test]
    fn malformed_output_identity_or_state_never_targets_primary_output() {
        let base: Vec<String> = [
            "outputid: 12",
            "outputname: Sonante Analyzer",
            "outputenabled: 1",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let name = crate::supervisor::MpdSupervisor::ANALYZER_OUTPUT_NAME;
        assert_eq!(auxiliary_output_state(&base, name).unwrap(), (12, true));
        let mut variants = vec![vec![], base[..2].to_vec()];
        let mut invalid = base.clone();
        invalid[2] = "outputenabled: unknown".into();
        variants.push(invalid);
        let mut duplicate = base.clone();
        duplicate.extend(base.clone());
        variants.push(duplicate);
        let mut duplicate = base.clone();
        duplicate.push("outputenabled: 0".into());
        variants.push(duplicate);
        let mut collision = base.clone();
        collision.extend([
            "outputid: 12".into(),
            "outputname: Sonante Output".into(),
            "outputenabled: 1".into(),
        ]);
        variants.push(collision);
        for lines in variants {
            assert!(auxiliary_output_state(&lines, name).is_err());
        }
    }

    #[test]
    fn shutdown_during_reads_or_enable_ack_cannot_leave_old_controller_enabled() {
        for stage in ["status", "currentsong", "outputs", "enableoutput 12"] {
            let stop = AtomicBool::new(false);
            let mut io = ReconcileIo::pcm(false);
            let result = reconcile_output_with_io(&stop, &mut |command| {
                let result = io.send(command);
                if command == stage {
                    stop.store(true, Ordering::Release);
                }
                result
            })
            .unwrap();
            assert_eq!(result, Some("stopped"));
            assert!(!io.enabled, "{stage}");
            if stage == "enableoutput 12" {
                assert_eq!(io.transitions(), ["enableoutput 12", "disableoutput 12"]);
            } else {
                assert!(io.transitions().is_empty());
            }
        }
    }

    #[test]
    fn transfer_keeps_explicit_disable_and_new_lease_rejects_stale_cleanup() {
        let mut analyzer = AudioAnalyzer::new("/missing/socket".into(), "/missing/fifo".into());
        let old = analyzer
            .ownership
            .claim("now-playing", "old-session".into());
        analyzer.active_lease = Some("old-lease".into());
        let old_stop = AtomicBool::new(true);
        let mut io = ReconcileIo::pcm(true);
        assert_eq!(io.reconcile(&old_stop).unwrap(), Some("stopped"));
        assert!(!io.enabled);
        let new = analyzer.ownership.claim("main", "new-session".into());
        analyzer.active_lease = Some("new-lease".into());
        let new_stop = AtomicBool::new(false);
        assert_eq!(io.reconcile(&new_stop).unwrap(), None);
        assert!(!analyzer.capture_matches(&old.host, &old.session_id, old.generation, "old-lease"));
        assert!(!analyzer.capture_matches(&new.host, &new.session_id, new.generation, "old-lease"));
        assert!(!analyzer.ownership.clear_if_host("now-playing"));
        assert!(analyzer.capture_matches(&new.host, &new.session_id, new.generation, "new-lease"));
        assert_eq!(io.reconcile(&new_stop).unwrap(), None);
        assert_eq!(io.transitions(), ["disableoutput 12", "enableoutput 12"]);
    }

    #[test]
    fn host_generations_reject_old_start_cleanup_and_close() {
        let mut ownership = AnalyzerOwnership::default();
        let old = ownership.claim("now-playing", "old".into());
        let new = ownership.claim("main", "new".into());
        assert!(!ownership.matches(&old.host, &old.session_id, old.generation));
        assert!(ownership.matches(&new.host, &new.session_id, new.generation));
        assert!(!ownership.matches("now-playing", &new.session_id, new.generation));
        let replay = ownership.claim("main", "new".into());
        assert!(!ownership.matches(&new.host, &new.session_id, new.generation));
        assert!(ownership.matches(&replay.host, &replay.session_id, replay.generation));
        assert!(!ownership.clear_if_host("now-playing"));
        assert!(ownership.matches(&replay.host, &replay.session_id, replay.generation));
        assert!(ownership.clear_if_host("main"));
        assert!(ownership.owner.is_none());
        assert!(authorized_analyzer_host("main"));
        assert!(authorized_analyzer_host("now-playing"));
        assert!(!authorized_analyzer_host("settings"));
    }

    #[test]
    fn closing_old_host_cannot_clear_new_owner_and_inactive_stop_is_idempotent() {
        let mut analyzer =
            AudioAnalyzer::new("/missing/mpd.socket".into(), "/missing/analyzer.pcm".into());
        analyzer.ownership.claim("main", "new-window".into());
        assert_ne!(analyzer.owner_host(), Some("now-playing"));
        assert_eq!(analyzer.owner_host(), Some("main"));
        analyzer.stop(None).unwrap();
        analyzer.stop(None).unwrap();
        assert_eq!(analyzer.owner_host(), Some("main"));
    }

    fn output_switch_fixture() -> AudioAnalyzer {
        let mut analyzer = AudioAnalyzer::new("unused".into(), "unused".into());
        analyzer.ownership.claim("main", "retained".into());
        analyzer.active_lease = Some("lease".into());
        analyzer.controller_stop = Some(Arc::new(AtomicBool::new(false)));
        analyzer
    }

    fn suspend_switch_fixture(
        analyzer: &mut AudioAnalyzer,
        io: &mut ReconcileIo,
    ) -> (Option<AnalyzerOwner>, Result<(), String>) {
        analyzer.suspend_for_output_switch_with(|analyzer| {
            let stop = analyzer.controller_stop.take().unwrap();
            stop.store(true, Ordering::Release);
            io.reconcile(&stop).map(|_| ())
        })
    }

    fn resume_switch_fixture(
        analyzer: &mut AudioAnalyzer,
        io: &mut ReconcileIo,
    ) -> Result<(), String> {
        let stop = Arc::new(AtomicBool::new(false));
        io.reconcile(&stop)?;
        analyzer.controller_stop = Some(stop);
        Ok(())
    }

    #[test]
    fn output_switch_confirmed_rollback_resumes_retained_capture() {
        use std::cell::{Cell, RefCell};
        for (failure, host) in [
            ("output start rejected", "main"),
            ("playback restore rejected", "now-playing"),
        ] {
            let analyzer = RefCell::new(output_switch_fixture());
            analyzer.borrow_mut().ownership.owner.as_mut().unwrap().host = host.into();
            let io = RefCell::new(ReconcileIo::pcm(true));
            let starts = Cell::new(0);
            let result = {
                let mut resume = crate::AnalyzerSwitchResume::new(|capture| {
                    analyzer.borrow_mut().resume_after_output_switch_with(
                        capture,
                        |current| current == host,
                        || false,
                        |analyzer| {
                            starts.set(starts.get() + 1);
                            resume_switch_fixture(analyzer, &mut io.borrow_mut())
                        },
                    )
                });
                let (capture, stopped) =
                    suspend_switch_fixture(&mut analyzer.borrow_mut(), &mut io.borrow_mut());
                stopped.unwrap();
                resume.capture = capture;
                if failure == "output start rejected" {
                    crate::confirm_device_switch_start(Err(failure.into()), || {
                        resume.after_rollback(Ok(()))
                    })
                    .map(|_| ())
                } else {
                    Err(crate::error_with_rollback(
                        failure.into(),
                        resume.after_rollback(Ok(())),
                    ))
                }
            };
            let error = result.unwrap_err();
            assert!(error.contains(failure));
            assert!(error.contains("Estado anterior restaurado"));
            assert_eq!(starts.get(), 1);
            assert!(analyzer.borrow().is_active());
            assert_eq!(
                io.borrow().transitions(),
                ["disableoutput 12", "enableoutput 12"]
            );
            analyzer.borrow_mut().controller_stop = None;
        }
    }

    #[test]
    fn output_switch_resume_requires_original_live_capture_and_no_shutdown() {
        use std::cell::{Cell, RefCell};
        for invalidation in [
            "inactive",
            "no_lease",
            "closed",
            "released",
            "host",
            "session",
            "generation",
            "ticket_without_lease",
            "lease",
            "lease_revoked",
            "new_capture",
            "shutdown",
            "shutdown_at_presence",
        ] {
            let analyzer = RefCell::new(output_switch_fixture());
            let mut io = ReconcileIo::pcm(true);
            if invalidation == "inactive" {
                analyzer.borrow_mut().controller_stop = None;
            }
            if invalidation == "no_lease" {
                analyzer.borrow_mut().active_lease = None;
            }
            let (mut capture, stopped) =
                suspend_switch_fixture(&mut analyzer.borrow_mut(), &mut io);
            stopped.unwrap();
            if matches!(invalidation, "inactive" | "no_lease") {
                assert!(capture.is_none());
            }
            let new_stop = Arc::new(AtomicBool::new(false));
            match invalidation {
                "released" => {
                    analyzer.borrow_mut().ownership.clear_if_host("main");
                }
                "host" => {
                    analyzer.borrow_mut().ownership.owner.as_mut().unwrap().host =
                        "now-playing".into();
                }
                "ticket_without_lease" => {
                    capture.as_mut().unwrap().lease_id = None;
                }
                "session" => {
                    analyzer
                        .borrow_mut()
                        .ownership
                        .owner
                        .as_mut()
                        .unwrap()
                        .session_id = "new".into();
                }
                "generation" => {
                    analyzer
                        .borrow_mut()
                        .ownership
                        .claim("main", "retained".into());
                }
                "lease" => {
                    analyzer.borrow_mut().active_lease = Some("new-lease".into());
                }
                "lease_revoked" => {
                    analyzer.borrow_mut().active_lease = None;
                }
                "new_capture" => {
                    analyzer.borrow_mut().controller_stop = Some(Arc::clone(&new_stop));
                }
                _ => {}
            }
            let expected_owner = analyzer.borrow().event_owner();
            let starts = Cell::new(0);
            let shutdown = Cell::new(invalidation == "shutdown");
            {
                let mut resume = crate::AnalyzerSwitchResume::new(|capture| {
                    analyzer.borrow_mut().resume_after_output_switch_with(
                        capture,
                        |_| {
                            if invalidation == "shutdown_at_presence" {
                                shutdown.set(true);
                            }
                            invalidation != "closed"
                        },
                        || shutdown.get(),
                        |_| {
                            starts.set(starts.get() + 1);
                            Ok(())
                        },
                    )
                });
                resume.capture = capture;
                resume.after_rollback(Ok(())).unwrap();
            }
            assert_eq!(starts.get(), 0, "{invalidation}");
            assert_eq!(
                analyzer.borrow().event_owner(),
                expected_owner,
                "{invalidation}"
            );
            assert_eq!(analyzer.borrow().is_active(), invalidation == "new_capture");
            assert!(
                !new_stop.load(Ordering::Acquire),
                "must not stop a newer capture"
            );
            analyzer.borrow_mut().controller_stop = None;
        }
    }

    #[test]
    fn output_switch_uncertain_or_failed_rollback_never_resumes() {
        use std::cell::Cell;
        for uncertain in [false, true] {
            let mut analyzer = output_switch_fixture();
            let (capture, stopped) =
                suspend_switch_fixture(&mut analyzer, &mut ReconcileIo::pcm(true));
            stopped.unwrap();
            let starts = Cell::new(0);
            let error = {
                let mut resume = crate::AnalyzerSwitchResume::new(|_| {
                    starts.set(starts.get() + 1);
                    Ok(())
                });
                resume.capture = capture;
                let error = if uncertain {
                    crate::config::ConfigSaveError::AfterRenameUnconfirmed(
                        "original persistence error".into(),
                    )
                } else {
                    crate::config::ConfigSaveError::BeforeRename(
                        "original persistence error".into(),
                    )
                };
                crate::config_save_failure_with_rollback(error, || {
                    assert!(
                        !uncertain,
                        "uncertain persistence must not invoke rollback or authorize resume"
                    );
                    resume
                        .after_rollback(Err("rollback failed".into()))
                        .map_err(crate::config::ConfigSaveError::BeforeRename)
                })
            };
            assert_eq!(starts.get(), 0);
            assert!(!analyzer.is_active());
            let message = crate::config_save_error_message(&error);
            assert!(message.contains("original persistence error"));
            assert_eq!(message.contains("rollback failed"), !uncertain);
        }
    }

    #[test]
    fn output_switch_success_and_confirmed_persistence_rollback_resume_once() {
        use std::cell::{Cell, RefCell};
        for rollback in [false, true] {
            let analyzer = RefCell::new(output_switch_fixture());
            let io = RefCell::new(ReconcileIo::pcm(true));
            let (capture, stopped) =
                suspend_switch_fixture(&mut analyzer.borrow_mut(), &mut io.borrow_mut());
            stopped.unwrap();
            let starts = Cell::new(0);
            {
                let mut resume = crate::AnalyzerSwitchResume::new(|capture| {
                    analyzer.borrow_mut().resume_after_output_switch_with(
                        capture,
                        |_| true,
                        || false,
                        |analyzer| {
                            starts.set(starts.get() + 1);
                            resume_switch_fixture(analyzer, &mut io.borrow_mut())
                        },
                    )
                });
                resume.capture = capture;
                if rollback {
                    let error = crate::config_save_failure_with_rollback(
                        crate::config::ConfigSaveError::BeforeRename("persist refused".into()),
                        || {
                            resume
                                .after_rollback(Ok(()))
                                .map_err(crate::config::ConfigSaveError::BeforeRename)
                        },
                    );
                    assert!(crate::config_save_error_message(&error).contains("persist refused"));
                } else {
                    resume.confirmed = true;
                }
            }
            assert_eq!(starts.get(), 1);
            assert!(analyzer.borrow().is_active());
            analyzer.borrow_mut().controller_stop = None;
        }
    }

    #[test]
    fn output_switch_analyzer_failures_preserve_primary_result_without_retry() {
        use std::cell::{Cell, RefCell};
        for failures in ["stop", "start", "both"] {
            let analyzer = RefCell::new(output_switch_fixture());
            let mut io = ReconcileIo::pcm(true);
            let stop_fails = failures != "start";
            let start_fails = failures != "stop";
            if stop_fails {
                io.fail = Some("disableoutput 12");
            }
            let (capture, stopped) = suspend_switch_fixture(&mut analyzer.borrow_mut(), &mut io);
            assert_eq!(stopped.is_err(), stop_fails);
            assert!(!analyzer.borrow().is_active());
            io.fail = None;
            io.enabled = false; // Confirmed supervisor restart disables the auxiliary output.
            let starts = Cell::new(0);
            let original = {
                let mut resume = crate::AnalyzerSwitchResume::new(|capture| {
                    analyzer.borrow_mut().resume_after_output_switch_with(
                        capture,
                        |_| true,
                        || false,
                        |analyzer| {
                            starts.set(starts.get() + 1);
                            if start_fails {
                                Err("synthetic analyzer start failure".into())
                            } else {
                                resume_switch_fixture(analyzer, &mut io)
                            }
                        },
                    )
                });
                resume.capture = capture;
                crate::confirm_device_switch_start(Err("primary output failure".into()), || {
                    resume.after_rollback(Ok(()))
                })
            };
            assert_eq!(starts.get(), 1);
            assert_eq!(analyzer.borrow().is_active(), !start_fails);
            assert_eq!(
                original.unwrap_err(),
                "Falha ao iniciar nova saída: primary output failure. Estado anterior restaurado."
            );
            analyzer.borrow_mut().controller_stop = None;
        }
        // An auxiliary failure must not claim that an applied configuration failed.
        let mut analyzer = output_switch_fixture();
        let (capture, stopped) = suspend_switch_fixture(&mut analyzer, &mut ReconcileIo::pcm(true));
        stopped.unwrap();
        let applied: Result<(), String> = {
            let mut resume = crate::AnalyzerSwitchResume::new(|capture| {
                analyzer.resume_after_output_switch_with(
                    capture,
                    |_| true,
                    || false,
                    |_| Err("synthetic FIFO error".into()),
                )
            });
            resume.capture = capture;
            resume.confirmed = true;
            Ok(())
        };
        assert!(applied.is_ok());
        assert!(!analyzer.is_active());
    }

    #[test]
    fn output_switch_shutdown_gate_refuses_resume_and_keeps_transaction_order() {
        use std::cell::Cell;
        for shutdown in [false, true] {
            let transaction = crate::ConfigTransactionState::new();
            let resumed = Cell::new(false);
            {
                let _save = transaction.begin().unwrap();
                let mut resume = crate::AnalyzerSwitchResume::new(|_| {
                    assert!(
                        transaction.operations.reserve().is_err(),
                        "Save must still own admission while resuming"
                    );
                    let Some(_permit) = transaction.try_begin_restart() else {
                        return Ok(());
                    };
                    resumed.set(true);
                    Ok(())
                });
                let mut analyzer = output_switch_fixture();
                let (capture, stopped) =
                    suspend_switch_fixture(&mut analyzer, &mut ReconcileIo::pcm(true));
                stopped.unwrap();
                resume.capture = capture;
                resume.after_rollback(Ok(())).unwrap();
                if shutdown {
                    transaction.request_shutdown();
                }
            }
            assert_eq!(resumed.get(), !shutdown);
            assert_eq!(transaction.begin().is_ok(), !shutdown);
        }
    }
    #[test]
    fn configuration_resume_follows_retained_owner_and_revocation() {
        let mut analyzer =
            AudioAnalyzer::new("/missing/mpd.socket".into(), "/missing/analyzer.pcm".into());
        analyzer.ownership.claim("main", "embedded".into());
        analyzer.stop(None).unwrap();
        assert!(analyzer.owner_is_present(|host| host == "main"));
        assert!(!analyzer.owner_is_present(|host| host == "now-playing"));
        assert!(!analyzer.ownership.clear_if_host("now-playing"));
        assert!(analyzer.owner_is_present(|host| host == "main"));
        analyzer.ownership.clear_if_host("main");
        assert!(!analyzer.owner_is_present(|_| true));
    }

    #[test]
    fn strict_mode_capture_lease_rejects_old_cleanup_and_tags_events() {
        let mut analyzer =
            AudioAnalyzer::new("/missing/mpd.socket".into(), "/missing/analyzer.pcm".into());
        let owner = analyzer.ownership.claim("main", "same-session".into());
        analyzer.active_lease = Some("new-cycle".into());
        assert!(!analyzer.capture_matches(
            "main",
            &owner.session_id,
            owner.generation,
            "old-cycle"
        ));
        assert!(analyzer.capture_matches("main", &owner.session_id, owner.generation, "new-cycle"));
        let target = analyzer.event_owner().unwrap();
        assert_eq!(target.host, "main");
        assert_eq!(target.lease_id.as_deref(), Some("new-cycle"));
        let payload = serde_json::to_value(AnalyzerEnvelope {
            owner: target,
            data: AnalyzerStatus {
                available: false,
                reason: Some("stopped".into()),
            },
        })
        .unwrap();
        assert_eq!(payload["owner"]["leaseId"], "new-cycle");
        assert_eq!(payload["owner"]["generation"], owner.generation);
    }

    fn pcm(samples: &[(i16, i16)]) -> Vec<u8> {
        samples
            .iter()
            .flat_map(|(left, right)| left.to_le_bytes().into_iter().chain(right.to_le_bytes()))
            .collect()
    }

    #[test]
    fn silence_has_zero_rms_and_peak() {
        assert_eq!(
            calculate_levels(&pcm(&[(0, 0); 8])),
            AudioLevelFrame {
                left_rms: 0.0,
                right_rms: 0.0,
                left_peak: 0.0,
                right_peak: 0.0,
                spectrum: Vec::new(),
                pcm_read_at_ms: None,
            }
        );
    }

    fn sine_pcm(frequency: f32, amplitude: f32, frames: usize) -> Vec<u8> {
        (0..frames)
            .flat_map(|index| {
                let phase =
                    2.0 * std::f32::consts::PI * frequency * index as f32 / SAMPLE_RATE as f32;
                let sample = (phase.sin() * amplitude * i16::MAX as f32) as i16;
                sample.to_le_bytes().into_iter().chain(sample.to_le_bytes())
            })
            .collect()
    }

    #[test]
    fn one_kilohertz_sine_is_dominant_in_its_logarithmic_band() {
        let mut analyzer = SpectrumAnalyzer::new();
        let spectrum = analyzer.analyze_pcm(&sine_pcm(1_000.0, 0.8, FFT_SIZE));
        let dominant = spectrum
            .iter()
            .enumerate()
            .max_by(|left, right| left.1.total_cmp(right.1))
            .map(|(index, _)| index)
            .unwrap();
        assert_eq!(dominant, frequency_to_band(1_000.0).unwrap());
    }

    #[test]
    fn spectrum_silence_is_zero() {
        let mut analyzer = SpectrumAnalyzer::new();
        let spectrum = analyzer.analyze_pcm(&pcm(&vec![(0, 0); FFT_SIZE]));
        assert!(spectrum.iter().all(|value| *value == 0.0));
    }

    #[test]
    fn strong_sine_spectrum_is_finite_and_normalized() {
        let mut analyzer = SpectrumAnalyzer::new();
        let spectrum = analyzer.analyze_pcm(&sine_pcm(997.0, 1.0, FFT_SIZE));
        assert!(spectrum
            .iter()
            .all(|value| value.is_finite() && (0.0..=1.0).contains(value)));
        assert!(spectrum.iter().any(|value| *value > 0.9));
    }

    #[test]
    fn each_bass_bar_answers_to_its_own_frequency() {
        let ranges: Vec<_> = (0..bass_only_bands()).map(|band| band_bin_range(band, BASS_FFT_SIZE)).collect();
        assert!(ranges.len() >= 10);
        for (band, (start, end)) in ranges.iter().enumerate() {
            assert!(end > start && (band == 0 || *start == ranges[band - 1].1), "band {band} repeats or skips a bin");
            assert_eq!(frequency_to_band(*start as f32 * SAMPLE_RATE as f32 / BASS_FFT_SIZE as f32), Some(band));
        }
        let ratio = SPECTRUM_MAX_HZ / SPECTRUM_MIN_HZ;
        for band in 0..20 {
            let centre = SPECTRUM_MIN_HZ * ratio.powf((band as f32 + 0.5) / SPECTRUM_BANDS as f32);
            let spectrum = SpectrumAnalyzer::new().analyze_pcm(&sine_pcm(centre, 0.5, BASS_FFT_SIZE));
            let loudest = (0..SPECTRUM_BANDS).max_by(|a, b| spectrum[*a].total_cmp(&spectrum[*b])).unwrap();
            assert_eq!(loudest, band, "{centre} Hz");
        }
        // A kick at 50 Hz and a bass note at 98 Hz were one block of equal bars.
        let mut both = Vec::new();
        for (a, b) in sine_pcm(50.0, 0.4, BASS_FFT_SIZE).chunks_exact(2).zip(sine_pcm(98.0, 0.4, BASS_FFT_SIZE).chunks_exact(2)) {
            both.extend((i16::from_le_bytes([a[0], a[1]]) + i16::from_le_bytes([b[0], b[1]])).to_le_bytes());
        }
        let spectrum = SpectrumAnalyzer::new().analyze_pcm(&both);
        let (kick, note) = (frequency_to_band(50.0).unwrap(), frequency_to_band(98.0).unwrap());
        let valley = spectrum[kick + 1..note].iter().copied().fold(1.0, f32::min);
        assert!(spectrum[kick] - valley > 0.2 && spectrum[note] - valley > 0.2, "{spectrum:?}");
    }

    #[test]
    fn middle_and_treble_keep_the_short_window() {
        // 2048 samples of a tone after silence: enough above, still partial in the bass.
        for (frequency, expected) in [(1_000.0, true), (8_000.0, true), (60.0, false)] {
            let mut analyzer = SpectrumAnalyzer::new();
            analyzer.analyze_pcm(&pcm(&vec![(0, 0); BASS_FFT_SIZE]));
            let level = analyzer.analyze_pcm(&sine_pcm(frequency, 1.0, FFT_SIZE))[frequency_to_band(frequency).unwrap()];
            assert_eq!(level > 0.97, expected, "{frequency} Hz: {level}");
        }
        assert_eq!(BASS_LATE_FRAMES, 2);
    }

    #[test]
    fn frequency_mapping_uses_bounded_logarithmic_bands() {
        assert_eq!(frequency_to_band(39.9), None);
        assert_eq!(frequency_to_band(40.0), Some(0));
        assert_eq!(frequency_to_band(20_000.0), Some(SPECTRUM_BANDS - 1));
        assert_eq!(frequency_to_band(20_001.0), None);
        let low = frequency_to_band(100.0).unwrap();
        let middle = frequency_to_band(1_000.0).unwrap();
        let high = frequency_to_band(10_000.0).unwrap();
        assert!(low < middle && middle < high);
        assert!((middle - low).abs_diff(high - middle) <= 1);
    }

    #[test]
    fn known_samples_have_real_per_channel_rms_and_peak() {
        let levels = calculate_levels(&pcm(&[(16_384, 8_192), (-16_384, -8_192)]));
        assert!((levels.left_rms - 0.5).abs() < 0.0001);
        assert!((levels.right_rms - 0.25).abs() < 0.0001);
        assert!((levels.left_peak - 0.5).abs() < 0.0001);
        assert!((levels.right_peak - 0.25).abs() < 0.0001);
    }

    #[test]
    fn full_scale_and_clipping_boundaries_are_normalized() {
        let levels = calculate_levels(&pcm(&[(i16::MIN, i16::MAX), (i16::MIN, i16::MAX)]));
        assert_eq!(levels.left_rms, 1.0);
        assert_eq!(levels.left_peak, 1.0);
        assert!(levels.right_rms <= 1.0);
        assert!(levels.right_peak <= 1.0);
    }

    #[test]
    fn dsd_is_detected_from_format_or_file_without_treating_pcm_as_dsd() {
        assert_eq!(
            dsd_or_dop_reason(&["audio: dsd64:2".into()], &[]),
            Some("current_audio_format_is_dsd")
        );
        assert_eq!(
            dsd_or_dop_reason(&[], &["file: album/track.DSF?token=redacted".into()]),
            Some("current_file_is_dsd")
        );
        assert_eq!(
            dsd_or_dop_reason(
                &["audio: 48000:24:2".into()],
                &["file: album/track.flac".into()]
            ),
            None
        );
    }

    #[test]
    fn analyzer_output_is_found_by_name_not_position() {
        let lines = vec![
            "outputid: 7".into(),
            "outputname: Sonante Output".into(),
            "outputid: 12".into(),
            "outputname: Sonante Analyzer".into(),
        ];
        assert_eq!(find_output_id(&lines, "Sonante Analyzer"), Some(12));
    }

    #[test]
    fn opening_and_closing_reader_preserves_fifo_inode_and_survives_late_writer() {
        let id = NEXT_FIFO_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("analyzer-tests")
            .join(format!("{}-{}", std::process::id(), id));
        fs::create_dir_all(&directory).unwrap();
        let fifo_path = directory.join("analyzer.pcm");
        crate::supervisor::MpdSupervisor::prepare_analyzer_fifo_path(&fifo_path).unwrap();
        let inode_before = fs::metadata(&fifo_path).unwrap().ino();

        let mut reader = open_fifo_reader(&fifo_path).unwrap();
        assert_eq!(fs::metadata(&fifo_path).unwrap().ino(), inode_before);
        let mut sample = [0_u8; 4];
        assert_eq!(reader.read(&mut sample).unwrap(), 0);

        let mut writer = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&fifo_path)
            .unwrap();
        writer.write_all(&[1, 2, 3, 4]).unwrap();
        assert_eq!(reader.read(&mut sample).unwrap(), 4);
        assert_eq!(sample, [1, 2, 3, 4]);

        drop(writer);
        drop(reader);
        assert!(fifo_path.exists());
        assert_eq!(fs::metadata(&fifo_path).unwrap().ino(), inode_before);
        fs::remove_dir_all(directory).unwrap();
    }
}
