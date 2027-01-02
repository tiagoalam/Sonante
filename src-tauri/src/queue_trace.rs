//! What the application writes when adding to the queue or continuing goes wrong: which check,
//! how long, what kind of failure and what differed. Fixed words, numbers and source lines only,
//! never a name, a path or an address.
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// The kind of a failure, without its text.
pub(crate) fn kind(error: &str) -> String {
    if let Some(code) = error.split_once("ACK [").and_then(|(_, rest)| rest.split_once('@')).and_then(|(code, _)| code.parse::<u32>().ok()) {
        return format!("ack={code}");
    }
    // Codes of the application itself say more than any category.
    if !error.is_empty() && error.len() <= 120 && error.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == ':') {
        return format!("code={error}");
    }
    let timeout = ["WouldBlock", "timed out", "temporarily unavailable", "temporariamente indisponível", "Prazo"]
        .iter().any(|word| error.contains(word));
    let greeting = error.contains("andshake");
    if timeout { return if greeting { "timeout_greeting".into() } else { "timeout".into() }; }
    if greeting || error.contains("conectar") { return "connection".into(); }
    "other".into()
}

fn verb(command: &str) -> &'static str {
    let line = command.strip_prefix("command_list_begin\n").unwrap_or(command);
    let word = line.split([' ', '\n']).next().unwrap_or_default();
    ["status", "playlistinfo", "addid", "rangeid", "deleteid", "delete", "move", "moveid", "pause", "play", "playid", "seek", "seekcur", "stop"]
        .into_iter().find(|known| *known == word).unwrap_or("other")
}

/// The commands of one operation, kept until it is known whether to tell them.
#[derive(Default)]
pub(crate) struct Trace {
    stage: Cell<&'static str>,
    steps: RefCell<Vec<String>>,
    differs: RefCell<String>,
}

impl Trace {
    pub(crate) fn stage(&self, stage: &'static str) { self.stage.set(stage); }
    pub(crate) fn differs(&self, what: impl Into<String>) {
        let mut differs = self.differs.borrow_mut();
        if !differs.is_empty() { differs.push(' '); }
        differs.push_str(&what.into());
    }
    pub(crate) fn command(&self, command: &str, started: Instant, result: &Result<Vec<String>, String>) {
        let mut steps = self.steps.borrow_mut();
        if steps.len() < 40 {
            let outcome = result.as_ref().map(|_| "ok".into()).unwrap_or_else(|error| kind(error));
            steps.push(format!("{}/{}:{}ms:{outcome}", self.stage.get(), verb(command), started.elapsed().as_millis()));
        }
    }
    pub(crate) fn line(&self, operation: &str, error: &str, took: Duration) -> String {
        format!("op={operation} stage={} ms={} {} differs=[{}] steps=[{}]", self.stage.get(), took.as_millis(),
            kind(error), self.differs.borrow(), self.steps.borrow().join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_of_the_person_reaches_the_line() {
        let trace = Trace::default();
        trace.stage("write");
        trace.command("command_list_begin\naddid \"/home/somebody/Song.flac\" 1\ncommand_list_end", Instant::now(),
            &Err("ACK [50@0] {addid} No such file /home/somebody/Song.flac".into()));
        let line = trace.line("add", "Falha ao ler resposta de http://host/?token=x: WouldBlock", Duration::from_millis(501));
        assert!(line.contains("write/addid:0ms:ack=50") && line.contains("ms=501 timeout"), "{line}");
        assert!(!line.contains("somebody") && !line.contains("token") && !line.contains("host"), "{line}");
        assert_eq!(kind("PLAYBACK_QUEUE_UNCERTAIN"), "code=PLAYBACK_QUEUE_UNCERTAIN");
        assert_eq!(kind("Falha ao ler handshake do MPD: Resource temporarily unavailable (os error 11)"), "timeout_greeting");
        assert_eq!(kind("Falha em /a/b"), "other");
    }
}
