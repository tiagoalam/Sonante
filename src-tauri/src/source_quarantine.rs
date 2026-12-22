// This restriction belongs to the owned MPD socket and survives output restarts.
use crate::source_identity::{ReadonlyIdentitySnapshot, ReadonlyOriginObservation as Observation};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, Weak, atomic::{AtomicBool, Ordering}, mpsc},
    time::{Duration, Instant},
};

pub(crate) const BLOCKED: &str = "SOURCE_PLAYBACK_QUARANTINED";
const PROOF_BUDGET: Duration = Duration::from_secs(2);
static POLICIES: Mutex<BTreeMap<String, Weak<Policy>>> = Mutex::new(BTreeMap::new());

pub(crate) struct Policy {
    library: PathBuf,
    sources: BTreeMap<String, PathBuf>,
    namespace: String,
    ledger: Vec<u8>,
    observations: BTreeMap<String, Observation>,
    proof_in_progress: AtomicBool,
}

pub(crate) struct Registration {
    socket: String,
    policy: Arc<Policy>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Ok(mut policies) = POLICIES.lock() {
            if policies.get(&self.socket).is_some_and(|entry| entry.ptr_eq(&Arc::downgrade(&self.policy))) {
                policies.remove(&self.socket);
            }
        }
    }
}

impl Policy {
    pub(crate) fn register(
        socket: &str,
        library: PathBuf,
        sources: BTreeMap<String, PathBuf>,
        namespace: String,
        ledger: Vec<u8>,
        observations: BTreeMap<String, Observation>,
    ) -> Result<Registration, String> {
        if !sources.keys().eq(observations.keys()) {
            return Err(BLOCKED.into());
        }
        let mut policies = POLICIES.lock().map_err(|_| BLOCKED)?;
        if policies.get(socket).and_then(Weak::upgrade).is_some() {
            return Err(BLOCKED.into());
        }
        let policy = Arc::new(Self { library, sources, namespace, ledger, observations, proof_in_progress: AtomicBool::new(false) });
        policies.insert(socket.to_owned(), Arc::downgrade(&policy));
        Ok(Registration { socket: socket.to_owned(), policy })
    }

    fn source_for(&self, physical: &Path) -> Result<&str, String> {
        if !physical.is_absolute()
            || self.sources.iter().any(|(id, root)|
                physical.starts_with(root) && self.observations.get(id) != Some(&Observation::Available))
        {
            return Err(BLOCKED.into());
        }
        self.sources.iter().filter(|(_, root)| physical.starts_with(root))
            .max_by_key(|(_, root)| root.components().count())
            .map(|(id, _)| id.as_str()).ok_or_else(|| BLOCKED.into())
    }

    // A relative library URI names a stable managed source ID. Never fall back
    // to a filesystem-relative lookup or interpret percent escapes as aliases.
    fn local_target(&self, uri: &str) -> Result<Option<(String, PathBuf)>, String> {
        if uri.is_empty() || uri.len() > 16_384 || uri.chars().any(char::is_control) {
            return Err(BLOCKED.into());
        }
        let path = if uri.starts_with("sonante-cue-range://") {
            PathBuf::from(crate::SqliteLibraryState::parse_sqlite_cue_range_uri(uri)?.path)
        } else if let Ok(url) = reqwest::Url::parse(uri) {
            match url.scheme() {
                "http" | "https" if url.host_str().is_some() => return Ok(None),
                "file" => {
                    let path = url.to_file_path().map_err(|_| BLOCKED)?;
                    // MPD and this guard must see the same decoded path.
                    if reqwest::Url::from_file_path(&path).ok().as_ref().map(reqwest::Url::as_str) != Some(uri) {
                        return Err(BLOCKED.into());
                    }
                    path
                }
                _ => return Err(BLOCKED.into()),
            }
        } else {
            if uri.contains("://") { return Err(BLOCKED.into()); }
            PathBuf::from(uri)
        };
        if path.components().any(|part| !matches!(part, Component::RootDir | Component::Normal(_))) {
            return Err(BLOCKED.into());
        }
        // Never pass absolute aliases into the original managed mirror.
        if path.starts_with(&self.library) { return Err(BLOCKED.into()); }
        let physical = match (!path.is_absolute()).then_some(path.as_path()) {
            Some(relative) => {
                let mut parts = relative.components();
                let Some(Component::Normal(alias)) = parts.next() else { return Err(BLOCKED.into()) };
                let alias = alias.to_str().ok_or(BLOCKED)?;
                if self.observations.get(alias) != Some(&Observation::Available) {
                    return Err(BLOCKED.into());
                }
                let root = self.sources.get(alias).ok_or(BLOCKED)?;
                if parts.as_path().as_os_str().is_empty() { return Err(BLOCKED.into()); }
                root.join(parts.as_path())
            }
            None => path,
        };
        // Never give MPD a local playlist, virtual CUE target, or other
        // file capable of naming additional media. SQLite CUE ranges name
        // their already resolved physical audio file above.
        let extension = physical.extension().and_then(|ext| ext.to_str()).unwrap_or("");
        if crate::local_media::classify_path(&physical) != crate::local_media::LocalMediaClass::PlayableAudio
            && !["aifc", "ape", "wave", "wma"].iter().any(|ext| extension.eq_ignore_ascii_case(ext))
        {
            return Err(BLOCKED.into());
        }
        let id = self.source_for(&physical)?;
        if self.sources.get(id) == Some(&physical) { return Err(BLOCKED.into()); }
        Ok(Some((id.to_owned(), physical)))
    }

    fn confirm_targets(&self, targets: BTreeSet<(String, PathBuf)>) -> Result<(), String> {
        let identity = ReadonlyIdentitySnapshot::open(&self.library).map_err(|_| BLOCKED)?;
        if !identity.matches_manifest(&self.namespace, &self.sources) || !identity.matches_ledger(&self.ledger) {
            return Err(BLOCKED.into());
        }

        let mut confirmed = BTreeSet::new();
        for (id, path) in targets {
            if confirmed.insert(id.clone()) && identity.observe(&id) != Ok(Observation::Available) {
                return Err(BLOCKED.into());
            }
            let canonical = path.canonicalize().map_err(|_| BLOCKED)?;
            let scanning_root = self.sources.get(&id) == Some(&path);
            let valid_type = std::fs::symlink_metadata(&canonical)
                .is_ok_and(|meta| if scanning_root { meta.is_dir() } else { meta.is_file() });
            if canonical != path || self.source_for(&canonical)? != id || !valid_type {
                return Err(BLOCKED.into());
            }
        }
        identity.revalidate().map_err(|_| BLOCKED.into())
    }

    fn command_targets(&self, command: &str) -> Result<BTreeSet<(String, PathBuf)>, String> {
        let mut targets = BTreeSet::new();
        for line in command.lines() {
            if line.chars().any(|c| c.is_control() && c != '\t') { return Err(BLOCKED.into()); }
            let line = line.trim_start_matches([' ', '\t']);
            let (name, args) = line.split_once([' ', '\t']).unwrap_or((line, ""));
            match name {
                "add" | "addid" | "readpicture" | "albumart" => {
                    let uri = media_argument(args)?;
                    targets.extend(self.local_target(&uri)?);
                }
                // Database scans can only start from the private filtered view.
                "update" | "rescan" if args.trim().is_empty() => {
                    targets.extend(self.sources.iter().filter(|(id, _)|
                        self.observations.get(*id) == Some(&Observation::Available))
                        .map(|(id, root)| (id.clone(), root.clone())));
                    if targets.is_empty() { return Err(BLOCKED.into()); }
                }
                // These commands cannot import media or accept a source path.
                "command_list_begin" | "command_list_ok_begin" | "command_list_end" |
                "status" | "currentsong" | "playlistinfo" | "playlistid" | "plchanges" |
                "listall" | "listallinfo" | "lsinfo" | "find" | "search" | "list" | "count" |
                "stats" | "ping" | "commands" | "outputs" | "enableoutput" | "disableoutput" |
                "toggleoutput" | "replay_gain_mode" | "replay_gain_status" | "getvol" | "setvol" |
                "volume" | "crossfade" | "random" | "repeat" | "single" | "consume" |
                "stop" | "pause" | "play" | "playid" | "next" | "previous" |
                "seek" | "seekid" | "seekcur" | "clear" | "clearerror" | "moveid" |
                "deleteid" | "delete" | "rangeid" | "swapid" | "swap" => {}
                _ => return Err(BLOCKED.into()),
            }
        }
        Ok(targets)
    }
}

// Only accept the MPD quoting emitted by AudioEngine::quote_mpd_argument, or
// a single unquoted word. A malformed escape never reaches the daemon.
fn media_argument(args: &str) -> Result<String, String> {
    let args = args.trim_start_matches([' ', '\t']);
    let Some(quoted) = args.strip_prefix('"') else {
        let value = args.split_ascii_whitespace().next().ok_or(BLOCKED)?;
        if value.contains(['"', '\\', '\'']) { return Err(BLOCKED.into()); }
        return Ok(value.to_owned());
    };
    let mut out = String::new();
    let mut characters = quoted.chars();
    while let Some(ch) = characters.next() {
        match ch {
            '"' if characters.as_str().is_empty() || characters.as_str().starts_with([' ', '\t']) => return Ok(out),
            '"' => return Err(BLOCKED.into()),
            '\\' => match characters.next() {
                Some(escaped @ ('"' | '\\')) => out.push(escaped),
                _ => return Err(BLOCKED.into()),
            },
            ch => out.push(ch),
        }
    }
    Err(BLOCKED.into())
}

fn policy_at(socket: &str) -> Result<Option<Arc<Policy>>, String> {
    Ok(POLICIES.lock().map_err(|_| BLOCKED)?.get(socket).and_then(Weak::upgrade))
}

fn default_policy() -> Result<Option<Arc<Policy>>, String> {
    policy_at(&crate::MpdSupervisor::socket_path().to_string_lossy())
}

pub(crate) fn observation(library: &Path, id: &str) -> Option<Observation> {
    let policy = default_policy().ok().flatten()?;
    (policy.library == library).then(|| policy.observations.get(id).copied()).flatten()
}

pub(crate) fn check_uri(socket: &str, uri: &str) -> Result<(), String> {
    if let Some(policy) = policy_at(socket)? { policy.local_target(uri)?; }
    Ok(())
}

pub(crate) fn check_default_uri(uri: &str) -> Result<(), String> {
    check_uri(&crate::MpdSupervisor::socket_path().to_string_lossy(), uri)
}

pub(crate) fn catalog_check_active() -> Result<bool, String> {
    Ok(default_policy()?.is_some())
}

pub(crate) fn check_catalog_root(root: &Path) -> Result<(), String> {
    if let Some(policy) = default_policy()? {
        let id = policy.source_for(root)?;
        if policy.sources.get(id).is_none_or(|admitted| admitted != root) { return Err(BLOCKED.into()); }
    }
    Ok(())
}

pub(crate) fn check_command(socket: &str, command: &str, deadline: Option<Instant>) -> Result<(), String> {
    let Some(policy) = policy_at(socket)? else { return Ok(()) };
    let targets = policy.command_targets(command)?;
    if targets.is_empty() { return Ok(()); }

    // Merely expiring the wait does not cancel a hard-mounted NFS syscall.
    // Keep one occupied proof slot per MPD until the worker itself unwinds.
    if policy.proof_in_progress.swap(true, Ordering::AcqRel) { return Err(BLOCKED.into()); }
    struct Slot(Arc<Policy>);
    impl Drop for Slot {
        fn drop(&mut self) { self.0.proof_in_progress.store(false, Ordering::Release); }
    }
    let slot = Slot(policy.clone());
    let deadline = deadline.unwrap_or_else(|| Instant::now() + PROOF_BUDGET).min(Instant::now() + PROOF_BUDGET);
    let (reply, result) = mpsc::sync_channel(1);
    std::thread::Builder::new().name("sonante-mpd-source-proof".into()).spawn(move || {
        let result = policy.confirm_targets(targets);
        drop(slot);
        let _ = reply.send(result);
    }).map_err(|_| BLOCKED)?;
    let result = result.recv_timeout(deadline.saturating_duration_since(Instant::now())).map_err(|_| BLOCKED)?;
    if Instant::now() >= deadline { return Err(BLOCKED.into()); }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_mpd_admits_a_real_confirmed_file_and_rejects_an_escape() {
        let temp = tempfile::tempdir().unwrap();
        let library = temp.path().join("library");
        let good = temp.path().join("good");
        let bad = temp.path().join("bad");
        std::fs::create_dir(&good).unwrap();
        std::fs::create_dir(&bad).unwrap();
        std::fs::write(good.join("track.wav"), b"synthetic").unwrap();
        std::fs::write(bad.join("track.wav"), b"quarantined").unwrap();
        std::os::unix::fs::symlink(bad.join("track.wav"), good.join("escape.wav")).unwrap();
        let (sources, namespace) = crate::source_identity::reserve(
            &library, &[good.clone(), bad.clone()], &BTreeMap::new(), None,
        ).unwrap();
        let ledger = std::fs::read(temp.path().join("local-source-identities.json")).unwrap();
        let observations = sources.iter().map(|(id, root)| (id.clone(),
            if *root == good { Observation::Available } else { Observation::PermissionDenied },
        )).collect();
        let alias = sources.iter().find(|(_, root)| **root == good).unwrap().0.clone();
        let socket = temp.path().join("mpd.sock");
        let socket = socket.to_str().unwrap();
        let _registration = Policy::register(socket, library, sources, namespace, ledger, observations).unwrap();
        assert_eq!(check_command(socket, &format!("add \"{alias}/track.wav\""), None), Ok(()));
        assert_eq!(check_command(socket, "rescan", None), Ok(()));
        assert_eq!(check_command(socket, &format!("add \"{alias}/escape.wav\""), None), Err(BLOCKED.into()));
        assert_eq!(check_command(socket, &format!("add \"{alias}/missing.wav\""), None), Err(BLOCKED.into()));
        assert_eq!(check_command(socket, &format!("add \"{alias}/album.cue/track0001\""), None), Err(BLOCKED.into()));
        assert_eq!(check_command(socket, &format!("add \"{alias}/playlist.m3u\""), None), Err(BLOCKED.into()));
    }

    #[test]
    fn quarantined_uris_never_reach_the_mpd_transport() {
        let temp = tempfile::tempdir().unwrap();
        let paths = BTreeMap::from([("Good".into(), temp.path().join("good")),
            ("Doubtful".into(), temp.path().join("bad")), ("Absent".into(), temp.path().join("missing"))]);
        let observed = BTreeMap::from([("Good".into(), Observation::Available),
            ("Doubtful".into(), Observation::Conflict), ("Absent".into(), Observation::NotFound)]);
        let socket = temp.path().join("mpd.sock");
        let socket = socket.to_str().unwrap();
        let _registration = Policy::register(socket, temp.path().join("library"), paths.clone(), String::new(), Vec::new(), observed).unwrap();
        let denied_file = reqwest::Url::from_file_path(paths["Doubtful"].join("track.flac")).unwrap();
        let burst = format!("command_list_begin\nclear\nadd \"https://example.invalid/stream\"\nadd \"{denied_file}\"\nplay 0\ncommand_list_end");
        for command in [burst.as_str(), "addid \"Absent/track.flac\" 0", "add Doubtful/track.flac",
            "load \"old-playlist\"", "searchadd any x", "addid \"Good/../Doubtful/track.flac\" 0"] {
            // A socket deliberately does not exist. Reaching the connector
            // would produce a transport error instead of the quarantine code.
            assert_eq!(crate::audio::AudioEngine::send_command_to_socket(socket, command), Err(BLOCKED.into()), "{command}");
        }
        assert_eq!(check_command(socket, "add \"https://example.invalid/stream\"\nplay", None), Ok(()));
        assert_eq!(check_command(socket, "status", None), Ok(()));
        let mut audio = crate::audio::AudioEngine::new(socket, temp.path().to_str().unwrap());
        assert_eq!(audio.play_uris(vec![denied_file.into()], 0), Err(BLOCKED.into()));
        assert!(audio.get_queue().is_empty());
    }
}
