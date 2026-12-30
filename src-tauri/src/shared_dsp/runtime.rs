//! Session-bound CamillaDSP WebSocket control, reused from the private PEQ spike.
use super::peq::{
    convert_preset, CamillaFilter, CamillaPipelineStep, PcmFormat, PeqConversionError,
};
use crate::equalizer::EqPreset;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::{client, Message};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(not(test))]
const VERIFY_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(test)]
const VERIFY_TIMEOUT: Duration = Duration::from_millis(120);
const VERIFY_INTERVAL: Duration = Duration::from_millis(20);
const MAX_REPLY_BYTES: usize = 2 * 1024 * 1024;
// Verified private Shared capture: 40ms ramp, -60dB transition attenuation,
// 100ms settle and a 4096-frame target buffer. No zero-gap/inaudibility claim.
pub(super) const VOLUME_RAMP_MS: u32 = 40;
const TRANSITION_SETTLE: Duration = Duration::from_millis(100);
const TRANSITION_ATTENUATION_DB: f64 = -60.0;
/// A test changes sound in the same time in both directions, whatever the engine took.
const TRIAL_TRANSITION: Duration = Duration::from_millis(260);

#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeError {
    Conversion(PeqConversionError),
    RuntimeUnavailable,
    WebSocketConnectFailed,
    WebSocketClosed,
    WebSocketTransportFailed,
    RequestTimeout,
    UnexpectedReply,
    UnexpectedConfig,
    ApplyRejected,
    VerificationFailed,
    RollbackFailed,
    SessionStale,
    IntentChanged,
    ConcurrentApply,
    RuntimePoisoned,
    CamillaNotRunning,
}

#[derive(Clone, Debug)]
pub(super) struct RuntimeEndpoint {
    pub port: u16,
    pub title: String,
    pub generation: u64,
    pub capture_name: String,
    pub playback_name: String,
}

impl RuntimeEndpoint {
    pub fn reserve(
        generation: u64,
        capture_name: String,
        playback_name: String,
    ) -> Result<Self, RuntimeError> {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .map_err(|_| RuntimeError::RuntimeUnavailable)?;
        let port = listener
            .local_addr()
            .map_err(|_| RuntimeError::RuntimeUnavailable)?
            .port();
        let mut secret = [0_u8; 16];
        File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut secret))
            .map_err(|_| RuntimeError::RuntimeUnavailable)?;
        let title = format!(
            "sonante_dsp_{generation}_{}",
            secret
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        );
        drop(listener); // CamillaDSP must bind its own socket; title proves the endpoint after spawn.
        Ok(Self {
            port,
            title,
            generation,
            capture_name,
            playback_name,
        })
    }
}

#[derive(Debug, Clone)]
enum Command {
    GetState,
    GetConfigJson,
    GetVolume,
    GetPeaks,
    ResetPeaks,
    GetLevels(f64),
    SetVolume(f64),
    PatchConfig(Value),
}

pub trait RuntimeTransport: Send + Sync {
    fn request(&self, port: u16, command: Value) -> Result<Value, RuntimeError>;
}

pub struct LocalWebSocketTransport;

fn classify_socket_error(error: tungstenite::Error) -> RuntimeError {
    match error {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
            RuntimeError::WebSocketClosed
        }
        tungstenite::Error::Protocol(
            tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
        ) => RuntimeError::WebSocketClosed,
        tungstenite::Error::Io(error) => match error.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
                RuntimeError::RequestTimeout
            }
            std::io::ErrorKind::UnexpectedEof
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::BrokenPipe => RuntimeError::WebSocketClosed,
            _ => RuntimeError::WebSocketTransportFailed,
        },
        tungstenite::Error::Protocol(_) | tungstenite::Error::Utf8(_) => {
            RuntimeError::UnexpectedReply
        }
        _ => RuntimeError::WebSocketTransportFailed,
    }
}

impl RuntimeTransport for LocalWebSocketTransport {
    fn request(&self, port: u16, command: Value) -> Result<Value, RuntimeError> {
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let stream = TcpStream::connect_timeout(&address.into(), CONNECT_TIMEOUT)
            .map_err(|_| RuntimeError::WebSocketConnectFailed)?;
        stream
            .set_read_timeout(Some(REQUEST_TIMEOUT))
            .map_err(|_| RuntimeError::WebSocketConnectFailed)?;
        stream
            .set_write_timeout(Some(REQUEST_TIMEOUT))
            .map_err(|_| RuntimeError::WebSocketConnectFailed)?;
        let url = format!("ws://127.0.0.1:{port}/");
        let (mut socket, _) =
            client(url, stream).map_err(|_| RuntimeError::WebSocketConnectFailed)?;
        socket
            .send(Message::Text(command.to_string().into()))
            .map_err(classify_socket_error)?;
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(RuntimeError::RequestTimeout);
            }
            socket
                .get_mut()
                .set_read_timeout(Some(remaining))
                .map_err(|_| RuntimeError::WebSocketTransportFailed)?;
            match socket.read() {
                Ok(Message::Text(text)) => {
                    if text.len() > MAX_REPLY_BYTES {
                        return Err(RuntimeError::UnexpectedReply);
                    }
                    let value =
                        serde_json::from_str(&text).map_err(|_| RuntimeError::UnexpectedReply);
                    // A normal close avoids leaving Camilla a reset connection
                    // for every control sample. Failure cannot undo its reply.
                    let _ = socket.close(None);
                    return value;
                }
                Ok(Message::Ping(_)) | Ok(Message::Pong(_)) => {}
                Ok(_) => return Err(RuntimeError::UnexpectedReply),
                Err(error) => return Err(classify_socket_error(error)),
            }
        }
    }
}

pub struct CamillaRuntimeController<T: RuntimeTransport = LocalWebSocketTransport> {
    endpoint: RuntimeEndpoint,
    current_generation: Arc<AtomicU64>,
    shared: Arc<RuntimeShared>,
    transport: T,
    expected_render: Mutex<Option<ExpectedRender>>,
}

// One deterministic conversion per unchanged input, owned by this controller.
// This is never an observation of the processor: health still reads config,
// gain and the PipeWire graph on every existing verification cycle.
struct ExpectedRender {
    preset: EqPreset,
    format: PcmFormat,
    reference: bool,
    config: Arc<Value>,
}

impl ExpectedRender {
    fn matches(&self, preset: &EqPreset, format: PcmFormat, reference: bool) -> bool {
        self.format == format && self.reference == reference && self.preset == *preset
            // Conversion hashes the serialized preset into filter identities.
            // PartialEq alone equates -0.0 and +0.0, whose JSON hashes differ.
            && self.preset.preamp_db.to_bits() == preset.preamp_db.to_bits()
            && self.preset.bands.iter().zip(&preset.bands).all(|(a, b)| {
                a.frequency_hz.to_bits() == b.frequency_hz.to_bits()
                    && a.gain_db.to_bits() == b.gain_db.to_bits()
                    && a.q.to_bits() == b.q.to_bits()
            })
    }
}

#[derive(Default)]
pub(super) struct RuntimeShared {
    applying: AtomicBool,
    poisoned: AtomicBool,
    published_preset: Mutex<Option<String>>,
    /// Where the main fader rests between changes: 0, or lower after a headphone saturated.
    rest_db: Mutex<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeHealth {
    Healthy,
    ApplyInProgress,
    Poisoned,
}

struct ApplyClaim<'a>(&'a AtomicBool);
impl Drop for ApplyClaim<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl<T: RuntimeTransport> CamillaRuntimeController<T> {
    pub(super) fn new(
        endpoint: RuntimeEndpoint,
        current_generation: Arc<AtomicU64>,
        shared: Arc<RuntimeShared>,
        transport: T,
    ) -> Self {
        Self {
            endpoint,
            current_generation,
            shared,
            transport,
            expected_render: Mutex::new(None),
        }
    }

    fn current(&self, generation: u64) -> Result<(), RuntimeError> {
        if generation != self.endpoint.generation
            || self.current_generation.load(Ordering::SeqCst) != generation
        {
            Err(RuntimeError::SessionStale)
        } else {
            Ok(())
        }
    }

    fn request(&self, generation: u64, command: Command) -> Result<Value, RuntimeError> {
        self.current(generation)?;
        let (name, payload) = match command {
            Command::GetState => ("GetState", json!("GetState")),
            Command::GetConfigJson => ("GetConfigJson", json!("GetConfigJson")),
            Command::GetVolume => ("GetVolume", json!("GetVolume")),
            Command::GetPeaks => ("GetSignalPeaksSinceStart", json!("GetSignalPeaksSinceStart")),
            Command::ResetPeaks => ("ResetSignalPeaksSinceStart", json!("ResetSignalPeaksSinceStart")),
            Command::GetLevels(seconds) => ("GetSignalLevelsSince", json!({"GetSignalLevelsSince": seconds})),
            Command::SetVolume(db) => ("SetVolume", json!({"SetVolume":db})),
            Command::PatchConfig(patch) => ("PatchConfig", json!({"PatchConfig":patch})),
        };
        let reply = self.transport.request(self.endpoint.port, payload)?;
        self.current(generation)?;
        let value = reply.get(name).ok_or(RuntimeError::UnexpectedReply)?;
        if value.get("result") != Some(&json!("Ok")) {
            return Err(RuntimeError::ApplyRejected);
        }
        Ok(value.clone())
    }

    fn config(&self, generation: u64) -> Result<Value, RuntimeError> {
        let reply = self.request(generation, Command::GetConfigJson)?;
        let encoded = reply
            .get("value")
            .and_then(Value::as_str)
            .ok_or(RuntimeError::UnexpectedReply)?;
        let config: Value =
            serde_json::from_str(encoded).map_err(|_| RuntimeError::UnexpectedConfig)?;
        let devices = config
            .get("devices")
            .ok_or(RuntimeError::UnexpectedConfig)?;
        if config.get("title").and_then(Value::as_str) != Some(self.endpoint.title.as_str())
            || devices
                .pointer("/capture/node_name")
                .or_else(|| devices.pointer("/capture/filename"))
                .and_then(Value::as_str)
                != Some(self.endpoint.capture_name.as_str())
            || devices
                .pointer("/playback/node_name")
                .and_then(Value::as_str)
                != Some(self.endpoint.playback_name.as_str())
        {
            return Err(RuntimeError::UnexpectedConfig);
        }
        Ok(config)
    }

    fn expected_render(
        &self,
        preset: &EqPreset,
        format: PcmFormat,
        reference: bool,
    ) -> Result<Arc<Value>, RuntimeError> {
        {
            let cached = self
                .expected_render
                .lock()
                .map_err(|_| RuntimeError::RuntimeUnavailable)?;
            if let Some(entry) = cached.as_ref() {
                if entry.matches(preset, format, reference) {
                    return Ok(Arc::clone(&entry.config));
                }
            }
        }
        // Calculate outside the lock. Concurrent callers may duplicate work,
        // but each receives only the conversion of its own complete input.
        let desired = if reference {
            super::peq::convert_reference(preset, format)
        } else {
            convert_preset(preset, format)
        }
        .map_err(RuntimeError::Conversion)?;
        let config =
            Arc::new(serde_json::to_value(desired).map_err(|_| RuntimeError::UnexpectedConfig)?);
        *self
            .expected_render
            .lock()
            .map_err(|_| RuntimeError::RuntimeUnavailable)? = Some(ExpectedRender {
            preset: preset.clone(),
            format,
            reference,
            config: Arc::clone(&config),
        });
        Ok(config)
    }
    pub(super) fn confirm_initial(
        &self,
        preset: &EqPreset,
        format: PcmFormat,
    ) -> Result<(), RuntimeError> {
        self.confirm_rendered(preset,format,false)
    }
    pub(super) fn confirm_rendered(&self,preset:&EqPreset,format:PcmFormat,reference:bool)->Result<(),RuntimeError>{
        let desired = self.expected_render(preset, format, reference)?;
        let config = self.config(self.endpoint.generation)?;
        if config
            .pointer("/devices/capture/type")
            .and_then(Value::as_str)
            != Some("RawFile")
            || config
                .pointer("/devices/capture/channels")
                .and_then(Value::as_u64)
                != Some(2)
            || config
                .pointer("/devices/capture/format")
                .and_then(Value::as_str)
                != Some(super::CAPTURE_FORMAT)
            || config
                .pointer("/devices/samplerate")
                .and_then(Value::as_u64)
                != Some(48000)
            || config
                .pointer("/devices/target_level")
                .and_then(Value::as_u64)
                != Some(4096)
            || config.pointer("/devices/resampler").is_some_and(|v| !v.is_null())
            || config
                .pointer("/devices/enable_rate_adjust")
                .and_then(Value::as_bool)
                != Some(false)
            || config
                .pointer("/devices/capture_samplerate")
                .is_some_and(|v| !v.is_null() && v.as_u64() != Some(48000))
            || self.volume_target(self.endpoint.generation)? > 0.001
            || !same_dsp(
                &config,
                &desired,
            )?
        {
            return Err(RuntimeError::UnexpectedConfig);
        }
        Ok(())
    }

    pub(super) fn probe_owned(&self) -> Result<(), RuntimeError> {
        let generation = self.endpoint.generation;
        self.config(generation)?;
        // With no MPD stream yet, CamillaDSP may report Inactive despite owning its nodes.
        Ok(())
    }

    fn running(&self, generation: u64) -> Result<(), RuntimeError> {
        let reply = self.request(generation, Command::GetState)?;
        match reply.get("value").and_then(Value::as_str) {
            Some("Running" | "Paused" | "Stalled") => Ok(()),
            _ => Err(RuntimeError::CamillaNotRunning),
        }
    }

    #[cfg(test)]
    pub fn published_preset(&self) -> Result<Option<String>, RuntimeError> {
        self.shared
            .published_preset
            .lock()
            .map(|value| value.clone())
            .map_err(|_| RuntimeError::RuntimeUnavailable)
    }

    pub fn health(&self) -> RuntimeHealth {
        if self.shared.poisoned.load(Ordering::Acquire) {
            RuntimeHealth::Poisoned
        } else if self.shared.applying.load(Ordering::Acquire) {
            RuntimeHealth::ApplyInProgress
        } else {
            RuntimeHealth::Healthy
        }
    }

    fn volume_target(&self, generation: u64) -> Result<f64, RuntimeError> {
        self.request(generation, Command::GetVolume)?
            .get("value")
            .and_then(Value::as_f64)
            .ok_or(RuntimeError::UnexpectedReply)
    }

    fn set_transition_gain(&self, generation: u64, db: f64) -> Result<(), RuntimeError> {
        self.request(generation, Command::SetVolume(db))?;
        if (self.volume_target(generation)? - db).abs() > 0.001 {
            return Err(RuntimeError::VerificationFailed);
        }
        Ok(())
    }

    pub(super) fn rest(&self) -> f64 { self.shared.rest_db.lock().map_or(0., |v| *v) }
    fn rest_at(&self, db: f64) { if let Ok(mut v) = self.shared.rest_db.lock() { *v = db; } }

    /// Moves the resting level with the fader's own ramp: no filter swap and no pause.
    pub(super) fn set_rest(&self, db: f64) -> Result<(), RuntimeError> {
        let generation = self.endpoint.generation;
        if self.shared.poisoned.load(Ordering::Acquire) { return Err(RuntimeError::RuntimePoisoned); }
        self.shared.applying.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| RuntimeError::ConcurrentApply)?;
        let _claim = ApplyClaim(&self.shared.applying);
        let result = self.set_transition_gain(generation, db);
        // After a doubtful answer, what the engine reports is the truth.
        match &result {
            Ok(()) => self.rest_at(db),
            Err(_) => if let Ok(seen) = self.volume_target(generation) { self.rest_at(seen); },
        }
        result
    }

    /// Highest sample sent to the output since the last reset; 1 is full scale.
    pub(super) fn playback_peak(&self) -> Result<f64, RuntimeError> {
        let reply = self.request(self.endpoint.generation, Command::GetPeaks)?;
        let peaks = reply.pointer("/value/playback").and_then(Value::as_array).ok_or(RuntimeError::UnexpectedReply)?;
        peaks.iter().try_fold(0f64, |most, v| v.as_f64().filter(|v| v.is_finite()).map(|v| most.max(v))).ok_or(RuntimeError::UnexpectedReply)
    }
    pub(super) fn reset_peaks(&self) -> Result<(), RuntimeError> {
        self.request(self.endpoint.generation, Command::ResetPeaks).map(|_| ())
    }

    /// How many dB the power of the last seconds changed from the input to the output.
    /// `None` when there was hardly any sound.
    pub(super) fn power_change(&self, seconds: f64) -> Result<Option<f64>, RuntimeError> {
        let reply = self.request(self.endpoint.generation, Command::GetLevels(seconds))?;
        let power = |side: &str| -> Result<f64, RuntimeError> {
            let channels = reply.pointer(&format!("/value/{side}")).and_then(Value::as_array).ok_or(RuntimeError::UnexpectedReply)?;
            Ok(channels.iter().filter_map(Value::as_f64).map(|db| 10f64.powf(db / 10.)).sum())
        };
        let (input, output) = (power("capture_rms")?, power("playback_rms")?);
        Ok((input > 1e-6 && output > 1e-9).then(|| 10. * (output / input).log10()))
    }

    /// Temporary filters. Always a full transition, even to the same filters, and always as long.
    pub(super) fn apply_trial(&self, generation: u64, preset: &EqPreset, format: PcmFormat, rest: f64) -> Result<(), RuntimeError> {
        self.apply_rendered_inner(generation, preset, format, false, true, TRANSITION_ATTENUATION_DB, TRANSITION_SETTLE, rest, Some(Instant::now() + TRIAL_TRANSITION), &|| true)
    }

    pub fn apply_preset(
        &self,
        generation: u64,
        preset: &EqPreset,
        format: PcmFormat,
    ) -> Result<(), RuntimeError> {
        self.apply_preset_inner(
            generation,
            preset,
            format,
            true,
            TRANSITION_ATTENUATION_DB,
            TRANSITION_SETTLE,
        )
    }

    fn apply_preset_inner(
        &self,
        generation: u64,
        preset: &EqPreset,
        format: PcmFormat,
        mitigate: bool,
        attenuation_db: f64,
        settle: Duration,
    ) -> Result<(), RuntimeError> {
        self.apply_rendered_inner(generation,preset,format,false,mitigate,attenuation_db,settle,0.,None,&||true)
    }
    pub(super) fn apply_comparison(&self,generation:u64,preset:&EqPreset,format:PcmFormat,reference:bool,valid:&dyn Fn()->bool)->Result<(),RuntimeError>{
        self.apply_rendered_inner(generation,preset,format,reference,true,TRANSITION_ATTENUATION_DB,TRANSITION_SETTLE,self.rest(),None,valid)
    }
    fn apply_rendered_inner(&self,generation:u64,preset:&EqPreset,format:PcmFormat,reference:bool,mitigate:bool,attenuation_db:f64,settle:Duration,next_rest:f64,until:Option<Instant>,valid:&dyn Fn()->bool)->Result<(),RuntimeError>{
        let rest=self.rest();
        let desired = if reference {super::peq::convert_reference(preset,format)}else{convert_preset(preset, format)}.map_err(RuntimeError::Conversion)?;
        self.current(generation)?;
        if !valid(){return Err(RuntimeError::IntentChanged)}
        if self.shared.poisoned.load(Ordering::Acquire) {
            return Err(RuntimeError::RuntimePoisoned);
        }
        self.shared
            .applying
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| RuntimeError::ConcurrentApply)?;
        let _claim = ApplyClaim(&self.shared.applying);
        if self.shared.poisoned.load(Ordering::Acquire) {
            return Err(RuntimeError::RuntimePoisoned);
        }
        self.running(generation)?;
        let previous = self.config(generation)?;
        if previous
            .pointer("/devices/samplerate")
            .and_then(Value::as_u64)
            != Some(u64::from(format.sample_rate_hz))
        {
            return Err(RuntimeError::UnexpectedConfig);
        }
        if previous
            .pointer("/devices/volume_ramp_time")
            .and_then(Value::as_f64)
            != Some(f64::from(VOLUME_RAMP_MS))
            || (self.volume_target(generation)? - rest).abs() > 0.001
        {
            return Err(RuntimeError::UnexpectedConfig);
        }
        let desired_value =
            serde_json::to_value(&desired).map_err(|_| RuntimeError::UnexpectedConfig)?;
        let patch = dsp_patch(&previous, &desired_value)?;
        // Main fader is temporary transition gain. Preset preamp remains in filters.
        if mitigate {
            if let Err(error) = self.set_transition_gain(generation, attenuation_db) {
                if error == RuntimeError::SessionStale {
                    return Err(error);
                }
                self.set_transition_gain(generation, rest).map_err(|_| {
                    self.shared.poisoned.store(true, Ordering::Release);
                    RuntimeError::RollbackFailed
                })?;
                return Err(error);
            }
            std::thread::sleep(settle);
        }
        // An intervening transport/config choice revokes the filter swap during settle.
        if !valid(){
            self.set_transition_gain(generation,rest).map_err(|_|{self.shared.poisoned.store(true,Ordering::Release);RuntimeError::RollbackFailed})?;
            return Err(RuntimeError::IntentChanged);
        }
        let update = self
            .request(generation, Command::PatchConfig(patch))
            .and_then(|_| self.verify(generation, &desired_value, &previous))
            .and_then(|_| {
                if mitigate {
                    if let Some(until) = until { std::thread::sleep(until.saturating_duration_since(Instant::now())); }
                    self.set_transition_gain(generation, next_rest)
                } else {
                    Ok(())
                }
            });
        if let Err(error) = update {
            if error == RuntimeError::SessionStale {
                return Err(error);
            }
            if !valid(){
                self.shared.poisoned.store(true,Ordering::Release);
                let _=self.set_transition_gain(generation,TRANSITION_ATTENUATION_DB);
                return Err(RuntimeError::RollbackFailed);
            }
            let rollback = (|| {
                let observed = self.config(generation)?;
                let restore = dsp_patch(&observed, &previous)?;
                self.request(generation, Command::PatchConfig(restore))?;
                self.verify(generation, &previous, &previous)?;
                self.set_transition_gain(generation, rest)
            })();
            if let Err(rollback_error) = rollback {
                self.shared.poisoned.store(true, Ordering::Release);
                // The effective config is unknown. Keep the owned session attenuated
                // and reject later applies until the supervisor recovers the session.
                if let Err(gain_error) =
                    self.set_transition_gain(generation, TRANSITION_ATTENUATION_DB)
                {
                    eprintln!("DSP rollback and fail-safe attenuation failed: {rollback_error:?}; {gain_error:?}");
                }
                return Err(RuntimeError::RollbackFailed);
            }
            return Err(error);
        }
        if mitigate { self.rest_at(next_rest); }
        self.current(generation)?;
        *self
            .shared
            .published_preset
            .lock()
            .map_err(|_| RuntimeError::RuntimeUnavailable)? = if reference {None}else{Some(preset.id.clone())};
        Ok(())
    }

    fn verify(
        &self,
        generation: u64,
        expected: &Value,
        baseline: &Value,
    ) -> Result<(), RuntimeError> {
        let deadline = Instant::now() + VERIFY_TIMEOUT;
        loop {
            let current = self.config(generation)?;
            if current.get("devices") != baseline.get("devices") {
                return Err(RuntimeError::UnexpectedConfig);
            }
            if same_dsp(&current, expected)? {
                self.running(generation)?;
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(RuntimeError::VerificationFailed);
            }
            std::thread::sleep(VERIFY_INTERVAL);
        }
    }
}

fn dsp_patch(from: &Value, to: &Value) -> Result<Value, RuntimeError> {
    let previous = from.get("filters").and_then(Value::as_object);
    let next = to.get("filters").and_then(Value::as_object);
    let pipeline = to.get("pipeline").ok_or(RuntimeError::UnexpectedConfig)?;
    let mut filters = Map::new();
    if let Some(previous) = previous {
        for key in previous.keys() {
            if !key.starts_with("peq_") {
                return Err(RuntimeError::UnexpectedConfig);
            }
            filters.insert(key.clone(), Value::Null);
        }
    }
    if let Some(next) = next {
        for (key, value) in next {
            filters.insert(key.clone(), value.clone());
        }
    }
    Ok(json!({"filters":filters,"pipeline":pipeline}))
}

#[derive(Deserialize, serde::Serialize)]
struct DspView {
    #[serde(default)]
    filters: Option<BTreeMap<String, CamillaFilter>>,
    #[serde(default)]
    pipeline: Option<Vec<CamillaPipelineStep>>,
}

fn same_dsp(left: &Value, right: &Value) -> Result<bool, RuntimeError> {
    let left: DspView =
        serde_json::from_value(left.clone()).map_err(|_| RuntimeError::UnexpectedConfig)?;
    let right: DspView =
        serde_json::from_value(right.clone()).map_err(|_| RuntimeError::UnexpectedConfig)?;
    let normalized_left = json!({"filters":left.filters.unwrap_or_default(),"pipeline":left.pipeline.unwrap_or_default()});
    let normalized_right = json!({"filters":right.filters.unwrap_or_default(),"pipeline":right.pipeline.unwrap_or_default()});
    Ok(numeric_eq(&normalized_left, &normalized_right))
}

fn numeric_eq(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() <= 0.00001,
            _ => false,
        },
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| numeric_eq(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| numeric_eq(value, other)))
        }
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::equalizer::flat_preset;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Barrier;

    struct FakeState {
        config: Mutex<Value>,
        volume: Mutex<f64>,
        peak: Mutex<f64>,
        patches: AtomicUsize,
        reject_patch: AtomicUsize,
        skip_patch: AtomicUsize,
        timeout_patch: AtomicUsize,
        drop_patch: AtomicUsize,
        stale_on_patch: AtomicUsize,
        stale_patch: AtomicBool,
        unavailable: AtomicBool,
        generation: Arc<AtomicU64>,
        entered: Option<Arc<Barrier>>,
        release: Option<Arc<Barrier>>,
    }

    #[derive(Clone)]
    struct FakeTransport(Arc<FakeState>);

    impl RuntimeTransport for FakeTransport {
        fn request(&self, _: u16, command: Value) -> Result<Value, RuntimeError> {
            if self.0.unavailable.load(Ordering::SeqCst) {
                return Err(RuntimeError::WebSocketConnectFailed);
            }
            if command == json!("GetState") {
                return Ok(json!({"GetState":{"result":"Ok","value":"Running"}}));
            }
            if command == json!("GetConfigJson") {
                let config = self.0.config.lock().unwrap().to_string();
                return Ok(json!({"GetConfigJson":{"result":"Ok","value":config}}));
            }
            if command == json!("GetVolume") {
                return Ok(
                    json!({"GetVolume":{"result":"Ok","value":*self.0.volume.lock().unwrap()}}),
                );
            }
            if command == json!("GetSignalPeaksSinceStart") {
                let peak = *self.0.peak.lock().unwrap();
                return Ok(json!({"GetSignalPeaksSinceStart":{"result":"Ok","value":{"playback":[peak / 2., peak],"capture":[1.0, 1.0]}}}));
            }
            if command.get("GetSignalLevelsSince").is_some() {
                return Ok(json!({"GetSignalLevelsSince":{"result":"Ok","value":{"playback_rms":[-23.0, -23.0],"capture_rms":[-20.0, -20.0],"playback_peak":[-1.0, -1.0],"capture_peak":[0.0, 0.0]}}}));
            }
            if command == json!("ResetSignalPeaksSinceStart") {
                *self.0.peak.lock().unwrap() = 0.;
                return Ok(json!({"ResetSignalPeaksSinceStart":{"result":"Ok"}}));
            }
            if let Some(volume) = command.get("SetVolume").and_then(Value::as_f64) {
                *self.0.volume.lock().unwrap() = volume;
                return Ok(json!({"SetVolume":{"result":"Ok"}}));
            }
            let patch = command
                .get("PatchConfig")
                .ok_or(RuntimeError::UnexpectedReply)?;
            let number = self.0.patches.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some(barrier) = &self.0.entered {
                if number == 1 {
                    barrier.wait();
                }
            }
            if let Some(barrier) = &self.0.release {
                if number == 1 {
                    barrier.wait();
                }
            }
            if self.0.stale_patch.swap(false, Ordering::SeqCst) {
                self.0.generation.store(99, Ordering::SeqCst);
            }
            if self.0.stale_on_patch.load(Ordering::SeqCst) == number {
                self.0.generation.store(99, Ordering::SeqCst);
            }
            if self.0.timeout_patch.load(Ordering::SeqCst) == number {
                return Err(RuntimeError::RequestTimeout);
            }
            if self.0.drop_patch.load(Ordering::SeqCst) == number {
                return Err(RuntimeError::WebSocketConnectFailed);
            }
            if self.0.reject_patch.load(Ordering::SeqCst) == number {
                return Ok(json!({"PatchConfig":{"result":{"ConfigValidationError":"rejected"}}}));
            }
            if self.0.skip_patch.load(Ordering::SeqCst) != number {
                let mut config = self.0.config.lock().unwrap();
                if let Some(filters) = patch.get("filters").and_then(Value::as_object) {
                    let destination = config["filters"].as_object_mut();
                    if destination.is_none() {
                        config["filters"] = json!({});
                    }
                    let destination = config["filters"].as_object_mut().unwrap();
                    for (key, value) in filters {
                        if value.is_null() {
                            destination.remove(key);
                        } else {
                            destination.insert(key.clone(), value.clone());
                        }
                    }
                }
                config["pipeline"] = patch["pipeline"].clone();
            }
            Ok(json!({"PatchConfig":{"result":"Ok"}}))
        }
    }

    fn fixture(rate: u32) -> (Arc<CamillaRuntimeController<FakeTransport>>, Arc<FakeState>) {
        let generation = Arc::new(AtomicU64::new(7));
        let state = Arc::new(FakeState {
            config: Mutex::new(
                json!({"title":"private_token","devices":{"samplerate":rate,"volume_ramp_time":40,"capture":{"node_name":"cap"},"playback":{"node_name":"play"}},"filters":null,"pipeline":[]}),
            ),
            volume: Mutex::new(0.0),
            peak: Mutex::new(0.0),
            patches: AtomicUsize::new(0),
            reject_patch: AtomicUsize::new(0),
            skip_patch: AtomicUsize::new(0),
            timeout_patch: AtomicUsize::new(0),
            drop_patch: AtomicUsize::new(0),
            stale_on_patch: AtomicUsize::new(0),
            stale_patch: AtomicBool::new(false),
            unavailable: AtomicBool::new(false),
            generation: Arc::clone(&generation),
            entered: None,
            release: None,
        });
        let endpoint = RuntimeEndpoint {
            port: 1234,
            title: "private_token".into(),
            generation: 7,
            capture_name: "cap".into(),
            playback_name: "play".into(),
        };
        let controller = Arc::new(CamillaRuntimeController::new(
            endpoint,
            generation,
            Arc::new(RuntimeShared::default()),
            FakeTransport(Arc::clone(&state)),
        ));
        (controller, state)
    }

    fn pcm(rate: u32) -> PcmFormat {
        PcmFormat {
            sample_rate_hz: rate,
            channels: 2,
        }
    }

    #[test]
    fn a_saturated_headphone_comes_down_one_db_at_a_time_without_swapping_filters_until_its_floor() {
        let (controller, state) = fixture(48000);
        let format = PcmFormat { sample_rate_hz: 48000, channels: 2 };
        let mut preset = flat_preset();
        preset.id = "hp-test".into();
        (preset.bands[0].enabled, preset.bands[0].gain_db) = (true, 6.);
        controller.apply_preset_inner(7, &preset, format, true, -60., Duration::ZERO).unwrap();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut watch = super::super::level::Watch::new(start);
        let mut levels = Vec::new();
        *state.peak.lock().unwrap() = 1.4; // left over from before the change: not counted
        for ms in (0..60_000).step_by(500) {
            if let Some(level) = watch.tick(&controller, &preset, at(ms)) { levels.push((ms, level)); }
            if ms >= 1500 { *state.peak.lock().unwrap() = 1.2; }
        }
        assert_eq!(levels.iter().map(|(_, level)| level.round()).collect::<Vec<_>>(), [-4., -5., -6., -7.]);
        assert!(levels.windows(2).all(|pair| pair[1].0 - pair[0].0 >= 5000), "{levels:?}");
        assert!((*state.volume.lock().unwrap() + 4.).abs() < 1e-6);
        assert_eq!(state.patches.load(Ordering::SeqCst), 1);
        // The A/B keeps that level on both sides; the next adjustment starts from its own.
        controller.apply_comparison(7, &preset, format, true, &|| true).unwrap();
        assert!((*state.volume.lock().unwrap() + 4.).abs() < 1e-6);
        controller.apply_preset(7, &preset, format).unwrap();
        assert_eq!((*state.volume.lock().unwrap(), controller.rest()), (0., 0.));
    }

    #[test]
    fn a_trial_always_makes_the_whole_transition_and_gives_the_level_back() {
        let (controller, state) = fixture(48000);
        let format = PcmFormat { sample_rate_hz: 48000, channels: 2 };
        let mut preset = flat_preset();
        preset.id = "hp-test".into();
        controller.apply_preset(7, &preset, format).unwrap();
        controller.set_rest(-2.).unwrap();
        // The same filters twice: skipping the second would tell that nothing changed.
        for patches in [2, 3] {
            let started = Instant::now();
            controller.apply_trial(7, &preset, format, 0.).unwrap();
            assert!(started.elapsed() >= TRIAL_TRANSITION);
            assert_eq!((state.patches.load(Ordering::SeqCst), *state.volume.lock().unwrap()), (patches, 0.));
        }
        controller.apply_trial(7, &preset, format, -2.).unwrap();
        assert_eq!((*state.volume.lock().unwrap(), controller.rest()), (-2., -2.));
        assert!((controller.power_change(5.).unwrap().unwrap() + 3.).abs() < 1e-9);
    }

    #[test]
    fn full_scale_music_and_manual_presets_never_lower_the_level() {
        let (controller, state) = fixture(48000);
        let mut preset = flat_preset();
        (preset.bands[0].enabled, preset.bands[0].gain_db) = (true, 6.);
        let start = Instant::now();
        for (id, peak) in [("hp-test", 1.), ("user_test", 1.5)] {
            preset.id = id.into();
            let mut watch = super::super::level::Watch::new(start);
            for s in 1..20 {
                assert_eq!(watch.tick(&controller, &preset, start + Duration::from_secs(s)), None);
                *state.peak.lock().unwrap() = peak;
            }
        }
        assert_eq!(*state.volume.lock().unwrap(), 0.);
    }

    #[test]
    fn consumer_clock_topology_requires_no_resampler_and_disabled_rate_adjust() {
        let (controller,state)=fixture(48000);let preset=flat_preset();
        let dsp=serde_json::to_value(convert_preset(&preset,pcm(48000)).unwrap()).unwrap();
        let baseline=json!({"title":"private_token","devices":{"samplerate":48000,"target_level":4096,"enable_rate_adjust":false,"capture":{"type":"RawFile","channels":2,"format":"F32_LE","filename":"cap"},"playback":{"node_name":"play"}},"filters":dsp["filters"],"pipeline":dsp["pipeline"]});
        *state.config.lock().unwrap()=baseline.clone();controller.confirm_initial(&preset,pcm(48000)).unwrap();
        for resampler in [json!({"type":"AsyncSinc","profile":"Balanced"}),json!({"type":"AsyncPoly","interpolation":"Linear"})] {
            let mut wrong=baseline.clone();wrong["devices"]["resampler"]=resampler;*state.config.lock().unwrap()=wrong;
            assert_eq!(controller.confirm_initial(&preset,pcm(48000)),Err(RuntimeError::UnexpectedConfig));
        }
        let mut wrong=baseline.clone();wrong["devices"]["enable_rate_adjust"]=json!(true);*state.config.lock().unwrap()=wrong;
        assert_eq!(controller.confirm_initial(&preset,pcm(48000)),Err(RuntimeError::UnexpectedConfig));
        let mut with_null=baseline;with_null["devices"]["resampler"]=Value::Null;*state.config.lock().unwrap()=with_null;
        controller.confirm_initial(&preset,pcm(48000)).unwrap();assert_eq!(state.patches.load(Ordering::SeqCst),0);
    }

    #[test]
    fn expected_render_cache_reuses_only_the_complete_unchanged_input() {
        let (controller, _) = fixture(48000);
        let preset = flat_preset();
        let original = controller
            .expected_render(&preset, pcm(48000), false)
            .unwrap();
        for _ in 0..32 {
            assert!(Arc::ptr_eq(
                &original,
                &controller
                    .expected_render(&preset, pcm(48000), false)
                    .unwrap()
            ));
        }
        let mut variants = Vec::new();
        let mut p = preset.clone();
        p.preamp_db = -0.0;
        variants.push(p);
        let mut p = preset.clone();
        p.bands[0].gain_db = -0.0;
        variants.push(p);
        let mut p = preset.clone();
        p.id = "other".into();
        variants.push(p);
        let mut p = preset.clone();
        p.name = "Other".into();
        variants.push(p);
        let mut p = preset.clone();
        p.preamp_db = -2.;
        variants.push(p);
        let mut p = preset.clone();
        p.bands[0].id = "other_band".into();
        variants.push(p);
        let mut p = preset.clone();
        p.bands[0].enabled = false;
        variants.push(p);
        let mut p = preset.clone();
        p.bands[0].frequency_hz = 60.;
        variants.push(p);
        let mut p = preset.clone();
        p.bands[0].gain_db = -2.;
        variants.push(p);
        let mut p = preset.clone();
        p.bands[0].q = 2.;
        variants.push(p);
        let mut p = preset.clone();
        p.bands[0].filter_type = crate::equalizer::EqFilterType::LowShelf;
        variants.push(p);
        let mut p = preset.clone();
        p.bands.swap(0, 1);
        variants.push(p);
        for variant in variants {
            let prior = controller
                .expected_render(&preset, pcm(48000), false)
                .unwrap();
            let next = controller
                .expected_render(&variant, pcm(48000), false)
                .unwrap();
            assert!(!Arc::ptr_eq(&prior, &next));
            assert_eq!(
                *next,
                serde_json::to_value(convert_preset(&variant, pcm(48000)).unwrap()).unwrap()
            );
        }
        let before = controller
            .expected_render(&preset, pcm(48000), false)
            .unwrap();
        let reference = controller
            .expected_render(&preset, pcm(48000), true)
            .unwrap();
        assert!(!Arc::ptr_eq(&before, &reference));
        let other_rate = controller
            .expected_render(&preset, pcm(44100), true)
            .unwrap();
        assert!(!Arc::ptr_eq(&reference, &other_rate));
        assert!(controller
            .expected_render(
                &preset,
                PcmFormat {
                    sample_rate_hz: 48000,
                    channels: 1
                },
                false
            )
            .is_err());
        assert!(controller.expected_render(&preset, pcm(0), false).is_err());
        let mut invalid = preset.clone();
        invalid.bands[0].q = f64::NAN;
        assert!(controller
            .expected_render(&invalid, pcm(48000), false)
            .is_err());
        invalid = preset;
        invalid.preamp_db = 24.;
        assert!(controller
            .expected_render(&invalid, pcm(48000), false)
            .is_err());
        // Failed conversions neither become entries nor overwrite a valid one.
        assert!(Arc::ptr_eq(
            &other_rate,
            &controller
                .expected_render
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .config
        ));
    }

    #[test]
    fn expected_render_cache_matches_uncached_presets_and_reference_exactly() {
        let (controller, _) = fixture(48000);
        for preset in crate::equalizer::built_in_presets() {
            for rate in [44100, 48000, 96000] {
                for reference in [false, true] {
                    let direct = if reference {
                        super::super::peq::convert_reference(&preset, pcm(rate))
                    } else {
                        convert_preset(&preset, pcm(rate))
                    };
                    match direct {
                        Ok(config) => {
                            let expected = serde_json::to_value(config).unwrap();
                            let cached = controller
                                .expected_render(&preset, pcm(rate), reference)
                                .unwrap();
                            assert_eq!(*cached, expected);
                            assert!(Arc::ptr_eq(
                                &cached,
                                &controller
                                    .expected_render(&preset, pcm(rate), reference)
                                    .unwrap()
                            ));
                        }
                        Err(error) => assert_eq!(
                            controller
                                .expected_render(&preset, pcm(rate), reference)
                                .unwrap_err(),
                            RuntimeError::Conversion(error)
                        ),
                    }
                }
            }
        }
    }

    #[test]
    fn cached_expected_render_still_detects_runtime_drift_disconnect_and_stale_session() {
        let (controller, state) = fixture(48000);
        let preset = flat_preset();
        let dsp = controller
            .expected_render(&preset, pcm(48000), false)
            .unwrap();
        let baseline = json!({"title":"private_token","devices":{"samplerate":48000,"target_level":4096,"enable_rate_adjust":false,"capture":{"type":"RawFile","channels":2,"format":"F32_LE","filename":"cap"},"playback":{"node_name":"play"}},"filters":dsp["filters"],"pipeline":dsp["pipeline"]});
        *state.config.lock().unwrap() = baseline.clone();
        controller.confirm_initial(&preset, pcm(48000)).unwrap();
        for (pointer, value) in [
            ("/filters/peq_preamp/parameters/gain", json!(0.)),
            ("/pipeline", json!([])),
            ("/title", json!("foreign")),
            ("/devices/capture/filename", json!("foreign")),
            ("/devices/playback/node_name", json!("foreign")),
            ("/devices/target_level", json!(1024)),
            ("/devices/enable_rate_adjust", json!(true)),
        ] {
            let mut wrong = baseline.clone();
            *wrong.pointer_mut(pointer).unwrap() = value;
            *state.config.lock().unwrap() = wrong;
            assert_eq!(
                controller.confirm_initial(&preset, pcm(48000)),
                Err(RuntimeError::UnexpectedConfig),
                "{pointer}"
            );
            assert!(Arc::ptr_eq(
                &dsp,
                &controller
                    .expected_render(&preset, pcm(48000), false)
                    .unwrap()
            ));
        }
        *state.config.lock().unwrap() = baseline;
        *state.volume.lock().unwrap() = 1.;
        assert_eq!(
            controller.confirm_initial(&preset, pcm(48000)),
            Err(RuntimeError::UnexpectedConfig)
        );
        *state.volume.lock().unwrap() = 0.;
        controller.confirm_initial(&preset, pcm(48000)).unwrap();
        state.unavailable.store(true, Ordering::SeqCst);
        assert_eq!(
            controller.confirm_initial(&preset, pcm(48000)),
            Err(RuntimeError::WebSocketConnectFailed)
        );
        state.unavailable.store(false, Ordering::SeqCst);
        state.generation.store(8, Ordering::SeqCst);
        assert_eq!(
            controller.confirm_initial(&preset, pcm(48000)),
            Err(RuntimeError::SessionStale)
        );
        assert_eq!(state.patches.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn concurrent_expected_render_callers_receive_their_own_conversion() {
        let (controller, _) = fixture(48000);
        let handles: Vec<_> = [false, true]
            .into_iter()
            .map(|reference| {
                let controller = Arc::clone(&controller);
                std::thread::spawn(move || {
                    let mut preset = flat_preset();
                    preset.bands[0].enabled = true;
                    preset.bands[0].gain_db = -2.;
                    let direct = if reference {
                        super::super::peq::convert_reference(&preset, pcm(48000))
                    } else {
                        convert_preset(&preset, pcm(48000))
                    }
                    .unwrap();
                    let expected = serde_json::to_value(direct).unwrap();
                    for _ in 0..16 {
                        assert_eq!(
                            *controller
                                .expected_render(&preset, pcm(48000), reference)
                                .unwrap(),
                            expected
                        );
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
    }
    #[test]
    fn flat_one_band_and_ten_band_apply_only_after_observed_config() {
        for rate in [44_100, 48_000, 96_000] {
            let (controller, state) = fixture(rate);
            let mut flat = flat_preset();
            assert_eq!(controller.published_preset().unwrap(), None);
            controller.apply_preset(7, &flat, pcm(rate)).unwrap();
            assert_eq!(*state.volume.lock().unwrap(), 0.0);
            assert_eq!(
                controller.published_preset().unwrap(),
                Some(flat.id.clone())
            );
            assert_eq!(
                state.config.lock().unwrap()["pipeline"]
                    .as_array()
                    .unwrap()
                    .len(),
                11
            );
            flat.bands.truncate(1);
            flat.id = "one".into();
            controller.apply_preset(7, &flat, pcm(rate)).unwrap();
            assert_eq!(*state.volume.lock().unwrap(), 0.0);
            assert_eq!(controller.published_preset().unwrap(), Some("one".into()));
            assert_eq!(
                state.config.lock().unwrap()["pipeline"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            assert_eq!(state.config.lock().unwrap()["devices"]["samplerate"], rate);
        }
    }

    #[test]
    fn selected_canonical_style_is_rendered_once_and_published_with_the_same_id() {
        let (controller, state) = fixture(48_000);
        let preset = crate::equalizer::built_in_presets().into_iter()
            .find(|preset| preset.id == "style_rock_v2").unwrap();
        let expected = convert_preset(&preset, pcm(48_000)).unwrap();
        controller.apply_preset(7, &preset, pcm(48_000)).unwrap();
        let actual = state.config.lock().unwrap();
        assert_eq!(actual["filters"], serde_json::to_value(&expected.filters).unwrap());
        assert_eq!(actual["pipeline"], serde_json::to_value(&expected.pipeline).unwrap());
        assert_eq!(actual["pipeline"].as_array().unwrap().len(),
            preset.bands.iter().filter(|band| band.enabled).count() + 1);
        assert_eq!(controller.published_preset().unwrap(), Some("style_rock_v2".into()));
    }

    #[test]
    fn restored_moods_resolve_and_apply_once_in_the_simulated_dsp() {
        let (controller, state) = fixture(48_000);
        let mood_ids = [
            "mood_balanced_v2", "mood_relaxing_v2", "mood_energetic_v2", "mood_cozy_v2",
        ];
        for id in mood_ids {
            let mut config = crate::equalizer::EqualizerConfig::default();
            let reference = crate::equalizer::PresetRef::BuiltIn { id: id.into() };
            config.set_active_preset(reference.clone()).unwrap();
            config.validate().unwrap();
            let selected = config.active().unwrap();
            assert_eq!(selected.id, id, "saved mood ID resolves directly");
            let expected = convert_preset(&selected, pcm(48_000)).unwrap();
            assert_eq!(expected.filters.len(), selected.bands.iter().filter(|band| band.enabled).count() + 1);
            controller.apply_preset(7, &selected, pcm(48_000)).unwrap();
            let actual = state.config.lock().unwrap();
            assert_eq!(actual["filters"], serde_json::to_value(&expected.filters).unwrap());
            assert_eq!(actual["pipeline"], serde_json::to_value(&expected.pipeline).unwrap());
            assert_eq!(controller.published_preset().unwrap(), Some(id.into()));
            drop(actual);
        }
    }

    #[test]
    fn retired_active_style_resolves_and_publishes_its_single_canonical_profile() {
        let (controller, state) = fixture(48_000);
        let mut config = crate::equalizer::EqualizerConfig::default();
        config.active_preset = crate::equalizer::PresetRef::BuiltIn {
            id: "style_reggae_v2".into(),
        };
        config.validate().unwrap();
        let resolved = config.active().unwrap();
        assert_eq!(resolved.id, "style_deep_bass_v1");
        let expected = convert_preset(&resolved, pcm(48_000)).unwrap();
        controller.apply_preset(7, &resolved, pcm(48_000)).unwrap();
        let actual = state.config.lock().unwrap();
        assert_eq!(actual["filters"], serde_json::to_value(&expected.filters).unwrap());
        assert_eq!(actual["pipeline"], serde_json::to_value(&expected.pipeline).unwrap());
        assert_eq!(controller.published_preset().unwrap(), Some("style_deep_bass_v1".into()));
    }

    #[test]
    fn zero_gain_enable_disable_and_frequency_gain_q_update_do_not_leave_old_filters() {
        let (controller, state) = fixture(48_000);
        let mut preset = flat_preset();
        preset.bands.truncate(1);
        controller.apply_preset(7, &preset, pcm(48_000)).unwrap();
        let name = state.config.lock().unwrap()["pipeline"][1]["names"][0]
            .as_str()
            .unwrap()
            .to_owned();
        preset.bands[0].gain_db = 3.0;
        preset.bands[0].frequency_hz = 1100.0;
        preset.bands[0].q = 2.0;
        controller.apply_preset(7, &preset, pcm(48_000)).unwrap();
        let new_name = state.config.lock().unwrap()["pipeline"][1]["names"][0]
            .as_str()
            .unwrap()
            .to_owned();
        assert_ne!(new_name, name);
        assert!(state.config.lock().unwrap()["filters"][&name].is_null());
        assert_eq!(
            state.config.lock().unwrap()["filters"][&new_name]["parameters"],
            json!({"type":"Peaking","freq":1100.0,"gain":3.0,"q":2.0})
        );
        preset.bands[0].gain_db = 0.0;
        controller.apply_preset(7, &preset, pcm(48_000)).unwrap();
        let zero_name = state.config.lock().unwrap()["pipeline"][1]["names"][0]
            .as_str()
            .unwrap()
            .to_owned();
        assert_ne!(zero_name, new_name);
        assert!(state.config.lock().unwrap()["filters"][&new_name].is_null());
        assert_eq!(
            state.config.lock().unwrap()["filters"][&zero_name]["parameters"]["gain"],
            0.0
        );
        preset.bands[0].enabled = false;
        controller.apply_preset(7, &preset, pcm(48_000)).unwrap();
        assert!(state.config.lock().unwrap()["filters"].get(&name).is_none());
        assert_eq!(
            state.config.lock().unwrap()["pipeline"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        preset.bands[0].enabled = true;
        controller.apply_preset(7, &preset, pcm(48_000)).unwrap();
        assert!(state.config.lock().unwrap()["filters"]
            .get(&zero_name)
            .is_some());
    }

    #[test]
    fn unavailable_wrong_identity_and_format_fail_before_patch() {
        let (controller, state) = fixture(48_000);
        let preset = flat_preset();
        state.unavailable.store(true, Ordering::SeqCst);
        assert_eq!(
            controller.apply_preset(7, &preset, pcm(48_000)),
            Err(RuntimeError::WebSocketConnectFailed)
        );
        state.unavailable.store(false, Ordering::SeqCst);
        state.config.lock().unwrap()["title"] = json!("foreign");
        assert_eq!(
            controller.apply_preset(7, &preset, pcm(48_000)),
            Err(RuntimeError::UnexpectedConfig)
        );
        state.config.lock().unwrap()["title"] = json!("private_token");
        assert_eq!(
            controller.apply_preset(7, &preset, pcm(44_100)),
            Err(RuntimeError::UnexpectedConfig)
        );
        assert_eq!(state.patches.load(Ordering::SeqCst), 0);
        assert_eq!(controller.published_preset().unwrap(), None);
    }

    #[test]
    fn rejection_and_timeout_restore_previous_and_do_not_publish() {
        for timeout in [false, true] {
            let (controller, state) = fixture(48_000);
            let flat = flat_preset();
            controller.apply_preset(7, &flat, pcm(48_000)).unwrap();
            let before = state.config.lock().unwrap().clone();
            let mut changed = flat.clone();
            changed.id = "changed".into();
            changed.bands[0].gain_db = 6.0;
            let next = state.patches.load(Ordering::SeqCst) + 1;
            if timeout {
                state.timeout_patch.store(next, Ordering::SeqCst);
            } else {
                state.reject_patch.store(next, Ordering::SeqCst);
            }
            assert_eq!(
                controller.apply_preset(7, &changed, pcm(48_000)),
                Err(if timeout {
                    RuntimeError::RequestTimeout
                } else {
                    RuntimeError::ApplyRejected
                })
            );
            assert!(same_dsp(&state.config.lock().unwrap(), &before).unwrap());
            assert_eq!(controller.published_preset().unwrap(), Some(flat.id));
            assert_eq!(*state.volume.lock().unwrap(), 0.0);
            assert_eq!(controller.health(), RuntimeHealth::Healthy);
        }
    }

    #[test]
    fn verification_mismatch_rolls_back_and_rollback_failure_is_distinct() {
        let (controller, state) = fixture(48_000);
        let preset = flat_preset();
        state.skip_patch.store(1, Ordering::SeqCst);
        assert_eq!(
            controller.apply_preset(7, &preset, pcm(48_000)),
            Err(RuntimeError::VerificationFailed)
        );
        assert_eq!(controller.published_preset().unwrap(), None);
        assert_eq!(*state.volume.lock().unwrap(), 0.0);
        assert_eq!(controller.health(), RuntimeHealth::Healthy);
        assert!(state.config.lock().unwrap()["pipeline"]
            .as_array()
            .unwrap()
            .is_empty());
        let (controller, state) = fixture(48_000);
        state.skip_patch.store(1, Ordering::SeqCst);
        state.reject_patch.store(2, Ordering::SeqCst);
        assert_eq!(
            controller.apply_preset(7, &preset, pcm(48_000)),
            Err(RuntimeError::RollbackFailed)
        );
        assert_eq!(controller.published_preset().unwrap(), None);
        assert_eq!(*state.volume.lock().unwrap(), TRANSITION_ATTENUATION_DB);
        assert_eq!(controller.health(), RuntimeHealth::Poisoned);
        assert_eq!(
            controller.apply_preset(7, &preset, pcm(48_000)),
            Err(RuntimeError::RuntimePoisoned)
        );
        *state.volume.lock().unwrap() = 0.0;
        assert_eq!(
            controller.apply_preset(7, &preset, pcm(48_000)),
            Err(RuntimeError::RuntimePoisoned)
        );
    }

    #[test]
    fn websocket_drop_during_patch_rolls_back_and_consecutive_applies_clear_gain() {
        let (controller, state) = fixture(48_000);
        let mut a = flat_preset();
        a.id = "a".into();
        a.bands[0].gain_db = 6.0;
        let mut b = a.clone();
        b.id = "b".into();
        b.bands[0].gain_db = -6.0;
        controller.apply_preset(7, &a, pcm(48_000)).unwrap();
        let before = state.config.lock().unwrap().clone();
        state.drop_patch.store(2, Ordering::SeqCst);
        assert_eq!(
            controller.apply_preset(7, &b, pcm(48_000)),
            Err(RuntimeError::WebSocketConnectFailed)
        );
        assert!(same_dsp(&state.config.lock().unwrap(), &before).unwrap());
        assert_eq!(controller.published_preset().unwrap(), Some("a".into()));
        assert_eq!(*state.volume.lock().unwrap(), 0.0);
        state.drop_patch.store(0, Ordering::SeqCst);
        for preset in [&b, &a, &b, &a] {
            controller.apply_preset(7, preset, pcm(48_000)).unwrap();
            assert_eq!(*state.volume.lock().unwrap(), 0.0);
        }
    }

    #[test]
    fn stale_generation_during_rollback_never_publishes() {
        let (controller, state) = fixture(48_000);
        state.skip_patch.store(1, Ordering::SeqCst);
        state.stale_on_patch.store(2, Ordering::SeqCst);
        assert_eq!(
            controller.apply_preset(7, &flat_preset(), pcm(48_000)),
            Err(RuntimeError::RollbackFailed)
        );
        assert_eq!(controller.published_preset().unwrap(), None);
    }

    #[test]
    fn real_socket_close_is_distinct_from_timeout() {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            socket.read().unwrap();
            socket.get_mut().shutdown(std::net::Shutdown::Both).unwrap();
        });
        assert_eq!(
            LocalWebSocketTransport.request(port, json!("GetState")),
            Err(RuntimeError::WebSocketClosed)
        );
        server.join().unwrap();
        assert_eq!(
            classify_socket_error(tungstenite::Error::Io(std::io::Error::from(
                std::io::ErrorKind::TimedOut,
            ))),
            RuntimeError::RequestTimeout
        );
        assert_eq!(
            classify_socket_error(tungstenite::Error::Io(std::io::Error::from(
                std::io::ErrorKind::PermissionDenied,
            ))),
            RuntimeError::WebSocketTransportFailed
        );
    }

    #[test]
    fn stale_completion_never_publishes_to_new_session() {
        let (controller, state) = fixture(48_000);
        state.stale_patch.store(true, Ordering::SeqCst);
        assert_eq!(
            controller.apply_preset(7, &flat_preset(), pcm(48_000)),
            Err(RuntimeError::SessionStale)
        );
        assert_eq!(controller.published_preset().unwrap(), None);
        assert_eq!(
            controller.apply_preset(7, &flat_preset(), pcm(48_000)),
            Err(RuntimeError::SessionStale)
        );
    }

    #[test]
    fn concurrent_apply_is_rejected_without_interleaving() {
        let generation = Arc::new(AtomicU64::new(7));
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let state = Arc::new(FakeState {
            config: Mutex::new(
                json!({"title":"private_token","devices":{"samplerate":48000,"volume_ramp_time":40,"capture":{"node_name":"cap"},"playback":{"node_name":"play"}},"filters":null,"pipeline":[]}),
            ),
            volume: Mutex::new(0.0),
            peak: Mutex::new(0.0),
            patches: AtomicUsize::new(0),
            reject_patch: AtomicUsize::new(0),
            skip_patch: AtomicUsize::new(0),
            timeout_patch: AtomicUsize::new(0),
            drop_patch: AtomicUsize::new(0),
            stale_on_patch: AtomicUsize::new(0),
            stale_patch: AtomicBool::new(false),
            unavailable: AtomicBool::new(false),
            generation: Arc::clone(&generation),
            entered: Some(Arc::clone(&entered)),
            release: Some(Arc::clone(&release)),
        });
        let endpoint = RuntimeEndpoint {
            port: 1234,
            title: "private_token".into(),
            generation: 7,
            capture_name: "cap".into(),
            playback_name: "play".into(),
        };
        let shared = Arc::new(RuntimeShared::default());
        let other_controller = CamillaRuntimeController::new(
            endpoint.clone(),
            Arc::clone(&generation),
            Arc::clone(&shared),
            FakeTransport(Arc::clone(&state)),
        );
        let controller = Arc::new(CamillaRuntimeController::new(
            endpoint,
            generation,
            shared,
            FakeTransport(Arc::clone(&state)),
        ));
        let worker = Arc::clone(&controller);
        let handle =
            std::thread::spawn(move || worker.apply_preset(7, &flat_preset(), pcm(48_000)));
        entered.wait();
        assert_eq!(other_controller.health(), RuntimeHealth::ApplyInProgress);
        assert_eq!(
            other_controller.apply_preset(7, &flat_preset(), pcm(48_000)),
            Err(RuntimeError::ConcurrentApply)
        );
        release.wait();
        assert_eq!(handle.join().unwrap(), Ok(()));
        assert_eq!(
            other_controller.published_preset().unwrap(),
            Some("flat".into())
        );
        assert_eq!(state.patches.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn comparison_reference_readback_gain_return_and_rejection_restore_actual_config() {
        let (c,t)=fixture(48000);let p=crate::equalizer::built_in_presets()[2].clone();
        c.apply_preset_inner(7,&p,pcm(48000),false,0.,Duration::ZERO).unwrap();let original=t.config.lock().unwrap().clone();
        c.apply_comparison(7,&p,pcm(48000),true,&||true).unwrap();let reference=t.config.lock().unwrap().clone();
        assert_eq!(reference["filters"].as_object().unwrap().len(),1);assert_eq!(reference["filters"]["peq_preamp"],original["filters"]["peq_preamp"]);assert_eq!(c.published_preset().unwrap(),None);
        t.reject_patch.store(t.patches.load(Ordering::SeqCst)+1,Ordering::SeqCst);
        assert!(c.apply_comparison(7,&p,pcm(48000),false,&||true).is_err());assert_eq!(*t.config.lock().unwrap(),reference);assert_eq!(*t.volume.lock().unwrap(),0.);
        c.apply_comparison(7,&p,pcm(48000),false,&||true).unwrap();assert_eq!(*t.config.lock().unwrap(),original);assert_eq!(c.published_preset().unwrap(),Some(p.id));
    }
    #[test]
    fn revoked_comparison_during_settle_never_patches_or_publishes_stale_filters() {
        let (c,t)=fixture(48000);let p=flat_preset();c.apply_preset_inner(7,&p,pcm(48000),false,0.,Duration::ZERO).unwrap();
        let before=t.config.lock().unwrap().clone();let patches=t.patches.load(Ordering::SeqCst);let n=AtomicUsize::new(0);
        assert_eq!(c.apply_comparison(7,&p,pcm(48000),true,&||n.fetch_add(1,Ordering::SeqCst)==0),Err(RuntimeError::IntentChanged));
        assert_eq!(t.patches.load(Ordering::SeqCst),patches);assert_eq!(*t.config.lock().unwrap(),before);assert_eq!(*t.volume.lock().unwrap(),0.);assert_eq!(c.health(),RuntimeHealth::Healthy);
    }

    #[test]
    fn failed_comparison_with_revoked_intent_does_not_restore_a_stale_filter_set() {
        let(c,t)=fixture(48000);let p=flat_preset();c.apply_preset_inner(7,&p,pcm(48000),false,0.,Duration::ZERO).unwrap();
        let patches=t.patches.load(Ordering::SeqCst);t.reject_patch.store(patches+1,Ordering::SeqCst);let n=AtomicUsize::new(0);
        assert_eq!(c.apply_comparison(7,&p,pcm(48000),true,&||n.fetch_add(1,Ordering::SeqCst)<2),Err(RuntimeError::RollbackFailed));
        assert_eq!(t.patches.load(Ordering::SeqCst),patches+1);assert_eq!(c.health(),RuntimeHealth::Poisoned);assert!(*t.volume.lock().unwrap()<=-60.);
    }

}
