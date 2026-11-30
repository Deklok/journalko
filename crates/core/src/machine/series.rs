//! Series machine: mirrors one series (a run of games against one opponent) from log events.
//! `step` is pure. The transition table in `docs/machines/series.md` is generated from it by the
//! `transition_table_matches_docs` test.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{GameId, Guid, SeriesId};
use crate::log::{GameResult, LogEventKind, Phase, RunbackChoice, SeriesKind, Slot};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SeriesState {
    None,
    Active(Series),
    /// An online series just went Idle with its last game ended. Only the next event is looked at:
    /// cabinet training quit after one game writes its bot line ~140 ms after Idle, and a real set
    /// never writes one. Anything else is handled as with no series.
    JustClosed { series: SeriesId, games: Vec<GameId> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Series {
    pub kind: SeriesKind,
    pub id: SeriesId,
    pub phase: Phase,
    pub picks: Picks,
    pub last_choice: Option<RunbackChoice>,
    /// Every game started in this series, in order. The last entry is the current game.
    pub seen: Vec<SeenGame>,
}

impl Series {
    /// How many games this series has started (the length of `seen`).
    pub fn games_started(&self) -> u32 {
        u32::try_from(self.seen.len()).unwrap_or(u32::MAX)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeenGame {
    pub game: GameId,
    pub ended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Picks {
    pub champions: BTreeMap<Slot, Guid>,
    pub modifiers: BTreeMap<Slot, Guid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeriesInput {
    Line(LogEventKind),
    Rotated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CloseHow {
    AfterGame,
    MidGame,
    Superseded,
    Rotated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SeriesEffect {
    Opened { series: SeriesId, kind: SeriesKind },
    GameStarted { series: SeriesId, kind: SeriesKind, game: GameId, index: u32, picks: Picks },
    GameEnded { series: SeriesId, kind: SeriesKind, game: GameId, result: GameResult },
    /// `before_game` is the index of the game this hop leads to: the next new game once the last
    /// game has ended, or the running game itself when the hop arrives while it is still running
    /// (a replayed block), so the set machine can tell the two apart.
    OptionsChanged { series: SeriesId, kind: SeriesKind, before_game: u32 },
    Closed { series: SeriesId, kind: SeriesKind, games_started: u32, how: CloseHow },
    /// The online series showed a bot controller: it is cabinet training, not a set. Reported once.
    BecamePractice { series: SeriesId },
    /// The bot line came as the very next event after the online series closed: it was cabinet
    /// training, not a set.
    PracticeAfterClose { series: SeriesId, games: Vec<GameId> },
    Anomaly { state: &'static str, input: String },
}

const MAX_ANOMALY_LINE: usize = 200;

/// Short description of the input kind. Raw lines are truncated.
fn input_kind(input: &SeriesInput) -> String {
    match input {
        SeriesInput::Rotated => "Rotated".to_string(),
        SeriesInput::Line(kind) => match kind {
            LogEventKind::SeriesStarted { .. } => "SeriesStarted".to_string(),
            LogEventKind::PhaseChanged(_) => "PhaseChanged".to_string(),
            LogEventKind::GameStarted { .. } => "GameStarted".to_string(),
            LogEventKind::GameEnded { .. } => "GameEnded".to_string(),
            LogEventKind::ChampionSelected { .. } => "ChampionSelected".to_string(),
            LogEventKind::ModifierSelected { .. } => "ModifierSelected".to_string(),
            LogEventKind::RunbackSelected { .. } => "RunbackSelected".to_string(),
            LogEventKind::SeriesEndedNotice => "SeriesEndedNotice".to_string(),
            LogEventKind::ConnectionClosed => "ConnectionClosed".to_string(),
            LogEventKind::BotController => "BotController".to_string(),
            LogEventKind::PauseChanged { .. } => "PauseChanged".to_string(),
            LogEventKind::Unrecognized { line } => {
                let short: String = line.chars().take(MAX_ANOMALY_LINE).collect();
                format!("Unrecognized: {short}")
            }
        },
    }
}

fn anomaly(state: &'static str, input: &SeriesInput) -> Vec<SeriesEffect> {
    vec![SeriesEffect::Anomaly { state, input: input_kind(input) }]
}

fn closed(s: &Series, how: CloseHow) -> SeriesEffect {
    SeriesEffect::Closed {
        series: s.id.clone(),
        kind: s.kind.clone(),
        games_started: s.games_started(),
        how,
    }
}

fn opened(id: SeriesId, kind: SeriesKind) -> (Series, SeriesEffect) {
    let effect = SeriesEffect::Opened { series: id.clone(), kind: kind.clone() };
    let series = Series {
        kind,
        id,
        phase: Phase::Idle,
        picks: Picks::default(),
        last_choice: None,
        seen: Vec::new(),
    };
    (series, effect)
}

/// The state after Idle closed `s`: an online series whose last game ended waits one event for a late bot line.
fn after_idle(s: Series) -> SeriesState {
    if s.kind == SeriesKind::Online && s.seen.last().is_some_and(|g| g.ended) {
        SeriesState::JustClosed { series: s.id, games: s.seen.into_iter().map(|g| g.game).collect() }
    } else {
        SeriesState::None
    }
}

pub fn step(state: SeriesState, input: SeriesInput) -> (SeriesState, Vec<SeriesEffect>) {
    match state {
        SeriesState::JustClosed { series, games } => match input {
            SeriesInput::Line(LogEventKind::BotController) => {
                (SeriesState::None, vec![SeriesEffect::PracticeAfterClose { series, games }])
            }
            // A repeated Idle changes nothing, as with no series.
            SeriesInput::Line(LogEventKind::PhaseChanged(Phase::Idle)) => {
                (SeriesState::JustClosed { series, games }, Vec::new())
            }
            other @ (SeriesInput::Line(_) | SeriesInput::Rotated) => step(SeriesState::None, other),
        },
        SeriesState::None => match &input {
            SeriesInput::Line(LogEventKind::SeriesStarted { kind, series }) => {
                let (s, effect) = opened(series.clone(), kind.clone());
                (SeriesState::Active(s), vec![effect])
            }
            SeriesInput::Line(LogEventKind::GameStarted { .. } | LogEventKind::Unrecognized { .. }) => {
                let effects = anomaly("None", &input);
                (SeriesState::None, effects)
            }
            SeriesInput::Line(
                LogEventKind::PhaseChanged(_)
                | LogEventKind::ChampionSelected { .. }
                | LogEventKind::ModifierSelected { .. }
                | LogEventKind::RunbackSelected { .. }
                | LogEventKind::GameEnded { .. }
                | LogEventKind::SeriesEndedNotice
                | LogEventKind::ConnectionClosed
                | LogEventKind::BotController
                | LogEventKind::PauseChanged { .. },
            )
            | SeriesInput::Rotated => (SeriesState::None, Vec::new()),
        },
        SeriesState::Active(mut s) => match input {
            SeriesInput::Rotated => {
                let effects = vec![closed(&s, CloseHow::Rotated)];
                (SeriesState::None, effects)
            }
            SeriesInput::Line(kind) => match kind {
                LogEventKind::SeriesStarted { kind, series } => {
                    if series == s.id {
                        (SeriesState::Active(s), Vec::new())
                    } else {
                        let old = closed(&s, CloseHow::Superseded);
                        let (new, opened_effect) = opened(series, kind);
                        (SeriesState::Active(new), vec![old, opened_effect])
                    }
                }
                LogEventKind::PhaseChanged(p) => match p {
                    Phase::Idle => match s.phase {
                        Phase::Idle => (SeriesState::Active(s), Vec::new()),
                        Phase::PostMatch => {
                            let effects = vec![closed(&s, CloseHow::AfterGame)];
                            (after_idle(s), effects)
                        }
                        Phase::Pregame | Phase::InGame => {
                            let effects = vec![closed(&s, CloseHow::MidGame)];
                            (after_idle(s), effects)
                        }
                    },
                    Phase::Pregame => match s.phase {
                        Phase::Pregame => (SeriesState::Active(s), Vec::new()),
                        Phase::PostMatch => {
                            s.phase = Phase::Pregame;
                            let last_ended = s.seen.last().is_none_or(|g| g.ended);
                            let before_game = if last_ended {
                                s.games_started().saturating_add(1)
                            } else {
                                s.games_started()
                            };
                            let effects = vec![SeriesEffect::OptionsChanged {
                                series: s.id.clone(),
                                kind: s.kind.clone(),
                                before_game,
                            }];
                            (SeriesState::Active(s), effects)
                        }
                        Phase::Idle | Phase::InGame => {
                            s.phase = Phase::Pregame;
                            (SeriesState::Active(s), Vec::new())
                        }
                    },
                    Phase::InGame | Phase::PostMatch => {
                        s.phase = p;
                        (SeriesState::Active(s), Vec::new())
                    }
                },
                LogEventKind::ChampionSelected { slot, champion } => {
                    s.picks.champions.insert(slot, champion);
                    (SeriesState::Active(s), Vec::new())
                }
                LogEventKind::ModifierSelected { slot, modifier } => {
                    s.picks.modifiers.insert(slot, modifier);
                    (SeriesState::Active(s), Vec::new())
                }
                LogEventKind::RunbackSelected { choice, .. } => {
                    s.last_choice = Some(choice);
                    (SeriesState::Active(s), Vec::new())
                }
                LogEventKind::GameStarted { game } => {
                    if s.seen.iter().any(|g| g.game == game) {
                        (SeriesState::Active(s), Vec::new())
                    } else {
                        s.seen.push(SeenGame { game: game.clone(), ended: false });
                        s.last_choice = None;
                        let effects = vec![SeriesEffect::GameStarted {
                            series: s.id.clone(),
                            kind: s.kind.clone(),
                            game,
                            index: s.games_started(),
                            picks: s.picks.clone(),
                        }];
                        (SeriesState::Active(s), effects)
                    }
                }
                LogEventKind::GameEnded { game, result } => {
                    let position = s.seen.iter().position(|g| g.game == game);
                    let is_last = position.is_some_and(|i| i + 1 == s.seen.len());
                    let ended = position.and_then(|i| s.seen.get(i)).map(|g| g.ended);
                    match (position, ended) {
                        (Some(i), Some(false)) => {
                            if let Some(g) = s.seen.get_mut(i) {
                                g.ended = true;
                            }
                            if is_last {
                                let effects = vec![SeriesEffect::GameEnded {
                                    series: s.id.clone(),
                                    kind: s.kind.clone(),
                                    game,
                                    result,
                                }];
                                (SeriesState::Active(s), effects)
                            } else {
                                // The end line of an earlier game that never got one: counted, not forwarded.
                                let effects = vec![SeriesEffect::Anomaly {
                                    state: "Active",
                                    input: "GameEnded: late end of an earlier game".to_string(),
                                }];
                                (SeriesState::Active(s), effects)
                            }
                        }
                        (Some(_), Some(true)) => (SeriesState::Active(s), Vec::new()),
                        (Some(_), None) | (None, _) => match result {
                            GameResult::SpectateCleanup => (SeriesState::Active(s), Vec::new()),
                            GameResult::Complete
                            | GameResult::Disconnect
                            | GameResult::EndRequested
                            | GameResult::UnhandledTickManagerShutdown
                            | GameResult::GvsFailure
                            | GameResult::Other(_) => match s.kind {
                                SeriesKind::Online => {
                                    let effects = vec![SeriesEffect::Anomaly {
                                        state: "Active",
                                        input: "GameEnded".to_string(),
                                    }];
                                    (SeriesState::Active(s), effects)
                                }
                                SeriesKind::Spectated
                                | SeriesKind::Bots
                                | SeriesKind::Offline(_)
                                | SeriesKind::Practice => {
                                    (SeriesState::Active(s), Vec::new())
                                }
                            },
                        },
                    }
                }
                LogEventKind::SeriesEndedNotice | LogEventKind::ConnectionClosed | LogEventKind::PauseChanged { .. } => {
                    (SeriesState::Active(s), Vec::new())
                }
                LogEventKind::BotController => match s.kind {
                    // Only after a game of this series has ended: offline training writes its bot lines
                    // just after its own Idle, which a new online series can start inside of.
                    SeriesKind::Online if s.seen.iter().any(|g| g.ended) => {
                        s.kind = SeriesKind::Practice;
                        let effects = vec![SeriesEffect::BecamePractice { series: s.id.clone() }];
                        (SeriesState::Active(s), effects)
                    }
                    // Offline training writes these after every game; a practice series already changed.
                    SeriesKind::Online
                    | SeriesKind::Spectated
                    | SeriesKind::Bots
                    | SeriesKind::Offline(_)
                    | SeriesKind::Practice => (SeriesState::Active(s), Vec::new()),
                },
                LogEventKind::Unrecognized { line } => {
                    let effects = anomaly("Active", &SeriesInput::Line(LogEventKind::Unrecognized { line }));
                    (SeriesState::Active(s), effects)
                }
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Ruleset;

    // ---- helpers ----

    fn sid(s: &str) -> SeriesId {
        SeriesId(s.to_string())
    }
    fn gid(s: &str) -> GameId {
        GameId(s.to_string())
    }
    fn guid(n: u8) -> Guid {
        Guid::parse(&format!("{n:032x}")).unwrap()
    }
    #[test]
    fn picks_survive_a_round_trip_through_json() {
        let mut picks = Picks::default();
        picks.champions.insert(Slot::LeftPoint, guid(1));
        picks.champions.insert(Slot::RightAssist, guid(2));
        picks.modifiers.insert(Slot::LeftPoint, guid(3));
        let json = serde_json::to_string(&picks).unwrap();
        assert_eq!(serde_json::from_str::<Picks>(&json).unwrap(), picks);
    }

    fn line(kind: LogEventKind) -> SeriesInput {
        SeriesInput::Line(kind)
    }
    fn started(kind: SeriesKind, id: &str) -> SeriesInput {
        line(LogEventKind::SeriesStarted { kind, series: sid(id) })
    }
    fn phase(p: Phase) -> SeriesInput {
        line(LogEventKind::PhaseChanged(p))
    }
    fn game_started(id: &str) -> SeriesInput {
        line(LogEventKind::GameStarted { game: gid(id) })
    }
    fn game_ended(id: &str, result: GameResult) -> SeriesInput {
        line(LogEventKind::GameEnded { game: gid(id), result })
    }
    fn runback(choice: RunbackChoice) -> SeriesInput {
        line(LogEventKind::RunbackSelected { slot: Slot::LeftPoint, choice })
    }
    fn champion(slot: Slot, n: u8) -> SeriesInput {
        line(LogEventKind::ChampionSelected { slot, champion: guid(n) })
    }
    fn modifier(slot: Slot, n: u8) -> SeriesInput {
        line(LogEventKind::ModifierSelected { slot, modifier: guid(n) })
    }
    fn unrecognized() -> SeriesInput {
        line(LogEventKind::Unrecognized { line: "weird".to_string() })
    }

    /// Active series "s1" in the given phase with game "g1" started (running).
    fn active(kind: SeriesKind, p: Phase) -> SeriesState {
        SeriesState::Active(Series {
            kind,
            id: sid("s1"),
            phase: p,
            picks: Picks::default(),
            last_choice: None,
            seen: vec![SeenGame { game: gid("g1"), ended: false }],
        })
    }

    fn seen_game(id: &str, ended: bool) -> SeenGame {
        SeenGame { game: gid(id), ended }
    }

    /// Table sample: an earlier game "g0" (finished, unless `g0_ended` is false) plus the current
    /// game "g1" (finished or running), with one champion picked.
    fn sample(kind: SeriesKind, p: Phase, g0_ended: bool, g1_ended: bool) -> SeriesState {
        let mut state = active(kind, p);
        if let SeriesState::Active(s) = &mut state {
            s.seen = vec![seen_game("g0", g0_ended), seen_game("g1", g1_ended)];
            s.picks.champions.insert(Slot::LeftPoint, guid(1));
        }
        state
    }
    fn active_two_games(kind: SeriesKind, p: Phase) -> SeriesState {
        sample(kind, p, true, false)
    }
    fn series_of(state: &SeriesState) -> &Series {
        match state {
            SeriesState::Active(s) => s,
            SeriesState::None | SeriesState::JustClosed { .. } => panic!("expected Active"),
        }
    }
    fn closed_fx(kind: SeriesKind, games_started: u32, how: CloseHow) -> SeriesEffect {
        SeriesEffect::Closed { series: sid("s1"), kind, games_started, how }
    }
    fn anomaly_fx(state: &'static str, input: &str) -> SeriesEffect {
        SeriesEffect::Anomaly { state, input: input.to_string() }
    }

    /// Feeds inputs from None; returns the final state and all effects.
    fn run(inputs: Vec<SeriesInput>) -> (SeriesState, Vec<SeriesEffect>) {
        let mut state = SeriesState::None;
        let mut all = Vec::new();
        for i in inputs {
            let (next, fx) = step(state, i);
            state = next;
            all.extend(fx);
        }
        (state, all)
    }

    // ---- scenarios ----

    fn normal_set() -> Vec<SeriesInput> {
        vec![
            started(SeriesKind::Online, "s1"),
            phase(Phase::Pregame),
            champion(Slot::LeftPoint, 1),
            champion(Slot::RightPoint, 2),
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::Complete),
            phase(Phase::PostMatch),
            runback(RunbackChoice::Accepted),
            phase(Phase::InGame),
            game_started("g2"),
            game_ended("g2", GameResult::Complete),
            phase(Phase::PostMatch),
            runback(RunbackChoice::Rejected),
            phase(Phase::Idle),
        ]
    }

    fn picks_with(champs: &[(Slot, u8)]) -> Picks {
        let mut p = Picks::default();
        for (slot, n) in champs {
            p.champions.insert(*slot, guid(*n));
        }
        p
    }

    fn expected_normal_effects() -> Vec<SeriesEffect> {
        let picks = picks_with(&[(Slot::LeftPoint, 1), (Slot::RightPoint, 2)]);
        vec![
            SeriesEffect::Opened { series: sid("s1"), kind: SeriesKind::Online },
            SeriesEffect::GameStarted {
                series: sid("s1"),
                kind: SeriesKind::Online,
                game: gid("g1"),
                index: 1,
                picks: picks.clone(),
            },
            SeriesEffect::GameEnded {
                series: sid("s1"),
                kind: SeriesKind::Online,
                game: gid("g1"),
                result: GameResult::Complete,
            },
            SeriesEffect::GameStarted {
                series: sid("s1"),
                kind: SeriesKind::Online,
                game: gid("g2"),
                index: 2,
                picks,
            },
            SeriesEffect::GameEnded {
                series: sid("s1"),
                kind: SeriesKind::Online,
                game: gid("g2"),
                result: GameResult::Complete,
            },
            closed_fx(SeriesKind::Online, 2, CloseHow::AfterGame),
        ]
    }

    #[test]
    fn a_normal_three_game_set() {
        let (state, effects) = run(normal_set());
        // its last game ended, so the next event is checked for a late bot line
        assert!(matches!(&state, SeriesState::JustClosed { series, .. } if *series == sid("s1")), "{state:?}");
        assert_eq!(effects, expected_normal_effects());
    }

    #[test]
    fn replaying_lines_changes_nothing() {
        let doubled: Vec<SeriesInput> = normal_set().into_iter().flat_map(|i| [i.clone(), i]).collect();
        let (state, effects) = run(doubled);
        assert!(matches!(&state, SeriesState::JustClosed { series, .. } if *series == sid("s1")), "{state:?}");
        assert_eq!(effects, expected_normal_effects());
    }

    #[test]
    fn lines_before_any_series_start_are_harmless() {
        let (state, effects) = run(vec![
            phase(Phase::PostMatch),
            runback(RunbackChoice::Rejected),
            phase(Phase::Idle),
        ]);
        assert_eq!(state, SeriesState::None);
        assert!(effects.is_empty());

        // a game's end line arrives after the series went Idle: a trailing line, not an anomaly
        let (state, effects) = run(vec![game_ended("g1", GameResult::Complete)]);
        assert_eq!(state, SeriesState::None);
        assert!(effects.is_empty());
    }

    // ---- one test per table row: state None ----

    #[test]
    fn none_series_started_opens() {
        let (state, fx) = step(SeriesState::None, started(SeriesKind::Online, "s1"));
        assert_eq!(
            state,
            SeriesState::Active(Series {
                kind: SeriesKind::Online,
                id: sid("s1"),
                phase: Phase::Idle,
                picks: Picks::default(),
                last_choice: None,
                seen: Vec::new(),
            })
        );
        assert_eq!(fx, vec![SeriesEffect::Opened { series: sid("s1"), kind: SeriesKind::Online }]);
    }

    #[test]
    fn none_game_started_and_unrecognized_are_anomalies() {
        let cases = [
            (game_started("g1"), "GameStarted"),
            (unrecognized(), "Unrecognized: weird"),
        ];
        for (input, label) in cases {
            let (state, fx) = step(SeriesState::None, input);
            assert_eq!(state, SeriesState::None);
            assert_eq!(fx, vec![anomaly_fx("None", label)]);
        }
    }

    #[test]
    fn none_game_ended_is_a_trailing_line() {
        for result in [GameResult::Complete, GameResult::Disconnect] {
            let (state, fx) = step(SeriesState::None, game_ended("g1", result));
            assert_eq!(state, SeriesState::None);
            assert!(fx.is_empty());
        }
    }

    #[test]
    fn none_trailing_inputs_do_nothing() {
        let inputs = [
            phase(Phase::PostMatch),
            champion(Slot::LeftPoint, 1),
            modifier(Slot::LeftPoint, 1),
            runback(RunbackChoice::Accepted),
            line(LogEventKind::SeriesEndedNotice),
            line(LogEventKind::ConnectionClosed),
            SeriesInput::Rotated,
        ];
        for input in inputs {
            let (state, fx) = step(SeriesState::None, input);
            assert_eq!(state, SeriesState::None);
            assert!(fx.is_empty());
        }
    }

    // ---- state Active ----

    #[test]
    fn active_same_series_started_is_a_replay() {
        let before = active(SeriesKind::Online, Phase::InGame);
        let (state, fx) = step(before.clone(), started(SeriesKind::Online, "s1"));
        assert_eq!(state, before);
        assert!(fx.is_empty());
    }

    #[test]
    fn active_other_series_started_supersedes_the_old_one() {
        let (state, fx) = step(active(SeriesKind::Online, Phase::InGame), started(SeriesKind::Spectated, "s2"));
        assert_eq!(
            fx,
            vec![
                closed_fx(SeriesKind::Online, 1, CloseHow::Superseded),
                SeriesEffect::Opened { series: sid("s2"), kind: SeriesKind::Spectated },
            ]
        );
        let s = series_of(&state);
        assert_eq!(s.id, sid("s2"));
        assert_eq!(s.kind, SeriesKind::Spectated);
        assert_eq!(s.phase, Phase::Idle);
        assert_eq!(s.picks, Picks::default());
        assert_eq!(s.games_started(), 0);
        assert!(s.seen.is_empty());
    }

    #[test]
    fn active_same_phase_is_unchanged() {
        for p in [Phase::Idle, Phase::Pregame, Phase::InGame, Phase::PostMatch] {
            let before = active(SeriesKind::Online, p);
            let (state, fx) = step(before.clone(), phase(p));
            assert_eq!(state, before);
            assert!(fx.is_empty());
        }
    }

    #[test]
    fn active_postmatch_idle_closes_after_game() {
        let (state, fx) = step(active(SeriesKind::Online, Phase::PostMatch), phase(Phase::Idle));
        assert_eq!(state, SeriesState::None);
        assert_eq!(fx, vec![closed_fx(SeriesKind::Online, 1, CloseHow::AfterGame)]);
    }

    #[test]
    fn active_ingame_or_pregame_idle_closes_mid_game() {
        for p in [Phase::InGame, Phase::Pregame] {
            let (state, fx) = step(active(SeriesKind::Online, p), phase(Phase::Idle));
            assert_eq!(state, SeriesState::None);
            assert_eq!(fx, vec![closed_fx(SeriesKind::Online, 1, CloseHow::MidGame)]);
        }
    }

    #[test]
    fn active_postmatch_pregame_changes_options() {
        let (state, fx) = step(sample(SeriesKind::Online, Phase::PostMatch, true, true), phase(Phase::Pregame));
        assert_eq!(series_of(&state).phase, Phase::Pregame);
        assert_eq!(
            fx,
            vec![SeriesEffect::OptionsChanged { series: sid("s1"), kind: SeriesKind::Online, before_game: 3 }]
        );
    }

    #[test]
    fn the_character_select_hop_names_the_game_that_will_follow() {
        // two games started and finished: the next new game is game 3
        let (_, fx) = step(sample(SeriesKind::Online, Phase::PostMatch, true, true), phase(Phase::Pregame));
        assert_eq!(
            fx,
            vec![SeriesEffect::OptionsChanged { series: sid("s1"), kind: SeriesKind::Online, before_game: 3 }]
        );
        // the hop arrives while game 2 is still running (a replayed block): it names game 2, not 3
        let (_, fx) = step(active_two_games(SeriesKind::Online, Phase::PostMatch), phase(Phase::Pregame));
        assert_eq!(
            fx,
            vec![SeriesEffect::OptionsChanged { series: sid("s1"), kind: SeriesKind::Online, before_game: 2 }]
        );
        // a spectated series reports its own kind
        let (_, fx) = step(sample(SeriesKind::Spectated, Phase::PostMatch, true, true), phase(Phase::Pregame));
        assert_eq!(
            fx,
            vec![SeriesEffect::OptionsChanged { series: sid("s1"), kind: SeriesKind::Spectated, before_game: 3 }]
        );
        // no game started yet: the first game is game 1
        let mut fresh = active(SeriesKind::Online, Phase::PostMatch);
        if let SeriesState::Active(s) = &mut fresh {
            s.seen.clear();
        }
        let (_, fx) = step(fresh, phase(Phase::Pregame));
        assert_eq!(
            fx,
            vec![SeriesEffect::OptionsChanged { series: sid("s1"), kind: SeriesKind::Online, before_game: 1 }]
        );
    }

    #[test]
    fn active_game_ended_for_an_earlier_game_that_never_ended_is_a_late_end() {
        let mut before = active_two_games(SeriesKind::Online, Phase::InGame);
        if let SeriesState::Active(s) = &mut before {
            s.seen = vec![seen_game("g0", false), seen_game("g1", false)];
        }
        let (state, fx) = step(before, game_ended("g0", GameResult::Complete));
        assert_eq!(series_of(&state).seen, vec![seen_game("g0", true), seen_game("g1", false)]);
        assert_eq!(fx, vec![anomaly_fx("Active", "GameEnded: late end of an earlier game")]);
        // the same line again is now a replay
        let (again, fx) = step(state.clone(), game_ended("g0", GameResult::Complete));
        assert_eq!(again, state);
        assert!(fx.is_empty());
        // the running game still ends normally afterwards
        let (_, fx) = step(state, game_ended("g1", GameResult::Complete));
        assert!(matches!(fx.as_slice(), [SeriesEffect::GameEnded { .. }]));
    }

    #[test]
    fn active_any_other_phase_change_just_sets_the_phase() {
        let cases = [
            (Phase::Idle, Phase::Pregame),
            (Phase::Idle, Phase::InGame),
            (Phase::Idle, Phase::PostMatch),
            (Phase::Pregame, Phase::InGame),
            (Phase::Pregame, Phase::PostMatch),
            (Phase::InGame, Phase::Pregame),
            (Phase::InGame, Phase::PostMatch),
            (Phase::PostMatch, Phase::InGame),
        ];
        for (from, to) in cases {
            let (state, fx) = step(active(SeriesKind::Online, from), phase(to));
            assert_eq!(series_of(&state).phase, to, "{from:?} -> {to:?}");
            assert!(fx.is_empty(), "{from:?} -> {to:?}");
        }
    }

    #[test]
    fn active_champion_and_modifier_selection_update_picks() {
        let (state, fx) = step(active(SeriesKind::Online, Phase::Pregame), champion(Slot::LeftAssist, 7));
        assert!(fx.is_empty());
        let (state, fx) = step(state, modifier(Slot::RightPoint, 9));
        assert!(fx.is_empty());
        let (state, fx) = step(state, champion(Slot::LeftAssist, 8));
        assert!(fx.is_empty());
        let s = series_of(&state);
        assert_eq!(s.picks.champions.get(&Slot::LeftAssist), Some(&guid(8)));
        assert_eq!(s.picks.modifiers.get(&Slot::RightPoint), Some(&guid(9)));
        assert_eq!(s.picks.champions.len(), 1);
        assert_eq!(s.picks.modifiers.len(), 1);
    }

    #[test]
    fn active_runback_selection_sets_last_choice() {
        let (state, fx) = step(active(SeriesKind::Online, Phase::PostMatch), runback(RunbackChoice::AcceptedChangeOptions));
        assert!(fx.is_empty());
        assert_eq!(series_of(&state).last_choice, Some(RunbackChoice::AcceptedChangeOptions));
    }

    #[test]
    fn active_game_started_for_the_current_game_is_a_replay() {
        let before = active(SeriesKind::Online, Phase::InGame);
        let (state, fx) = step(before.clone(), game_started("g1"));
        assert_eq!(state, before);
        assert!(fx.is_empty());
    }

    #[test]
    fn active_game_started_for_a_new_game_counts_it_and_clears_last_choice() {
        let mut before = active(SeriesKind::Online, Phase::InGame);
        if let SeriesState::Active(s) = &mut before {
            s.last_choice = Some(RunbackChoice::Accepted);
            s.picks.champions.insert(Slot::LeftPoint, guid(1));
        }
        let (state, fx) = step(before, game_started("g2"));
        let s = series_of(&state);
        assert_eq!(s.games_started(), 2);
        assert_eq!(s.seen, vec![seen_game("g1", false), seen_game("g2", false)]);
        assert_eq!(s.last_choice, None);
        assert_eq!(s.phase, Phase::InGame);
        assert_eq!(
            fx,
            vec![SeriesEffect::GameStarted {
                series: sid("s1"),
                kind: SeriesKind::Online,
                game: gid("g2"),
                index: 2,
                picks: picks_with(&[(Slot::LeftPoint, 1)]),
            }]
        );
    }

    #[test]
    fn active_game_started_for_an_earlier_game_is_a_replay() {
        let before = active_two_games(SeriesKind::Online, Phase::InGame);
        let (state, fx) = step(before.clone(), game_started("g0"));
        assert_eq!(state, before);
        assert!(fx.is_empty());
    }

    #[test]
    fn active_game_ended_for_an_earlier_game_is_a_replay() {
        for kind in [SeriesKind::Online, SeriesKind::Spectated, SeriesKind::Bots, SeriesKind::Offline(Ruleset::Training)] {
            for result in [GameResult::Complete, GameResult::Disconnect, GameResult::SpectateCleanup] {
                let before = active_two_games(kind.clone(), Phase::InGame);
                let (state, fx) = step(before.clone(), game_ended("g0", result));
                assert_eq!(state, before);
                assert!(fx.is_empty());
            }
        }
    }

    #[test]
    fn replaying_a_block_that_spans_two_games_changes_nothing() {
        let set = normal_set();
        // Up to and including game 2's GameEnded.
        let (before, _) = run(set[..12].to_vec());
        assert_eq!(series_of(&before).games_started(), 2);
        // Replay from game 1's GameStarted through game 2's GameEnded.
        let mut state = before.clone();
        let mut effects = Vec::new();
        for input in set[5..12].iter().cloned() {
            let (next, fx) = step(state, input);
            state = next;
            effects.extend(fx);
        }
        assert!(effects.is_empty(), "unexpected effects {effects:?}");
        assert_eq!(series_of(&state).games_started(), 2);
        // Replayed lines legitimately set phase and last_choice again.
        let mut expected = series_of(&before).clone();
        expected.phase = series_of(&state).phase;
        expected.last_choice = series_of(&state).last_choice;
        assert_eq!(series_of(&state), &expected);
    }

    #[test]
    fn active_game_started_does_not_touch_the_phase() {
        let (state, _) = step(active(SeriesKind::Online, Phase::Pregame), game_started("g2"));
        assert_eq!(series_of(&state).phase, Phase::Pregame);
    }

    #[test]
    fn active_game_ended_for_the_running_game_ends_it() {
        let (state, fx) = step(active(SeriesKind::Online, Phase::InGame), game_ended("g1", GameResult::Disconnect));
        assert_eq!(series_of(&state).seen, vec![seen_game("g1", true)]);
        assert_eq!(
            fx,
            vec![SeriesEffect::GameEnded {
                series: sid("s1"),
                kind: SeriesKind::Online,
                game: gid("g1"),
                result: GameResult::Disconnect,
            }]
        );
    }

    #[test]
    fn active_game_ended_for_an_already_ended_game_is_a_replay() {
        let (ended, _) = step(active(SeriesKind::Online, Phase::InGame), game_ended("g1", GameResult::Complete));
        let (state, fx) = step(ended.clone(), game_ended("g1", GameResult::Complete));
        assert_eq!(state, ended);
        assert!(fx.is_empty());
    }

    #[test]
    fn active_foreign_game_ended_spectate_cleanup_is_ignored() {
        for kind in [SeriesKind::Online, SeriesKind::Spectated, SeriesKind::Bots, SeriesKind::Offline(Ruleset::Training)] {
            let before = active(kind, Phase::InGame);
            let (state, fx) = step(before.clone(), game_ended("g9", GameResult::SpectateCleanup));
            assert_eq!(state, before);
            assert!(fx.is_empty());
        }
    }

    #[test]
    fn active_online_foreign_game_ended_is_an_anomaly() {
        let before = active(SeriesKind::Online, Phase::InGame);
        let (state, fx) = step(before.clone(), game_ended("g9", GameResult::Complete));
        assert_eq!(state, before);
        assert_eq!(fx, vec![anomaly_fx("Active", "GameEnded")]);
    }

    #[test]
    fn active_spectated_or_offline_foreign_game_ended_is_ignored() {
        for kind in [SeriesKind::Spectated, SeriesKind::Bots, SeriesKind::Offline(Ruleset::Training)] {
            let before = active(kind, Phase::InGame);
            let (state, fx) = step(before.clone(), game_ended("g9", GameResult::Complete));
            assert_eq!(state, before);
            assert!(fx.is_empty());
        }
    }

    #[test]
    fn active_series_ended_notice_and_connection_closed_change_nothing() {
        for kind in [LogEventKind::SeriesEndedNotice, LogEventKind::ConnectionClosed] {
            let before = active(SeriesKind::Online, Phase::PostMatch);
            let (state, fx) = step(before.clone(), line(kind));
            assert_eq!(state, before);
            assert!(fx.is_empty());
        }
    }

    #[test]
    fn active_rotated_closes_and_resets() {
        let (state, fx) = step(active(SeriesKind::Online, Phase::InGame), SeriesInput::Rotated);
        assert_eq!(state, SeriesState::None);
        assert_eq!(fx, vec![closed_fx(SeriesKind::Online, 1, CloseHow::Rotated)]);
    }

    #[test]
    fn active_unrecognized_is_an_anomaly() {
        let before = active(SeriesKind::Online, Phase::InGame);
        let (state, fx) = step(before.clone(), unrecognized());
        assert_eq!(state, before);
        assert_eq!(fx, vec![anomaly_fx("Active", "Unrecognized: weird")]);
    }

    fn bot_controller() -> SeriesInput {
        line(LogEventKind::BotController)
    }

    #[test]
    fn a_bot_controller_turns_an_online_series_into_practice() {
        let (state, fx) = run(vec![
            started(SeriesKind::Online, "s1"),
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::EndRequested),
            bot_controller(),
        ]);
        assert_eq!(series_of(&state).kind, SeriesKind::Practice);
        let became: Vec<&SeriesEffect> =
            fx.iter().filter(|e| matches!(e, SeriesEffect::BecamePractice { .. })).collect();
        assert_eq!(became, vec![&SeriesEffect::BecamePractice { series: sid("s1") }]);
        // the second line of the pair, and any later one, changes nothing
        let (again, fx) = step(state.clone(), bot_controller());
        assert_eq!(again, state);
        assert!(fx.is_empty());
    }

    #[test]
    fn a_bot_line_before_any_game_of_the_series_ended_changes_nothing() {
        // Offline training writes its bot lines ~100 ms after its own Idle; a queue pop can start an
        // online series inside that gap. Only a game of this series that has ended makes it practice.
        let (state, fx) = run(vec![started(SeriesKind::Online, "s1"), bot_controller()]);
        assert_eq!(series_of(&state).kind, SeriesKind::Online);
        assert!(fx.iter().all(|e| !matches!(e, SeriesEffect::BecamePractice { .. })), "{fx:?}");
        let (state, fx) = run(vec![started(SeriesKind::Online, "s1"), game_started("g1"), bot_controller()]);
        assert_eq!(series_of(&state).kind, SeriesKind::Online, "a game still running");
        assert!(fx.iter().all(|e| !matches!(e, SeriesEffect::BecamePractice { .. })), "{fx:?}");
    }

    #[test]
    fn a_practice_series_reports_its_games_as_practice() {
        let (state, _) = run(vec![
            started(SeriesKind::Online, "s1"),
            game_started("g1"),
            game_ended("g1", GameResult::EndRequested),
            bot_controller(),
        ]);
        let (state, fx) = step(state, game_started("g2"));
        assert!(matches!(&fx[..], [SeriesEffect::GameStarted { kind: SeriesKind::Practice, index: 2, .. }]));
        let (state, fx) = step(state, game_ended("g9", GameResult::Complete));
        assert!(fx.is_empty(), "a foreign end in a practice series is no anomaly: {fx:?}");
        let (state, fx) = step(state, phase(Phase::PostMatch));
        assert!(fx.is_empty());
        let (state, fx) = step(state, phase(Phase::Idle));
        assert_eq!(state, SeriesState::None);
        assert!(matches!(&fx[..], [SeriesEffect::Closed { kind: SeriesKind::Practice, .. }]));
    }

    #[test]
    fn a_bot_controller_anywhere_else_changes_nothing() {
        let (state, fx) = step(SeriesState::None, bot_controller());
        assert_eq!(state, SeriesState::None);
        assert!(fx.is_empty());
        for kind in [
            SeriesKind::Spectated,
            SeriesKind::Bots,
            SeriesKind::Offline(Ruleset::Training),
            SeriesKind::Offline(Ruleset::Replay),
            SeriesKind::Practice,
        ] {
            for p in [Phase::Idle, Phase::Pregame, Phase::InGame, Phase::PostMatch] {
                let before = active(kind.clone(), p);
                let (state, fx) = step(before.clone(), bot_controller());
                assert_eq!(state, before, "{kind:?} {p:?}");
                assert!(fx.is_empty(), "{kind:?} {p:?}: {fx:?}");
            }
        }
    }

    #[test]
    fn anomaly_truncates_long_unrecognized_lines() {
        let long = "x".repeat(5000);
        let (_, fx) = step(SeriesState::None, line(LogEventKind::Unrecognized { line: long }));
        match fx.as_slice() {
            [SeriesEffect::Anomaly { input, .. }] => {
                assert_eq!(input.chars().count(), "Unrecognized: ".len() + MAX_ANOMALY_LINE)
            }
            other => panic!("unexpected effects {other:?}"),
        }
    }

    fn one_game_cabinet_quit() -> Vec<SeriesInput> {
        vec![
            started(SeriesKind::Online, "s1"),
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::EndRequested),
            phase(Phase::Idle),
        ]
    }

    #[test]
    fn ser_bot_after_idle_a_late_bot_line_makes_the_closed_series_practice() {
        let (state, fx) = run(one_game_cabinet_quit());
        assert_eq!(fx.last(), Some(&closed_fx(SeriesKind::Online, 1, CloseHow::MidGame)));
        assert_eq!(state, SeriesState::JustClosed { series: sid("s1"), games: vec![gid("g1")] });
        // a repeated Idle line keeps it waiting
        let (state, fx) = step(state, phase(Phase::Idle));
        assert_eq!((&state, fx), (&SeriesState::JustClosed { series: sid("s1"), games: vec![gid("g1")] }, vec![]));
        let (state, fx) = step(state, bot_controller());
        assert_eq!(state, SeriesState::None);
        assert_eq!(fx, vec![SeriesEffect::PracticeAfterClose { series: sid("s1"), games: vec![gid("g1")] }]);
        // the second line of the pair changes nothing
        let (state, fx) = step(state, bot_controller());
        assert_eq!(state, SeriesState::None);
        assert!(fx.is_empty(), "{fx:?}");
    }

    #[test]
    fn ser_bot_after_other_any_other_event_first_keeps_the_close() {
        let (state, _) = run(one_game_cabinet_quit());
        let (state, fx) = step(state, line(LogEventKind::SeriesEndedNotice));
        assert_eq!(state, SeriesState::None);
        assert!(fx.is_empty(), "{fx:?}");
        let (_, fx) = step(state, bot_controller());
        assert!(fx.is_empty(), "a bot line after another event is not this series': {fx:?}");
        // the event that comes first is handled as with no series
        let (state, _) = run(one_game_cabinet_quit());
        let (state, fx) = step(state, started(SeriesKind::Online, "s2"));
        assert_eq!(series_of(&state).id, sid("s2"));
        assert!(matches!(&fx[..], [SeriesEffect::Opened { .. }]), "{fx:?}");
    }

    #[test]
    fn ser_idle_before_any_end_only_an_online_series_with_its_last_game_ended_waits() {
        // no game ended: the close is final at once
        let (state, _) = run(vec![started(SeriesKind::Online, "s1"), phase(Phase::Pregame), phase(Phase::Idle)]);
        assert_eq!(state, SeriesState::None);
        let (state, _) = run(vec![started(SeriesKind::Online, "s1"), game_started("g1"), phase(Phase::InGame), phase(Phase::Idle)]);
        assert_eq!(state, SeriesState::None, "the last game still running");
        // other kinds never wait
        for kind in [SeriesKind::Offline(Ruleset::Training), SeriesKind::Spectated, SeriesKind::Bots] {
            let (state, _) = run(vec![
                started(kind.clone(), "s1"),
                phase(Phase::InGame),
                game_started("g1"),
                game_ended("g1", GameResult::EndRequested),
                phase(Phase::Idle),
            ]);
            assert_eq!(state, SeriesState::None, "{kind:?}");
        }
    }

    // ---- generated table ----

    fn state_samples() -> Vec<(String, SeriesState)> {
        let mut v = vec![("None".to_string(), SeriesState::None)];
        let mut add = |state: SeriesState| v.push((state_label(&state), state));
        let mut no_games = active(SeriesKind::Online, Phase::Pregame);
        if let SeriesState::Active(s) = &mut no_games {
            s.seen.clear();
        }
        add(no_games);
        add(active_two_games(SeriesKind::Online, Phase::InGame));
        let mut post_match = sample(SeriesKind::Online, Phase::PostMatch, true, true);
        if let SeriesState::Active(s) = &mut post_match {
            s.last_choice = Some(RunbackChoice::Accepted);
        }
        add(post_match);
        add(sample(SeriesKind::Online, Phase::PostMatch, true, false));
        add(sample(SeriesKind::Online, Phase::Pregame, true, true));
        add(sample(SeriesKind::Online, Phase::InGame, false, false));
        add(active_two_games(SeriesKind::Offline(Ruleset::Training), Phase::InGame));
        add(active_two_games(SeriesKind::Spectated, Phase::InGame));
        add(active_two_games(SeriesKind::Bots, Phase::InGame));
        add(sample(SeriesKind::Practice, Phase::InGame, true, true));
        add(SeriesState::JustClosed { series: sid("s1"), games: vec![gid("g1")] });
        v
    }

    fn kind_label(k: &SeriesKind) -> String {
        match k {
            SeriesKind::Online => "Online".to_string(),
            SeriesKind::Spectated => "Spectated".to_string(),
            SeriesKind::Bots => "Bots".to_string(),
            SeriesKind::Practice => "Practice".to_string(),
            SeriesKind::Offline(r) => match r {
                Ruleset::Training => "Offline(Training)".to_string(),
                Ruleset::Replay => "Offline(Replay)".to_string(),
                Ruleset::Other(o) => format!("Offline(Other {o})"),
            },
        }
    }

    fn state_label(s: &SeriesState) -> String {
        match s {
            SeriesState::None => "None".to_string(),
            SeriesState::JustClosed { .. } => "JustClosed(Online, last game finished)".to_string(),
            SeriesState::Active(s) => {
                let n = s.games_started();
                let mut game = match s.seen.last() {
                    None => "no games yet".to_string(),
                    Some(c) if c.ended && s.phase == Phase::Pregame => {
                        format!("between games: game {n} finished")
                    }
                    Some(c) if c.ended => format!("game {n} finished"),
                    Some(_) => format!("game {n} running"),
                };
                let earlier = s.seen.len().saturating_sub(1);
                if let Some(i) = s.seen.iter().take(earlier).position(|g| !g.ended) {
                    game.push_str(&format!(", game {} never ended", i + 1));
                }
                format!("Active({}, {:?}, {})", kind_label(&s.kind), s.phase, game)
            }
        }
    }

    fn phase_samples() -> Vec<(String, SeriesInput)> {
        [Phase::Idle, Phase::Pregame, Phase::InGame, Phase::PostMatch]
            .into_iter()
            .map(|p| (format!("PhaseChanged({p:?})"), phase(p)))
            .collect()
    }

    fn other_samples() -> Vec<(String, SeriesInput)> {
        vec![
            ("ChampionSelected".into(), champion(Slot::RightPoint, 2)),
            ("ModifierSelected".into(), modifier(Slot::LeftPoint, 3)),
            ("RunbackSelected(Accepted)".into(), runback(RunbackChoice::Accepted)),
            ("SeriesEndedNotice".into(), line(LogEventKind::SeriesEndedNotice)),
            ("ConnectionClosed".into(), line(LogEventKind::ConnectionClosed)),
            ("BotController".into(), line(LogEventKind::BotController)),
            ("PauseChanged(PAUSE)".into(), line(LogEventKind::PauseChanged { paused: true })),
            ("Unrecognized".into(), unrecognized()),
            ("Rotated".into(), SeriesInput::Rotated),
        ]
    }

    /// Inputs that make sense when no series is open.
    fn inputs_without_series() -> Vec<(String, SeriesInput)> {
        let mut v: Vec<(String, SeriesInput)> = vec![
            ("SeriesStarted".into(), started(SeriesKind::Online, "s1")),
            ("GameStarted".into(), game_started("g1")),
            ("GameEnded(Complete)".into(), game_ended("g1", GameResult::Complete)),
        ];
        v.extend(phase_samples());
        v.extend(other_samples());
        v
    }

    /// Inputs for an open series "s1". Rows about "the current game" (g1) or "an earlier game" (g0)
    /// appear only in states that have them.
    fn inputs_with_series(games: usize) -> Vec<(String, SeriesInput)> {
        let mut v: Vec<(String, SeriesInput)> = vec![
            ("SeriesStarted(same id as the open series)".into(), started(SeriesKind::Online, "s1")),
            ("SeriesStarted(a different id, Online)".into(), started(SeriesKind::Online, "s2")),
        ];
        if games >= 1 {
            v.push(("GameStarted(the current game)".into(), game_started("g1")));
        }
        if games >= 2 {
            v.push(("GameStarted(an earlier game of this series)".into(), game_started("g0")));
        }
        v.push(("GameStarted(a new game)".into(), game_started("g2")));
        if games >= 1 {
            v.push(("GameEnded(the current game, Complete)".into(), game_ended("g1", GameResult::Complete)));
        }
        if games >= 2 {
            v.push((
                "GameEnded(an earlier game of this series, Complete)".into(),
                game_ended("g0", GameResult::Complete),
            ));
        }
        v.push(("GameEnded(a game not in this series, Complete)".into(), game_ended("g2", GameResult::Complete)));
        v.push((
            "GameEnded(a game not in this series, SpectateCleanup)".into(),
            game_ended("g2", GameResult::SpectateCleanup),
        ));
        v.extend(phase_samples());
        v.extend(other_samples());
        v
    }

    fn inputs_for(state: &SeriesState) -> Vec<(String, SeriesInput)> {
        match state {
            SeriesState::None | SeriesState::JustClosed { .. } => inputs_without_series(),
            SeriesState::Active(s) => inputs_with_series(s.seen.len()),
        }
    }

    fn all_input_samples() -> Vec<(String, SeriesInput)> {
        let mut v = inputs_without_series();
        v.extend(inputs_with_series(2));
        v
    }

    fn effect_label(e: &SeriesEffect) -> String {
        match e {
            SeriesEffect::Opened { .. } => "Opened".to_string(),
            SeriesEffect::GameStarted { index, .. } => format!("GameStarted(#{index})"),
            SeriesEffect::GameEnded { .. } => "GameEnded".to_string(),
            SeriesEffect::OptionsChanged { before_game, .. } => format!("OptionsChanged(before game {before_game})"),
            SeriesEffect::Closed { how, .. } => format!("Closed({how:?})"),
            SeriesEffect::BecamePractice { .. } => "BecamePractice".to_string(),
            SeriesEffect::PracticeAfterClose { .. } => "PracticeAfterClose".to_string(),
            SeriesEffect::Anomaly { .. } => "Anomaly".to_string(),
        }
    }

    /// What the step stored that the state label does not show, found by diffing before and after.
    fn recorded(before: &SeriesState, after: &SeriesState, effects: &[SeriesEffect]) -> String {
        let mut notes: Vec<String> = Vec::new();
        match (before, after) {
            (SeriesState::Active(b), SeriesState::Active(a)) if b.id == a.id => {
                for (slot, champ) in &a.picks.champions {
                    if b.picks.champions.get(slot) != Some(champ) {
                        notes.push(format!("champion stored ({slot:?})"));
                    }
                }
                for (slot, fuse) in &a.picks.modifiers {
                    if b.picks.modifiers.get(slot) != Some(fuse) {
                        notes.push(format!("fuse stored ({slot:?})"));
                    }
                }
                if a.last_choice != b.last_choice {
                    match a.last_choice {
                        Some(c) => notes.push(format!("last choice = {c:?}")),
                        None => notes.push("last choice cleared".to_string()),
                    }
                }
                if a.kind != b.kind {
                    notes.push(format!("kind = {}", kind_label(&a.kind)));
                }
                if a.seen.len() > b.seen.len() {
                    notes.push("game added to this series".to_string());
                }
                let earlier = b.seen.len().saturating_sub(1);
                for (i, (was, now)) in b.seen.iter().zip(a.seen.iter()).enumerate() {
                    if i < earlier && !was.ended && now.ended {
                        notes.push(format!("end of game {} recorded", i + 1));
                    }
                }
            }
            (SeriesState::Active(_), SeriesState::Active(_))
            | (SeriesState::None | SeriesState::JustClosed { .. }, SeriesState::Active(_)) => {
                notes.push("new series with empty picks".to_string());
            }
            (_, SeriesState::None | SeriesState::JustClosed { .. }) => {}
        }
        for e in effects {
            if let SeriesEffect::GameStarted { picks, .. } = e {
                notes.push(format!(
                    "picks copied into the game (champions: {}, fuses: {})",
                    picks.champions.len(),
                    picks.modifiers.len()
                ));
            }
        }
        for e in effects {
            if let SeriesEffect::Closed { games_started: 0, .. } = e {
                notes.push("closed with no games".to_string());
            }
        }
        if notes.is_empty() {
            "-".to_string()
        } else {
            notes.join("; ")
        }
    }

    const LEGEND: &str = "\
A series is the games played in a row against one opponent online (rematches included, not a best-of),
or one training or spectating session. The machine reads log events one at a time. Each row below
is one event arriving while the machine is in the state named in the heading.

How to read the columns:

- **Next state**: what the machine is in afterwards. `None` means no series is open.
- **Effects**: what the machine reports to the rest of the app. `(none)` means it reports nothing
  (the event was a replay, or is legitimately ignored in that state).
- **Recorded**: what the machine stored that the state label does not show. `-` means nothing.

Effects:

- `Opened`: a series began.
- `GameStarted(#n)`: game number n of the series began. It carries a copy of the current picks.
- `GameEnded`: the running game finished.
- `OptionsChanged`: someone went back to character select between games. It names the game it
  comes before (`before game 3`). If lines are delivered a second time while the game after the
  hop is still running, the repeated hop names that running game and is ignored by the set machine,
  so it does not mark the following game. This does not cover every repeat: a repeat that arrives
  after that game has ended looks exactly like a real hop. The full guarantee is that each log line
  is delivered to the machines only once, which the watcher is required to do.
- `Closed(AfterGame)`: normal end of the series (the series went from post-match to idle).
- `Closed(MidGame)`: the series ended during a game or during character select. With no games yet
  (a disconnect at character select) it is a close with zero games; the set machine turns that
  into \"abandoned\".
- `Closed(Superseded)`: a new series started while this one was still open.
- `Closed(Rotated)`: the game restarted and its log rotated.
- `BecamePractice`: an online series showed a bot controller line (`Destroy BotController` or
  `Destroy MLBotController`) after one of its games ended. That is cabinet training in a private
  lobby, not a set: the series becomes `Practice` and is reported once. Its games go on being
  reported, as `Practice`. Before any of its games has ended the line changes nothing: offline
  training writes it just after its own Idle, and a new online series can start in that moment.
- `PracticeAfterClose`: the bot controller line came as the very next event after an online series
  closed with its last game finished (`JustClosed`). Cabinet training quit after one game, with no
  reset, writes it about 140 ms after Idle; a real set never writes one. The set machine drops the
  set it just closed. A repeated Idle keeps it waiting; any other event first and the close stands:
  the event is handled as in `None`.
- `Anomaly`: an input the machine has no rule for in that state. Nothing else changes and the anomaly
  is counted, so a game patch that changes the log shows up.

Notes:

- Picks (champions and fuses) persist across games and across the return from post-match to
  character select, because the game only logs a pick when it changes.
- A line that names a game this series has already started is a replay and changes nothing.
- The one exception is the end line of an earlier game that never got its own end: it is recorded,
  reported as an `Anomaly` and not passed on as a game end. The sample state ending in `game 1 never
  ended` shows it; in the other states the same line is a plain replay. A state label also says
  `game n never ended` when a new game starts while the one before it was still running.
- A game's end line can arrive just after its training series has closed, so a game end with no open
  series is ignored. A game start with no open series means the start of the series was missed, so it
  is reported as an anomaly.
- Rotated with no open series does nothing.
- The bot controller lines also follow every offline training game (often after the series has
  closed), so outside an online series they change nothing.
";

    fn render_table() -> String {
        let mut out = String::new();
        out.push_str("# Series machine: transition table\n\n");
        out.push_str(
            "Generated from `crates/core/src/machine/series.rs` by the `transition_table_matches_docs` test. \
             Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.\n\n",
        );
        out.push_str(LEGEND);
        for (state_name, state) in state_samples() {
            out.push_str(&format!("\n## {state_name}\n\n"));
            out.push_str("| Input | Next state | Effects | Recorded |\n|---|---|---|---|\n");
            for (input_name, input) in inputs_for(&state) {
                let (next, effects) = step(state.clone(), input);
                let fx = if effects.is_empty() {
                    "(none)".to_string()
                } else {
                    effects.iter().map(effect_label).collect::<Vec<_>>().join(" + ")
                };
                let rec = recorded(&state, &next, &effects);
                out.push_str(&format!("| {input_name} | {} | {fx} | {rec} |\n", state_label(&next)));
            }
        }
        out
    }

    #[test]
    fn transition_table_matches_docs() {
        let rendered = render_table();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/machines/series.md");
        if std::env::var("UPDATE_TABLES").as_deref() == Ok("1") {
            std::fs::write(&path, &rendered).unwrap();
            return;
        }
        let on_disk = std::fs::read_to_string(&path)
            .expect("docs/machines/series.md is missing: regenerate it (see the command in its first lines)")
            .replace("\r\n", "\n");
        assert_eq!(
            on_disk, rendered,
            "docs/machines/series.md is stale: regenerate it (see the command in its first lines)"
        );
    }

    #[test]
    fn a_pause_changes_no_series() {
        let mut states = vec![SeriesState::None];
        for p in [Phase::Idle, Phase::InGame, Phase::PostMatch] {
            states.push(active(SeriesKind::Online, p));
            states.push(active(SeriesKind::Offline(Ruleset::Training), p));
        }
        for state in states {
            for paused in [true, false] {
                let (next, effects) = step(state.clone(), line(LogEventKind::PauseChanged { paused }));
                assert_eq!(next, state);
                assert!(effects.is_empty(), "{effects:?}");
            }
        }
    }

    #[test]
    fn no_input_panics_in_any_state() {
        for (_, state) in state_samples() {
            for (_, input) in all_input_samples() {
                let _ = step(state.clone(), input);
            }
        }
    }

    #[test]
    fn step_is_total_over_the_input_kinds() {
        let names: std::collections::BTreeSet<String> = all_input_samples()
            .iter()
            .map(|(_, i)| input_kind(i).split(':').next().unwrap().to_string())
            .collect();
        for expected in [
            "SeriesStarted",
            "PhaseChanged",
            "GameStarted",
            "GameEnded",
            "ChampionSelected",
            "ModifierSelected",
            "RunbackSelected",
            "SeriesEndedNotice",
            "ConnectionClosed",
            "BotController",
            "PauseChanged",
            "Unrecognized",
            "Rotated",
        ] {
            assert!(names.contains(expected), "no sample input for {expected}");
        }
    }
}
