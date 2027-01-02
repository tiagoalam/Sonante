//! Pinned package-owned runtimes, with explicit debug-only development overrides.
//! This identifies a build; it does not certify a live audio route.
use serde::Serialize;
use sha2::{Digest, Sha256};
#[cfg(any(test, not(feature = "homologation-package")))]
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
#[cfg(any(test, not(feature = "homologation-package")))]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Child;

const PRIVATE_SHA256: &str = "46ea7b1eaa1969f377698155b041589e9475998a3859a4c96f7937565fda7841";
#[cfg(target_arch = "x86_64")]
const INSTALLED_DIRECT_SHA256: &str = "63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc";
#[cfg(target_arch = "aarch64")]
const INSTALLED_DIRECT_SHA256: &str = "44a69f9c5113059d2b5666d872e5f95454746239e4a70268cdb46a3cb77ff731";
// The ARM64 homologation runtime derives mpd-direct from the pinned v1 binary only by
// shortening its RPATH (scripts/repair-aarch64-private-pipewire.py). Same code and
// same evidence, different file identity; the x86_64 runtime is unchanged.
#[cfg(target_arch = "x86_64")]
const HOMOLOGATION_DIRECT_SHA256: &str = INSTALLED_DIRECT_SHA256;
#[cfg(all(target_arch = "aarch64", not(feature = "homologation-distribution-engines")))]
const HOMOLOGATION_DIRECT_SHA256: &str = ARM64_HOMOLOGATION_DIRECT_SHA256;
#[cfg(all(target_arch = "aarch64", feature = "homologation-distribution-engines"))]
const HOMOLOGATION_DIRECT_SHA256: &str = DISTRIBUTION_DIRECT_SHA256;
#[allow(dead_code)]
const ARM64_HOMOLOGATION_DIRECT_SHA256: &str = "aaaedd31912655b6a0913f88ab48144185d79074e7ecf1f86022fef5df3a0977";
#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(target_arch = "x86_64")]
const INSTALLED_EQ_SHA256: &str = "6b9cb9820c1704175af312377fae6f20ad80486f69ee17cd190bc6390bc1d5ff";
#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(target_arch = "aarch64")]
const INSTALLED_EQ_SHA256: &str = "d221749bbc295563b06518daace8d9f63f00967cfd4fbdbb7869e2b8234f9a3f";
#[cfg(not(feature = "homologation-package"))]
const DEV_EQ_SHA256: &str = "f7157589c34c8c98e8989112e1e53284dee6abdba83c5bf4b894592d134674b0";
#[cfg(all(feature = "homologation-package", target_arch = "x86_64"))]
const HOMOLOGATION_EQ_SHA256: &str = "55da6c03c4907261815ed40046a195be5e847e9a068bcdc6ff97d6443b0bac74";
#[cfg(all(feature = "homologation-distribution-engines", target_arch = "aarch64"))]
const HOMOLOGATION_EQ_SHA256: &str = DISTRIBUTION_EQ_SHA256;
#[cfg(all(feature = "homologation-package", target_arch = "aarch64", not(feature = "homologation-distribution-engines")))]
const HOMOLOGATION_EQ_SHA256: &str = "fa57f29b202a5c17fb967c84b96fda291842c8f2cbdfb609c52df5293ad5c091";
#[cfg(target_arch = "x86_64")]
const DISTRIBUTION_DIRECT_SHA256: &str = INSTALLED_DIRECT_SHA256;
#[cfg(target_arch = "aarch64")]
const DISTRIBUTION_DIRECT_SHA256: &str = "4a9c83261d16d97823c37cf1dfc5fdac42137e77b18947d9dc410ec2db110c5a";
#[cfg(target_arch = "x86_64")]
const DISTRIBUTION_EQ_SHA256: &str = "55da6c03c4907261815ed40046a195be5e847e9a068bcdc6ff97d6443b0bac74";
#[cfg(target_arch = "aarch64")]
const DISTRIBUTION_EQ_SHA256: &str = "6dffe4d120833581ff0b5a4ec14019a60c0b43c725a209b6c7bd4e70ad6e6019";

pub(crate) const COORDINATED_MODE_AVAILABLE: bool = cfg!(feature = "homologation-package")
    || cfg!(all(target_os = "linux", not(debug_assertions), not(feature = "experimental-package")));

#[cfg(all(debug_assertions, target_os = "linux", not(feature = "homologation-package")))]
const QUALIFIED_DEV_RUNTIME_ROOT: &str = crate::installed_runtimes::QUALIFIED_DEV_RUNTIME_ROOT_ENV;
const MAX_ENGINE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum EngineEvidence {
    Identified {
        evidence_id: &'static str,
        scope: &'static str,
        pcm_eof_flush: bool,
    },
}

pub(crate) fn sample_evidence<T: PartialEq>(
    active: bool,
    before: Option<&T>,
    mut current: impl FnMut() -> Option<T>,
    read: impl FnOnce(&T) -> Option<EngineEvidence>,
) -> Option<EngineEvidence> {
    if !active {
        return None;
    }
    let before = before?;
    if current().as_ref() != Some(before) {
        return None;
    }
    let evidence = read(before);
    if current().as_ref() != Some(before) {
        return None;
    }
    evidence
}

pub(crate) struct MpdEngine {
    program: PathBuf,
    private_sha256: Option<String>,
}

impl MpdEngine {
    #[cfg(test)]
    pub(crate) fn startup_fixture(program: PathBuf, private_sha256: Option<String>) -> Self {
        Self { program, private_sha256 }
    }

    pub(crate) fn resolve() -> Result<Self, String> {
        #[cfg(feature = "homologation-package")]
        {
            let program = crate::installed_runtimes::resolve_homologation(
                crate::installed_runtimes::Kind::Direct,
            )?;
            let actual = hash_file(&program)?;
            if actual == HOMOLOGATION_DIRECT_SHA256 {
                return Ok(Self { program, private_sha256: Some(actual) });
            }
            return Self::from_packaged_identity(program.clone(), actual);
        }
        #[cfg(not(feature = "homologation-package"))]
        {
        if !cfg!(debug_assertions) {
            return Ok(Self { program: crate::installed_runtimes::release(crate::installed_runtimes::Kind::Direct,"SONANTE_DEV_MPD_PATH")?, private_sha256: Some(if cfg!(feature = "experimental-package") {
                INSTALLED_DIRECT_SHA256
            } else {
                DISTRIBUTION_DIRECT_SHA256
            }.into()) });
        }
        // Explicit development-only root for the already-qualified runtime
        // bundle. Its manifest and every listed resource are checked against
        // the source-pinned allowlist before the binary can be started.
        #[cfg(all(debug_assertions, target_os = "linux"))]
        if let Some(runtime_root) = std::env::var_os(QUALIFIED_DEV_RUNTIME_ROOT) {
            let program = crate::installed_runtimes::resolve_development_root(
                crate::installed_runtimes::Kind::Direct,
                runtime_root.as_os_str(),
            )?;
            return Self::from_packaged_identity(program, INSTALLED_DIRECT_SHA256.into());
        }
        if let Some(override_path) = std::env::var_os("SONANTE_DEV_MPD_PATH") {
            return Self::resolve_override(
                Some(override_path.as_os_str()),
                cfg!(all(debug_assertions, target_os = "linux")),
                PRIVATE_SHA256,
            );
        }

        // Development must use the same package-owned Direct runtime as the
        // release path. Falling back to `mpd` from PATH silently changes the
        // engine build and can attach the private profile to an unrelated
        // system daemon/runtime.
        let program =
            crate::installed_runtimes::resolve(crate::installed_runtimes::Kind::Direct)?;
        let actual = hash_file(&program)?;
        Self::from_packaged_identity(program, actual)
        }
    }

    /// EQ-only variant: the proven Direct binary and its evidence remain unchanged.
    pub(crate) fn resolve_eq() -> Result<Self,String> {
        #[cfg(feature = "homologation-package")]
        {
            let program = crate::installed_runtimes::resolve_homologation(
                crate::installed_runtimes::Kind::Eq,
            )?;
            let actual = hash_file(&program)?;
            if actual != HOMOLOGATION_EQ_SHA256 {
                return Err("O motor MPD EQ não corresponde ao pacote de homologação.".into());
            }
            return Ok(Self { program, private_sha256: Some(actual) });
        }
        #[cfg(not(feature = "homologation-package"))]
        {
            if !cfg!(debug_assertions) {
                return Ok(Self { program: crate::installed_runtimes::release(crate::installed_runtimes::Kind::Eq,"SONANTE_EQ_MPD_PATH")?, private_sha256: Some(if cfg!(feature = "experimental-package") {
                    INSTALLED_EQ_SHA256
                } else {
                    DISTRIBUTION_EQ_SHA256
                }.into()) });
            }
            // A qualified development bundle is a matched Direct/EQ/Camilla set.
            // Keep mode transitions on that same allowlisted manifest instead of
            // silently switching to the older standalone EQ-only development build.
            #[cfg(all(debug_assertions, target_os = "linux"))]
            if let Some(runtime_root) = std::env::var_os(QUALIFIED_DEV_RUNTIME_ROOT) {
                let program = crate::installed_runtimes::resolve_development_root(
                    crate::installed_runtimes::Kind::Eq,
                    runtime_root.as_os_str(),
                )?;
                return Ok(Self {
                    program,
                    private_sha256: Some(INSTALLED_EQ_SHA256.into()),
                });
            }
            let value=std::env::var_os("SONANTE_EQ_MPD_PATH").ok_or("EQ_MPD_RUNTIME_MISSING")?;
            Self::resolve_override(Some(value.as_os_str()),cfg!(all(debug_assertions,target_os="linux")),DEV_EQ_SHA256)
        }
    }

    #[cfg(any(test, not(feature = "homologation-package")))]
    fn resolve_override(
        value: Option<&OsStr>,
        allowed: bool,
        expected: &str,
    ) -> Result<Self, String> {
        let Some(value) = value else {
            return Err("Runtime MPD privado não foi selecionado.".into());
        };
        if !allowed {
            return Err(
                "Motor MPD experimental disponível apenas no desenvolvimento Linux.".into(),
            );
        }
        let path = Path::new(value);
        if !path.is_absolute() {
            return Err("O motor MPD experimental exige um caminho absoluto.".into());
        }
        let program = path
            .canonicalize()
            .map_err(|_| "Motor MPD experimental indisponível.".to_string())?;
        let metadata = program.metadata().map_err(|e| e.to_string())?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
            return Err("O motor MPD experimental precisa ser um arquivo executável.".into());
        }
        let actual = Self::validated_override_hash(hash_file(&program)?, expected)?;
        Ok(Self {
            program,
            private_sha256: Some(actual),
        })
    }

    fn from_packaged_identity(program: PathBuf, actual: String) -> Result<Self, String> {
        if actual != INSTALLED_DIRECT_SHA256 {
            return Err(
                "Runtime MPD Direct do pacote não corresponde ao manifesto validado.".into(),
            );
        }
        Ok(Self {
            program,
            private_sha256: Some(actual),
        })
    }

    #[cfg(any(test, not(feature = "homologation-package")))]
    fn validated_override_hash(actual: String, expected: &str) -> Result<String, String> {
        // Explicit Linux debug override only. No path fallback or release change.
        let installed_direct = cfg!(all(debug_assertions, target_os = "linux"))
            && expected == PRIVATE_SHA256 && actual == INSTALLED_DIRECT_SHA256;
        if actual != expected && !installed_direct {
            return Err(
                "O motor MPD experimental não corresponde à compilação privada validada.".into(),
            );
        }
        Ok(actual)
    }

    /// The hash `verify_child` holds the running engine to, when it has one.
    pub(crate) fn sha256(&self) -> Option<&str> {
        self.private_sha256.as_deref()
    }

    pub(crate) fn program(&self) -> &Path {
        &self.program
    }

    /// Whether this engine says it has the libmad decoder.
    pub(crate) fn has_mad_decoder(&self) -> bool {
        self.version_report().lines().any(|line| line.trim_start().starts_with("[mad] "))
    }

    /// Whether this engine says it can resample with libsoxr. A `resampler` block for
    /// an engine without it would keep it from starting.
    pub(crate) fn has_soxr_resampler(&self) -> bool {
        let report = self.version_report();
        let mut lines = report.lines();
        lines.find(|line| line.trim_end() == "Filters:").is_some()
            && lines.next().is_some_and(|filters| filters.split_whitespace().any(|name| name == "soxr"))
    }

    /// What `--version` prints: MPD answers it without reading a configuration or opening
    /// anything. Asked once per executable; empty when the engine does not answer.
    fn version_report(&self) -> String {
        use std::{collections::HashMap, process::{Command, Stdio}, sync::Mutex, time::{Duration, Instant}};
        type Key = (PathBuf, u64, Option<std::time::SystemTime>);
        static REPORTS: Mutex<Option<HashMap<Key, String>>> = Mutex::new(None);
        let Ok(metadata) = self.program.metadata() else { return String::new() };
        let key = (self.program.clone(), metadata.len(), metadata.modified().ok());
        let mut reports = REPORTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let reports = reports.get_or_insert_with(HashMap::new);
        if let Some(report) = reports.get(&key) {
            return report.clone();
        }
        let ask = || -> Option<String> {
            let mut command = Command::new(&self.program);
            command.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            let mut child = crate::supervisor::spawn_private_mpd(&mut command).ok()?;
            let stdout = child.stdout.take()?;
            let reader = std::thread::spawn(move || {
                let mut text = String::new();
                stdout.take(64 * 1024).read_to_string(&mut text).map(|_| text).ok()
            });
            let deadline = Instant::now() + Duration::from_secs(3);
            while child.try_wait().ok()?.is_none() {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            reader.join().ok()?
        };
        match ask() {
            Some(report) => {
                reports.insert(key, report.clone());
                report
            }
            None => String::new(),
        }
    }

    pub(crate) fn supports_coordinated_eq(&self) -> bool {
        #[cfg(feature = "homologation-package")]
        { self.private_sha256.as_deref() == Some(HOMOLOGATION_EQ_SHA256) }
        #[cfg(not(feature = "homologation-package"))]
        { self.private_sha256.as_deref() == Some(DISTRIBUTION_EQ_SHA256) }
    }

    // Cached only after the owned child's executable has been verified.
    // This is build provenance, never a current-stream bit comparison.
    pub(crate) fn evidence(&self, is_shared: bool) -> Option<EngineEvidence> {
        self.evidence_for_arch(is_shared, cfg!(target_arch = "aarch64"))
    }

    fn evidence_for_arch(&self, is_shared: bool, arm64: bool) -> Option<EngineEvidence> {
        [PRIVATE_SHA256, INSTALLED_DIRECT_SHA256, DISTRIBUTION_DIRECT_SHA256, HOMOLOGATION_DIRECT_SHA256]
            .iter().any(|sha| self.private_sha256.as_deref() == Some(*sha)).then_some(
            EngineEvidence::Identified {
                evidence_id: if self.private_sha256.as_deref() != Some(PRIVATE_SHA256) {
                    if arm64 { "mpd-strict-arm64-dop-tail-20261205" }
                    else { "mpd-strict-ubuntu2204-dop-tail-20261203" }
                } else { "mpd-strict-route-20261017" },
                scope: "pcm_dsd_route_strict",
                pcm_eof_flush: !is_shared,
            },
        )
    }

    pub(crate) fn configure_output(
        &self,
        section: String,
        is_shared: bool,
    ) -> Result<String, String> {
        if self.private_sha256.is_none() || is_shared {
            return Ok(section);
        }
        let prefix = section
            .strip_suffix("\n}")
            .ok_or_else(|| "Seção ALSA inválida para o motor experimental.".to_string())?;
        Ok(format!("{prefix}\n    pcm_eof_flush \"yes\"\n    sonante_direct_strict \"no\"\n}}"))
    }

    pub(crate) fn verify_child(&self, child: &Child) -> Result<(), String> {
        if let Some(expected) = &self.private_sha256 {
            let actual = hash_file(&PathBuf::from(format!("/proc/{}/exe", child.id())))?;
            if &actual != expected {
                return Err(
                    "A identidade do processo MPD experimental divergiu da validação.".into(),
                );
            }
        }
        Ok(())
    }
}

fn hash_file(path: &Path) -> Result<String, String> {
    let file = File::open(path)
        .map_err(|_| "Não foi possível conferir a identidade do MPD.".to_string())?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    if length == 0 || length > MAX_ENGINE_BYTES {
        return Err("Tamanho inválido para o motor MPD.".into());
    }
    let mut reader = file.take(MAX_ENGINE_BYTES + 1);
    let mut digest = Sha256::new();
    let mut bytes = [0u8; 65536];
    let mut total = 0;
    loop {
        let count = reader.read(&mut bytes).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > MAX_ENGINE_BYTES {
            return Err("Motor MPD excedeu o limite de leitura.".into());
        }
        digest.update(&bytes[..count]);
    }
    if total != length {
        return Err("Motor MPD mudou durante a leitura.".into());
    }
    Ok(format!("{:x}", digest.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn frontend_dsd_contract_matches_serialized_engine_evidence() {
        // Use a pinned hash for this host and exercise both architecture
        // branches of the evidence projection without starting a runtime.
        let engine = MpdEngine::startup_fixture(
            "/not-executed/contract".into(),
            Some(DISTRIBUTION_DIRECT_SHA256.into()),
        );
        let private = MpdEngine::startup_fixture(
            "/not-executed/contract".into(),
            Some(PRIVATE_SHA256.into()),
        );
        let serialized = serde_json::json!({
            "x86_64": engine.evidence_for_arch(false, false).unwrap(),
            "arm64": engine.evidence_for_arch(false, true).unwrap(),
            "private": private.evidence(false).unwrap(),
            "shared": engine.evidence_for_arch(true, false).unwrap(),
        });
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/dsd-engine-evidence.json"
        )).unwrap();
        assert_eq!(serialized, fixture, "update the frontend fixture and verify both UI consumers if the producer contract changes");
    }

    #[test]
    fn sampling_discards_changed_or_missing_context_and_never_reads_when_inactive() {
        let proof = EngineEvidence::Identified {
            evidence_id: "test",
            scope: "test",
            pcm_eof_flush: true,
        };
        assert!(sample_evidence(
            false,
            Some(&7),
            || panic!("inactive context read"),
            |_| panic!("inactive evidence read")
        )
        .is_none());
        assert!(sample_evidence::<u32>(
            true,
            None,
            || panic!("missing context read"),
            |_| panic!("missing evidence read")
        )
        .is_none());
        assert!(sample_evidence(
            true,
            Some(&7),
            || Some(8),
            |_| panic!("changed evidence read")
        )
        .is_none());
        let mut changes = [Some(7), None].into_iter();
        assert!(sample_evidence(
            true,
            Some(&7),
            || changes.next().flatten(),
            |_| Some(proof.clone())
        )
        .is_none());
        assert_eq!(
            sample_evidence(true, Some(&7), || Some(7), |_| Some(proof.clone())),
            Some(proof)
        );
        assert!(sample_evidence(true, Some(&7), || Some(7), |_| None).is_none());
    }

    #[test]
    fn evidence_is_scoped_to_the_pinned_build_and_output_configuration() {
        let unidentified = MpdEngine {
            program: PathBuf::from("/unused"),
            private_sha256: None,
        };
        assert!(unidentified.evidence(false).is_none());
        let private = MpdEngine {
            program: PathBuf::from("/unused"),
            private_sha256: Some(PRIVATE_SHA256.into()),
        };
        let direct = serde_json::to_value(private.evidence(false).unwrap()).unwrap();
        assert_eq!(direct["scope"], "pcm_dsd_route_strict");
        assert_eq!(direct["evidence_id"], "mpd-strict-route-20261017");
        assert_eq!(direct["pcm_eof_flush"], true);
        assert_eq!(
            serde_json::to_value(private.evidence(true).unwrap()).unwrap()["pcm_eof_flush"],
            false
        );
        let changed = MpdEngine {
            program: PathBuf::from("/unused"),
            private_sha256: Some("0".repeat(64)),
        };
        assert!(changed.evidence(false).is_none());
        assert!(!direct.to_string().contains("/unused"));
        assert!(direct.get("bitperfect").is_none());
    }

    #[test]
    fn live_child_identity_is_checked_without_trusting_its_name() {
        let program = Path::new("/usr/bin/cat");
        let expected = hash_file(program).unwrap();
        let engine =
            MpdEngine::resolve_override(Some(program.as_os_str()), true, &expected).unwrap();
        // Keep stdin open so this owned fixture cannot expire while a busy
        // runner is descheduled between spawn and the executable hash checks.
        let mut child = std::process::Command::new(engine.program())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // A successful spawn alone is not the fixture's readiness proof.
        // Echo a bounded challenge before sampling /proc/<pid>/exe so this
        // test observes the running auxiliary, not its startup transition.
        let challenge = b"owned-fixture-ready\n";
        let sent = std::io::Write::write_all(child.stdin.as_mut().unwrap(), challenge);
        let mut output = child.stdout.take().unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut echoed = [0u8; 20];
            let result = output.read_exact(&mut echoed).map(|_| echoed);
            let _ = send.send(result);
        });
        let ready = receive.recv_timeout(std::time::Duration::from_secs(5));
        let accepted = engine.verify_child(&child);
        let wrong = MpdEngine {
            program: program.into(),
            private_sha256: Some("0".repeat(64)),
        };
        let rejected = wrong.verify_child(&child);
        let _ = child.kill();
        child.wait().unwrap();
        reader.join().unwrap();
        assert!(sent.is_ok(), "owned fixture challenge: {sent:?}");
        assert!(matches!(&ready, Ok(Ok(bytes)) if bytes.as_slice() == challenge),
            "owned fixture must echo its readiness challenge: {ready:?}");
        assert!(accepted.is_ok(), "owned fixture identity: {accepted:?}");
        assert!(rejected.is_err());
    }
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "sonante-engine-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&dir).unwrap();
            let path = dir.join("candidate");
            std::fs::write(&path, b"private fixture").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    #[test]
    fn explicit_debug_direct_hash_admission_preserves_the_matched_identity() {
        let accepted = MpdEngine::validated_override_hash(
            INSTALLED_DIRECT_SHA256.into(), PRIVATE_SHA256,
        );
        if cfg!(all(debug_assertions, target_os = "linux")) {
            assert_eq!(accepted.unwrap(), INSTALLED_DIRECT_SHA256);
        } else {
            assert!(accepted.is_err());
        }
        assert_eq!(MpdEngine::validated_override_hash(
            PRIVATE_SHA256.into(), PRIVATE_SHA256,
        ).unwrap(), PRIVATE_SHA256);
        assert_eq!(MpdEngine::validated_override_hash(
            INSTALLED_DIRECT_SHA256.into(), INSTALLED_DIRECT_SHA256,
        ).unwrap(), INSTALLED_DIRECT_SHA256);
        assert!(MpdEngine::validated_override_hash(
            PRIVATE_SHA256.into(), INSTALLED_DIRECT_SHA256,
        ).is_err());
        assert_eq!(MpdEngine::validated_override_hash(
            INSTALLED_EQ_SHA256.into(), INSTALLED_EQ_SHA256,
        ).unwrap(), INSTALLED_EQ_SHA256);
        for (actual, expected) in [
            (INSTALLED_EQ_SHA256, PRIVATE_SHA256),
            (INSTALLED_DIRECT_SHA256, INSTALLED_EQ_SHA256),
            (PRIVATE_SHA256, INSTALLED_EQ_SHA256),
            (&INSTALLED_DIRECT_SHA256[..63], PRIVATE_SHA256),
            ("changed candidate", PRIVATE_SHA256),
        ] {
            assert!(MpdEngine::validated_override_hash(actual.into(), expected).is_err());
        }
    }

    #[cfg(all(debug_assertions, target_os = "linux", not(feature = "homologation-package")))]
    #[test]
    #[ignore = "run with SONANTE_064_QUALIFIED_MPD_RUNTIME_ROOT set to the qualified bundle"]
    fn explicit_qualified_development_runtime_root_checks_manifest_and_binary_identity() {
        let root = std::env::var_os(QUALIFIED_DEV_RUNTIME_ROOT)
            .expect("the qualified DEV runtime root is explicit");
        let expected = PathBuf::from(root).join("mpd-direct");
        let engine = MpdEngine::resolve().expect("the complete pinned runtime bundle verifies");
        assert_eq!(engine.program(), expected);
        assert_eq!(hash_file(engine.program()).unwrap(), INSTALLED_DIRECT_SHA256);
    }

    #[cfg(all(debug_assertions, target_os = "linux", not(feature = "homologation-package")))]
    #[test]
    #[ignore = "run with SONANTE_064_QUALIFIED_MPD_RUNTIME_ROOT set to the qualified bundle"]
    fn qualified_development_runtime_root_selects_manifest_admitted_eq_binary() {
        let root = std::env::var_os(QUALIFIED_DEV_RUNTIME_ROOT)
            .expect("the qualified DEV runtime root is explicit");
        let expected = PathBuf::from(root).join("mpd-eq");
        let engine = MpdEngine::resolve_eq().expect("the matched EQ binary verifies from the pinned manifest");
        assert_eq!(engine.program(), expected);
        assert_eq!(hash_file(engine.program()).unwrap(), INSTALLED_EQ_SHA256);
        assert_eq!(engine.private_sha256.as_deref(), Some(INSTALLED_EQ_SHA256));
    }

    #[test]
    fn explicit_installed_direct_identity_keeps_its_build_evidence_and_output_policy() {
        if !cfg!(all(debug_assertions, target_os = "linux")) { return; }
        let actual = MpdEngine::validated_override_hash(
            INSTALLED_DIRECT_SHA256.into(), PRIVATE_SHA256,
        ).unwrap();
        let engine = MpdEngine {
            program: "/not-executed/explicit-installed-direct".into(),
            private_sha256: Some(actual),
        };
        let evidence = serde_json::to_value(engine.evidence(false).unwrap()).unwrap();
        assert_eq!(evidence["evidence_id"], if cfg!(target_arch = "aarch64") {
            "mpd-strict-arm64-dop-tail-20261205"
        } else {
            "mpd-strict-ubuntu2204-dop-tail-20261203"
        });
        assert_eq!(evidence["pcm_eof_flush"], true);
        assert!(evidence.get("bitperfect").is_none());
        let shared = "audio_output {\n type \"alsa\"\n}".to_string();
        assert_eq!(engine.configure_output(shared.clone(), true).unwrap(), shared);
        let direct = engine.configure_output(shared, false).unwrap();
        assert_eq!(direct.matches("pcm_eof_flush").count(), 1);
        assert_eq!(direct.matches("sonante_direct_strict").count(), 1);
    }

    #[test]
    fn missing_debug_override_is_not_a_path_fallback() {
        assert!(MpdEngine::resolve_override(None, true, PRIVATE_SHA256).is_err());
        assert!(MpdEngine::resolve_override(None, false, PRIVATE_SHA256).is_err());
    }

    #[test]
    fn packaged_direct_runtime_requires_the_qualified_identity() {
        let path = PathBuf::from("/usr/lib/sonante/runtimes/v1/mpd-direct");
        let engine =
            MpdEngine::from_packaged_identity(path.clone(), INSTALLED_DIRECT_SHA256.into())
                .unwrap();
        assert_eq!(engine.program(), path);
        assert_eq!(
            engine.private_sha256.as_deref(),
            Some(INSTALLED_DIRECT_SHA256)
        );
        assert!(MpdEngine::from_packaged_identity(path, PRIVATE_SHA256.into()).is_err());
    }

    #[test]
    fn packaged_direct_engine_preserves_config_policy() {
        let engine = MpdEngine::from_packaged_identity(
            PathBuf::from("/usr/lib/sonante/runtimes/v1/mpd-direct"),
            INSTALLED_DIRECT_SHA256.into(),
        )
        .unwrap();
        let section = "audio_output {\n type \"alsa\"\n}".to_string();
        assert_eq!(
            engine.configure_output(section.clone(), false).unwrap(),
            format!(
                "{}\n    pcm_eof_flush \"yes\"\n    sonante_direct_strict \"no\"\n}}",
                section.strip_suffix("\n}").unwrap()
            )
        );
        assert_eq!(
            engine.configure_output(section.clone(), true).unwrap(),
            section
        );
    }
    #[test]
    fn release_override_is_rejected_without_fallback() {
        assert!(
            MpdEngine::resolve_override(Some(OsStr::new("/unused")), false, PRIVATE_SHA256)
                .is_err()
        );
    }
    #[test]
    fn relative_missing_and_wrong_hash_are_rejected() {
        assert!(
            MpdEngine::resolve_override(Some(OsStr::new("mpd")), true, PRIVATE_SHA256).is_err()
        );
        assert!(MpdEngine::resolve_override(
            Some(OsStr::new("/missing/private-mpd")),
            true,
            PRIVATE_SHA256
        )
        .is_err());
        let f = Fixture::new();
        assert!(MpdEngine::resolve_override(Some(f.0.as_os_str()), true, PRIVATE_SHA256).is_err());
    }
    // The engine identity pins must follow the prepared manifests. A manifest-only change
    // (AUDIO-RELIABILITY-03: RPATH repair) once left mpd-direct refused at startup, which
    // the manifest checks could not see. Runs on every architecture.
    #[test]
    fn arm64_homologation_manifest_binaries_match_the_engine_identity_pins() {
        let manifest: serde_json::Value = serde_json::from_str(include_str!(
            "../../packaging/aarch64-homologation-runtimes.json"
        ))
        .unwrap();
        assert_eq!(manifest["binaries"]["mpd-direct"].as_str(), Some(ARM64_HOMOLOGATION_DIRECT_SHA256));
        let v1: serde_json::Value = serde_json::from_str(include_str!(
            "../../packaging/aarch64-homologation-runtimes.v1.json"
        ))
        .unwrap();
        // The repaired Direct binary is the pinned v1 build with only its RPATH shortened.
        assert_eq!(v1["binaries"]["mpd-direct"].as_str(), Some("44a69f9c5113059d2b5666d872e5f95454746239e4a70268cdb46a3cb77ff731"));
        #[cfg(target_arch = "aarch64")]
        {
            let evidence = |sha: &str| MpdEngine::startup_fixture(PathBuf::from("/unused"), Some(sha.into())).evidence_for_arch(false, true);
            assert!(evidence(HOMOLOGATION_DIRECT_SHA256).is_some());
            assert!(evidence(DISTRIBUTION_DIRECT_SHA256).is_some());
            // The build with the published engines never admits the homologation one.
            assert_eq!(evidence(ARM64_HOMOLOGATION_DIRECT_SHA256).is_some(), !cfg!(feature = "homologation-distribution-engines"));
        }
        assert_eq!(manifest["binaries"]["mpd-eq"].as_str(), Some("fa57f29b202a5c17fb967c84b96fda291842c8f2cbdfb609c52df5293ad5c091"));
    }

    // The real startup path: the engine the supervisor will launch must be admitted and
    // carry the identity its live process is later checked against. Runs on the target
    // with the prepared runtime; this is the check that was missing when the ARM64
    // runtime repair left the engine's own identity pin behind.
    #[cfg(feature = "homologation-package")]
    #[test]
    fn homologation_direct_resolver_admits_the_prepared_runtime_with_its_own_identity() {
        let root = crate::installed_runtimes::homologation_runtime_root().unwrap();
        let engine = MpdEngine::resolve().unwrap();
        assert_eq!(engine.program(), root.join("mpd-direct"));
        let actual = hash_file(engine.program()).unwrap();
        assert_eq!(actual, HOMOLOGATION_DIRECT_SHA256);
        assert_eq!(engine.private_sha256.as_deref(), Some(actual.as_str()));
        assert!(engine.evidence(false).is_some());
    }

    #[cfg(feature = "homologation-package")]
    #[test]
    fn homologation_eq_resolver_uses_the_manifest_verified_candidate() {
        let root = crate::installed_runtimes::homologation_runtime_root().unwrap();
        let engine = MpdEngine::resolve_eq().unwrap();
        assert_eq!(engine.program(), root.join("mpd-eq"));
        assert!(engine.supports_coordinated_eq());
        assert_eq!(hash_file(engine.program()).unwrap(), HOMOLOGATION_EQ_SHA256);
    }

    #[cfg(feature = "homologation-package")]
    #[test]
    fn coordinated_eq_capability_requires_exact_homologation_hash() {
        let candidate = MpdEngine::startup_fixture(PathBuf::from("/unused/mpd-eq"), Some(HOMOLOGATION_EQ_SHA256.into()));
        let official = MpdEngine::startup_fixture(PathBuf::from("/unused/mpd-eq"), Some(INSTALLED_EQ_SHA256.into()));
        let unverified = MpdEngine::startup_fixture(PathBuf::from("/unused/mpd-eq"), None);
        assert!(candidate.supports_coordinated_eq());
        assert!(!official.supports_coordinated_eq());
        assert!(!unverified.supports_coordinated_eq());
    }

    #[cfg(not(feature = "homologation-package"))]
    #[test]
    fn distribution_manifests_match_owned_engine_and_capability_pins() {
        #[cfg(target_arch = "x86_64")]
        let manifests = [
            include_str!("../../packaging/distribution-0.9.8/x86_64.runtime.json"),
            include_str!("../../packaging/distribution-0.9.8/x86_64-arch.runtime.json"),
            include_str!("../../packaging/distribution-0.9.8/x86_64-fedora.runtime.json"),
        ];
        #[cfg(target_arch = "aarch64")]
        let manifests = [
            include_str!("../../packaging/distribution-0.9.8/aarch64.runtime.json"),
        ];
        for manifest in manifests {
            let value: serde_json::Value = serde_json::from_str(manifest).unwrap();
            assert_eq!(value["binaries"]["mpd-direct"], DISTRIBUTION_DIRECT_SHA256);
            assert_eq!(value["binaries"]["mpd-eq"], DISTRIBUTION_EQ_SHA256);
        }
        let candidate = MpdEngine::startup_fixture(
            PathBuf::from("/unused/mpd-eq"), Some(DISTRIBUTION_EQ_SHA256.into()),
        );
        let legacy = MpdEngine::startup_fixture(
            PathBuf::from("/unused/mpd-eq"), Some(INSTALLED_EQ_SHA256.into()),
        );
        assert!(candidate.supports_coordinated_eq());
        assert!(!legacy.supports_coordinated_eq());
    }

    #[test]
    fn exact_candidate_enables_only_direct_output() {
        let f = Fixture::new();
        let expected = hash_file(&f.0).unwrap();
        let engine = MpdEngine::resolve_override(Some(f.0.as_os_str()), true, &expected).unwrap();
        let section = "audio_output {\n type \"alsa\"\n dop \"yes\"\n}".to_string();
        assert_eq!(
            engine.configure_output(section.clone(), true).unwrap(),
            section
        );
        let direct = engine.configure_output(section, false).unwrap();
        assert_eq!(direct.matches("pcm_eof_flush").count(), 1);
        assert_eq!(direct.matches("sonante_direct_strict \"no\"").count(), 1);
        assert!(direct.contains("dop \"yes\""));
        assert!(engine.configure_output("invalid".into(), false).is_err());
    }
    #[test]
    fn non_executable_and_changed_candidate_are_rejected() {
        let f = Fixture::new();
        let expected = hash_file(&f.0).unwrap();
        std::fs::set_permissions(&f.0, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(MpdEngine::resolve_override(Some(f.0.as_os_str()), true, &expected).is_err());
        std::fs::set_permissions(&f.0, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(&f.0, b"changed").unwrap();
        assert!(MpdEngine::resolve_override(Some(f.0.as_os_str()), true, &expected).is_err());
    }
}
