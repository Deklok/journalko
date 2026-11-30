//! Set machine: groups the games of one online series into a "set" and, as the log half of each
//! game's life cycle, decides which finished games deserve a result-file fetch. `step` is pure. The
//! transition table in `docs/machines/set.md` is generated from it by the
//! `set_transition_table_matches_docs` test.

use serde::Serialize;

use crate::ids::{GameId, SeriesId};
use crate::log::{GameResult, SeriesKind};
use crate::machine::series::{CloseHow, Picks, SeriesEffect};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SetState {
    NoSet,
    Open(OpenSet),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenSet {
    pub series: SeriesId,
    pub games: Vec<SetGame>,
    pub options_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetGame {
    pub game: GameId,
    pub index: u32,
    pub picks: Picks,
    pub result: Option<GameResult>,
    pub options_changed_before: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SetEnd {
    AfterGame,
    MidGame,
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClosedSet {
    pub series: SeriesId,
    pub end: SetEnd,
    pub games: Vec<SetGame>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SetEffect {
    FetchWanted { game: GameId },
    SetClosed(ClosedSet),
    SetAbandoned { series: SeriesId },
    /// The set's series turned out to be cabinet training: everything stored about it goes.
    SetDropped { series: SeriesId, games: Vec<GameId> },
    Anomaly { state: &'static str, input: String },
}

/// Only online series are tracked as sets.
pub(crate) fn is_online(kind: &SeriesKind) -> bool {
    match kind {
        SeriesKind::Online => true,
        SeriesKind::Spectated | SeriesKind::Bots | SeriesKind::Offline(_) | SeriesKind::Practice => false,
    }
}

/// Complete, Disconnect and GvsFailure end in a way that leaves a result file to download.
fn wants_fetch(result: &GameResult) -> bool {
    match result {
        GameResult::Complete | GameResult::Disconnect | GameResult::GvsFailure => true,
        GameResult::EndRequested
        | GameResult::SpectateCleanup
        | GameResult::UnhandledTickManagerShutdown
        | GameResult::Other(_) => false,
    }
}

fn end_of(how: CloseHow) -> SetEnd {
    match how {
        CloseHow::AfterGame => SetEnd::AfterGame,
        CloseHow::MidGame => SetEnd::MidGame,
        CloseHow::Superseded | CloseHow::Rotated => SetEnd::Interrupted,
    }
}

fn anomaly(state: &'static str, input: &str) -> Vec<SetEffect> {
    vec![SetEffect::Anomaly { state, input: input.to_string() }]
}

/// Ends a set: `SetAbandoned` when no game ever started, otherwise `SetClosed`.
fn finish(set: OpenSet, end: SetEnd) -> SetEffect {
    if set.games.is_empty() {
        SetEffect::SetAbandoned { series: set.series }
    } else {
        SetEffect::SetClosed(ClosedSet { series: set.series, end, games: set.games })
    }
}

fn new_set(series: &SeriesId) -> OpenSet {
    OpenSet { series: series.clone(), games: Vec::new(), options_changed: false }
}

pub fn step(state: SetState, input: &SeriesEffect) -> (SetState, Vec<SetEffect>) {
    match state {
        SetState::NoSet => match input {
            SeriesEffect::Opened { series, kind } => {
                if is_online(kind) {
                    (SetState::Open(new_set(series)), Vec::new())
                } else {
                    (SetState::NoSet, Vec::new())
                }
            }
            SeriesEffect::GameStarted { kind, .. } => {
                (SetState::NoSet, if is_online(kind) { anomaly("NoSet", "GameStarted") } else { Vec::new() })
            }
            SeriesEffect::GameEnded { kind, .. } => {
                (SetState::NoSet, if is_online(kind) { anomaly("NoSet", "GameEnded") } else { Vec::new() })
            }
            SeriesEffect::Closed { kind, .. } => {
                (SetState::NoSet, if is_online(kind) { anomaly("NoSet", "Closed") } else { Vec::new() })
            }
            // Without an open set there is nothing to flag, or to drop.
            SeriesEffect::OptionsChanged { .. } | SeriesEffect::BecamePractice { .. } => (SetState::NoSet, Vec::new()),
            // The set this series made was just closed: it was cabinet training after all.
            SeriesEffect::PracticeAfterClose { series, games } => {
                (SetState::NoSet, vec![SetEffect::SetDropped { series: series.clone(), games: games.clone() }])
            }
            SeriesEffect::Anomaly { .. } => (SetState::NoSet, Vec::new()),
        },
        SetState::Open(mut set) => match input {
            SeriesEffect::Opened { series, kind } => {
                if !is_online(kind) {
                    (SetState::Open(set), Vec::new())
                } else if *series == set.series {
                    (SetState::Open(set), anomaly("Open", "Opened: same series"))
                } else {
                    // Never drop a set's games: finish the old set as a superseded one, then open the new one.
                    let mut effects = vec![finish(set, SetEnd::Interrupted)];
                    effects.extend(anomaly("Open", "Opened: another series"));
                    (SetState::Open(new_set(series)), effects)
                }
            }
            SeriesEffect::GameStarted { series, kind, game, index, picks } => {
                if !is_online(kind) {
                    (SetState::Open(set), Vec::new())
                } else if *series != set.series {
                    (SetState::Open(set), anomaly("Open", "GameStarted: other series"))
                } else {
                    set.games.push(SetGame {
                        game: game.clone(),
                        index: *index,
                        picks: picks.clone(),
                        result: None,
                        options_changed_before: set.options_changed,
                    });
                    set.options_changed = false;
                    (SetState::Open(set), Vec::new())
                }
            }
            SeriesEffect::OptionsChanged { series, kind, before_game } => {
                // A hop for a game that has already started is a replayed line: ignore it.
                let before_next_game = set.games.last().is_none_or(|last| *before_game > last.index);
                if is_online(kind) && *series == set.series && before_next_game {
                    set.options_changed = true;
                }
                (SetState::Open(set), Vec::new())
            }
            SeriesEffect::GameEnded { series, kind, game, result } => {
                if !is_online(kind) {
                    (SetState::Open(set), Vec::new())
                } else if *series != set.series {
                    (SetState::Open(set), anomaly("Open", "GameEnded: other series"))
                } else {
                    match set.games.last_mut() {
                        Some(last) if last.game == *game => {
                            if last.result.is_some() {
                                (SetState::Open(set), Vec::new())
                            } else {
                                last.result = Some(result.clone());
                                let effects = if wants_fetch(result) {
                                    vec![SetEffect::FetchWanted { game: game.clone() }]
                                } else {
                                    Vec::new()
                                };
                                (SetState::Open(set), effects)
                            }
                        }
                        Some(_) | None => {
                            (SetState::Open(set), anomaly("Open", "GameEnded: not the last game"))
                        }
                    }
                }
            }
            SeriesEffect::Closed { series, kind, how, .. } => {
                if !is_online(kind) {
                    (SetState::Open(set), Vec::new())
                } else if *series != set.series {
                    (SetState::Open(set), anomaly("Open", "Closed: other series"))
                } else {
                    (SetState::NoSet, vec![finish(set, end_of(*how))])
                }
            }
            SeriesEffect::BecamePractice { series } => {
                if *series != set.series {
                    (SetState::Open(set), anomaly("Open", "BecamePractice: other series"))
                } else {
                    let games = set.games.into_iter().map(|g| g.game).collect();
                    (SetState::NoSet, vec![SetEffect::SetDropped { series: set.series, games }])
                }
            }
            // It follows a close at once, so a set is never open by then.
            SeriesEffect::PracticeAfterClose { .. } => (SetState::Open(set), anomaly("Open", "PracticeAfterClose")),
            SeriesEffect::Anomaly { .. } => (SetState::Open(set), Vec::new()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Guid;
    use crate::log::{Ruleset, Slot};

    // ---- helpers ----

    fn sid(s: &str) -> SeriesId {
        SeriesId(s.to_string())
    }
    fn gid(s: &str) -> GameId {
        GameId(s.to_string())
    }
    fn picks() -> Picks {
        let mut p = Picks::default();
        p.champions.insert(Slot::LeftPoint, Guid::parse(&format!("{:032x}", 1)).unwrap());
        p
    }
    fn set_game(id: &str, index: u32, result: Option<GameResult>, before: bool) -> SetGame {
        SetGame { game: gid(id), index, picks: picks(), result, options_changed_before: before }
    }
    fn open(games: Vec<SetGame>, options_changed: bool) -> SetState {
        SetState::Open(OpenSet { series: sid("s1"), games, options_changed })
    }
    fn opened(kind: SeriesKind, id: &str) -> SeriesEffect {
        SeriesEffect::Opened { series: sid(id), kind }
    }
    fn game_started(kind: SeriesKind, series: &str, game: &str, index: u32) -> SeriesEffect {
        SeriesEffect::GameStarted { series: sid(series), kind, game: gid(game), index, picks: picks() }
    }
    fn game_ended(kind: SeriesKind, series: &str, game: &str, result: GameResult) -> SeriesEffect {
        SeriesEffect::GameEnded { series: sid(series), kind, game: gid(game), result }
    }
    fn closed(kind: SeriesKind, series: &str, how: CloseHow) -> SeriesEffect {
        SeriesEffect::Closed { series: sid(series), kind, games_started: 1, how }
    }
    fn options_changed(series: &str, before_game: u32) -> SeriesEffect {
        SeriesEffect::OptionsChanged { series: sid(series), kind: SeriesKind::Online, before_game }
    }
    fn anomaly_fx(state: &'static str, input: &str) -> SetEffect {
        SetEffect::Anomaly { state, input: input.to_string() }
    }
    fn one_finished() -> SetState {
        open(vec![set_game("g1", 1, Some(GameResult::Complete), false)], false)
    }
    fn one_running() -> SetState {
        open(vec![set_game("g1", 1, None, false)], false)
    }

    // ---- one test per row of the rules table ----

    fn became_practice(series: &str) -> SeriesEffect {
        SeriesEffect::BecamePractice { series: sid(series) }
    }

    #[test]
    fn a_set_that_becomes_practice_is_dropped() {
        let (state, fx) = step(open(vec![set_game("g1", 1, Some(GameResult::EndRequested), false)], false), &became_practice("s1"));
        assert_eq!(state, SetState::NoSet);
        assert_eq!(fx, vec![SetEffect::SetDropped { series: sid("s1"), games: vec![gid("g1")] }]);
        // later games of that series and its end open and close nothing
        let (state, fx) = step(state, &game_started(SeriesKind::Practice, "s1", "g2", 2));
        assert_eq!((state.clone(), fx), (SetState::NoSet, vec![]));
        let (state, fx) = step(state, &game_ended(SeriesKind::Practice, "s1", "g2", GameResult::EndRequested));
        assert_eq!((state.clone(), fx), (SetState::NoSet, vec![]));
        let (state, fx) = step(state, &closed(SeriesKind::Practice, "s1", CloseHow::AfterGame));
        assert_eq!((state, fx), (SetState::NoSet, vec![]));
    }

    fn practice_after_close(series: &str) -> SeriesEffect {
        SeriesEffect::PracticeAfterClose { series: sid(series), games: vec![gid("g1")] }
    }

    #[test]
    fn set_closed_then_practice_the_just_closed_set_is_dropped() {
        let (state, fx) = step(open(vec![set_game("g1", 1, Some(GameResult::EndRequested), false)], false), &closed(SeriesKind::Online, "s1", CloseHow::MidGame));
        assert_eq!(state, SetState::NoSet);
        assert!(matches!(&fx[..], [SetEffect::SetClosed(_)]), "{fx:?}");
        let (state, fx) = step(state, &practice_after_close("s1"));
        assert_eq!(state, SetState::NoSet);
        assert_eq!(fx, vec![SetEffect::SetDropped { series: sid("s1"), games: vec![gid("g1")] }]);
        // never while a set is open
        let before = one_finished();
        let (state, fx) = step(before.clone(), &practice_after_close("s1"));
        assert_eq!(state, before);
        assert_eq!(fx, vec![anomaly_fx("Open", "PracticeAfterClose")]);
    }

    #[test]
    fn practice_with_no_set_or_for_another_series() {
        let (state, fx) = step(SetState::NoSet, &became_practice("s1"));
        assert_eq!((state, fx), (SetState::NoSet, vec![]));
        let before = one_finished();
        let (state, fx) = step(before.clone(), &became_practice("s2"));
        assert_eq!(state, before);
        assert_eq!(fx, vec![anomaly_fx("Open", "BecamePractice: other series")]);
    }

    #[test]
    fn no_set_opened_opens_a_set_with_no_games() {
        let (state, fx) = step(SetState::NoSet, &opened(SeriesKind::Online, "s1"));
        assert_eq!(state, open(vec![], false));
        assert!(fx.is_empty());
    }

    #[test]
    fn open_opened_another_series_closes_the_old_set_then_opens() {
        let (state, fx) = step(one_finished(), &opened(SeriesKind::Online, "s2"));
        assert_eq!(
            state,
            SetState::Open(OpenSet { series: sid("s2"), games: vec![], options_changed: false })
        );
        assert_eq!(
            fx,
            vec![
                SetEffect::SetClosed(ClosedSet {
                    series: sid("s1"),
                    end: SetEnd::Interrupted,
                    games: vec![set_game("g1", 1, Some(GameResult::Complete), false)],
                }),
                anomaly_fx("Open", "Opened: another series"),
            ]
        );
    }

    #[test]
    fn open_opened_another_series_with_an_empty_old_set_abandons_it() {
        let (state, fx) = step(open(vec![], true), &opened(SeriesKind::Online, "s2"));
        assert_eq!(
            state,
            SetState::Open(OpenSet { series: sid("s2"), games: vec![], options_changed: false })
        );
        assert_eq!(
            fx,
            vec![SetEffect::SetAbandoned { series: sid("s1") }, anomaly_fx("Open", "Opened: another series")]
        );
    }

    #[test]
    fn open_opened_same_series_is_an_anomaly_and_changes_nothing() {
        let before = one_finished();
        let (state, fx) = step(before.clone(), &opened(SeriesKind::Online, "s1"));
        assert_eq!(state, before);
        assert_eq!(fx, vec![anomaly_fx("Open", "Opened: same series")]);
    }

    #[test]
    fn open_game_started_appends_the_game() {
        let (state, fx) = step(open(vec![], false), &game_started(SeriesKind::Online, "s1", "g1", 1));
        assert_eq!(state, open(vec![set_game("g1", 1, None, false)], false));
        assert!(fx.is_empty());
    }

    #[test]
    fn open_game_started_copies_and_clears_the_options_flag() {
        let before = open(vec![set_game("g1", 1, Some(GameResult::Complete), false)], true);
        let (state, fx) = step(before, &game_started(SeriesKind::Online, "s1", "g2", 2));
        assert_eq!(
            state,
            open(
                vec![set_game("g1", 1, Some(GameResult::Complete), false), set_game("g2", 2, None, true)],
                false
            )
        );
        assert!(fx.is_empty());
    }

    #[test]
    fn open_options_changed_sets_the_flag() {
        let (state, fx) = step(one_finished(), &options_changed("s1", 2));
        assert_eq!(state, open(vec![set_game("g1", 1, Some(GameResult::Complete), false)], true));
        assert!(fx.is_empty());
        // no game yet: any game number is still ahead
        let (state, fx) = step(open(vec![], false), &options_changed("s1", 1));
        assert_eq!(state, open(vec![], true));
        assert!(fx.is_empty());
    }

    #[test]
    fn open_stale_options_changed_is_ignored() {
        // before_game is not greater than the last game's index: the hop belongs to a game that
        // has already started (a replayed line), so it must not flag the next game.
        let two = open(
            vec![set_game("g1", 1, Some(GameResult::Complete), false), set_game("g2", 2, None, false)],
            false,
        );
        for before_game in [1, 2] {
            let (state, fx) = step(two.clone(), &options_changed("s1", before_game));
            assert_eq!(state, two, "before_game {before_game}");
            assert!(fx.is_empty());
        }
        let (state, _) = step(two, &options_changed("s1", 3));
        assert_eq!(
            state,
            open(
                vec![set_game("g1", 1, Some(GameResult::Complete), false), set_game("g2", 2, None, false)],
                true
            )
        );
    }

    #[test]
    fn open_options_changed_for_a_non_online_series_is_ignored() {
        let before = one_finished();
        let input =
            SeriesEffect::OptionsChanged { series: sid("s1"), kind: SeriesKind::Spectated, before_game: 2 };
        let (state, fx) = step(before.clone(), &input);
        assert_eq!(state, before);
        assert!(fx.is_empty());
    }

    #[test]
    fn an_interrupted_close_keeps_a_game_that_is_still_running() {
        let (state, fx) = step(one_running(), &closed(SeriesKind::Online, "s1", CloseHow::Superseded));
        assert_eq!(state, SetState::NoSet);
        assert_eq!(
            fx,
            vec![SetEffect::SetClosed(ClosedSet {
                series: sid("s1"),
                end: SetEnd::Interrupted,
                games: vec![set_game("g1", 1, None, false)],
            })]
        );
    }

    #[test]
    fn open_game_ended_complete_stores_and_wants_a_fetch() {
        let (state, fx) = step(one_running(), &game_ended(SeriesKind::Online, "s1", "g1", GameResult::Complete));
        assert_eq!(state, open(vec![set_game("g1", 1, Some(GameResult::Complete), false)], false));
        assert_eq!(fx, vec![SetEffect::FetchWanted { game: gid("g1") }]);
    }

    #[test]
    fn open_game_ended_disconnect_stores_and_wants_a_fetch() {
        let (state, fx) = step(one_running(), &game_ended(SeriesKind::Online, "s1", "g1", GameResult::Disconnect));
        assert_eq!(state, open(vec![set_game("g1", 1, Some(GameResult::Disconnect), false)], false));
        assert_eq!(fx, vec![SetEffect::FetchWanted { game: gid("g1") }]);
    }

    #[test]
    fn gvs_fetch_a_gvs_failure_end_stores_and_wants_a_fetch() {
        // GVS-fetch: the game server never confirmed the end, yet Riot keeps a summary for the game.
        let (state, fx) = step(one_running(), &game_ended(SeriesKind::Online, "s1", "g1", GameResult::GvsFailure));
        assert_eq!(state, open(vec![set_game("g1", 1, Some(GameResult::GvsFailure), false)], false));
        assert_eq!(fx, vec![SetEffect::FetchWanted { game: gid("g1") }]);
    }

    #[test]
    fn open_game_ended_any_other_result_stores_without_a_fetch() {
        let results = [
            GameResult::EndRequested,
            GameResult::SpectateCleanup,
            GameResult::UnhandledTickManagerShutdown,
            GameResult::Other("Whatever".to_string()),
        ];
        for result in results {
            let (state, fx) = step(one_running(), &game_ended(SeriesKind::Online, "s1", "g1", result.clone()));
            assert_eq!(state, open(vec![set_game("g1", 1, Some(result.clone()), false)], false), "{result:?}");
            assert!(fx.is_empty(), "{result:?}");
        }
    }

    #[test]
    fn open_game_ended_twice_yields_exactly_one_fetch() {
        let ended = game_ended(SeriesKind::Online, "s1", "g1", GameResult::Complete);
        let (state, first) = step(one_running(), &ended);
        let (state2, second) = step(state.clone(), &ended);
        assert_eq!(first, vec![SetEffect::FetchWanted { game: gid("g1") }]);
        assert!(second.is_empty());
        assert_eq!(state2, state);
    }

    #[test]
    fn open_game_ended_for_another_game_is_an_anomaly() {
        let before = open(
            vec![set_game("g1", 1, Some(GameResult::Complete), false), set_game("g2", 2, None, false)],
            false,
        );
        for game in ["g1", "g9"] {
            let (state, fx) =
                step(before.clone(), &game_ended(SeriesKind::Online, "s1", game, GameResult::Complete));
            assert_eq!(state, before);
            assert_eq!(fx, vec![anomaly_fx("Open", "GameEnded: not the last game")]);
        }
        let (state, fx) = step(open(vec![], false), &game_ended(SeriesKind::Online, "s1", "g1", GameResult::Complete));
        assert_eq!(state, open(vec![], false));
        assert_eq!(fx, vec![anomaly_fx("Open", "GameEnded: not the last game")]);
    }

    #[test]
    fn open_closed_with_games_closes_the_set() {
        let cases = [
            (CloseHow::AfterGame, SetEnd::AfterGame),
            (CloseHow::MidGame, SetEnd::MidGame),
            (CloseHow::Superseded, SetEnd::Interrupted),
            (CloseHow::Rotated, SetEnd::Interrupted),
        ];
        for (how, end) in cases {
            let (state, fx) = step(one_finished(), &closed(SeriesKind::Online, "s1", how));
            assert_eq!(state, SetState::NoSet);
            assert_eq!(
                fx,
                vec![SetEffect::SetClosed(ClosedSet {
                    series: sid("s1"),
                    end,
                    games: vec![set_game("g1", 1, Some(GameResult::Complete), false)],
                })]
            );
        }
    }

    #[test]
    fn open_closed_with_no_games_is_abandoned() {
        let (state, fx) = step(open(vec![], false), &closed(SeriesKind::Online, "s1", CloseHow::MidGame));
        assert_eq!(state, SetState::NoSet);
        assert_eq!(fx, vec![SetEffect::SetAbandoned { series: sid("s1") }]);
    }

    #[test]
    fn no_set_game_started_game_ended_closed_are_anomalies() {
        let cases = [
            (game_started(SeriesKind::Online, "s1", "g1", 1), "GameStarted"),
            (game_ended(SeriesKind::Online, "s1", "g1", GameResult::Complete), "GameEnded"),
            (closed(SeriesKind::Online, "s1", CloseHow::AfterGame), "Closed"),
        ];
        for (input, label) in cases {
            let (state, fx) = step(SetState::NoSet, &input);
            assert_eq!(state, SetState::NoSet);
            assert_eq!(fx, vec![anomaly_fx("NoSet", label)]);
        }
    }

    #[test]
    fn no_set_options_changed_is_ignored_silently() {
        let (state, fx) = step(SetState::NoSet, &options_changed("s1", 1));
        assert_eq!(state, SetState::NoSet);
        assert!(fx.is_empty());
    }

    #[test]
    fn open_options_changed_for_another_series_is_ignored_silently() {
        let before = one_finished();
        let (state, fx) = step(before.clone(), &options_changed("s2", 2));
        assert_eq!(state, before);
        assert!(fx.is_empty());
    }

    #[test]
    fn series_anomaly_is_never_acted_on() {
        let input = SeriesEffect::Anomaly { state: "Active", input: "GameEnded".to_string() };
        for before in [SetState::NoSet, open(vec![], false), one_finished()] {
            let (state, fx) = step(before.clone(), &input);
            assert_eq!(state, before);
            assert!(fx.is_empty());
        }
    }

    #[test]
    fn open_effects_naming_another_series_are_anomalies() {
        let before = one_running();
        let cases = [
            (game_started(SeriesKind::Online, "s2", "g2", 2), "GameStarted: other series"),
            (game_ended(SeriesKind::Online, "s2", "g1", GameResult::Complete), "GameEnded: other series"),
            (closed(SeriesKind::Online, "s2", CloseHow::AfterGame), "Closed: other series"),
        ];
        for (input, label) in cases {
            let (state, fx) = step(before.clone(), &input);
            assert_eq!(state, before);
            assert_eq!(fx, vec![anomaly_fx("Open", label)]);
        }
    }

    #[test]
    fn non_online_effects_change_nothing() {
        for kind in [SeriesKind::Spectated, SeriesKind::Bots, SeriesKind::Offline(Ruleset::Training)] {
            let inputs = [
                opened(kind.clone(), "s1"),
                game_started(kind.clone(), "s1", "g1", 1),
                game_ended(kind.clone(), "s1", "g1", GameResult::Complete),
                closed(kind.clone(), "s1", CloseHow::AfterGame),
            ];
            for before in [SetState::NoSet, open(vec![], false), one_running()] {
                for input in &inputs {
                    let (state, fx) = step(before.clone(), input);
                    assert_eq!(state, before, "{input:?}");
                    assert!(fx.is_empty(), "{input:?}");
                }
            }
        }
    }

    // ---- generated table ----

    fn state_samples() -> Vec<(String, SetState)> {
        let mut v = Vec::new();
        for state in [
            SetState::NoSet,
            open(vec![], false),
            one_finished(),
            open(vec![set_game("g1", 1, Some(GameResult::Complete), false), set_game("g2", 2, None, false)], false),
            open(vec![set_game("g1", 1, None, false)], true),
        ] {
            v.push((state_label(&state), state));
        }
        v
    }

    fn result_label(r: &GameResult) -> String {
        match r {
            GameResult::Complete => "Complete".to_string(),
            GameResult::Disconnect => "Disconnect".to_string(),
            GameResult::EndRequested => "EndRequested".to_string(),
            GameResult::SpectateCleanup => "SpectateCleanup".to_string(),
            GameResult::UnhandledTickManagerShutdown => "UnhandledTickManagerShutdown".to_string(),
            GameResult::GvsFailure => "GvsFailure".to_string(),
            GameResult::Other(o) => format!("Other {o}"),
        }
    }

    fn state_label(s: &SetState) -> String {
        match s {
            SetState::NoSet => "NoSet".to_string(),
            SetState::Open(set) => {
                let mut parts: Vec<String> = Vec::new();
                if set.games.is_empty() {
                    parts.push("no games".to_string());
                }
                for g in &set.games {
                    match &g.result {
                        Some(r) => parts.push(format!("game {} finished: {}", g.index, result_label(r))),
                        None => parts.push(format!("game {} running", g.index)),
                    }
                }
                if set.options_changed {
                    parts.push("options-changed flag set".to_string());
                }
                format!("Open({})", parts.join(", "))
            }
        }
    }

    fn all_results() -> Vec<GameResult> {
        vec![
            GameResult::Complete,
            GameResult::Disconnect,
            GameResult::EndRequested,
            GameResult::SpectateCleanup,
            GameResult::UnhandledTickManagerShutdown,
            GameResult::GvsFailure,
            GameResult::Other("Whatever".to_string()),
        ]
    }

    fn anomaly_input() -> (String, SeriesEffect) {
        (
            "series: Anomaly".to_string(),
            SeriesEffect::Anomaly { state: "Active", input: "GameEnded".to_string() },
        )
    }

    fn non_online_inputs() -> Vec<(String, SeriesEffect)> {
        vec![
            ("series: Opened(Spectated)".into(), opened(SeriesKind::Spectated, "s7")),
            ("series: GameStarted(Offline, Training)".into(), game_started(SeriesKind::Offline(Ruleset::Training), "s7", "g7", 1)),
        ]
    }

    /// Inputs whose label is true for this particular state.
    fn inputs_for(state: &SetState) -> Vec<(String, SeriesEffect)> {
        let mut v: Vec<(String, SeriesEffect)> = Vec::new();
        match state {
            SetState::NoSet => {
                v.push(("series: Opened(Online)".into(), opened(SeriesKind::Online, "s1")));
                v.push(("series: GameStarted(Online)".into(), game_started(SeriesKind::Online, "s1", "g1", 1)));
                v.push((
                    "series: GameEnded(Online, Complete)".into(),
                    game_ended(SeriesKind::Online, "s1", "g1", GameResult::Complete),
                ));
                v.push(("series: OptionsChanged".into(), options_changed("s1", 1)));
                v.push(("series: Closed(Online, AfterGame)".into(), closed(SeriesKind::Online, "s1", CloseHow::AfterGame)));
                v.push(("series: BecamePractice".into(), became_practice("s1")));
                v.push(("series: PracticeAfterClose".into(), practice_after_close("s1")));
            }
            SetState::Open(set) => {
                v.push(("series: Opened(Online, another series)".into(), opened(SeriesKind::Online, "s2")));
                v.push(("series: Opened(Online, this series again)".into(), opened(SeriesKind::Online, "s1")));
                let next = u32::try_from(set.games.len()).unwrap_or(u32::MAX) + 1;
                v.push((
                    "series: GameStarted(Online, this series, a new game)".into(),
                    game_started(SeriesKind::Online, "s1", "gn", next),
                ));
                v.push((
                    "series: GameStarted(Online, another series)".into(),
                    game_started(SeriesKind::Online, "s2", "gx", 1),
                ));
                v.push((
                    "series: OptionsChanged(this series, before the next game)".into(),
                    options_changed("s1", next),
                ));
                if let Some(last) = set.games.last() {
                    v.push((
                        "series: OptionsChanged(this series, a game that already started)".into(),
                        options_changed("s1", last.index),
                    ));
                }
                v.push(("series: OptionsChanged(another series)".into(), options_changed("s2", next)));
                if let Some(last) = set.games.last() {
                    let stored = if last.result.is_some() { ", result already stored" } else { "" };
                    for r in all_results() {
                        v.push((
                            format!("series: GameEnded(last game{stored}, {})", result_label(&r)),
                            game_ended(SeriesKind::Online, "s1", &last.game.0, r),
                        ));
                    }
                }
                v.push((
                    "series: GameEnded(a game that is not the last game, Complete)".into(),
                    game_ended(SeriesKind::Online, "s1", "g9", GameResult::Complete),
                ));
                v.push((
                    "series: GameEnded(another series, Complete)".into(),
                    game_ended(SeriesKind::Online, "s2", "g1", GameResult::Complete),
                ));
                for how in [CloseHow::AfterGame, CloseHow::MidGame, CloseHow::Superseded, CloseHow::Rotated] {
                    v.push((
                        format!("series: Closed(Online, this series, {how:?})"),
                        closed(SeriesKind::Online, "s1", how),
                    ));
                }
                v.push((
                    "series: Closed(Online, another series, AfterGame)".into(),
                    closed(SeriesKind::Online, "s2", CloseHow::AfterGame),
                ));
                v.push(("series: BecamePractice(this series)".into(), became_practice("s1")));
                v.push(("series: BecamePractice(another series)".into(), became_practice("s2")));
                v.push(("series: PracticeAfterClose".into(), practice_after_close("s1")));
            }
        }
        v.extend(non_online_inputs());
        v.push(anomaly_input());
        v
    }

    fn all_input_samples() -> Vec<(String, SeriesEffect)> {
        let mut v = Vec::new();
        for (_, state) in state_samples() {
            v.extend(inputs_for(&state));
        }
        v
    }

    fn end_label(e: SetEnd) -> &'static str {
        match e {
            SetEnd::AfterGame => "AfterGame",
            SetEnd::MidGame => "MidGame",
            SetEnd::Interrupted => "Interrupted",
        }
    }

    fn effect_label(e: &SetEffect) -> String {
        match e {
            SetEffect::FetchWanted { .. } => "FetchWanted".to_string(),
            SetEffect::SetClosed(c) => format!("SetClosed({})", end_label(c.end)),
            SetEffect::SetAbandoned { .. } => "SetAbandoned".to_string(),
            SetEffect::SetDropped { .. } => "SetDropped".to_string(),
            SetEffect::Anomaly { .. } => "Anomaly".to_string(),
        }
    }

    /// What the step did that the state label (and the Effects column) does not already show,
    /// found by diffing before and after.
    fn recorded(before: &SetState, after: &SetState) -> String {
        let mut notes: Vec<String> = Vec::new();
        match (before, after) {
            (SetState::Open(b), SetState::Open(a)) if b.series == a.series => {
                if a.games.len() > b.games.len() {
                    if let Some(g) = a.games.last() {
                        notes.push(format!(
                            "picks copied into the game; options changed before it: {}",
                            if g.options_changed_before { "yes" } else { "no" }
                        ));
                    }
                }
                if b.options_changed && !a.options_changed {
                    notes.push("options-changed flag cleared".to_string());
                }
            }
            (SetState::Open(b), SetState::Open(_)) | (SetState::Open(b), SetState::NoSet) => {
                // The Effects column names the closed set or the abandoned one; add what it holds.
                match b.games.len() {
                    0 => {}
                    1 => notes.push("the closed set holds 1 game".to_string()),
                    n => notes.push(format!("the closed set holds {n} games")),
                }
            }
            (SetState::NoSet, SetState::Open(_)) | (SetState::NoSet, SetState::NoSet) => {}
        }
        if notes.is_empty() {
            "-".to_string()
        } else {
            notes.join("; ")
        }
    }

    const LEGEND: &str = "\
A set is the games of one online series: what a player thinks of as \"the games I played against that
person\". The set machine does not read the log. It reads what the series machine reports (see
`series.md`) and groups the online games into sets. Spectated, bot and offline (training) series never make
a set: every input about them is ignored, whatever state the machine is in (two of them are
shown near the bottom of each table).

Each row below is one thing the series machine reported, arriving while the set machine is in the
state named in the heading. Inputs are written as the series reports them, for example
`series: GameEnded(last game, Complete)`.

How to read the columns:

- **Next state**: what the set machine is in afterwards.
- **Effects**: what the set machine reports to the rest of the app. `(none)` means nothing.
- **Recorded**: what the machine did that the state label and the Effects column do not already
  show (for example how many games a closed set holds). `-` means nothing.

States:

- `NoSet`: no online set is open.
- `Open(...)`: a set is open. The brackets list its games (`game 2 running`, `game 1 finished: Complete`)
  and, when it is on, the options-changed flag (someone went back to character select between
  games; the next game remembers it, then the flag clears).

Effects:

- `FetchWanted`: this game ended in a way that has a result file to download (Complete,
  Disconnect or GvsFailure). Every other way a game can end stores the result and fetches
  nothing. It is reported once per game, even if the same game end arrives twice.
- `SetClosed(AfterGame)`: the set ended normally, after a finished game.
- `SetClosed(MidGame)`: the set ended during a game or during character select.
- `SetClosed(Interrupted)`: the set was cut off, because another series started or the log rotated.
- `SetAbandoned`: the series ended before any game started. Nothing is shown in history.
- `SetDropped`: the set's series showed a bot controller (`BecamePractice`): it is cabinet training in
  a private lobby, not a set. The set and its games are removed and their fetches cancelled. Later
  games of that series are `Practice` and, like every other non-online input, change nothing.
  Also after `PracticeAfterClose`: the bot line came right after the series closed, so the set just
  closed is removed the same way.
- `Anomaly`: an input the machine did not expect in that state. It is reported so a change in the
  game's log after a patch shows up. Usually nothing else happens; the rows where something
  does (`Opened` for another series while a set is open) say so in the Effects column.

The tables list sample states to show each rule, including a few the game cannot actually produce
(for example two games running at once).

Notes:

- `OptionsChanged` names the game the character-select hop comes before. It is acted on only when
  the series is online, a set is open for that series, and that number is higher than the set's last
  game. If lines are delivered a second time while the game after the hop is still running, the
  repeated hop names that running game and is ignored (the `a game that already started` row), so
  it does not mark the following game. This does not cover every repeat: a repeat that arrives
  after that game has ended looks exactly like a real hop. The full guarantee is that each log line
  is delivered to the machines only once, which the watcher is required to do. With no open set,
  or for another series, the hop is ignored too.
- `series: Anomaly` (the series machine complaining) is never acted on here. The tracker passes it on
  by itself.
- `GameEnded` for the last game when that game already has a result changes nothing.
- A set's games are never thrown away: if the series machine reports a new series while a set is
  open, the old set is finished first (`SetClosed(Interrupted)`, or `SetAbandoned` if it had no
  games), then the new one opens, and an `Anomaly` is reported because the series machine should
  have closed the old one itself.
";

    fn render_table() -> String {
        let mut out = String::new();
        out.push_str("# Set machine: transition table\n\n");
        out.push_str(
            "Generated from `crates/core/src/machine/set.rs` by the `set_transition_table_matches_docs` test. \
             Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.\n\n",
        );
        out.push_str(LEGEND);
        for (state_name, state) in state_samples() {
            out.push_str(&format!("\n## {state_name}\n\n"));
            out.push_str("| Input | Next state | Effects | Recorded |\n|---|---|---|---|\n");
            for (input_name, input) in inputs_for(&state) {
                let (next, effects) = step(state.clone(), &input);
                let fx = if effects.is_empty() {
                    "(none)".to_string()
                } else {
                    effects.iter().map(effect_label).collect::<Vec<_>>().join(" + ")
                };
                let rec = recorded(&state, &next);
                out.push_str(&format!("| {input_name} | {} | {fx} | {rec} |\n", state_label(&next)));
            }
        }
        out
    }

    #[test]
    fn set_transition_table_matches_docs() {
        let rendered = render_table();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/machines/set.md");
        if std::env::var("UPDATE_TABLES").as_deref() == Ok("1") {
            std::fs::write(&path, &rendered).unwrap();
            return;
        }
        let on_disk = std::fs::read_to_string(&path)
            .expect("docs/machines/set.md is missing: regenerate it (see the command in its first lines)")
            .replace("\r\n", "\n");
        assert_eq!(
            on_disk, rendered,
            "docs/machines/set.md is stale: regenerate it (see the command in its first lines)"
        );
    }

    #[test]
    fn no_input_panics_in_any_state() {
        for (_, state) in state_samples() {
            for (_, input) in all_input_samples() {
                let _ = step(state.clone(), &input);
            }
        }
    }
}
