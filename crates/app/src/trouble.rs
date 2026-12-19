//! Trouble worth a bug report: what the window offers to report, kept in memory for this run only.
//!
//! Nothing here is stored and nothing here sends anything: the player sends a report only by
//! pressing Send in the dialog.
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, PoisonError};

use journal_store::views::words::{word, Lang, Word};
use serde::Serialize;

use crate::runtime::Status;

/// Trouble a live fetch ran into, in the order the window shows it. A rebuild re-reading old
/// files never notes any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Unreadable,
    Rejected(u16),
    Region,
}

impl Kind {
    fn id(self) -> String {
        match self {
            Kind::Unreadable => "unreadable".into(),
            Kind::Rejected(code) => format!("rejected-{code}"),
            Kind::Region => "region".into(),
        }
    }

    fn text(self, lang: Lang) -> String {
        match self {
            Kind::Unreadable => word(Word::TroubleUnreadable, lang).into(),
            Kind::Rejected(code) => format!("{} ({code})", word(Word::TroubleRejected, lang)),
            Kind::Region => word(Word::TroubleRegion, lang).into(),
        }
    }
}

/// One reason for the strip: `id` names it whatever the language (the × sends it back), `text` is
/// what the player reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Trouble {
    pub id: String,
    pub text: String,
}

/// What this run has noted, and the ids of the reasons the player closed.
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

    pub fn dismiss(&mut self, id: &str) {
        if !self.dismissed.iter().any(|d| d == id) {
            self.dismissed.push(id.to_string());
        }
    }

    /// The reason the window shows: the tray's problem first, then the noted trouble by rank; none
    /// while a game is active, when this copy can't send a report, or once the player closed it.
    pub fn current(&self, status: &Status, active: bool, can_send: bool, lang: Lang) -> Option<Trouble> {
        if active || !can_send {
            return None;
        }
        let problem = match status {
            Status::Problem(problem) => {
                Some(Trouble { id: format!("problem-{}", problem.kind.id()), text: crate::tray::reason_text(problem, lang) })
            }
            _ => None,
        };
        let noted = self.noted.iter().map(|k| Trouble { id: k.id(), text: k.text(lang) });
        problem.into_iter().chain(noted).find(|t| !self.dismissed.contains(&t.id))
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

pub fn dismiss(id: &str) {
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner).dismiss(id);
}

/// A game is running now: the strips under the top bar stay away during one.
pub fn game_active() -> bool {
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    i128::from(ACTIVE_UNTIL_MS.load(Ordering::Relaxed)) > now_ms as i128
}

pub fn current(status: &Status, can_send: bool, lang: Lang) -> Option<Trouble> {
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner).current(status, game_active(), can_send, lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::runtime::ProblemKind;

    const LOG: &str = "can't read the game log";
    const EN: Lang = Lang::En;

    fn log_problem() -> Status {
        Status::problem(ProblemKind::GameLog)
    }

    fn text(t: Option<Trouble>) -> Option<String> {
        t.map(|t| t.text)
    }

    #[test]
    fn nudge_problem_the_tray_problem_is_the_reason_and_clears_with_it() {
        let memory = Memory::new();
        assert_eq!(memory.current(&log_problem(), false, true, EN), Some(Trouble { id: "problem-game-log".into(), text: LOG.into() }));
        assert_eq!(memory.current(&Status::Watching, false, true, EN), None);
    }

    #[test]
    fn nudge_gate_none_during_a_game_or_without_somewhere_to_send() {
        let mut memory = Memory::new();
        memory.note(Kind::Region);
        assert_eq!(memory.current(&log_problem(), true, true, EN), None, "NUDGE-gate: shown while a game is active");
        assert_eq!(memory.current(&log_problem(), false, false, EN), None, "NUDGE-gate: shown on a copy that can't send");
        assert_eq!(memory.current(&Status::GameRunning, true, true, EN), None);
    }

    #[test]
    fn nudge_gaveup_one_reason_at_a_time_by_rank() {
        let mut memory = Memory::new();
        memory.note(Kind::Region);
        assert_eq!(text(memory.current(&Status::Watching, false, true, EN)).as_deref(), Some("the app couldn't find where to look up a game"), "TROUBLE-text");
        memory.note(Kind::Rejected(403));
        assert_eq!(text(memory.current(&Status::Watching, false, true, EN)).as_deref(), Some("Riot's service refused a game's stats (403)"));
        memory.note(Kind::Unreadable);
        assert_eq!(text(memory.current(&Status::Watching, false, true, EN)).as_deref(), Some("a game's summary couldn't be read"));
        assert_eq!(text(memory.current(&log_problem(), false, true, EN)).as_deref(), Some(LOG));
    }

    #[test]
    fn trouble_text_a_region_give_up_says_the_app_could_not_find_where_to_look() {
        let mut memory = Memory::new();
        memory.note(Kind::Region);
        let en = text(memory.current(&Status::Watching, false, true, EN));
        let es = text(memory.current(&Status::Watching, false, true, Lang::Es));
        assert_eq!(en.as_deref(), Some("the app couldn't find where to look up a game"), "TROUBLE-text");
        assert_eq!(es.as_deref(), Some("la app no encontró dónde buscar una partida"), "TROUBLE-text");
    }

    #[test]
    fn nudge_dismiss_hides_that_reason_for_the_run_and_a_different_one_shows() {
        let mut memory = Memory::new();
        memory.note(Kind::Unreadable);
        memory.note(Kind::Region);
        memory.dismiss("unreadable");
        assert_eq!(text(memory.current(&Status::Watching, false, true, EN)).as_deref(), Some("the app couldn't find where to look up a game"));
        memory.dismiss("region");
        memory.note(Kind::Unreadable);
        assert_eq!(memory.current(&Status::Watching, false, true, EN), None, "NUDGE-dismiss: a closed reason came back");
        assert_eq!(text(memory.current(&log_problem(), false, true, EN)).as_deref(), Some(LOG));
    }

    #[test]
    fn i18n_kinds_a_dismissed_trouble_stays_hidden_across_a_switch() {
        // I18N-kinds: the strip's × sends the id, so a switch of language does not bring it back.
        let mut memory = Memory::new();
        memory.note(Kind::Region);
        memory.note(Kind::Rejected(403));
        let shown = memory.current(&Status::Watching, false, true, EN).unwrap();
        assert_eq!(shown.id, "rejected-403");
        memory.dismiss(&shown.id);
        let es = memory.current(&Status::Watching, false, true, Lang::Es);
        assert_eq!(es.as_ref().map(|t| t.id.as_str()), Some("region"), "a dismissed trouble stays hidden across a switch");
        assert_eq!(es.unwrap().text, "la app no encontró dónde buscar una partida", "TROUBLE-text");
        memory.dismiss("region");
        assert_eq!(memory.current(&Status::Watching, false, true, Lang::Es), None, "a dismissed trouble stays hidden across a switch");
        let problem = memory.current(&log_problem(), false, true, Lang::Es).unwrap();
        assert_eq!((problem.id.as_str(), problem.text.as_str()), ("problem-game-log", "no se puede leer el log del juego"));
        assert_eq!(serde_json::to_value(&problem).unwrap(), serde_json::json!({ "id": "problem-game-log", "text": "no se puede leer el log del juego" }));
    }

    #[test]
    fn i18n_kinds_trouble_words_in_spanish() {
        assert_eq!(Kind::Unreadable.text(Lang::Es), "no se pudo leer el resumen de una partida");
        assert_eq!(Kind::Rejected(403).text(Lang::Es), "el servicio de Riot rechazó las stats de una partida (403)");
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
