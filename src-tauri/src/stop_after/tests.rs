use super::*;

/// The part of MPD that matters here, as observed in MPD 0.24.
struct Mpd { state: &'static str, song: Option<usize>, queue: usize, repeat: bool, single: &'static str, stream: bool, sent: Vec<String> }

impl Mpd {
    fn playing(queue: usize) -> Self { Self { state: "play", song: Some(0), queue, repeat: false, single: "0", stream: false, sent: Vec::new() } }
    fn send(&mut self, command: &str) -> Lines {
        if command != "status" { self.sent.push(command.into()); }
        match command {
            "status" => {
                let mut lines = vec![format!("state: {}", self.state), format!("repeat: {}", u8::from(self.repeat)), format!("single: {}", self.single), "random: 0".into()];
                if let Some(song) = self.song {
                    lines.push(format!("song: {song}"));
                    if !self.stream { lines.push("duration: 180.0".into()); }
                    if song + 1 < self.queue { lines.push(format!("nextsong: {}", song + 1)); }
                }
                return Ok(lines);
            }
            "repeat 0" => self.repeat = false,
            "repeat 1" => self.repeat = true,
            "single 0" => self.single = "0",
            "single 1" => self.single = "1",
            "single oneshot" => self.single = "oneshot",
            other => panic!("touched the transport or the queue: {other}"),
        }
        Ok(Vec::new())
    }
    /// The track playing reaches its end.
    fn end(&mut self) {
        let song = self.song.unwrap();
        if song + 1 == self.queue { self.state = "stop"; self.song = None; return; }
        self.song = Some(song + 1);
        if self.single == "oneshot" { self.state = "pause"; self.single = "0"; }
    }
}

/// Records of the queue: positions 0-2 are one, 3-4 another.
const DISC: [u8; 5] = [1, 1, 1, 2, 2];
fn step(armed: &mut Armed, mpd: &mut Mpd) -> Step { tick(armed, &mut |c| mpd.send(c), |a, b| DISC[a] != DISC[b]).unwrap() }
fn armed(scope: Scope, mpd: &mut Mpd) -> Armed {
    let mut armed = arm(scope, &mut |c| mpd.send(c)).unwrap();
    assert_eq!(step(&mut armed, mpd), Step::Waiting);
    armed
}

#[test]
fn end_of_track_follows_skips_and_leaves_the_next_one_paused() {
    let mut mpd = Mpd::playing(5);
    let mut wait = armed(Scope::Track, &mut mpd);
    mpd.song = Some(3); // skipped by hand
    assert_eq!(step(&mut wait, &mut mpd), Step::Waiting);
    mpd.end();
    assert_eq!(step(&mut wait, &mut mpd), Step::Done);
    assert_eq!((mpd.state, mpd.song, mpd.queue), ("pause", Some(4), 5));
}

#[test]
fn end_of_record_waits_for_its_last_track_even_after_a_reorder() {
    let mut mpd = Mpd::playing(5);
    let mut wait = armed(Scope::Disc, &mut mpd);
    assert_eq!(mpd.single, "0");
    mpd.end();
    assert_eq!(step(&mut wait, &mut mpd), Step::Waiting);
    mpd.end(); // the last of the first record
    assert_eq!(step(&mut wait, &mut mpd), Step::Waiting);
    assert_eq!(mpd.single, "oneshot");
    mpd.song = Some(1); // jumped back inside the record
    assert_eq!(step(&mut wait, &mut mpd), Step::Waiting);
    assert_eq!(mpd.single, "0");
    mpd.end();
    assert_eq!(step(&mut wait, &mut mpd), Step::Waiting);
    mpd.end();
    assert_eq!(step(&mut wait, &mut mpd), Step::Done);
    assert_eq!((mpd.state, mpd.song), ("pause", Some(3)));
}

#[test]
fn repeat_is_suspended_and_comes_back_also_at_the_end_of_the_queue() {
    let mut mpd = Mpd { repeat: true, single: "1", song: Some(4), ..Mpd::playing(5) };
    let mut wait = armed(Scope::Track, &mut mpd);
    assert!(!mpd.repeat);
    mpd.end();
    assert_eq!(step(&mut wait, &mut mpd), Step::Done);
    disarm(&wait, &mut |c| mpd.send(c)).unwrap();
    assert!(mpd.repeat);
    assert_eq!((mpd.single, mpd.state), ("1", "stop"));
}

#[test]
fn a_stop_by_hand_keeps_it_armed_and_nothing_without_an_end_is_armed() {
    let mut mpd = Mpd::playing(5);
    let mut wait = armed(Scope::Track, &mut mpd);
    mpd.state = "stop";
    assert_eq!(step(&mut wait, &mut mpd), Step::Waiting);
    for mpd in [Mpd { state: "stop", ..Mpd::playing(2) }, Mpd { stream: true, repeat: true, ..Mpd::playing(1) }] {
        let mut mpd = mpd;
        assert_eq!(arm(Scope::Track, &mut |c| mpd.send(c)).unwrap_err(), NOTHING_PLAYING);
        assert!(mpd.sent.is_empty());
    }
}
