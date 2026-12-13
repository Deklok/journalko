use serde::{Deserialize, Serialize};

use crate::ids::{GameId, Guid, LogTime, SeriesId};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogEvent {
    pub at: LogTime,
    pub kind: LogEventKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SeriesKind {
    Online,
    Spectated,
    /// A match against bots. Behaves like a training series: it is never a set.
    Bots,
    Offline(Ruleset),
    /// An online series that showed a bot controller after one of its games ended: cabinet training
    /// in a private lobby. It is never a set.
    Practice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Ruleset {
    Training,
    Replay,
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Phase {
    Idle,
    Pregame,
    InGame,
    PostMatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Slot {
    LeftPoint,
    LeftAssist,
    RightPoint,
    RightAssist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RunbackChoice {
    Accepted,
    AcceptedChangeOptions,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum GameResult {
    Complete,
    Disconnect,
    EndRequested,
    SpectateCleanup,
    UnhandledTickManagerShutdown,
    GvsFailure,
    Other(String),
}

impl GameResult {
    /// The result the game and the Riot API call by this name.
    pub fn named(name: &str) -> GameResult {
        match name {
            "complete" => GameResult::Complete,
            "disconnect" => GameResult::Disconnect,
            "end_requested" => GameResult::EndRequested,
            "spectate_cleanup" => GameResult::SpectateCleanup,
            "unhandled_tick_manager_shutdown" => GameResult::UnhandledTickManagerShutdown,
            "gvs_failure" => GameResult::GvsFailure,
            other => GameResult::Other(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum LogEventKind {
    SeriesStarted { kind: SeriesKind, series: SeriesId },
    PhaseChanged(Phase),
    GameStarted { game: GameId },
    GameEnded { game: GameId, result: GameResult },
    ChampionSelected { slot: Slot, champion: Guid },
    ModifierSelected { slot: Slot, modifier: Guid },
    RunbackSelected { slot: Slot, choice: RunbackChoice },
    SeriesEndedNotice,
    ConnectionClosed,
    /// `LogLionGameMode: Destroy BotController` or `Destroy MLBotController`. Written after every
    /// training game, never after a game of a real online set.
    BotController,
    /// `LogLionPauseManager: Pause state changed event: PAUSE` (`paused: true`) or `UNPAUSE`.
    PauseChanged { paused: bool },
    Unrecognized { line: String },
}
