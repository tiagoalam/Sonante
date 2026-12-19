//! Durable, audio-transition-only recovery for the two persisted mode files.
//!
//! This journal does not own a motor, playback, or admission. Its fixed file
//! set and compare-before-restore rules are intentionally narrower than a
//! general settings transaction system.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::PathBuf};

const JOURNAL_FILE: &str = "audio-transition-journal.json";
const CONFIG_FILE: &str = "config.json";
const EQ_FILE: &str = crate::equalizer::FILE_NAME;
const JOURNAL_VERSION: u32 = 1;
const MAX_CONFIG_BYTES: usize = 8 * 1024 * 1024;
const MAX_EQ_BYTES: usize = 1024 * 1024;
const MAX_JOURNAL_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AudioModeTarget {
    Direct,
    Equalizer,
}

/// What the transition left behind. A recovery from an engine that was proven absent
/// has no origin to restore, only the two configuration files. Journals written
/// before this field existed never carry it and always mean a functional origin;
/// a functional origin is not serialized, so ordinary journals stay byte-identical
/// and a build that does not know the field preserves (and refuses) the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum JournalOrigin {
    #[default]
    Functional,
    Absent,
}

impl JournalOrigin {
    fn is_functional(&self) -> bool { *self == Self::Functional }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum FixedFile {
    Journal,
    Config,
    Equalizer,
}

impl FixedFile {
    fn basename(self) -> &'static str {
        match self {
            Self::Journal => JOURNAL_FILE,
            Self::Config => CONFIG_FILE,
            Self::Equalizer => EQ_FILE,
        }
    }

    fn maximum_bytes(self) -> usize {
        match self {
            Self::Journal => MAX_JOURNAL_BYTES,
            Self::Config => MAX_CONFIG_BYTES,
            Self::Equalizer => MAX_EQ_BYTES,
        }
    }
}

trait JournalIo {
    fn read(&self, file: FixedFile) -> Result<Option<Vec<u8>>, String>;
    fn write_synced(&self, file: FixedFile, bytes: &[u8]) -> Result<(), String>;
    fn remove_synced(&self, file: FixedFile) -> Result<bool, String>;
}

struct FileJournalIo {
    directory: PathBuf,
}

impl FileJournalIo {
    fn profile() -> Self {
        Self {
            directory: crate::persistence::sonante_config_dir(),
        }
    }

    fn path(&self, file: FixedFile) -> PathBuf {
        self.directory.join(file.basename())
    }
}

impl JournalIo for FileJournalIo {
    fn read(&self, file: FixedFile) -> Result<Option<Vec<u8>>, String> {
        if file == FixedFile::Journal {
            match fs::symlink_metadata(&self.directory) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(_) => return Err("AUDIO_TRANSITION_JOURNAL_READ_FAILED".into()),
                Ok(_) => {}
            }
        }
        let path = self.path(file);
        crate::persistence::prepare_private_file_for_load(&path, file.basename())
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_READ_FAILED".to_string())?;
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW);
        }
        let mut input = match options.open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("AUDIO_TRANSITION_JOURNAL_READ_FAILED".into()),
        };
        let metadata = input
            .metadata()
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_READ_FAILED")?;
        if !metadata.is_file() || metadata.len() > file.maximum_bytes() as u64 {
            return Err("AUDIO_TRANSITION_JOURNAL_FILE_INVALID".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.nlink() != 1 {
                return Err("AUDIO_TRANSITION_JOURNAL_FILE_INVALID".into());
            }
        }
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        input
            .by_ref()
            .take(file.maximum_bytes() as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_READ_FAILED")?;
        if bytes.len() > file.maximum_bytes() {
            return Err("AUDIO_TRANSITION_JOURNAL_FILE_INVALID".into());
        }
        Ok(Some(bytes))
    }

    fn write_synced(&self, file: FixedFile, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() > file.maximum_bytes() {
            return Err("AUDIO_TRANSITION_JOURNAL_FILE_TOO_LARGE".into());
        }
        crate::persistence::atomic_write_private_synced(&self.path(file), bytes, file.basename())
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_WRITE_FAILED".into())
    }

    fn remove_synced(&self, file: FixedFile) -> Result<bool, String> {
        crate::persistence::remove_private_synced(&self.path(file), file.basename())
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_REMOVE_FAILED".into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum JournalState {
    Pending,
    Committed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum OriginalFile {
    Absent,
    Present { sha256: String, base64: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileEntry {
    original: OriginalFile,
    target_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JournalRecord {
    version: u32,
    state: JournalState,
    generation: u64,
    target: AudioModeTarget,
    #[serde(default, skip_serializing_if = "JournalOrigin::is_functional")]
    origin: JournalOrigin,
    config: FileEntry,
    equalizer: FileEntry,
}

impl OriginalFile {
    fn capture(bytes: Option<&[u8]>) -> Self {
        match bytes {
            None => Self::Absent,
            Some(bytes) => Self::Present {
                sha256: digest(bytes),
                base64: BASE64.encode(bytes),
            },
        }
    }

    fn bytes(&self) -> Result<Option<Vec<u8>>, String> {
        match self {
            Self::Absent => Ok(None),
            Self::Present { sha256, base64 } => {
                let bytes = BASE64
                    .decode(base64)
                    .map_err(|_| "AUDIO_TRANSITION_JOURNAL_INVALID".to_string())?;
                if digest(&bytes) != *sha256 {
                    return Err("AUDIO_TRANSITION_JOURNAL_INVALID".into());
                }
                Ok(Some(bytes))
            }
        }
    }

    fn sha256(&self) -> Option<&str> {
        match self {
            Self::Absent => None,
            Self::Present { sha256, .. } => Some(sha256),
        }
    }

    fn matches(&self, bytes: Option<&[u8]>) -> bool {
        match (self.sha256(), bytes) {
            (None, None) => true,
            (Some(expected), Some(bytes)) => digest(bytes) == expected,
            _ => false,
        }
    }
}

impl JournalRecord {
    fn validate(&self) -> Result<(), String> {
        if self.version != JOURNAL_VERSION {
            return Err("AUDIO_TRANSITION_JOURNAL_VERSION_UNSUPPORTED".into());
        }
        if self.generation == 0
            || !valid_digest(&self.config.target_sha256)
            || !valid_digest(&self.equalizer.target_sha256)
        {
            return Err("AUDIO_TRANSITION_JOURNAL_INVALID".into());
        }
        for (entry, maximum) in [
            (&self.config, MAX_CONFIG_BYTES),
            (&self.equalizer, MAX_EQ_BYTES),
        ] {
            match &entry.original {
                OriginalFile::Absent => {}
                OriginalFile::Present { sha256, .. } => {
                    if !valid_digest(sha256) {
                        return Err("AUDIO_TRANSITION_JOURNAL_INVALID".into());
                    }
                    let bytes = entry.original.bytes()?;
                    if bytes.as_ref().is_none_or(|value| value.len() > maximum) {
                        return Err("AUDIO_TRANSITION_JOURNAL_INVALID".into());
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecoveryOutcome {
    NoJournal,
    PendingRestored,
    CommittedCleaned,
}

/// Non-sensitive in-memory fingerprints tying the coordinator preflight to
/// the exact file pair captured by Pending. The journal itself still keeps
/// the prior bytes needed for crash recovery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConfigurationSnapshot {
    config_sha256: Option<String>,
    equalizer_sha256: Option<String>,
}

impl ConfigurationSnapshot {
    fn matches(&self, config: Option<&[u8]>, equalizer: Option<&[u8]>) -> bool {
        self.config_sha256.as_deref() == config.map(digest).as_deref()
            && self.equalizer_sha256.as_deref() == equalizer.map(digest).as_deref()
    }
}

#[allow(dead_code)]
pub(crate) struct AudioTransitionJournal {
    record: JournalRecord,
    // Production constructors bind this to the fixed profile directory. The
    // optional value is absent only for in-memory JournalIo unit fixtures.
    directory: Option<PathBuf>,
}

#[allow(dead_code)]
impl AudioTransitionJournal {
    /// A live mode change never repairs an interrupted operation in place:
    /// the in-memory engine may already differ from the files. Startup owns
    /// journal recovery before the supervisor is created.
    pub(crate) fn ensure_no_recovery_pending() -> Result<(), String> {
        match FileJournalIo::profile().read(FixedFile::Journal)? {
            None => Ok(()),
            Some(_) => Err("AUDIO_TRANSITION_RECOVERY_PENDING".into()),
        }
    }

    /// Fingerprint the two fixed files during preflight. Callers reload their
    /// validated models after capture, then `begin_expected` verifies these
    /// fingerprints again in the same read that records the Pending originals.
    pub(crate) fn capture_configuration_snapshot() -> Result<ConfigurationSnapshot, String> {
        let io = FileJournalIo::profile();
        Self::capture_configuration_snapshot_with(&io)
    }

    #[cfg(test)]
    pub(crate) fn capture_configuration_snapshot_at(
        directory: &std::path::Path,
    ) -> Result<ConfigurationSnapshot, String> {
        let io = FileJournalIo { directory: directory.to_path_buf() };
        Self::capture_configuration_snapshot_with(&io)
    }

    fn capture_configuration_snapshot_with(
        io: &impl JournalIo,
    ) -> Result<ConfigurationSnapshot, String> {
        let config = io.read(FixedFile::Config)?;
        let equalizer = io.read(FixedFile::Equalizer)?;
        Ok(ConfigurationSnapshot {
            config_sha256: config.as_deref().map(digest),
            equalizer_sha256: equalizer.as_deref().map(digest),
        })
    }

    /// Capture exact prior representations and durably publish Pending before
    /// either configuration file can be changed by the future operation.
    pub(crate) fn begin(
        generation: u64,
        target: AudioModeTarget,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        let io = FileJournalIo::profile();
        Self::begin_inner(
            &io,
            Some(io.directory.clone()),
            generation,
            target,
            None,
            config_target,
            equalizer_target,
        )
    }

    pub(crate) fn begin_expected(
        generation: u64,
        target: AudioModeTarget,
        expected: &ConfigurationSnapshot,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        let io = FileJournalIo::profile();
        Self::begin_inner(
            &io, Some(io.directory.clone()), generation, target, Some(expected),
            config_target, equalizer_target,
        )
    }

    /// Recovery of an engine that was proven absent. The operation is recorded as
    /// such, so recovery never presumes an origin route to restore.
    pub(crate) fn begin_expected_absent_origin(
        generation: u64,
        target: AudioModeTarget,
        expected: &ConfigurationSnapshot,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        let io = FileJournalIo::profile();
        Self::begin_inner_with_origin(
            &io, Some(io.directory.clone()), generation, target, JournalOrigin::Absent,
            Some(expected), config_target, equalizer_target,
        )
    }

    pub(crate) fn origin(&self) -> JournalOrigin { self.record.origin }

    #[cfg(test)]
    pub(crate) fn begin_expected_absent_origin_at(
        directory: &std::path::Path,
        generation: u64,
        target: AudioModeTarget,
        expected: &ConfigurationSnapshot,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        let io = FileJournalIo { directory: directory.to_path_buf() };
        Self::begin_inner_with_origin(
            &io, Some(directory.to_path_buf()), generation, target, JournalOrigin::Absent,
            Some(expected), config_target, equalizer_target,
        )
    }

    #[cfg(test)]
    pub(crate) fn begin_expected_at(
        directory: &std::path::Path,
        generation: u64,
        target: AudioModeTarget,
        expected: &ConfigurationSnapshot,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        let io = FileJournalIo { directory: directory.to_path_buf() };
        Self::begin_inner(
            &io, Some(directory.to_path_buf()), generation, target, Some(expected),
            config_target, equalizer_target,
        )
    }

    fn begin_with(
        io: &impl JournalIo,
        generation: u64,
        target: AudioModeTarget,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        Self::begin_inner(io, None, generation, target, None, config_target, equalizer_target)
    }

    fn begin_with_expected(
        io: &impl JournalIo,
        generation: u64,
        target: AudioModeTarget,
        expected: &ConfigurationSnapshot,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        Self::begin_inner(io, None, generation, target, Some(expected), config_target, equalizer_target)
    }

    fn begin_inner(
        io: &impl JournalIo,
        directory: Option<PathBuf>,
        generation: u64,
        target: AudioModeTarget,
        expected: Option<&ConfigurationSnapshot>,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        Self::begin_inner_with_origin(
            io, directory, generation, target, JournalOrigin::Functional, expected,
            config_target, equalizer_target,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_inner_with_origin(
        io: &impl JournalIo,
        directory: Option<PathBuf>,
        generation: u64,
        target: AudioModeTarget,
        origin: JournalOrigin,
        expected: Option<&ConfigurationSnapshot>,
        config_target: &[u8],
        equalizer_target: &[u8],
    ) -> Result<Self, String> {
        if generation == 0
            || config_target.len() > MAX_CONFIG_BYTES
            || equalizer_target.len() > MAX_EQ_BYTES
        {
            return Err("AUDIO_TRANSITION_JOURNAL_INPUT_INVALID".into());
        }
        if io.read(FixedFile::Journal)?.is_some() {
            return Err("AUDIO_TRANSITION_JOURNAL_ALREADY_EXISTS".into());
        }
        let config_before = io.read(FixedFile::Config)?;
        let equalizer_before = io.read(FixedFile::Equalizer)?;
        if expected.is_some_and(|snapshot| {
            !snapshot.matches(config_before.as_deref(), equalizer_before.as_deref())
        }) {
            return Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into());
        }
        let record = JournalRecord {
            version: JOURNAL_VERSION,
            state: JournalState::Pending,
            generation,
            target,
            origin,
            config: FileEntry {
                original: OriginalFile::capture(config_before.as_deref()),
                target_sha256: digest(config_target),
            },
            equalizer: FileEntry {
                original: OriginalFile::capture(equalizer_before.as_deref()),
                target_sha256: digest(equalizer_target),
            },
        };
        record.validate()?;
        let journal = Self { record, directory };
        journal.persist_record(io)?;
        Ok(journal)
    }

    pub(crate) fn persist_config_target(&self, bytes: &[u8]) -> Result<(), String> {
        self.persist_target(&self.file_io()?, FixedFile::Config, bytes)
    }

    pub(crate) fn persist_equalizer_target(&self, bytes: &[u8]) -> Result<(), String> {
        self.persist_target(&self.file_io()?, FixedFile::Equalizer, bytes)
    }

    fn persist_target(
        &self,
        io: &impl JournalIo,
        file: FixedFile,
        bytes: &[u8],
    ) -> Result<(), String> {
        if self.record.state != JournalState::Pending {
            return Err("AUDIO_TRANSITION_JOURNAL_NOT_PENDING".into());
        }
        let entry = self.entry(file)?;
        if digest(bytes) != entry.target_sha256 || bytes.len() > file.maximum_bytes() {
            return Err("AUDIO_TRANSITION_TARGET_MISMATCH".into());
        }
        let current = io.read(file)?;
        if current
            .as_deref()
            .is_some_and(|value| digest(value) == entry.target_sha256)
        {
            return Ok(());
        }
        if !entry.original.matches(current.as_deref()) {
            return Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into());
        }
        io.write_synced(file, bytes)?;
        let written = io.read(file)?;
        if written
            .as_deref()
            .is_some_and(|value| digest(value) == entry.target_sha256)
        {
            Ok(())
        } else {
            Err("AUDIO_TRANSITION_TARGET_UNCONFIRMED".into())
        }
    }

    pub(crate) fn commit(&mut self) -> Result<(), String> {
        self.commit_with(&self.file_io()?)
    }

    fn commit_with(&mut self, io: &impl JournalIo) -> Result<(), String> {
        if self.record.state != JournalState::Pending {
            return Err("AUDIO_TRANSITION_JOURNAL_NOT_PENDING".into());
        }
        self.verify_targets(io)?;
        let mut committed = self.record.clone();
        committed.state = JournalState::Committed;
        Self::write_record(io, &committed)?;
        self.record = committed;
        Ok(())
    }

    pub(crate) fn finish(&mut self) -> Result<(), String> {
        self.finish_with(&self.file_io()?)
    }

    fn finish_with(&self, io: &impl JournalIo) -> Result<(), String> {
        if self.record.state != JournalState::Committed {
            return Err("AUDIO_TRANSITION_JOURNAL_NOT_COMMITTED".into());
        }
        self.verify_targets(io)?;
        io.remove_synced(FixedFile::Journal)?;
        Ok(())
    }

    /// Abort an admitted runtime operation before it is finalized. If a
    /// Committed marker was already written, first durably return it to
    /// Pending, then restore the original pair. A marker write failure stops
    /// before either configuration file is changed.
    pub(crate) fn rollback_configuration(&self) -> Result<(), String> {
        self.rollback_configuration_with(&self.file_io()?)
    }

    /// Keep a failed live transition recoverable without touching either
    /// configuration file. A committed pair that could not be rolled back
    /// while the target motor may still own resources must become Pending so
    /// startup restores the original pair before any engine is created.
    pub(crate) fn preserve_pending_for_recovery(&mut self) -> Result<(), String> {
        self.preserve_pending_for_recovery_with(&self.file_io()?)
    }

    fn preserve_pending_for_recovery_with(&mut self, io: &impl JournalIo) -> Result<(), String> {
        let bytes = io.read(FixedFile::Journal)?
            .ok_or_else(|| "AUDIO_TRANSITION_JOURNAL_MISSING".to_string())?;
        let mut on_disk: JournalRecord = serde_json::from_slice(&bytes)
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_INVALID".to_string())?;
        on_disk.validate()?;
        if !same_operation(&self.record, &on_disk) {
            return Err("AUDIO_TRANSITION_JOURNAL_DIVERGED".into());
        }
        if on_disk.state == JournalState::Committed {
            on_disk.state = JournalState::Pending;
            Self::write_record(io, &on_disk)?;
        }
        self.record = on_disk;
        Ok(())
    }

    fn rollback_configuration_with(&self, io: &impl JournalIo) -> Result<(), String> {
        let bytes = io
            .read(FixedFile::Journal)?
            .ok_or_else(|| "AUDIO_TRANSITION_JOURNAL_MISSING".to_string())?;
        let on_disk: JournalRecord = serde_json::from_slice(&bytes)
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_INVALID".to_string())?;
        on_disk.validate()?;
        if !same_operation(&self.record, &on_disk) {
            return Err("AUDIO_TRANSITION_JOURNAL_DIVERGED".into());
        }
        let mut pending = on_disk;
        let marker_was_committed = pending.state == JournalState::Committed;
        pending.state = JournalState::Pending;
        if marker_was_committed {
            Self::write_record(io, &pending)?;
        }
        let rollback = Self { record: pending, directory: self.directory.clone() };
        rollback.recover_pending(io)?;
        io.remove_synced(FixedFile::Journal)?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn recover_startup_at(directory: &std::path::Path) -> Result<RecoveryOutcome, String> {
        Self::recover_with(&FileJournalIo { directory: directory.to_path_buf() })
    }

    pub(crate) fn recover_startup() -> Result<RecoveryOutcome, String> {
        Self::recover_with(&FileJournalIo::profile())
    }

    fn recover_with(io: &impl JournalIo) -> Result<RecoveryOutcome, String> {
        let Some(bytes) = io.read(FixedFile::Journal)? else {
            return Ok(RecoveryOutcome::NoJournal);
        };
        let record: JournalRecord = serde_json::from_slice(&bytes)
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_INVALID".to_string())?;
        record.validate()?;
        let journal = Self { record, directory: None };
        match journal.record.state {
            JournalState::Pending => {
                journal.recover_pending(io)?;
                io.remove_synced(FixedFile::Journal)?;
                Ok(RecoveryOutcome::PendingRestored)
            }
            JournalState::Committed => {
                journal.verify_targets(io)?;
                io.remove_synced(FixedFile::Journal)?;
                Ok(RecoveryOutcome::CommittedCleaned)
            }
        }
    }

    fn recover_pending(&self, io: &impl JournalIo) -> Result<(), String> {
        // Check both files before restoring either one. A known external edit
        // must not be overwritten just because the other file was changed by
        // the interrupted transaction.
        for file in [FixedFile::Config, FixedFile::Equalizer] {
            let entry = self.entry(file)?;
            let current = io.read(file)?;
            let is_before = entry.original.matches(current.as_deref());
            let is_target = current
                .as_deref()
                .is_some_and(|value| digest(value) == entry.target_sha256);
            if !is_before && !is_target {
                return Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into());
            }
        }

        for file in [FixedFile::Config, FixedFile::Equalizer] {
            let entry = self.entry(file)?;
            let current = io.read(file)?;
            if entry.original.matches(current.as_deref()) {
                continue;
            }
            match entry.original.bytes()? {
                Some(previous) => io.write_synced(file, &previous)?,
                None => {
                    io.remove_synced(file)?;
                }
            }
            let restored = io.read(file)?;
            if !entry.original.matches(restored.as_deref()) {
                return Err("AUDIO_TRANSITION_RESTORE_UNCONFIRMED".into());
            }
        }
        Ok(())
    }

    fn verify_targets(&self, io: &impl JournalIo) -> Result<(), String> {
        for file in [FixedFile::Config, FixedFile::Equalizer] {
            let entry = self.entry(file)?;
            let bytes = io.read(file)?;
            if !bytes
                .as_deref()
                .is_some_and(|value| digest(value) == entry.target_sha256)
            {
                return Err("AUDIO_TRANSITION_TARGET_UNCONFIRMED".into());
            }
        }
        Ok(())
    }

    fn entry(&self, file: FixedFile) -> Result<&FileEntry, String> {
        match file {
            FixedFile::Config => Ok(&self.record.config),
            FixedFile::Equalizer => Ok(&self.record.equalizer),
            FixedFile::Journal => Err("AUDIO_TRANSITION_JOURNAL_INVALID".into()),
        }
    }

    fn file_io(&self) -> Result<FileJournalIo, String> {
        self.directory.as_ref()
            .map(|directory| FileJournalIo { directory: directory.clone() })
            .ok_or_else(|| "AUDIO_TRANSITION_JOURNAL_IO_UNAVAILABLE".to_string())
    }

    fn persist_record(&self, io: &impl JournalIo) -> Result<(), String> {
        Self::write_record(io, &self.record)
    }

    fn write_record(io: &impl JournalIo, record: &JournalRecord) -> Result<(), String> {
        record.validate()?;
        let bytes = serde_json::to_vec(record)
            .map_err(|_| "AUDIO_TRANSITION_JOURNAL_ENCODE_FAILED".to_string())?;
        io.write_synced(FixedFile::Journal, &bytes)
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn same_operation(left: &JournalRecord, right: &JournalRecord) -> bool {
    left.version == right.version
        && left.generation == right.generation
        && left.target == right.target
        && left.origin == right.origin
        && left.config == right.config
        && left.equalizer == right.equalizer
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashSet,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "sonante-audio-journal-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        path
    }

    struct TestIo {
        fs: FileJournalIo,
        fail: Option<(IoAction, FixedFile)>,
        seen: std::sync::Mutex<HashSet<(IoAction, FixedFile)>>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum IoAction {
        Read,
        Write,
        Rename,
        Remove,
    }

    impl TestIo {
        fn new(directory: PathBuf) -> Self {
            Self {
                fs: FileJournalIo { directory },
                fail: None,
                seen: std::sync::Mutex::new(HashSet::new()),
            }
        }

        fn failing(directory: PathBuf, action: IoAction, file: FixedFile) -> Self {
            let mut io = Self::new(directory);
            io.fail = Some((action, file));
            io
        }

        fn inject(&self, action: IoAction, file: FixedFile) -> Result<(), String> {
            self.seen.lock().unwrap().insert((action, file));
            if self.fail == Some((action, file)) {
                Err("injected I/O failure".into())
            } else {
                Ok(())
            }
        }
    }

    impl JournalIo for TestIo {
        fn read(&self, file: FixedFile) -> Result<Option<Vec<u8>>, String> {
            self.inject(IoAction::Read, file)?;
            self.fs.read(file)
        }

        fn write_synced(&self, file: FixedFile, bytes: &[u8]) -> Result<(), String> {
            if self.fail == Some((IoAction::Rename, file)) {
                self.seen.lock().unwrap().insert((IoAction::Rename, file));
                return crate::persistence::atomic_write_private_synced_with_rename_failure(
                    &self.fs.path(file),
                    bytes,
                    file.basename(),
                )
                .map_err(|_| "injected rename failure".to_string());
            }
            self.inject(IoAction::Write, file)?;
            self.fs.write_synced(file, bytes)
        }

        fn remove_synced(&self, file: FixedFile) -> Result<bool, String> {
            self.inject(IoAction::Remove, file)?;
            self.fs.remove_synced(file)
        }
    }

    fn seed(path: &PathBuf, config: Option<&[u8]>, eq: Option<&[u8]>) {
        if let Some(config) = config {
            fs::write(path.join(CONFIG_FILE), config).unwrap();
        }
        if let Some(eq) = eq {
            fs::write(path.join(EQ_FILE), eq).unwrap();
        }
    }

    fn begin(io: &impl JournalIo) -> AudioTransitionJournal {
        AudioTransitionJournal::begin_with(
            io,
            42,
            AudioModeTarget::Equalizer,
            b"config-target",
            b"eq-target",
        )
        .unwrap()
    }

    fn record(version: u32) -> JournalRecord {
        JournalRecord {
            version,
            state: JournalState::Pending,
            generation: 42,
            target: AudioModeTarget::Equalizer,
            origin: JournalOrigin::Functional,
            config: FileEntry {
                original: OriginalFile::capture(Some(b"c0")),
                target_sha256: digest(b"config-target"),
            },
            equalizer: FileEntry {
                original: OriginalFile::capture(Some(b"e0")),
                target_sha256: digest(b"eq-target"),
            },
        }
    }

    fn read(path: &PathBuf, file: &str) -> Option<Vec<u8>> {
        fs::read(path.join(file)).ok()
    }

    #[test]
    fn no_journal_keeps_configuration_untouched() {
        let dir = temp_dir();
        seed(&dir, Some(b"config-before"), Some(b"eq-before"));
        let io = TestIo::new(dir.clone());
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::NoJournal)
        );
        assert_eq!(
            read(&dir, CONFIG_FILE).as_deref(),
            Some(b"config-before".as_slice())
        );
        assert_eq!(
            read(&dir, EQ_FILE).as_deref(),
            Some(b"eq-before".as_slice())
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn absent_profile_directory_is_not_created_by_no_journal_recovery() {
        let root = temp_dir();
        let profile = root.join("not-created");
        let io = TestIo::new(profile.clone());
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::NoJournal)
        );
        assert!(!profile.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pending_is_durable_private_versioned_and_contains_only_fixed_file_state() {
        let dir = temp_dir();
        seed(&dir, Some(b"secret-config-before"), Some(b"eq-before"));
        let io = TestIo::new(dir.clone());
        let journal = begin(&io);
        let bytes = fs::read(dir.join(JOURNAL_FILE)).unwrap();
        let record: JournalRecord = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(record.version, JOURNAL_VERSION);
        assert_eq!(record.state, JournalState::Pending);
        assert_eq!(record.generation, 42);
        assert_eq!(record.target, AudioModeTarget::Equalizer);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(dir.join(JOURNAL_FILE))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(dir.join(CONFIG_FILE))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(dir.join(EQ_FILE))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(dir.join(CONFIG_FILE))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pending_recovery_handles_crash_before_any_target_write() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        begin(&io);
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::PendingRestored)
        );
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        assert!(!dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pending_recovery_rolls_back_crash_between_file_writes() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::PendingRestored)
        );
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pending_recovery_rolls_back_crash_after_both_writes_before_commit() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&io, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::PendingRestored)
        );
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn committed_recovery_confirms_targets_and_only_cleans_journal() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let mut journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&io, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        journal.commit_with(&io).unwrap();
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::CommittedCleaned)
        );
        assert_eq!(
            read(&dir, CONFIG_FILE).as_deref(),
            Some(b"config-target".as_slice())
        );
        assert_eq!(
            read(&dir, EQ_FILE).as_deref(),
            Some(b"eq-target".as_slice())
        );
        assert!(!dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn commit_marker_rename_failure_keeps_pending_and_rolls_back_both_files() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let mut journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&io, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        let failing = TestIo::failing(dir.clone(), IoAction::Rename, FixedFile::Journal);
        assert!(journal.commit_with(&failing).is_err());
        assert_eq!(journal.record.state, JournalState::Pending);
        let persisted: JournalRecord =
            serde_json::from_slice(&fs::read(dir.join(JOURNAL_FILE)).unwrap()).unwrap();
        assert_eq!(persisted.state, JournalState::Pending);
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::PendingRestored)
        );
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finish_removes_a_committed_journal_and_reports_unlink_failure() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let mut journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&io, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        journal.commit_with(&io).unwrap();
        let failing = TestIo::failing(dir.clone(), IoAction::Remove, FixedFile::Journal);
        assert!(journal.finish_with(&failing).is_err());
        assert!(dir.join(JOURNAL_FILE).exists());
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::CommittedCleaned)
        );
        assert!(!dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn admitted_runtime_rollback_reverts_committed_pair_before_finalization() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let mut journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&io, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        journal.commit_with(&io).unwrap();
        journal.rollback_configuration_with(&io).unwrap();
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        assert!(!dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn uncertain_live_rollback_demotes_committed_pair_for_startup_restore() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let mut journal = begin(&io);
        journal.persist_target(&io, FixedFile::Config, b"config-target").unwrap();
        journal.persist_target(&io, FixedFile::Equalizer, b"eq-target").unwrap();
        journal.commit_with(&io).unwrap();
        journal.preserve_pending_for_recovery_with(&io).unwrap();
        let bytes = read(&dir, JOURNAL_FILE).unwrap();
        let record: JournalRecord = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(record.state, JournalState::Pending);
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"config-target".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"eq-target".as_slice()));
        assert_eq!(AudioTransitionJournal::recover_with(&io), Ok(RecoveryOutcome::PendingRestored));
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rollback_rewrites_committed_marker_when_commit_outcome_was_uncertain() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&io, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        let mut on_disk = journal.record.clone();
        on_disk.state = JournalState::Committed;
        io.write_synced(FixedFile::Journal, &serde_json::to_vec(&on_disk).unwrap())
            .unwrap();
        let failing = TestIo::failing(dir.clone(), IoAction::Rename, FixedFile::Journal);
        assert!(journal.rollback_configuration_with(&failing).is_err());
        assert_eq!(
            read(&dir, CONFIG_FILE).as_deref(),
            Some(b"config-target".as_slice())
        );
        assert_eq!(
            read(&dir, EQ_FILE).as_deref(),
            Some(b"eq-target".as_slice())
        );

        journal.rollback_configuration_with(&io).unwrap();
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        assert!(!dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn runtime_rollback_requires_the_same_generation_and_file_snapshots() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let journal = begin(&io);
        assert_eq!(journal.rollback_configuration_with(&io), Ok(()));
        let replacement = begin(&io);
        let mut divergent = replacement.record.clone();
        divergent.generation += 1;
        fs::write(
            dir.join(JOURNAL_FILE),
            serde_json::to_vec(&divergent).unwrap(),
        )
        .unwrap();
        assert_eq!(
            replacement.rollback_configuration_with(&io),
            Err("AUDIO_TRANSITION_JOURNAL_DIVERGED".into())
        );
        assert!(dir.join(JOURNAL_FILE).exists());
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restore_of_previously_absent_files_removes_targets_idempotently() {
        let dir = temp_dir();
        let io = TestIo::new(dir.clone());
        let journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&io, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Ok(RecoveryOutcome::PendingRestored)
        );
        assert!(!dir.join(CONFIG_FILE).exists());
        assert!(!dir.join(EQ_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn interrupted_recovery_can_be_repeated_without_losing_originals() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let base = TestIo::new(dir.clone());
        let journal = begin(&base);
        journal
            .persist_target(&base, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&base, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        let interrupted = TestIo::failing(dir.clone(), IoAction::Write, FixedFile::Equalizer);
        assert!(AudioTransitionJournal::recover_with(&interrupted).is_err());
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(
            read(&dir, EQ_FILE).as_deref(),
            Some(b"eq-target".as_slice())
        );
        assert!(dir.join(JOURNAL_FILE).exists());
        assert_eq!(
            AudioTransitionJournal::recover_with(&base),
            Ok(RecoveryOutcome::PendingRestored)
        );
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn injected_target_write_failure_leaves_pending_recoverable() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let base = TestIo::new(dir.clone());
        let journal = begin(&base);
        let failing = TestIo::failing(dir.clone(), IoAction::Write, FixedFile::Config);
        assert!(journal
            .persist_target(&failing, FixedFile::Config, b"config-target")
            .is_err());
        assert!(dir.join(JOURNAL_FILE).exists());
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(
            AudioTransitionJournal::recover_with(&base),
            Ok(RecoveryOutcome::PendingRestored)
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failure_to_publish_pending_prevents_any_configuration_write() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let failing = TestIo::failing(dir.clone(), IoAction::Write, FixedFile::Journal);
        assert!(AudioTransitionJournal::begin_with(
            &failing,
            42,
            AudioModeTarget::Direct,
            b"config-target",
            b"eq-target",
        )
        .is_err());
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        assert!(!dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn expected_preflight_fingerprints_reject_configuration_edits_before_pending() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let expected = ConfigurationSnapshot {
            config_sha256: Some(digest(b"c0")),
            equalizer_sha256: Some(digest(b"e0")),
        };
        fs::write(dir.join(CONFIG_FILE), b"external config edit").unwrap();
        let io = TestIo::new(dir.clone());
        assert!(matches!(
            AudioTransitionJournal::begin_with_expected(
                &io, 42, AudioModeTarget::Direct, &expected, b"config-target", b"eq-target",
            ),
            Err(error) if error == "AUDIO_TRANSITION_CONFIG_DIVERGED"
        ));
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"external config edit".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        assert!(!dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn injected_atomic_rename_failure_keeps_pending_and_prior_file() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let base = TestIo::new(dir.clone());
        let journal = begin(&base);
        let failing = TestIo::failing(dir.clone(), IoAction::Rename, FixedFile::Config);
        assert!(journal
            .persist_target(&failing, FixedFile::Config, b"config-target")
            .is_err());
        assert!(dir.join(JOURNAL_FILE).exists());
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(
            AudioTransitionJournal::recover_with(&base),
            Ok(RecoveryOutcome::PendingRestored)
        );
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn truncated_invalid_and_unknown_version_journals_are_preserved() {
        let dir = temp_dir();
        let io = TestIo::new(dir.clone());
        seed(&dir, Some(b"c0"), Some(b"e0"));
        begin(&io);
        for invalid in [b"{\"version\":".as_slice(), b"not-json".as_slice()] {
            fs::write(dir.join(JOURNAL_FILE), invalid).unwrap();
            assert_eq!(
                AudioTransitionJournal::recover_with(&io),
                Err("AUDIO_TRANSITION_JOURNAL_INVALID".into())
            );
            assert_eq!(fs::read(dir.join(JOURNAL_FILE)).unwrap(), invalid);
            assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        }
        fs::write(
            dir.join(JOURNAL_FILE),
            serde_json::to_vec(&record(2)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Err("AUDIO_TRANSITION_JOURNAL_VERSION_UNSUPPORTED".into())
        );
        assert!(dir.join(JOURNAL_FILE).exists());
        let mut arbitrary_path = serde_json::to_value(record(JOURNAL_VERSION)).unwrap();
        arbitrary_path["path"] = serde_json::json!("/tmp/should-never-be-opened");
        let invalid = serde_json::to_vec(&arbitrary_path).unwrap();
        fs::write(dir.join(JOURNAL_FILE), &invalid).unwrap();
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Err("AUDIO_TRANSITION_JOURNAL_INVALID".into())
        );
        assert_eq!(fs::read(dir.join(JOURNAL_FILE)).unwrap(), invalid);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pending_divergence_is_detected_before_either_file_is_overwritten() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        fs::write(dir.join(EQ_FILE), b"external-eq-edit").unwrap();
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into())
        );
        assert_eq!(
            read(&dir, CONFIG_FILE).as_deref(),
            Some(b"config-target".as_slice())
        );
        assert_eq!(
            read(&dir, EQ_FILE).as_deref(),
            Some(b"external-eq-edit".as_slice())
        );
        assert!(dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn committed_divergence_is_preserved_and_not_rolled_back() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let mut journal = begin(&io);
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        journal
            .persist_target(&io, FixedFile::Equalizer, b"eq-target")
            .unwrap();
        journal.commit_with(&io).unwrap();
        fs::write(dir.join(CONFIG_FILE), b"external-config-edit").unwrap();
        assert_eq!(
            AudioTransitionJournal::recover_with(&io),
            Err("AUDIO_TRANSITION_TARGET_UNCONFIRMED".into())
        );
        assert_eq!(
            read(&dir, CONFIG_FILE).as_deref(),
            Some(b"external-config-edit".as_slice())
        );
        assert!(dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn journal_removal_failure_is_retryable_after_files_are_restored() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let base = TestIo::new(dir.clone());
        let journal = begin(&base);
        journal
            .persist_target(&base, FixedFile::Config, b"config-target")
            .unwrap();
        let failing = TestIo::failing(dir.clone(), IoAction::Remove, FixedFile::Journal);
        assert!(AudioTransitionJournal::recover_with(&failing).is_err());
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert!(dir.join(JOURNAL_FILE).exists());
        assert_eq!(
            AudioTransitionJournal::recover_with(&base),
            Ok(RecoveryOutcome::PendingRestored)
        );
        assert!(!dir.join(JOURNAL_FILE).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn target_mismatch_and_commit_before_both_files_are_rejected() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let mut journal = begin(&io);
        assert_eq!(
            journal.persist_target(&io, FixedFile::Config, b"wrong"),
            Err("AUDIO_TRANSITION_TARGET_MISMATCH".into())
        );
        journal
            .persist_target(&io, FixedFile::Config, b"config-target")
            .unwrap();
        assert_eq!(
            journal.commit_with(&io),
            Err("AUDIO_TRANSITION_TARGET_UNCONFIRMED".into())
        );
        assert_eq!(journal.record.state, JournalState::Pending);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recovery_only_reads_and_writes_the_fixed_persistence_files() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        begin(&io);
        let outcome = AudioTransitionJournal::recover_with(&io).unwrap();
        assert_eq!(outcome, RecoveryOutcome::PendingRestored);
        assert!(io.seen.lock().unwrap().iter().all(|(_, file)| {
            matches!(
                file,
                FixedFile::Journal | FixedFile::Config | FixedFile::Equalizer
            )
        }));
        fs::remove_dir_all(dir).unwrap();
    }

    // --- AUDIO-RELIABILITY-04B2: recovery of an engine that was proven absent ---

    fn begin_absent(io: &impl JournalIo) -> AudioTransitionJournal {
        AudioTransitionJournal::begin_inner_with_origin(
            io, None, 42, AudioModeTarget::Equalizer, JournalOrigin::Absent, None,
            b"config-target", b"eq-target",
        )
        .unwrap()
    }

    #[test]
    fn a_normal_journal_is_byte_identical_and_an_absent_origin_is_explicit() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        begin(&io);
        let normal = fs::read(dir.join(JOURNAL_FILE)).unwrap();
        assert!(!String::from_utf8(normal.clone()).unwrap().contains("\"origin\":"));
        fs::remove_file(dir.join(JOURNAL_FILE)).unwrap();
        let journal = begin_absent(&io);
        assert_eq!(journal.origin(), JournalOrigin::Absent);
        let absent = fs::read(dir.join(JOURNAL_FILE)).unwrap();
        assert!(String::from_utf8(absent).unwrap().contains("\"origin\":\"absent\""));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn journals_written_before_the_field_existed_still_mean_a_functional_origin() {
        let legacy = serde_json::to_vec(&record(JOURNAL_VERSION)).unwrap();
        let parsed: JournalRecord = serde_json::from_slice(&legacy).unwrap();
        assert_eq!(parsed.origin, JournalOrigin::Functional);
        parsed.validate().unwrap();
        // The two kinds are different operations: a Pending of one is never adopted as the other.
        let mut other = parsed.clone();
        other.origin = JournalOrigin::Absent;
        assert!(!same_operation(&parsed, &other));
        // An unknown origin is refused, not reinterpreted.
        let mut value: serde_json::Value = serde_json::from_slice(&legacy).unwrap();
        value["origin"] = "somewhere_else".into();
        assert!(serde_json::from_value::<JournalRecord>(value).is_err());
    }

    #[test]
    fn an_absent_origin_journal_is_recovered_from_every_interruption_point() {
        // Interrupted before any write, between the two writes, after both before the commit,
        // and after the commit: files end byte-exact at the original pair, or confirmed target.
        for point in ["before_writes", "between_writes", "after_writes", "committed"] {
            let dir = temp_dir();
            seed(&dir, Some(b"c0"), Some(b"e0"));
            let io = TestIo::new(dir.clone());
            let journal = begin_absent(&io);
            if matches!(point, "between_writes" | "after_writes" | "committed") {
                journal.persist_target(&io, FixedFile::Config, b"config-target").unwrap();
            }
            if matches!(point, "after_writes" | "committed") {
                journal.persist_target(&io, FixedFile::Equalizer, b"eq-target").unwrap();
            }
            let mut journal = journal;
            if point == "committed" { journal.commit_with(&io).unwrap(); }
            // The process dies here; the next start recovers from the journal alone.
            let outcome = AudioTransitionJournal::recover_with(&TestIo::new(dir.clone())).unwrap();
            if point == "committed" {
                assert_eq!(outcome, RecoveryOutcome::CommittedCleaned);
                assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"config-target".as_slice()));
                assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"eq-target".as_slice()));
            } else {
                assert_eq!(outcome, RecoveryOutcome::PendingRestored, "{point}");
                assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()), "{point}");
                assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()), "{point}");
            }
            assert!(!dir.join(JOURNAL_FILE).exists(), "{point}");
            // Repeating the recovery is harmless.
            assert_eq!(AudioTransitionJournal::recover_with(&TestIo::new(dir.clone())).unwrap(), RecoveryOutcome::NoJournal);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_rolled_back_absent_origin_leaves_the_exact_files_and_allows_a_new_attempt() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let journal = begin_absent(&io);
        journal.persist_target(&io, FixedFile::Config, b"config-target").unwrap();
        journal.persist_target(&io, FixedFile::Equalizer, b"eq-target").unwrap();
        journal.rollback_configuration_with(&io).unwrap();
        assert_eq!(read(&dir, CONFIG_FILE).as_deref(), Some(b"c0".as_slice()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"e0".as_slice()));
        // Not permanent: nothing is left to block the next legitimate attempt.
        begin_absent(&io);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_external_edit_during_an_absent_origin_recovery_is_never_overwritten() {
        let dir = temp_dir();
        seed(&dir, Some(b"c0"), Some(b"e0"));
        let io = TestIo::new(dir.clone());
        let journal = begin_absent(&io);
        journal.persist_target(&io, FixedFile::Config, b"config-target").unwrap();
        fs::write(dir.join(EQ_FILE), b"edited elsewhere").unwrap();
        assert_eq!(AudioTransitionJournal::recover_with(&io), Err("AUDIO_TRANSITION_CONFIG_DIVERGED".into()));
        assert_eq!(read(&dir, EQ_FILE).as_deref(), Some(b"edited elsewhere".as_slice()));
        assert!(dir.join(JOURNAL_FILE).exists(), "the journal is kept until it can be resolved");
        fs::remove_dir_all(dir).unwrap();
    }
}
