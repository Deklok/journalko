//! Trouble worth a bug report: what the window offers to report, kept in memory for this run only.
//!
//! Nothing here is stored and nothing here sends anything: the player sends a report only by
//! pressing Send in the dialog.
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, PoisonError};

/// Trouble a live fetch ran into, in the order the window shows it. A rebuild re-reading old
/// files never notes any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Unreadable,
    Rejected(u16),
    Region,
}

impl Kind {
    fn text(self) -> String {
        match self {
            Kind::Unreadable => "a game's summary couldn't be read".into(),
            Kind::Rejected(code) => format!("Riot's service refused a game's stats ({code})"),
            Kind::Region => "Riot's service has no stats for your region".into(),
        }
    }
}

/// What this run has noted, and the reasons the player closed.
#[derive(Debug, Default)]
pub struct Memory {
    noted: Vec<Kind>,
    dismissed: Vec<String>,
}

impl Memory {
    pub const fn new() -> Memory {
        Memory { noted: Vec::new(), dismissed: Vec::new() }
    }

    pub fn note(&mut self, kind: Kind) {
        if !self.noted.contains(&kind) {
            self.noted.push(kind);
            self.noted.sort();
        }
    }

    pub fn dismiss(&mut self, reason: &str) {
        if !self.dismissed.iter().any(|d| d == reason) {
            self.dismissed.push(reason.to_string());
        }
    }

    /// The reason the window shows: the tray's problem first, then the noted trouble by rank; none
    /// while a game is active, when this copy can't send a report, or once the player closed it.
    pub fn current(&self, status: &str, active: bool, can_send: bool) -> Option<String> {
        if active || !can_send {
            return None;
        }
        let problem = status.strip_prefix("Problem: ").map(str::to_string);
        problem.into_iter().chain(self.noted.iter().map(|k| k.text())).find(|r| !self.dismissed.contains(r))
    }
}

/// The run's memory. The runtime notes into it; the shell reads it.
pub static MEMORY: Mutex<Memory> = Mutex::new(Memory::new());

/// Until when (Unix ms) a game counts as active. Set by the runtime on every status; a time, not a
/// flag, so a runtime that stopped while a game ran can't hide the strip for the rest of the run.
static ACTIVE_UNTIL_MS: AtomicI64 = AtomicI64::new(0);

pub fn set_game_active_until(until_ms: i64) {
    ACTIVE_UNTIL_MS.store(until_ms, Ordering::Relaxed);
}

pub fn note(memory: &Mutex<Memory>, kind: Kind) {
    memory.lock().unwrap_or_else(PoisonError::into_inner).note(kind);
}

pub fn dismiss(reason: &str) {
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner).dismiss(reason);
}

pub fn current(status: &str, can_send: bool) -> Option<String> {
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let active = i128::from(ACTIVE_UNTIL_MS.load(Ordering::Relaxed)) > now_ms as i128;
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner).current(status, active, can_send)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "can't read the game log";

    #[test]
    fn nudge_problem_the_tray_problem_is_the_reason_and_clears_with_it() {
        let memory = Memory::new();
        assert_eq!(memory.current(&format!("Problem: {LOG}"), false, true).as_deref(), Some(LOG));
        assert_eq!(memory.current("Watching", false, true), None);
    }

    #[test]
    fn nudge_gate_none_during_a_game_or_without_somewhere_to_send() {
        let mut memory = Memory::new();
        memory.note(Kind::Region);
        let status = format!("Problem: {LOG}");
        assert_eq!(memory.current(&status, true, true), None, "NUDGE-gate: shown while a game is active");
        assert_eq!(memory.current(&status, false, false), None, "NUDGE-gate: shown on a copy that can't send");
        assert_eq!(memory.current("Game running", true, true), None);
    }

    #[test]
    fn nudge_gaveup_one_reason_at_a_time_by_rank() {
        let mut memory = Memory::new();
        memory.note(Kind::Region);
        assert_eq!(memory.current("Watching", false, true).as_deref(), Some("Riot's service has no stats for your region"));
        memory.note(Kind::Rejected(403));
        assert_eq!(memory.current("Watching", false, true).as_deref(), Some("Riot's service refused a game's stats (403)"));
        memory.note(Kind::Unreadable);
        assert_eq!(memory.current("Watching", false, true).as_deref(), Some("a game's summary couldn't be read"));
        assert_eq!(memory.current(&format!("Problem: {LOG}"), false, true).as_deref(), Some(LOG));
    }

    #[test]
    fn nudge_dismiss_hides_that_reason_for_the_run_and_a_different_one_shows() {
        let mut memory = Memory::new();
        memory.note(Kind::Unreadable);
        memory.note(Kind::Region);
        memory.dismiss("a game's summary couldn't be read");
        assert_eq!(memory.current("Watching", false, true).as_deref(), Some("Riot's service has no stats for your region"));
        memory.dismiss("Riot's service has no stats for your region");
        memory.note(Kind::Unreadable);
        assert_eq!(memory.current("Watching", false, true), None, "NUDGE-dismiss: a closed reason came back");
        assert_eq!(memory.current(&format!("Problem: {LOG}"), false, true).as_deref(), Some(LOG));
    }

    #[test]
    fn nudge_nosend_noting_showing_and_dismissing_never_reach_the_sender() {
        // The module holds no sender: its whole surface is this memory and a flag. The report goes
        // out only through `send_feedback`, which nothing here calls.
        let source = include_str!("trouble.rs");
        let code = source.split("#[cfg(test)]").next().unwrap();
        for word in ["send_feedback", "feedback::", "journal_sources", "reqwest", "ureq"] {
            assert!(!code.contains(word), "NUDGE-nosend: trouble.rs reaches `{word}`");
        }
    }
}
