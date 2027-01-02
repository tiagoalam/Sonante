use super::*;
#[test]
fn queue_admission_retries_only_transient_reads_with_a_bounded_budget() {
    use std::cell::Cell;
    let reads = Cell::new(0);
    let value = AudioEngine::retry_queue_admission_observation(
        Duration::from_secs(2), || Ok(()),
        |_, _| {
            let count = reads.get() + 1;
            reads.set(count);
            if count < 3 { Err("QUEUE_ADMISSION_TRANSPORT:WouldBlock".into()) }
            else { Ok("valid snapshot") }
        },
    ).unwrap();
    assert_eq!(value, "valid snapshot");
    assert_eq!(reads.get(), 3);
}

#[test]
fn queue_admission_expiry_and_identity_divergence_do_not_become_queue_uncertainty() {
    use std::cell::Cell;
    let reads = Cell::new(0);
    let started = Instant::now();
    let error = AudioEngine::retry_queue_admission_observation::<()>(
        Duration::from_millis(250), || Ok(()),
        |_, _| { reads.set(reads.get() + 1); Err("QUEUE_ADMISSION_TRANSPORT:WouldBlock".into()) },
    ).unwrap_err();
    assert_eq!(error, "MPD_QUEUE_OBSERVATION_UNAVAILABLE");
    assert!(started.elapsed() >= Duration::from_millis(240));
    assert!(started.elapsed() < Duration::from_millis(500));
    assert!(reads.get() >= 2);

    let identity_error = AudioEngine::retry_queue_admission_observation::<()>(
        Duration::from_secs(2), || Ok(()),
        |_, _| Err("QUEUE_REPLACEMENT_CHANGED".into()),
    ).unwrap_err();
    assert_eq!(identity_error, "QUEUE_REPLACEMENT_CHANGED");

    let checks = Cell::new(0);
    let cancelled = AudioEngine::retry_queue_admission_observation::<()>(
        Duration::from_secs(2), || { let n=checks.get()+1; checks.set(n); if n > 1 { Err("PLAYBACK_SUPERSEDED".into()) } else { Ok(()) } },
        |_, _| Err("QUEUE_ADMISSION_TRANSPORT:WouldBlock".into()),
    ).unwrap_err();
    assert_eq!(cancelled, "PLAYBACK_SUPERSEDED");
}

#[test]
fn final_prewrite_observation_refusal_preserves_the_last_confirmed_queue() {
    for refusal in ["MPD_QUEUE_OBSERVATION_UNAVAILABLE", "MPD_QUEUE_OBSERVATION_REJECTED",
        "MPD_QUEUE_OBSERVATION_CHANGED", "MPD_QUEUE_OBSERVATION_INVALID"] {
        let mut engine = fixture();
        let previous = engine.get_queue();
        let tracks = vec![TrackMetadata { uri:"new.flac".into(), ..engine.queue[0].clone() }];
        let writes = std::cell::Cell::new(0);
        let error = engine.play_tracks_with_io(tracks, vec!["new.flac".into()], 0,
            |_| { writes.set(writes.get()+1); Err(refusal.into()) },
            |_| panic!("no write means no persistence"),
        ).unwrap_err();
        assert_eq!(error, refusal);
        assert_eq!(writes.get(), 1, "only the read-admission callback ran; it did not send a queue batch");
        assert_eq!(engine.get_queue(), previous);
        assert!(engine.queue_coherent);
        assert!(engine.pending_queue_recovery.is_none());
    }
}

#[test]
fn range_replacement_keeps_snapshot_first_staging_and_preserves_queue_when_unavailable() {
    let mut engine = fixture();
    let previous = engine.get_queue();
    let track = engine.queue[0].clone();
    let operations = std::cell::RefCell::new(Vec::new());
    let error = engine.play_tracks_with_io(vec![track], vec!["sonante-cue-range://fixture".into()], 0,
        |command| {
            operations.borrow_mut().push(command.to_owned());
            Err("QUEUE_INSERT_UNAVAILABLE".into())
        }, |_| panic!("unavailable initial range snapshot cannot persist"),
    ).unwrap_err();
    assert_eq!(error, "QUEUE_INSERT_UNAVAILABLE");
    assert_eq!(*operations.borrow(), vec!["status"]);
    assert_eq!(engine.get_queue(), previous);
    assert!(engine.queue_coherent);
}

pub(crate) fn fixture() -> AudioEngine { AudioEngine {
 socket_path:String::new(),music_dir:String::new(),queue:vec![TrackMetadata{title:"Old".into(),artist:"Fixture".into(),album:"Fixture".into(),thumb:Some("fixture-cover".into()),plex_image:None,media_locator:None,uri:"old.flac".into(),duration:Some(120.0)}],unavailable_occurrences:Vec::new(),cache_write_protected:false,queue_media_resources:Vec::new(),restored_resume:None,startup_restore:StartupQueueRestore::Ready,queue_structure_reserved:Arc::new(AtomicU8::new(0)),queue_coherent:true,pending_queue_recovery:None,cache_persistence_pending:false,playback_intent:0,eq_intervention:Arc::new(AtomicU64::new(0)),direct_playback:None, last_song: Default::default(), pending_restore: None, parked: Default::default(), commands: Default::default(), transport: Default::default(),
} }
#[test]
fn partial_queue_failure_fences_actual_engine() {
 let mut engine=fixture(); let tracks=engine.queue.clone();
 let error=engine.play_tracks_with_io(tracks,vec!["new.flac".into()],0,
    |_|Err("ACK [50@1] {add} rejected".into()), |_|panic!("must not persist rejected queue")).unwrap_err();
 assert_eq!(error,"PLAYBACK_QUEUE_UNCERTAIN");
 assert!(engine.play_index(0,false).is_err());
 assert!(engine.persist_shutdown_resume().is_err());
 assert!(engine.current_media_for_queue_index(Some(0)).is_none());
 assert!(engine.get_queue().is_empty());
}

#[test]
fn command_list_effects_never_publish_old_identity_or_shutdown_cursor() {
 use std::cell::RefCell;
 for failed_at in ["add", "play", "reply"] {
  let mut e=fixture(); let tracks=vec![e.queue[0].clone(),e.queue[0].clone()];
  let real=RefCell::new(vec!["old.flac".to_string()]);
  let result=e.play_tracks_with_io(tracks,vec!["new.flac".into(),"new.flac".into()],0,|batch| {
   for line in batch.lines() {
    if line=="clear" { real.borrow_mut().clear(); }
    if line.starts_with("add ") {
     if failed_at=="add" && real.borrow().len()==1 { return Err("ACK [50@2] {add} unavailable".into()); }
     real.borrow_mut().push("new.flac".into());
    }
    if line.starts_with("play ") && failed_at=="play" {return Err("ACK [50@3] {play} refused".into());}
   }
   Err("EOF after all commands executed".into())
  }, |_|panic!("partial effects must not write cache"));
  assert_eq!(result.unwrap_err(),"PLAYBACK_QUEUE_UNCERTAIN");
  assert!(!real.borrow().is_empty());
  assert!(e.restored_resume.is_none());assert!(e.current_media_for_queue_index(Some(0)).is_none());
  assert!(e.capture_device_switch_queue().is_err());assert!(e.play_index(0,false).is_err());
  assert!(e.seek(1.0,false).is_err());assert!(e.persist_shutdown_resume().is_err());
  let status=e.get_status_with_io(true,true,|_|panic!("telemetry must not read artwork"), |cmd|Ok(if cmd=="status" { vec!["state: play".into(),"song: 0".into(),"audio: 96000:24:2".into(),"volume: 100".into()] } else { vec!["file: new.flac".into(),"Pos: 0".into(),"Title: New".into()] })).unwrap();
  assert_eq!(status.title,"New");assert!(status.current_media.is_none());assert!(status.processing.is_none());
  assert_eq!(status.playback_error,Some(PlaybackDiagnostic::QueueUncertain));
  // An explicit new selection, including duplicate occurrences, recovers.
  let tracks=vec![e.queue[0].clone(),e.queue[0].clone()];
  e.play_tracks_with_io(tracks,vec!["new.flac".into(),"new.flac".into()],1, |_|Ok(vec![]), |_|Ok(())).unwrap();
  assert!(e.queue_coherent);assert_eq!(e.get_queue().len(),2);assert!(e.current_media_for_queue_index(Some(1)).is_some());
 }
}

#[test]
fn persistence_failure_after_ok_is_distinct_and_never_overwrites_saved_resume() {
 let mut e=fixture(); let mut replacement=e.queue[0].clone();replacement.title="New".into();replacement.uri="new.flac".into();
 let result=e.play_tracks_with_io(vec![replacement],vec!["new.flac".into()],0, |_|Ok(vec![]), |_|Err("EACCES".into()));
 assert_eq!(result.unwrap_err(),"PLAYBACK_PERSISTENCE_FAILED");assert!(e.queue_coherent);assert!(e.cache_persistence_pending);
 assert_eq!(e.get_queue()[0].title,"New");
 // Empty socket ensures this must fail before any capture/status or disk I/O.
 assert_eq!(e.persist_shutdown_resume().unwrap_err(),"PLAYBACK_PERSISTENCE_FAILED");
}

#[test]
fn latest_admitted_backend_intent_survives_old_failure_cancel_and_switch() {
 let mut e=fixture();let old=e.admit_playback_intent().unwrap();let new=e.admit_playback_intent().unwrap();
 assert_eq!(e.validate_playback_intent(&old).unwrap_err(),"PLAYBACK_SUPERSEDED");
 e.cancel_playback_intent(&old);assert!(e.validate_playback_intent(&new).is_ok());
 e.invalidate_playback_intents();assert!(e.validate_playback_intent(&new).is_err());
 let token=e.admit_playback_intent().unwrap();let _switch=e.capture_device_switch_queue().unwrap();
 assert!(e.validate_playback_intent(&token).is_err());assert!(e.admit_playback_intent().is_err());
}

#[test]
fn textual_validation_happens_before_any_effect_and_tokens_do_not_cross_errors() {
 let mut e=fixture();let tracks=e.queue.clone();
 assert!(e.play_tracks_with_io(tracks,vec!["invalid\nclear".into()],0, |_|panic!("invalid argument must not send"), |_|panic!()).is_err());
 assert!(e.queue_coherent);
 let tracks=e.queue.clone();
 let error=e.play_tracks_with_io(tracks,vec!["https://fixture.invalid/part?X-Plex-Token=private".into()],0, |_|Err("ACK token private".into()), |_|panic!()).unwrap_err();
 assert_eq!(error,"PLAYBACK_QUEUE_UNCERTAIN");assert!(!error.contains("private"));
}

#[test]
fn uncertain_queue_allows_pause_and_mute_but_never_resumes() {
 use std::{io::{BufRead,BufReader,Write},os::unix::net::UnixListener};
 let dir=std::env::temp_dir().join(format!("sonante-queue-fence-{}",std::process::id()));
 std::fs::create_dir(&dir).unwrap();let path=dir.join("mpd.sock");
 let listener=UnixListener::bind(&path).unwrap();
 let server=std::thread::spawn(move || {
  for (expected,response) in [("pause 1","OK\n"),("status","state: play\nOK\n"),("pause 1","OK\n"),("setvol 0","OK\n"),("status","state: pause\nOK\n")] {
   let (mut stream,_)=listener.accept().unwrap();stream.write_all(b"OK MPD 0.24.15\n").unwrap();
   let mut line=String::new();BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();assert_eq!(line.trim_end(),expected);stream.write_all(response.as_bytes()).unwrap();
  }
 });
 let mut e=fixture();e.socket_path=path.to_string_lossy().into();e.mark_queue_uncertain();
 e.pause().unwrap();e.toggle_play_pause(false).unwrap();e.set_volume(0).unwrap();
 assert_eq!(e.toggle_play_pause(false).unwrap_err(),"PLAYBACK_QUEUE_UNCERTAIN");
 server.join().unwrap();std::fs::remove_file(path).unwrap();std::fs::remove_dir(dir).unwrap();
}

#[test]
fn cue_ranges_late_play_reply_reconciles_applied_mixed_queue() {
 use std::{cell::RefCell, io::{BufRead, BufReader, Write}, os::unix::net::UnixListener};
 use base64::Engine as _;

 let dir = tempfile::tempdir().unwrap();
 let socket = dir.path().join("mpd.sock");
 let listener = UnixListener::bind(&socket).unwrap();
 let physical_uri="/synthetic/Other/track.flac";
 let cue_path="/synthetic/Album/image.flac";
 let server = std::thread::spawn(move || {
  let mut status_reads=0;
  for expected in ["status","playlistinfo","status","play 1","status","playlistinfo","status"] {
   let (mut stream, _) = listener.accept().unwrap();
   stream.write_all(b"OK MPD 0.24.15\n").unwrap();
   let mut command = String::new();
   BufReader::new(stream.try_clone().unwrap()).read_line(&mut command).unwrap();
   assert_eq!(command.trim_end(),expected);
   let response=match expected {
    "status"=>{status_reads+=1; if status_reads<=2 {"playlist: 7\nplaylistlength: 3\nstate: stop\nOK\n".to_string()} else {"playlist: 7\nplaylistlength: 3\nstate: play\nsong: 1\nsongid: 41\nelapsed: 0.1\nOK\n".to_string()}},
    "playlistinfo"=>format!("file: {physical_uri}\nPos: 0\nId: 40\nfile: {cue_path}\nRange: 2-12\nPos: 1\nId: 41\nfile: {cue_path}\nRange: 2-12\nPos: 2\nId: 42\nOK\n"),
    "play 1"=>{std::thread::sleep(Duration::from_millis(650));"OK\n".to_string()},
    _=>unreachable!(),
   };
   let _=stream.write_all(response.as_bytes()); // Late write is expected after the client deadline.
  }
 });

 let cue = format!("sonante-cue-range://{}/{}/{}",
  base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("/synthetic/Album/image.flac"), 150, 900);
 let mut physical = fixture().queue[0].clone();
 physical.uri = physical_uri.into();
 physical.title = "Physical".into();
 let mut virtual_track = physical.clone();
 virtual_track.uri = cue.clone();
 virtual_track.title = "CUE section".into();
 virtual_track.album = "Album".into();
 virtual_track.thumb = Some("cue-artwork".into());
 let tracks = vec![physical.clone(), virtual_track.clone(), virtual_track.clone()];
 let uris = vec![physical.uri.clone(), cue.clone(), cue.clone()];
 let mut audio = fixture();
 let mpd_entries = RefCell::new(Vec::<(String, Option<String>, u64)>::new());
 let next_id = RefCell::new(40u64);
 let version = RefCell::new(1u64);
 let state = RefCell::new("stop");
 let socket_path = socket.to_string_lossy().into_owned();
 let gate=crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new()));
 let config=crate::config::AppConfig::default();
 gate.bind(&config,std::process::id(),None);
 let mut persisted=false;
 let result = audio.play_tracks_with_io(tracks, uris.clone(), 1, |command| {
  match command {
   "status" => { let mut lines=vec![format!("playlist: {}", *version.borrow()),
      format!("playlistlength: {}", mpd_entries.borrow().len()), format!("state: {}", *state.borrow())];
      if *state.borrow()=="play" { lines.extend(["song: 1".into(), format!("songid: {}", mpd_entries.borrow().get(1).map(|e| e.2).unwrap_or(0)), "elapsed: 0.0".into()]); }
      Ok(lines) },
   "playlistinfo" => Ok(mpd_entries.borrow().iter().enumerate().flat_map(|(pos,(uri,range,id))| {
      let mut lines=vec![format!("file: {uri}")]; if let Some(range)=range {lines.push(format!("Range: {range}"));}
      lines.extend([format!("Pos: {pos}"),format!("Id: {id}")]); lines
   }).collect()),
   "stop" => { *state.borrow_mut()="stop"; Ok(vec![]) },
   command if command.starts_with("addid ") => {
     let args=command.strip_prefix("addid ").unwrap(); let (quoted,pos)=args.rsplit_once(' ').unwrap();
     let uri=quoted.trim_matches('"').to_string(); let pos=pos.parse::<usize>().unwrap();
     let id=*next_id.borrow(); *next_id.borrow_mut()+=1; mpd_entries.borrow_mut().insert(pos,(uri,None,id)); *version.borrow_mut()+=1; Ok(vec![format!("Id: {id}")])
   },
   command if command.starts_with("rangeid ") => {
     let args=command.strip_prefix("rangeid ").unwrap(); let (id,range)=args.split_once(' ').unwrap();
     let id=id.parse::<u64>().unwrap(); let mut entries=mpd_entries.borrow_mut(); let entry=entries.iter_mut().find(|e|e.2==id).unwrap();
     let (start,end)=range.split_once(':').unwrap(); entry.1=Some(format!("{start}-{}",end)); *version.borrow_mut()+=1; Ok(vec![])
   },
   command if command.starts_with("command_list_begin\n") => {
     for line in command.lines().filter_map(|l|l.strip_prefix("deleteid ")) {let id=line.parse::<u64>().unwrap();mpd_entries.borrow_mut().retain(|e|e.2!=id);*version.borrow_mut()+=1;}
     Ok(vec![])
   },
   "play 1" => {
     *state.borrow_mut()="play";
     AudioEngine::send_reconcilable_range_play(&socket_path,&gate,command,&uris,1,Duration::from_millis(500))
   },
   _ => panic!("unexpected MPD command: {command}"),
  }
 }, |engine| {persisted=true; assert_eq!(engine.queue[1].title,"CUE section"); Ok(())});
 server.join().unwrap();

 assert_eq!(result,Ok(()));
 assert!(persisted);
 assert_eq!(*state.borrow(),"play");
 assert_eq!(mpd_entries.borrow().len(),3);
 assert_eq!(mpd_entries.borrow()[0].0,physical.uri);
 assert_eq!(mpd_entries.borrow()[1].1.as_deref(),Some("2-12"));
 assert_ne!(mpd_entries.borrow()[1].2,mpd_entries.borrow()[2].2); // duplicate occurrences have unique MPD IDs
 assert!(audio.queue_coherent);
 assert_eq!(audio.queue[0].title,"Physical");
 assert_eq!(audio.queue[1].title,"CUE section");
 assert_eq!(audio.queue[1].thumb.as_deref(),Some("cue-artwork"));
 assert!(audio.current_media_for_queue_index(Some(1)).is_some());
}

#[test]
fn replacement_reconciliation_checks_duplicate_occurrences_and_active_cursor() {
    for prefix in ["local/", "http://plex.invalid/", "http://subsonic.invalid/"] {
        for count in [10, 50, 100, 500] {
            let expected: Vec<_> = (0..count).map(|index| format!("{prefix}{}.wav", index/2)).collect();
            let entries: Vec<_> = expected.iter().enumerate().map(|(pos, uri)| MpdQueueEntry {
                uri: uri.clone(), pos, id: 1000 + pos as u64, range: None,
            }).collect();
            let before = (MpdQueueStatus {
                playlist_version: 10, playlist_length: 0, current_index: None,
                elapsed: 0., state: PlaybackState::Stopped,
            }, vec![], None);
            // The player may already have advanced from the selected occurrence.
            let mut after = (MpdQueueStatus {
                playlist_version: 12, playlist_length: count, current_index: Some(4),
                elapsed: 0., state: PlaybackState::Playing,
            }, entries, Some(1004));
            assert!(AudioEngine::replacement_matches(&before, &after, &expected));
            after.0.state = PlaybackState::Paused;
            assert!(AudioEngine::replacement_matches(&before, &after, &expected));
            after.2 = Some(1005); // Same URI, wrong occurrence.
            assert!(!AudioEngine::replacement_matches(&before, &after, &expected));
            after.2 = Some(1004);
            after.1.swap(0, 2);
            assert!(!AudioEngine::replacement_matches(&before, &after, &expected));
            after.1.swap(0, 2);
            assert!(!AudioEngine::replacement_matches(&after, &after, &expected));
            after.1.pop();
            assert!(!AudioEngine::replacement_matches(&before, &after, &expected));
        }
    }
}

#[test]
fn pending_queue_recovery_requires_full_occurrence_proof_and_respects_stopped_state() {
    let old = (MpdQueueStatus { playlist_version: 10, playlist_length: 1,
        current_index: None, elapsed: 0.0, state: PlaybackState::Stopped },
        vec![MpdQueueEntry { uri: "old.wav".into(), range: None, pos: 0, id: 10 }], None);
    let entries = vec![
        MpdQueueEntry { uri: "same.wav".into(), range: None, pos: 0, id: 21 },
        MpdQueueEntry { uri: "same.wav".into(), range: None, pos: 1, id: 22 },
    ];
    let candidate = PendingQueueRecovery {
        tracks: vec![fixture().queue[0].clone(), fixture().queue[0].clone()],
        expected_uris: vec!["same.wav".into(), "same.wav".into()], start_index: 1,
        owner: (123, 8), playback_intent: 5,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Conventional { owner: (123, 8), before: old },
        created_at: Instant::now(), attempts: 0,
    };
    let playing = (MpdQueueStatus { playlist_version: 12, playlist_length: 2,
        current_index: Some(1), elapsed: 0.1, state: PlaybackState::Playing }, entries.clone(), Some(22));
    assert!(AudioEngine::pending_queue_recovery_matches(&candidate, &playing));
    let advanced = (MpdQueueStatus { current_index: Some(0), ..playing.0 }, entries.clone(), Some(21));
    assert!(AudioEngine::pending_queue_recovery_matches(&candidate, &advanced),
        "natural movement is accepted when it identifies a distinct occurrence in the proven queue");
    let paused = (MpdQueueStatus { state: PlaybackState::Paused, ..playing.0 }, entries.clone(), Some(22));
    assert!(AudioEngine::pending_queue_recovery_matches(&candidate, &paused));
    let stopped = (MpdQueueStatus { state: PlaybackState::Stopped, current_index: None,
        elapsed: 0.0, ..playing.0 }, entries.clone(), None);
    assert!(AudioEngine::pending_queue_recovery_matches(&candidate, &stopped),
        "structural recovery does not claim playback when the MPD is stopped");

    let mut altered = playing.clone();
    altered.1[1].uri = "other.wav".into();
    assert!(!AudioEngine::pending_queue_recovery_matches(&candidate, &altered));
    let mut reused_id = playing.clone();
    reused_id.1[1].id = 10;
    assert!(!AudioEngine::pending_queue_recovery_matches(&candidate, &reused_id));
    let mut duplicate_id = playing.clone();
    duplicate_id.1[1].id = duplicate_id.1[0].id;
    assert!(!AudioEngine::pending_queue_recovery_matches(&candidate, &duplicate_id));
    let mut stale_revision = playing.clone();
    stale_revision.0.playlist_version = 10;
    assert!(!AudioEngine::pending_queue_recovery_matches(&candidate, &stale_revision));

    use base64::Engine as _;
    let cue = format!("sonante-cue-range://{}/{}/{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("/synthetic/Album/disc.flac"), 150, 900);
    let expected = vec!["/synthetic/Other/track.flac".into(), cue.clone(), cue];
    let range_entries = vec![
        MpdQueueEntry { uri: "/synthetic/Other/track.flac".into(), range: None, pos: 0, id: 40 },
        MpdQueueEntry { uri: "/synthetic/Album/disc.flac".into(), range: Some("2-12".into()), pos: 1, id: 41 },
        MpdQueueEntry { uri: "/synthetic/Album/disc.flac".into(), range: Some("2-12".into()), pos: 2, id: 42 },
    ];
    let range_before = (MpdQueueStatus { playlist_version: 31, playlist_length: 3,
        current_index: None, elapsed: 0.0, state: PlaybackState::Stopped }, range_entries.clone(), None);
    let range_candidate = PendingQueueRecovery {
        tracks: vec![fixture().queue[0].clone(); 3], expected_uris: expected, start_index: 1,
        owner: (123, 8), playback_intent: 5,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Ranges { owner: (123, 8), before: range_before },
        created_at: Instant::now(), attempts: 0,
    };
    let range_playing = (MpdQueueStatus { playlist_version: 31, playlist_length: 3,
        current_index: Some(2), elapsed: 0.1, state: PlaybackState::Playing }, range_entries.clone(), Some(42));
    assert!(AudioEngine::pending_queue_recovery_matches(&range_candidate, &range_playing),
        "ranges and duplicate IDs remain positionally distinct after natural advancement");
    let range_stopped = (MpdQueueStatus { state: PlaybackState::Stopped, current_index: None,
        elapsed: 0.0, ..range_playing.0 }, range_entries.clone(), None);
    assert!(AudioEngine::pending_queue_recovery_matches(&range_candidate, &range_stopped));
    let mut bad_range = range_playing.clone();
    bad_range.1[2].range = Some("3-12".into());
    assert!(!AudioEngine::pending_queue_recovery_matches(&range_candidate, &bad_range));
    let mut replaced_range_ids = range_playing.clone();
    replaced_range_ids.1[2].id = 99;
    assert!(!AudioEngine::pending_queue_recovery_matches(&range_candidate, &replaced_range_ids));
    let mut changed_revision = range_playing;
    changed_revision.0.playlist_version += 1;
    assert!(!AudioEngine::pending_queue_recovery_matches(&range_candidate, &changed_revision));
}

#[test]
fn pending_queue_candidate_is_invalidated_by_intent_route_or_expiry_and_persistence_stays_visible() {
    let mut engine = fixture();
    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    let config = crate::config::AppConfig::default();
    gate.bind(&config, std::process::id(), None);
    engine.direct_playback = Some(gate.clone());
    engine.mark_queue_uncertain();
    let owner = gate.queue_reconciliation_owner().unwrap();
    let before = (MpdQueueStatus { playlist_version: 1, playlist_length: 0,
        current_index: None, elapsed: 0.0, state: PlaybackState::Stopped }, vec![], None);
    engine.pending_queue_recovery = Some(PendingQueueRecovery {
        tracks: vec![fixture().queue[0].clone()], expected_uris: vec!["new.wav".into()], start_index: 0,
        owner, playback_intent: engine.playback_intent,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Conventional { owner, before: before.clone() }, created_at: Instant::now(), attempts: 0,
    });
    engine.admit_playback_intent().unwrap();
    assert!(engine.pending_queue_recovery.is_none(), "new intent revokes the old candidate");

    let owner = gate.queue_reconciliation_owner().unwrap();
    let before = (MpdQueueStatus { playlist_version: 1, playlist_length: 0,
        current_index: None, elapsed: 0.0, state: PlaybackState::Stopped }, vec![], None);
    engine.pending_queue_recovery = Some(PendingQueueRecovery {
        tracks: vec![fixture().queue[0].clone()], expected_uris: vec!["new.wav".into()], start_index: 0,
        owner, playback_intent: engine.playback_intent,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Conventional { owner, before }, created_at: Instant::now(), attempts: 0,
    });
    let mut changed_route = config.clone();
    changed_route.alsa_device = "hw:CARD=Changed,DEV=0".into();
    gate.bind(&changed_route, owner.0, None);
    engine.recover_pending_queue_from_mpd();
    assert!(engine.pending_queue_recovery.is_none(), "route/instance rebind invalidates an old candidate");

    let owner = gate.queue_reconciliation_owner().unwrap();
    let expired_before = (MpdQueueStatus { playlist_version: 1, playlist_length: 0,
        current_index: None, elapsed: 0.0, state: PlaybackState::Stopped }, vec![], None);
    engine.pending_queue_recovery = Some(PendingQueueRecovery {
        tracks: vec![fixture().queue[0].clone()], expected_uris: vec!["new.wav".into()], start_index: 0,
        owner, playback_intent: engine.playback_intent,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Conventional { owner, before: expired_before.clone() },
        created_at: Instant::now() - PENDING_QUEUE_RECOVERY_TTL - Duration::from_millis(1),
        attempts: 0,
    });
    engine.recover_pending_queue_from_mpd();
    assert!(engine.pending_queue_recovery.is_none(), "expired candidate is discarded without querying MPD");
    assert!(!engine.queue_coherent);

    let candidate = PendingQueueRecovery {
        tracks: vec![fixture().queue[0].clone()], expected_uris: vec!["new.wav".into()], start_index: 0,
        owner, playback_intent: engine.playback_intent,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Conventional { owner, before: expired_before }, created_at: Instant::now(), attempts: 0,
    };
    let gate = engine.direct_playback.clone().unwrap();
    assert!(engine.publish_pending_queue_candidate(candidate, &gate, |_| Err("simulated disk full".into())));
    assert!(engine.queue_coherent, "queue identity was proven independently of cache persistence");
    assert!(engine.cache_persistence_pending);
    assert!(engine.ensure_queue_persisted().is_err(), "failed persistence remains explicit to callers");
    assert!(engine.current_media_for_queue_index(Some(0)).is_some());
}

#[test]
fn pending_queue_read_timeouts_retry_only_within_the_candidate_lifetime() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(b"OK MPD 0.24.0\n").unwrap();
        let mut command = String::new();
        BufReader::new(stream.try_clone().unwrap()).read_line(&mut command).unwrap();
        assert_eq!(command.trim_end(), "status", "retry is a read-only snapshot");
        std::thread::sleep(Duration::from_millis(1100));
    });
    let mut engine = fixture();
    engine.socket_path = socket.to_string_lossy().into_owned();
    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
    let owner = gate.queue_reconciliation_owner().unwrap();
    engine.direct_playback = Some(gate);
    engine.mark_queue_uncertain();
    let before = (MpdQueueStatus { playlist_version: 10, playlist_length: 0,
        current_index: None, elapsed: 0.0, state: PlaybackState::Stopped }, vec![], None);
    engine.pending_queue_recovery = Some(PendingQueueRecovery {
        tracks: vec![fixture().queue[0].clone()], expected_uris: vec!["new.wav".into()], start_index: 0,
        owner, playback_intent: engine.playback_intent,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Conventional { owner, before }, created_at: Instant::now(), attempts: 0,
    });
    engine.recover_pending_queue_from_mpd();
    server.join().unwrap();
    assert!(engine.pending_queue_recovery.is_some(), "a read timeout is inconclusive, not a mismatch");
    assert!(!engine.queue_coherent);
    engine.pending_queue_recovery.as_mut().unwrap().created_at =
        Instant::now() - PENDING_QUEUE_RECOVERY_TTL - Duration::from_millis(1);
    engine.recover_pending_queue_from_mpd();
    assert!(engine.pending_queue_recovery.is_none(), "the fixed lifetime prevents indefinite retries");
}

#[test]
fn range_play_confirmation_checks_mixed_order_ids_ranges_cursor_and_advanced_cursor() {
 use base64::Engine as _;
 let physical="/synthetic/AlbumB/track.flac".to_string();
 let cue=format!("sonante-cue-range://{}/{}/{}",
  base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("/synthetic/AlbumA/image.flac"),75,450);
 for count in [10usize,100] {
  let expected:Vec<String>=(0..count).map(|i| if i%3==0 {physical.clone()} else {cue.clone()}).collect();
  let entries:Vec<_>=expected.iter().enumerate().map(|(pos,uri)|expected_queue_entry(uri,700+pos as u64,pos).unwrap()).collect();
  let before=(MpdQueueStatus{playlist_version:90,playlist_length:count,current_index:None,elapsed:0.,state:PlaybackState::Stopped},entries.clone(),None);
  assert!(AudioEngine::range_play_snapshot_matches(&before,&expected));
  let active=4usize;
  let after=(MpdQueueStatus{playlist_version:90,playlist_length:count,current_index:Some(active),elapsed:0.1,state:PlaybackState::Playing},entries.clone(),Some(704));
  assert!(AudioEngine::range_play_confirmation_matches(&before,&after,&expected,2));
  let advanced=5usize;
  let advanced_after=(MpdQueueStatus{playlist_version:90,playlist_length:count,current_index:Some(advanced),elapsed:0.0,state:PlaybackState::Playing},entries.clone(),Some(705));
  assert!(AudioEngine::range_play_confirmation_matches(&before,&advanced_after,&expected,2));
  let mut wrong_range=entries.clone(); wrong_range[1].range=Some("2-7".into());
  let divergent=(after.0.clone(),wrong_range,after.2);
  assert!(!AudioEngine::range_play_confirmation_matches(&before,&divergent,&expected,2));
  let mut old_ids=entries.clone();old_ids[3].id=old_ids[2].id;
  let duplicate_id=(before.0.clone(),old_ids,None);
  assert!(!AudioEngine::range_play_snapshot_matches(&duplicate_id,&expected));
 }
}

#[test]
fn cue_range_reconciliation_rejects_instance_swap_and_bad_followup_read() {
 use std::{io::{BufRead,BufReader,Write},os::unix::net::UnixListener};
 use base64::Engine as _;
 let dir=tempfile::tempdir().unwrap();
 let cue=format!("sonante-cue-range://{}/{}/{}",base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("/synthetic/Album/side.flac"),150,900);
 let expected=vec![cue];
 let config=crate::config::AppConfig::default();

 for outcome in ["instance_swap","explicit_ack","after_read_timeout","availability_reconcile"] {
  let socket=dir.path().join(format!("{outcome}.sock"));
  let listener=UnixListener::bind(&socket).unwrap();
  let gate=Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
  gate.bind(&config,std::process::id(),None);
  let gate_server=gate.clone();
  let config_server=config.clone();
  let server=std::thread::spawn(move||{
   for (step,command) in ["before_status_1","before_queue","before_status_2","play","after_status_1","after_queue","after_status_2"].into_iter().enumerate() {
    if matches!(outcome,"instance_swap"|"explicit_ack") && step>3 || outcome=="after_read_timeout" && step>4 { break; }
    let (mut stream,_)=listener.accept().unwrap();
    stream.write_all(b"OK MPD 0.24.15\n").unwrap();
    let mut actual=String::new(); BufReader::new(stream.try_clone().unwrap()).read_line(&mut actual).unwrap();
    let expected_command=if command.starts_with("before_status")||command.starts_with("after_status") {"status"}
      else if command.ends_with("queue") {"playlistinfo"} else {"play 0"};
    assert_eq!(actual.trim_end(),expected_command);
    if command=="play" && outcome=="instance_swap" { gate_server.bind(&config_server,std::process::id().wrapping_add(1),None); }
    if command=="after_status_1" && outcome=="availability_reconcile" {
     gate_server.set_available(false);
     gate_server.set_available(true);
    }
    let body=match command {
      "before_status_1"|"before_status_2"=>"playlist: 4\nplaylistlength: 1\nstate: stop\nOK\n".to_string(),
      "before_queue"=>"file: /synthetic/Album/side.flac\nRange: 2-12\nPos: 0\nId: 44\nOK\n".to_string(),
      "play" if outcome=="explicit_ack"=>"ACK [50@0] {play} rejected\n".to_string(),
      "play"=>"OK\n".to_string(),
      "after_status_1"|"after_status_2"=>"playlist: 4\nplaylistlength: 1\nstate: play\nsong: 0\nsongid: 44\nelapsed: 0.1\nOK\n".to_string(),
      "after_queue"=>"file: /synthetic/Album/side.flac\nRange: 2-12\nPos: 0\nId: 44\nOK\n".to_string(),
      _=>unreachable!(),
    };
    if command=="play" && matches!(outcome,"after_read_timeout"|"availability_reconcile") { std::thread::sleep(Duration::from_millis(150)); }
    if command=="after_status_1" && outcome=="after_read_timeout" { std::thread::sleep(Duration::from_millis(1100)); }
    let _=stream.write_all(body.as_bytes());
   }
  });
  let mut evidence = None;
  let result=AudioEngine::send_reconcilable_range_play_with_evidence(socket.to_str().unwrap(),&gate,"play 0",&expected,0,Duration::from_millis(100),&mut evidence);
  if outcome=="availability_reconcile" { assert!(result.is_ok(),"same-instance availability flap during range reconciliation: {result:?}"); }
  else if outcome=="instance_swap" { assert_eq!(result.unwrap_err(),"PLAYBACK_REPLACEMENT_OWNER_CHANGED"); }
  else if outcome=="explicit_ack" { assert!(result.unwrap_err().starts_with("ACK [50@0] {play}")); assert!(evidence.is_none()); }
  else { assert!(result.is_err(),"an unavailable follow-up read must leave the result unconfirmed"); assert!(evidence.is_some()); }
  server.join().unwrap();
 }
}

#[test]
fn replacement_uses_fresh_read_connections_after_lost_reply() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    for outcome in ["normal", "eof", "late", "partial", "ack", "generation", "availability",
        "availability_reconcile", "route_change", "revoked", "read_timeout"] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("mpd");
        let listener = UnixListener::bind(&socket).unwrap();
        let gate = crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new()));
        let config = crate::config::AppConfig::default();
        let pid = std::process::id();
        gate.bind(&config, pid, None);
        let batch = "command_list_begin\nclear\nadd \"same.wav\"\nadd \"same.wav\"\nplay 1\ncommand_list_end";
        let old = "playlist: 11\nplaylistlength: 0\nstate: stop\nOK\n";
        let new = "playlist: 14\nplaylistlength: 2\nstate: play\nsong: 1\nsongid: 22\nelapsed: 0.1\nOK\n";
        let mut steps = vec![("status", old), ("playlistinfo", "OK\n"), ("status", old),
            (batch, match outcome { "normal" | "availability" => "OK\n", "ack" => "ACK [50@2] {add} unavailable\n", _ => "" })];
        if matches!(outcome, "eof" | "late" | "partial" | "availability_reconcile" | "read_timeout") {
            steps.push(("status", if outcome == "read_timeout" { "" } else { new }));
            if outcome != "read_timeout" {
                steps.extend([("playlistinfo", if outcome == "partial" { "file: same.wav\nPos: 0\nId: 21\nOK\n" }
                    else { "file: same.wav\nPos: 0\nId: 21\nfile: same.wav\nPos: 1\nId: 22\nOK\n" }), ("status", new)]);
            }
        }
        std::thread::scope(|scope| {
            let gate = &gate;
            let config = &config;
            let server = scope.spawn(move || {
                let mut late = None;
                let mut reconciling = false;
                for (command, response) in steps {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream.write_all(b"OK MPD 0.24.0\n").unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    for expected in command.lines() {
                        let mut actual = String::new();
                        reader.read_line(&mut actual).unwrap();
                        assert_eq!(actual.trim_end(), expected);
                    }
                    if outcome == "generation" && command == batch { gate.bind(config, pid, None); }
                    if outcome == "availability" && command == batch {
                        gate.set_available(false);
                        gate.set_available(true);
                    }
                    if outcome == "route_change" && command == batch {
                        let mut route = config.clone();
                        route.alsa_device = "hw:CARD=Changed,DEV=0".into();
                        gate.commit_choice(&route);
                        gate.bind(&route, pid, None);
                    }
                    if outcome == "revoked" && command == batch { gate.clear(); }
                    let hold_reply = matches!(outcome, "late" | "availability_reconcile") && command == batch;
                    if hold_reply {
                        late = Some(stream);
                        reconciling = true;
                        continue;
                    }
                    if outcome == "availability_reconcile" && reconciling && command == "status" {
                        gate.set_available(false);
                        gate.set_available(true);
                        reconciling = false;
                    }
                    if outcome == "read_timeout" && command == "status" && response.is_empty() {
                        std::thread::sleep(Duration::from_millis(1150));
                    } else {
                        stream.write_all(response.as_bytes()).unwrap();
                    }
                }
                if let Some(mut stream) = late.take() { let _ = stream.write_all(b"OK\n"); }
            });
            let mut engine = fixture();
            let mut track = engine.queue[0].clone();
            track.title = "Prepared".into();
            track.uri = "same.wav".into();
            let expected = vec![track.uri.clone(); 2];
            let mut persisted = false;
            let mut recovery_evidence = None;
            let result = engine.play_tracks_with_io(vec![track; 2], expected.clone(), 1, |command| {
                AudioEngine::send_reconcilable_replacement_with_evidence(
                    socket.to_str().unwrap(), gate, command, &expected, Duration::from_millis(120), &mut recovery_evidence,
                )
            }, |audio| {
                assert_eq!(audio.queue[1].title, "Prepared");
                assert_eq!(audio.queue[1].thumb.as_deref(), Some("fixture-cover"));
                persisted = true;
                Ok(())
            });
            let confirmed = matches!(outcome, "normal" | "eof" | "late" | "availability" | "availability_reconcile");
            assert_eq!(result.is_ok(), confirmed, "{outcome}: {result:?}");
            assert_eq!(engine.queue_coherent, confirmed);
            assert_eq!(persisted, confirmed);
            assert_eq!(recovery_evidence.is_some(), outcome == "read_timeout",
                "only an ambiguous write followed by an unavailable read retains recovery evidence: {outcome}");
            server.join().unwrap();
        });
    }
}

#[test]
fn transient_prewrite_snapshot_retry_runs_off_audio_mutex_then_engine_applies_queue() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
    let (observation_started_tx, observation_started_rx) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let mut seen = 0;
        loop {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.15\n").unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut command = String::new();
            reader.read_line(&mut command).unwrap();
            let command = command.trim_end().to_owned();
            seen += 1;
            if seen == 1 {
                assert_eq!(command, "status");
                // The first observation expires; only a later read may admit a write.
                observation_started_tx.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(1_100));
                let _ = stream.write_all(b"playlist: 1\nplaylistlength: 0\nstate: stop\nOK\n");
                continue;
            }
            if command == "command_list_begin" {
                let mut batch = command;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    batch.push_str(&line);
                    if line.trim_end() == "command_list_end" { break; }
                }
                assert!(batch.contains("clear\n") && batch.contains("add \"same.wav\"\n") && batch.contains("play 0\n"));
                stream.write_all(b"list_OK\nlist_OK\nlist_OK\nOK\n").unwrap();
                break;
            }
            let response = match command.as_str() {
                "status" => b"playlist: 1\nplaylistlength: 0\nstate: stop\nOK\n".as_slice(),
                "playlistinfo" => b"OK\n".as_slice(),
                _ => panic!("unexpected pre-write command {command}"),
            };
            stream.write_all(response).unwrap();
        }
    });

    let engine = Arc::new(std::sync::Mutex::new(fixture()));
    {
        let mut audio = engine.lock().unwrap();
        audio.socket_path = socket.to_string_lossy().into_owned();
        audio.direct_playback = Some(gate.clone());
    }
    let lock_probe = engine.clone();
    let probe = std::thread::spawn(move || {
        observation_started_rx.recv().unwrap();
        lock_probe.try_lock().is_ok()
    });
    let (socket_path, gate, owner) = {
        let audio = engine.lock().unwrap();
        (audio.socket_path.clone(), gate.clone(), gate.queue_reconciliation_owner().unwrap())
    };
    let observation_started = Instant::now();
    AudioEngine::wait_for_queue_replacement_admission(&socket_path, &gate, owner,
        Duration::from_secs(5), || Ok(())).unwrap();
    let observation_wait = observation_started.elapsed();
    let available_during_observation = probe.join().unwrap();
    let mut audio = engine.lock().unwrap();
    let mutex_started = Instant::now();
    let mut track = audio.queue[0].clone();
    track.uri = "same.wav".into();
    let expected = vec!["same.wav".into()];
    let result = audio.play_tracks(vec![track.clone()], expected, 0);
    let mutex_held = mutex_started.elapsed();
    drop(audio);
    eprintln!("[TEST] pre_snapshot_observation_wait_ms={}", observation_wait.as_millis());
    eprintln!("[TEST] audio_state_mutex_held_ms={}", mutex_held.as_millis());
    assert!(available_during_observation, "AudioState must be available while the first observation is deliberately delayed");
    assert!(observation_wait >= Duration::from_secs(1), "the test must observe the controlled pre-snapshot delay");
    server.join().unwrap();

    assert!(result.is_ok(), "a later valid observation permits the ordinary confirmed replacement");
    assert!(mutex_held < Duration::from_millis(500), "queue application must retain AudioState only for the short confirmed replacement");
    assert!(engine.lock().unwrap().queue_coherent);
    assert_eq!(engine.lock().unwrap().queue, vec![track]);
}

#[test]
fn conventional_queue_replacement_confirms_3_5_8_second_replies_without_delaying_fast_path() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    assert_eq!(MPD_QUEUE_REPLACE_BUDGET, Duration::from_secs(10));
    assert_eq!(MPD_IO_READ_SLICE, Duration::from_millis(500), "the global read slice and CUE/range budget stay unchanged");
    for delay in [Duration::ZERO, Duration::from_secs(3), Duration::from_secs(5), Duration::from_secs(8)] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("mpd.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
        gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
        let (batch_received_tx, batch_received_rx) = std::sync::mpsc::channel();
        let batches = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let server_batches = batches.clone();
        let server = std::thread::spawn(move || {
            let old_status = "playlist: 1\nplaylistlength: 1\nstate: stop\nOK\n";
            for (expected, response) in [
                ("status", old_status),
                ("playlistinfo", "file: old.flac\nPos: 0\nId: 7\nOK\n"),
                ("status", old_status),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.write_all(b"OK MPD 0.24.15\n").unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut command = String::new();
                reader.read_line(&mut command).unwrap();
                assert_eq!(command.trim_end(), expected);
                stream.write_all(response.as_bytes()).unwrap();
            }
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.15\n").unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut batch = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                batch.push_str(&line);
                if line.trim_end() == "command_list_end" { break; }
            }
            assert!(batch.contains("clear\n") && batch.contains("add \"new.flac\"\n") && batch.contains("play 0\n"));
            server_batches.lock().unwrap().push(batch);
            batch_received_tx.send(()).unwrap();
            std::thread::sleep(delay);
            stream.write_all(b"list_OK\nlist_OK\nlist_OK\nOK\n").unwrap();
        });

        let engine = Arc::new(std::sync::Mutex::new(fixture()));
        {
            let mut audio = engine.lock().unwrap();
            audio.socket_path = socket.to_string_lossy().into_owned();
            audio.direct_playback = Some(gate.clone());
        }
        let worker_engine = engine.clone();
        let worker_gate = gate.clone();
        let socket_path = socket.to_string_lossy().into_owned();
        let worker = std::thread::spawn(move || {
            let mut audio = worker_engine.lock().unwrap();
            let lock_started = Instant::now();
            let mut track = audio.queue[0].clone();
            track.title = format!("Prepared after {} ms", delay.as_millis());
            track.thumb = Some("prepared-cover".into());
            track.uri = "new.flac".into();
            let expected = vec![track.uri.clone()];
            let mut evidence = None;
            let result = audio.play_tracks_with_io(vec![track.clone()], expected.clone(), 0,
                |command| AudioEngine::send_reconcilable_replacement_with_evidence(
                    &socket_path, &worker_gate, command, &expected, MPD_QUEUE_REPLACE_BUDGET, &mut evidence,
                ),
                |audio| {
                    assert_eq!(audio.queue[0].title, track.title);
                    assert_eq!(audio.queue[0].thumb.as_deref(), Some("prepared-cover"));
                    Ok(())
                },
            );
            let held = lock_started.elapsed();
            (result, held, track, audio.queue.clone(), audio.queue_coherent, evidence.is_some())
        });

        batch_received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let write_blocked_other_audio_users = if delay.is_zero() {
            None
        } else {
            std::thread::sleep(Duration::from_millis(50));
            Some(matches!(engine.try_lock(), Err(std::sync::TryLockError::WouldBlock)))
        };
        let (result, held, track, queue, coherent, has_evidence) = worker.join().unwrap();
        server.join().unwrap();

        assert!(result.is_ok(), "{} ms delayed ACK must be confirmed inside the conventional budget: {result:?}", delay.as_millis());
        assert!(coherent);
        assert_eq!(queue, vec![track.clone()]);
        assert!(!has_evidence, "an acknowledged replacement needs no uncertain recovery candidate");
        assert_eq!(batches.lock().unwrap().len(), 1, "a queue replacement is sent exactly once");
        eprintln!("[TEST] conventional_ack_delay_ms={} audio_state_hold_ms={}", delay.as_millis(), held.as_millis());
        if delay.is_zero() {
            assert!(held < Duration::from_millis(500), "the fast path must not wait for the 10 s ceiling");
        } else {
            assert_eq!(write_blocked_other_audio_users, Some(true), "the active MPD write retains AudioState");
            assert!(held >= delay, "measured lock retention must include the delayed MPD response");
            assert!(held < delay + Duration::from_secs(2), "lock retention should remain close to the actual server delay");
        }
    }
}

#[test]
fn conventional_queue_exceeding_10_seconds_recovers_later_without_replaying_write() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
    let batches = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let server_batches = batches.clone();
    let server = std::thread::spawn(move || {
        let old_status = "playlist: 1\nplaylistlength: 1\nstate: stop\nOK\n";
        for (expected, response) in [
            ("status", old_status),
            ("playlistinfo", "file: old.flac\nPos: 0\nId: 7\nOK\n"),
            ("status", old_status),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.15\n").unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut command = String::new();
            reader.read_line(&mut command).unwrap();
            assert_eq!(command.trim_end(), expected);
            stream.write_all(response.as_bytes()).unwrap();
        }
        let (mut delayed_write, _) = listener.accept().unwrap();
        delayed_write.write_all(b"OK MPD 0.24.15\n").unwrap();
        let mut reader = BufReader::new(delayed_write.try_clone().unwrap());
        let mut batch = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            batch.push_str(&line);
            if line.trim_end() == "command_list_end" { break; }
        }
        assert!(batch.contains("clear\n") && batch.contains("add \"new.flac\"\n") && batch.contains("play 0\n"));
        server_batches.lock().unwrap().push(batch);

        // Model an MPD that has applied the list but cannot answer any read while
        // it finishes a cold-open/probe longer than both the write and immediate
        // reconciliation budgets.
        std::thread::sleep(Duration::from_secs(12));
        let _ = delayed_write.write_all(b"list_OK\nlist_OK\nlist_OK\nOK\n");

        let stable_status = "playlist: 2\nplaylistlength: 1\nstate: play\nsong: 0\nsongid: 21\nelapsed: 0.1\nvolume: 100\nOK\n";
        let stable_queue = "file: new.flac\nPos: 0\nId: 21\nOK\n";
        let stable_song = "file: new.flac\nTitle: Prepared late\nArtist: Fixture\nAlbum: Cold path\nPos: 0\nId: 21\nOK\n";
        let mut answered = 0;
        while answered < 5 {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.write_all(b"OK MPD 0.24.15\n");
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut command = String::new();
            if reader.read_line(&mut command).unwrap_or(0) == 0 { continue; }
            let response = match command.trim_end() {
                "status" => stable_status,
                "playlistinfo" => stable_queue,
                "currentsong" => stable_song,
                other => panic!("unexpected post-stall read {other}"),
            };
            server_batches.lock().unwrap().push(command.trim().to_owned());
            stream.write_all(response.as_bytes()).unwrap();
            answered += 1;
        }
    });

    let mut engine = fixture();
    engine.socket_path = socket.to_string_lossy().into_owned();
    engine.direct_playback = Some(gate.clone());
    let mut track = engine.queue[0].clone();
    track.title = "Prepared late".into();
    track.artist = "Fixture".into();
    track.album = "Cold path".into();
    track.thumb = Some("prepared-cover".into());
    track.uri = "new.flac".into();
    let started = Instant::now();
    let result = engine.play_tracks(vec![track.clone()], vec![track.uri.clone()], 0);
    let elapsed = started.elapsed();
    assert_eq!(result.unwrap_err(), "PLAYBACK_QUEUE_UNCERTAIN");
    assert!(elapsed >= MPD_QUEUE_REPLACE_BUDGET, "the test must exceed the 10 s write budget: {elapsed:?}");
    assert!(elapsed < MPD_QUEUE_REPLACE_BUDGET + Duration::from_secs(3), "write plus immediate read reconciliation stays bounded: {elapsed:?}");
    eprintln!("[TEST] over_budget_apply_elapsed_ms={}", elapsed.as_millis());
    assert!(!engine.queue_coherent);
    assert!(engine.pending_queue_recovery.is_some(), "ambiguous write/read timeout keeps its bounded candidate");
    assert!(engine.get_queue().is_empty());

    // The fake server remains unavailable for 12 s from the write. The initial
    // timeout and one-second immediate read have elapsed; wait only for it to
    // return, then let the next ordinary telemetry cycle recover by reads.
    std::thread::sleep(Duration::from_millis(1_300));
    let status = engine.get_telemetry_status_with_recovery().unwrap();
    server.join().unwrap();

    assert!(engine.queue_coherent, "stable exact queue identity restores the mirror");
    assert_eq!(engine.queue, vec![track.clone()]);
    assert!(engine.pending_queue_recovery.is_none());
    assert_eq!(status.state, "play");
    assert_eq!(status.title, "Prepared late");
    assert!(status.current_media.is_some());
    assert_eq!(status.thumb.as_deref(), Some("prepared-cover"));
    assert_eq!(batches.lock().unwrap().iter().filter(|command| command.contains("command_list_begin\nclear\n")).count(), 1,
        "telemetry recovery must never replay clear/add/play");
    assert!(!engine.cache_persistence_pending);
    eprintln!("[TEST] later_recovery_state={} queue_length={} artwork_restored={}", status.state, engine.queue.len(), status.thumb.is_some());
}

#[test]
fn persistent_prewrite_snapshot_failure_refuses_without_write_or_queue_invalidation() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(b"OK MPD 0.24.15\n").unwrap();
        let mut command = String::new();
        BufReader::new(stream.try_clone().unwrap()).read_line(&mut command).unwrap();
        assert_eq!(command.trim_end(), "status");
        std::thread::sleep(Duration::from_millis(1_100));
        let _ = stream.write_all(b"playlist: 1\nplaylistlength: 2\nstate: play\nsong: 1\nOK\n");

    });

    let mut engine = fixture();
    engine.socket_path = socket.to_string_lossy().into_owned();
    engine.direct_playback = Some(gate);
    let mut track = engine.queue[0].clone();
    track.uri = "same.wav".into();
    let before = engine.get_queue();
    let expected = vec!["same.wav".into(); 2];
    let error = engine.play_tracks(vec![track.clone(), track], expected, 1).unwrap_err();
    assert_eq!(error, "MPD_QUEUE_OBSERVATION_UNAVAILABLE");
    assert!(engine.pending_queue_recovery.is_none());
    assert!(engine.queue_coherent, "no write was sent, so queue confidence remains intact");
    assert_eq!(engine.get_queue(), before, "the prior logical queue remains available");

    server.join().unwrap();
}

#[test]
fn replacement_does_not_confirm_after_a_new_initial_playback_intent() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd");
    let listener = UnixListener::bind(&socket).unwrap();
    let pid = std::process::id();
    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    let config = crate::config::AppConfig::default();
    gate.bind(&config, pid, None);
    let intent = Arc::new(crate::initial_plex_playback::Gate::default());
    intent.publish("intent-before".into(), socket.to_string_lossy().into_owned(), pid).unwrap();
    let session = intent.current().unwrap().unwrap();
    intent.bind("intent-before", session.clone()).unwrap();
    let _effect = session.enter().unwrap();
    let intent_server = intent.clone();
    let socket_path = socket.to_string_lossy().into_owned();
    let batch = "command_list_begin\nclear\nadd \"same.wav\"\nadd \"same.wav\"\nplay 1\ncommand_list_end";
    let old = "playlist: 11\nplaylistlength: 0\nstate: stop\nOK\n";
    let server = std::thread::spawn(move || {
        for (command, response) in [("status", old), ("playlistinfo", "OK\n"), ("status", old), (batch, "")] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            for expected in command.lines() {
                let mut actual = String::new();
                reader.read_line(&mut actual).unwrap();
                assert_eq!(actual.trim_end(), expected);
            }
            if command == batch {
                intent_server.invalidate();
                intent_server.publish("intent-after".into(), socket_path.clone(), pid).unwrap();
                std::thread::sleep(Duration::from_millis(180));
                let _ = stream.write_all(b"OK\n");
            } else {
                stream.write_all(response.as_bytes()).unwrap();
            }
        }
    });
    let expected = vec!["same.wav".to_owned(), "same.wav".to_owned()];
    let result = AudioEngine::send_reconcilable_replacement(
        socket.to_str().unwrap(), &gate, batch, &expected, Duration::from_millis(120),
    );
    assert_eq!(result.unwrap_err(), "PLAYBACK_REPLACEMENT_OWNER_CHANGED");
    server.join().unwrap();
}

#[test]
fn late_applied_queue_recovers_from_existing_telemetry_without_replaying_writes() {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
    let commands = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let observed_commands = commands.clone();
    let server = std::thread::spawn(move || {
        let before = "playlist: 11\nplaylistlength: 0\nstate: stop\nOK\n";
        for (expected, response) in [("status", before), ("playlistinfo", "OK\n"), ("status", before)] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut actual = String::new();
            reader.read_line(&mut actual).unwrap();
            assert_eq!(actual.trim_end(), expected);
            stream.write_all(response.as_bytes()).unwrap();
        }

        let (mut batch_stream, _) = listener.accept().unwrap();
        batch_stream.write_all(b"OK MPD 0.24.0\n").unwrap();
        let mut reader = BufReader::new(batch_stream.try_clone().unwrap());
        let mut batch = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            batch.push_str(&line);
            if line.trim_end() == "command_list_end" { break; }
        }
        assert!(batch.contains("clear\n") && batch.contains("play 1\n"));
        observed_commands.lock().unwrap().push(batch);
        // The MPD applies both duplicate occurrences but closes the reply stream.
        drop(batch_stream);

        let (mut blocked_read, _) = listener.accept().unwrap();
        blocked_read.write_all(b"OK MPD 0.24.0\n").unwrap();
        let mut reader = BufReader::new(blocked_read.try_clone().unwrap());
        let mut query = String::new();
        reader.read_line(&mut query).unwrap();
        assert_eq!(query.trim_end(), "status");
        // Keep the immediate reconciliation unavailable until its one-second budget expires.
        std::thread::sleep(Duration::from_millis(1100));

        let stable_status = "playlist: 12\nplaylistlength: 2\nstate: play\nsong: 1\nsongid: 22\nelapsed: 0.1\nvolume: 100\nOK\n";
        for (expected, response) in [
            ("status", stable_status),
            ("playlistinfo", "file: same.wav\nPos: 0\nId: 21\nfile: same.wav\nPos: 1\nId: 22\nOK\n"),
            ("status", stable_status),
            ("status", stable_status),
            ("currentsong", "file: same.wav\nTitle: Prepared duplicate\nArtist: Fixture\nAlbum: Fixture\nPos: 1\nId: 22\nOK\n"),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut query = String::new();
            reader.read_line(&mut query).unwrap();
            assert_eq!(query.trim_end(), expected);
            observed_commands.lock().unwrap().push(query.trim().to_owned());
            stream.write_all(response.as_bytes()).unwrap();
        }
    });

    let mut engine = fixture();
    engine.direct_playback = Some(gate.clone());
    engine.socket_path = socket.to_string_lossy().into_owned();
    let mut first = engine.queue[0].clone();
    first.title = "Prepared duplicate".into();
    first.thumb = Some("prepared-cover".into());
    first.uri = "same.wav".into();
    let tracks = vec![first.clone(), first.clone()];
    let expected = vec!["same.wav".to_owned(), "same.wav".to_owned()];
    let error = engine.play_tracks(tracks, expected, 1).unwrap_err();
    assert_eq!(error, "PLAYBACK_QUEUE_UNCERTAIN");
    assert!(engine.pending_queue_recovery.is_some(), "ambiguous application should retain a bounded candidate");
    assert!(!engine.queue_coherent, "the write result is initially uncertain");
    assert!(engine.get_queue().is_empty());
    let candidate = engine.pending_queue_recovery.as_ref().unwrap();
    assert_eq!(candidate.playback_intent, engine.playback_intent);
    assert!(candidate.initial_effect.is_current());
    assert!(gate.queue_reconciliation_owner_is_current(candidate.owner));
    let status = engine.get_telemetry_status_with_recovery().unwrap();
    server.join().unwrap();

    assert!(engine.queue_coherent, "a later exact read-only proof repairs queue confidence");
    assert_eq!(engine.queue, vec![first.clone(), first]);
    assert_eq!(status.state, "play");
    assert_eq!(status.title, "Prepared duplicate");
    assert!(status.current_media.is_some());
    assert_eq!(status.thumb.as_deref(), Some("prepared-cover"));
    assert!(engine.ensure_queue_coherent().is_ok());
    assert!(engine.ensure_queue_persisted().is_ok());
    let recorded = commands.lock().unwrap();
    assert_eq!(recorded.iter().filter(|command| command.contains("command_list_begin\nclear\n")).count(), 1);
    assert_eq!(recorded.iter().filter(|command| command.as_str() == "play 1").count(), 0,
        "later recovery performs reads only");
}

#[test]
fn staged_mixed_cue_ranges_recover_after_lost_final_play_confirmation() {
    use base64::Engine as _;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let physical_uri = "/synthetic/Other/track.flac".to_owned();
    let cue_path = "/synthetic/Album/disc.flac".to_owned();
    let cue = format!("sonante-cue-range://{}/{}/{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&cue_path), 150, 900);
    let observed = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let observed_server = observed.clone();
    let server = std::thread::spawn(move || {
        let mut version = 10u64;
        let mut entries = Vec::<MpdQueueEntry>::new();
        let mut next_id = 40u64;
        let mut state = "stop";
        let mut cursor: Option<usize> = None;
        let mut after_lost_play = false;
        let mut recovery_statuses = 0;
        loop {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut command = String::new();
            BufReader::new(stream.try_clone().unwrap()).read_line(&mut command).unwrap();
            let command = command.trim_end().to_owned();
            observed_server.lock().unwrap().push(command.clone());

            if command == "status" && after_lost_play && recovery_statuses == 0 {
                // First post-write snapshot times out; the next telemetry cycle is stable.
                std::thread::sleep(Duration::from_millis(1100));
                recovery_statuses = 1;
                continue;
            }
            let current_id = cursor.and_then(|index| entries.get(index)).map(|entry| entry.id);
            let status = || {
                let mut result = format!("playlist: {version}\nplaylistlength: {}\nstate: {state}\n", entries.len());
                if let (Some(index), Some(id)) = (cursor, current_id) {
                    result.push_str(&format!("song: {index}\nsongid: {id}\nelapsed: 0.2\n"));
                }
                result.push_str("volume: 100\nOK\n");
                result
            };
            let response = if command == "status" {
                if recovery_statuses > 0 { recovery_statuses += 1; }
                status()
            } else if command == "playlistinfo" {
                entries.iter().enumerate().map(|(index, entry)| {
                    let mut item = format!("file: {}\n", entry.uri);
                    if let Some(range) = &entry.range { item.push_str(&format!("Range: {range}\n")); }
                    item.push_str(&format!("Pos: {index}\nId: {}\n", entry.id));
                    item
                }).collect::<String>() + "OK\n"
            } else if command.starts_with("addid ") {
                let mut parts = command.split_whitespace();
                let _ = parts.next();
                let uri = parts.next().unwrap().trim_matches('"').to_owned();
                let position = parts.next().unwrap().parse::<usize>().unwrap();
                let id = next_id;
                next_id += 1;
                entries.insert(position, MpdQueueEntry { uri, range: None, pos: position, id });
                for (pos, entry) in entries.iter_mut().enumerate() { entry.pos = pos; }
                version += 1;
                format!("Id: {id}\nOK\n")
            } else if command.starts_with("rangeid ") {
                let mut parts = command.split_whitespace();
                let _ = parts.next();
                let id = parts.next().unwrap().parse::<u64>().unwrap();
                let range = parts.next().unwrap();
                let (start, end) = range.split_once(':').unwrap();
                let entry = entries.iter_mut().find(|entry| entry.id == id).unwrap();
                entry.range = Some(format!("{}-{}", start.parse::<f64>().unwrap(), end.parse::<f64>().unwrap()));
                version += 1;
                "OK\n".to_owned()
            } else if command == "play 1" {
                state = "play";
                cursor = Some(1);
                after_lost_play = true;
                continue; // MPD applied play but the reply was lost.
            } else if command == "currentsong" {
                let index = cursor.unwrap();
                let entry = &entries[index];
                format!("file: {}\nTitle: CUE duplicate\nArtist: Fixture\nAlbum: Mixed\nPos: {index}\nId: {}\nOK\n", entry.uri, entry.id)
            } else {
                panic!("unexpected command during read-only range recovery: {command}");
            };
            stream.write_all(response.as_bytes()).unwrap();
            if command == "currentsong" { break; }
            if recovery_statuses >= 3 && command == "status" { cursor = Some(2); }
        }
    });

    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
    let mut physical = fixture().queue[0].clone();
    physical.uri = physical_uri.clone();
    physical.title = "Physical".into();
    physical.thumb = None;
    let mut virtual_track = physical.clone();
    virtual_track.uri = cue.clone();
    virtual_track.title = "CUE duplicate".into();
    virtual_track.album = "Mixed".into();
    virtual_track.thumb = Some("cue-cover".into());
    let mut engine = fixture();
    engine.socket_path = socket.to_string_lossy().into_owned();
    engine.direct_playback = Some(gate);
    let error = engine.play_tracks_with_recovery_budgets(
        vec![physical.clone(), virtual_track.clone(), virtual_track.clone()],
        vec![physical_uri, cue.clone(), cue], 1,
        Duration::from_millis(120), Duration::from_millis(120),
    ).unwrap_err();
    assert_eq!(error, "PLAYBACK_QUEUE_UNCERTAIN");
    assert!(!engine.queue_coherent);
    let status = engine.get_telemetry_status_with_recovery().unwrap();
    server.join().unwrap();

    assert!(engine.queue_coherent);
    assert_eq!(engine.queue.len(), 3);
    assert_eq!(status.title, "CUE duplicate");
    assert!(status.current_media.is_some());
    assert_eq!(status.thumb.as_deref(), Some("cue-cover"));
    let commands = observed.lock().unwrap();
    assert_eq!(commands.iter().filter(|command| command.as_str() == "play 1").count(), 1);
    assert_eq!(commands.iter().filter(|command| command.starts_with("addid ")).count(), 3);
    assert_eq!(commands.iter().filter(|command| command.starts_with("rangeid ")).count(), 2);
    assert!(!commands.iter().any(|command| command == "clear" || command.starts_with("deleteid ")),
        "later confirmation must only read the staged queue");
}

#[test]
fn pending_mixed_cue_queue_recovers_only_by_exact_ids_ranges_and_order() {
    use base64::Engine as _;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let physical_uri = "/synthetic/Other/track.flac";
    let cue_path = "/synthetic/Album/disc.flac";
    let cue = format!("sonante-cue-range://{}/{}/{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(cue_path), 150, 900);
    let stable_status = "playlist: 31\nplaylistlength: 3\nstate: play\nsong: 2\nsongid: 42\nelapsed: 0.2\nvolume: 100\nOK\n";
    let server = std::thread::spawn(move || {
        for (expected, response) in [
            ("status", stable_status),
            ("playlistinfo", "file: /synthetic/Other/track.flac\nPos: 0\nId: 40\nfile: /synthetic/Album/disc.flac\nRange: 2-12\nPos: 1\nId: 41\nfile: /synthetic/Album/disc.flac\nRange: 2-12\nPos: 2\nId: 42\nOK\n"),
            ("status", stable_status),
            ("status", stable_status),
            ("currentsong", "file: /synthetic/Album/disc.flac\nTitle: CUE section\nArtist: Fixture\nAlbum: Mixed\nPos: 2\nId: 42\nOK\n"),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), expected);
            assert!(!line.starts_with("clear") && !line.starts_with("add")
                && !line.starts_with("rangeid") && !line.starts_with("deleteid") && !line.starts_with("play "));
            stream.write_all(response.as_bytes()).unwrap();
        }
    });

    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
    let owner = gate.queue_reconciliation_owner().unwrap();
    let entries = vec![
        MpdQueueEntry { uri: physical_uri.into(), range: None, pos: 0, id: 40 },
        MpdQueueEntry { uri: cue_path.into(), range: Some("2-12".into()), pos: 1, id: 41 },
        MpdQueueEntry { uri: cue_path.into(), range: Some("2-12".into()), pos: 2, id: 42 },
    ];
    let before = (MpdQueueStatus { playlist_version: 31, playlist_length: 3,
        current_index: None, elapsed: 0.0, state: PlaybackState::Stopped }, entries, None);
    let mut physical = fixture().queue[0].clone();
    physical.uri = physical_uri.into();
    physical.title = "Physical".into();
    physical.thumb = None;
    let mut virtual_track = physical.clone();
    virtual_track.uri = cue.clone();
    virtual_track.title = "CUE section".into();
    virtual_track.album = "Mixed".into();
    virtual_track.thumb = Some("cue-artwork".into());
    let mut engine = fixture();
    engine.socket_path = socket.to_string_lossy().into_owned();
    engine.direct_playback = Some(gate.clone());
    engine.queue_coherent = false;
    engine.pending_queue_recovery = Some(PendingQueueRecovery {
        tracks: vec![physical, virtual_track.clone(), virtual_track.clone()],
        expected_uris: vec!["/synthetic/Other/track.flac".into(), cue.clone(), cue], start_index: 1,
        owner, playback_intent: engine.playback_intent,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Ranges { owner, before }, created_at: Instant::now(), attempts: 0,
    });

    let status = engine.get_telemetry_status_with_recovery().unwrap();
    server.join().unwrap();
    assert!(engine.queue_coherent);
    assert_eq!(engine.queue.len(), 3);
    assert_eq!(engine.queue[1].title, "CUE section");
    assert!(status.current_media.is_some());
    assert_eq!(status.title, "CUE section", "the active cursor advanced naturally to a duplicate CUE occurrence");
    assert_eq!(status.thumb.as_deref(), Some("cue-artwork"));
}

#[test]
fn stopped_mpds_queue_recovery_restores_structure_without_claiming_playback() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let stopped = "playlist: 12\nplaylistlength: 1\nstate: stop\nvolume: 100\nOK\n";
    let server = std::thread::spawn(move || {
        for (expected, response) in [
            ("status", stopped), ("playlistinfo", "file: recovered.wav\nPos: 0\nId: 21\nOK\n"),
            ("status", stopped), ("status", stopped),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut command = String::new();
            BufReader::new(stream.try_clone().unwrap()).read_line(&mut command).unwrap();
            assert_eq!(command.trim_end(), expected);
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    gate.bind(&crate::config::AppConfig::default(), std::process::id(), None);
    let owner = gate.queue_reconciliation_owner().unwrap();
    let old = (MpdQueueStatus { playlist_version: 10, playlist_length: 0,
        current_index: None, elapsed: 0.0, state: PlaybackState::Stopped }, vec![], None);
    let mut recovered = fixture().queue[0].clone();
    recovered.uri = "recovered.wav".into();
    recovered.thumb = Some("recovered-cover".into());
    let mut engine = fixture();
    engine.socket_path = socket.to_string_lossy().into_owned();
    engine.direct_playback = Some(gate.clone());
    engine.mark_queue_uncertain();
    engine.pending_queue_recovery = Some(PendingQueueRecovery {
        tracks: vec![recovered], expected_uris: vec!["recovered.wav".into()], start_index: 0,
        owner, playback_intent: engine.playback_intent,
        initial_effect: crate::initial_plex_playback::recovery_token(),
        evidence: QueueRecoveryEvidence::Conventional { owner, before: old }, created_at: Instant::now(), attempts: 0,
    });
    let status = engine.get_telemetry_status_with_recovery().unwrap();
    server.join().unwrap();
    assert!(engine.queue_coherent);
    assert_eq!(engine.queue[0].title, "Old");
    assert_eq!(status.state, "stop");
    assert!(status.current_media.is_none());
    assert!(status.thumb.is_none(), "no active track art is shown for a stopped MPD");
}

#[test]
fn queue_replacement_peer_helper() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let Ok(mode) = std::env::var("SONANTE_QUEUE_PEER_HELPER_MODE") else { return; };
    let socket = std::path::PathBuf::from(std::env::var_os("SONANTE_QUEUE_PEER_HELPER_SOCKET").unwrap());
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    if mode == "old" {
        let batch = "command_list_begin\nclear\nadd \"same.wav\"\nadd \"same.wav\"\nplay 1\ncommand_list_end";
        let old = "playlist: 11\nplaylistlength: 0\nstate: stop\nOK\n";
        for (command, response) in [("status", old), ("playlistinfo", "OK\n"), ("status", old), (batch, "")] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"OK MPD 0.24.0\n").unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            for expected in command.lines() {
                let mut actual = String::new();
                reader.read_line(&mut actual).unwrap();
                assert_eq!(actual.trim_end(), expected);
            }
            if command == batch {
                println!("APPLIED");
                let _ = std::io::stdout().flush();
                std::thread::sleep(Duration::from_secs(3));
            } else {
                stream.write_all(response.as_bytes()).unwrap();
            }
        }
    } else if mode == "replacement" {
        listener.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_millis(700);
        while std::time::Instant::now() < deadline {
            match listener.accept() {
                Ok(_) => { println!("UNEXPECTED_COMMAND"); return; }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
                Err(error) => panic!("replacement listener failed: {error}"),
            }
        }
        println!("NO_COMMAND");
    } else {
        panic!("unknown helper mode");
    }
}

#[test]
fn replacement_does_not_reconcile_or_write_to_an_actual_replacement_process() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mpd.sock");
    let test_binary = std::env::current_exe().unwrap();
    let spawn_helper = |mode: &str| {
        Command::new(&test_binary)
            .args(["queue_replacement_peer_helper", "--nocapture"])
            .env("SONANTE_QUEUE_PEER_HELPER_MODE", mode)
            .env("SONANTE_QUEUE_PEER_HELPER_SOCKET", &socket)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut old_process = spawn_helper("old");
    let old_pid = old_process.id();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !socket.exists() && std::time::Instant::now() < deadline { std::thread::sleep(Duration::from_millis(5)); }
    assert!(socket.exists(), "old MPD peer did not bind its private socket");

    let gate = Arc::new(crate::direct_playback::Gate::new(Arc::new(crate::config_save_operation::Coordinator::new())));
    let config = crate::config::AppConfig::default();
    gate.bind(&config, old_pid, None);
    let operation_gate = gate.clone();
    let operation_socket = socket.to_string_lossy().into_owned();
    let batch = "command_list_begin\nclear\nadd \"same.wav\"\nadd \"same.wav\"\nplay 1\ncommand_list_end";
    let expected = vec!["same.wav".to_owned(), "same.wav".to_owned()];
    let operation = std::thread::spawn(move || AudioEngine::send_reconcilable_replacement(
        &operation_socket, &operation_gate, batch, &expected, Duration::from_millis(150),
    ));

    let mut applied = false;
    let mut output = BufReader::new(old_process.stdout.take().unwrap());
    let mut line = String::new();
    while output.read_line(&mut line).unwrap() > 0 {
        if line.trim() == "APPLIED" { applied = true; break; }
        line.clear();
    }
    assert!(applied, "the old MPD child did not report applying the queue");
    gate.clear();
    old_process.kill().unwrap();
    old_process.wait().unwrap();

    let replacement = spawn_helper("replacement");
    let replacement_pid = replacement.id();
    assert_ne!(replacement_pid, old_pid);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !socket.exists() && std::time::Instant::now() < deadline { std::thread::sleep(Duration::from_millis(5)); }
    assert!(socket.exists(), "replacement MPD peer did not bind its private socket");
    gate.bind(&config, replacement_pid, None);

    assert_eq!(operation.join().unwrap().unwrap_err(), "PLAYBACK_REPLACEMENT_OWNER_CHANGED");
    let output = replacement.wait_with_output().unwrap();
    assert!(String::from_utf8_lossy(&output.stdout).contains("NO_COMMAND"),
        "the retired operation must not query or write the replacement process");
}
