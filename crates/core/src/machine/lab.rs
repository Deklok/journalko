//! Lab machine: time spent in training mode, from the same log events the series machine reads.
//! `step` is pure. For offline training it follows the reference timings, taken from an earlier
//! prototype; cabinet training in a private lobby (an online series followed by bot-controller
//! lines) gets the same rules, with each game held until the bot line proves it was practice. The
//! table in `docs/machines/lab.md` is generated from it by the `transition_table_matches_docs` test.

use serde::Serialize;

use crate::ids::{GameId, Guid, LogTime, SeriesId};
use crate::log::{LogEventKind, Phase, Ruleset, SeriesKind, Slot};

/// One finished training game: start to `Completed ProcessEndOfGame`, minus its pauses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LabGame {
    pub series: SeriesId,
    pub game: GameId,
    pub started_at: LogTime,
    pub ended_at: LogTime,
    pub wall_ms: i64,
    pub active_ms: i64,
    pub point: Option<Guid>,
    pub assist: Option<Guid>,
    pub fuse: Option<Guid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LabState {
    session: Option<Session>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Session {
    series: SeriesId,
    /// An online series: cabinet training only once a bot line follows one of its ended games.
    online: bool,
    /// The online series showed that bot line: its games count at their end.
    practice: bool,
    /// One of this series' games has ended (the bot-line rule of the series machine).
    ended_any: bool,
    /// The series closed while a game was open: that game's end is the session's last event.
    closing: bool,
    point: Option<Guid>,
    assist: Option<Guid>,
    fuse: Option<Guid>,
    /// The right side's picks: online logs carry the local player's picks only, on whichever side they sit.
    right: (Option<Guid>, Option<Guid>, Option<Guid>),
    open: Option<OpenGame>,
    /// When the current pause began. Kept on the session, as the earlier prototype keeps it.
    paused_at: Option<LogTime>,
    /// An online game that ended, waiting for the bot line.
    held: Option<LabGame>,
    /// Idle came with a game held: only a bot line as the very next event releases it (the series
    /// machine's `JustClosed`).
    after_close: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OpenGame {
    game: GameId,
    start: LogTime,
    paused_ms: i64,
    point: Option<Guid>,
    assist: Option<Guid>,
    fuse: Option<Guid>,
}

#[derive(Debug, Clone, Copy)]
pub enum LabInput<'a> {
    Line(&'a LogEventKind),
    Rotated,
}

fn open_session(kind: &SeriesKind, series: &SeriesId) -> Option<Session> {
    let online = match kind {
        SeriesKind::Offline(Ruleset::Training) => false,
        SeriesKind::Online => true,
        SeriesKind::Offline(Ruleset::Replay | Ruleset::Other(_))
        | SeriesKind::Spectated
        | SeriesKind::Bots
        | SeriesKind::Practice => return None,
    };
    Some(Session {
        series: series.clone(),
        online,
        practice: false,
        ended_any: false,
        closing: false,
        point: None,
        assist: None,
        fuse: None,
        right: (None, None, None),
        open: None,
        paused_at: None,
        held: None,
        after_close: false,
    })
}

impl LabState {
    /// Idle came with a game held: the next event decides whether it was practice.
    pub(crate) fn waits_after_close(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.after_close)
    }
}

fn keep(s: Session) -> LabState {
    LabState { session: Some(s) }
}

pub fn step(state: LabState, input: LabInput, at: LogTime) -> (LabState, Option<LabGame>) {
    let Some(mut s) = state.session else {
        return match input {
            LabInput::Line(LogEventKind::SeriesStarted { kind, series }) => {
                (LabState { session: open_session(kind, series) }, None)
            }
            LabInput::Line(_) | LabInput::Rotated => (LabState::default(), None),
        };
    };
    let kind = match input {
        // The log rotated: an open or held game is lost, as at the end of a file in the earlier prototype.
        LabInput::Rotated => return (LabState::default(), None),
        LabInput::Line(kind) => kind,
    };
    if s.after_close {
        if matches!(kind, LogEventKind::BotController) {
            return (LabState::default(), s.held.take());
        }
        // A repeated Idle changes nothing, as in the series machine.
        if matches!(kind, LogEventKind::PhaseChanged(Phase::Idle)) {
            return (keep(s), None);
        }
        return step(LabState::default(), input, at);
    }
    if s.closing {
        return closing_step(s, kind, at);
    }
    match kind {
        // A repeated start of the open series changes nothing, as in the series machine (which then keeps
        // its first kind: a set's game must never also be lab time).
        LogEventKind::SeriesStarted { series, .. } if *series == s.series => (keep(s), None),
        // Any other new series ends this session; its open or held game is dropped.
        LogEventKind::SeriesStarted { kind, series } => (LabState { session: open_session(kind, series) }, None),
        LogEventKind::ChampionSelected { slot, champion } => {
            match slot {
                Slot::LeftPoint => s.point = Some(champion.clone()),
                Slot::LeftAssist => s.assist = Some(champion.clone()),
                Slot::RightPoint => s.right.0 = Some(champion.clone()),
                Slot::RightAssist => s.right.1 = Some(champion.clone()),
            }
            (keep(s), None)
        }
        LogEventKind::ModifierSelected { slot, modifier } => {
            match slot {
                Slot::LeftPoint => s.fuse = Some(modifier.clone()),
                Slot::RightPoint => s.right.2 = Some(modifier.clone()),
                Slot::LeftAssist | Slot::RightAssist => {}
            }
            (keep(s), None)
        }
        LogEventKind::GameStarted { game } => {
            // A held online game that no bot line followed was a real game: it is never lab time.
            s.held = None;
            // The team is the left side's picks, as offline; online (cabinet training) the player may sit on
            // the right, and then only the right side has picks.
            let left = (s.point.clone(), s.assist.clone(), s.fuse.clone());
            // Champions decide the side: a cabinet player on the right can still log a fuse for the left dummy.
            let no_left = left.0.is_none() && left.1.is_none();
            let (point, assist, fuse) = if s.online && no_left { s.right.clone() } else { left };
            // A second start replaces the open game: the timer restarts, as in the earlier prototype.
            s.open = Some(OpenGame { game: game.clone(), start: at, paused_ms: 0, point, assist, fuse });
            (keep(s), None)
        }
        LogEventKind::PauseChanged { paused: true } => {
            if s.open.is_some() {
                s.paused_at = Some(at);
            }
            (keep(s), None)
        }
        LogEventKind::PauseChanged { paused: false } => {
            if let Some(open) = s.open.as_mut() {
                if let Some(began) = s.paused_at.take() {
                    open.paused_ms += at.0 - began.0;
                }
            }
            (keep(s), None)
        }
        LogEventKind::GameEnded { game, .. } => {
            // Offline, the end closes the open game whatever its id, as the earlier prototype does. Online, it
            // must name the open game, as the series machine requires before it counts a game as ended: a set's
            // game is then never lab time.
            if s.online && s.open.as_ref().is_some_and(|o| o.game != *game) {
                return (keep(s), None);
            }
            let Some(open) = s.open.take() else { return (keep(s), None) };
            let mut paused_ms = open.paused_ms;
            if let Some(began) = s.paused_at.take() {
                paused_ms += at.0 - began.0;
            }
            let wall_ms = at.0 - open.start.0;
            let game = LabGame {
                series: s.series.clone(),
                game: open.game,
                started_at: open.start,
                ended_at: at,
                wall_ms,
                active_ms: (wall_ms - paused_ms).max(0),
                point: open.point,
                assist: open.assist,
                fuse: open.fuse,
            };
            s.ended_any = true;
            if !s.online || s.practice {
                (keep(s), Some(game))
            } else {
                s.held = Some(game);
                (keep(s), None)
            }
        }
        LogEventKind::BotController => {
            if s.online && s.ended_any {
                s.practice = true;
                let released = s.held.take();
                (keep(s), released)
            } else {
                (keep(s), None)
            }
        }
        LogEventKind::PhaseChanged(Phase::Idle) => close(s),
        // Only Idle ends a session. The earlier prototype also ends one on the `Series ended` notice, but the
        // previous series' notice can arrive seconds after the next series started, and would end it before its first
        // game (no real log has it either way; the numbers are the same).
        LogEventKind::PhaseChanged(Phase::Pregame | Phase::InGame | Phase::PostMatch)
        | LogEventKind::SeriesEndedNotice
        | LogEventKind::RunbackSelected { .. }
        | LogEventKind::ConnectionClosed
        | LogEventKind::Unrecognized { .. } => (keep(s), None),
    }
}

/// The series has closed (Idle came while a game was open), so the series machine has no series: the
/// session only waits for that game's end. A new series opens as usual; a game start or anything else
/// that would need an open series ends the session with no game.
fn closing_step(mut s: Session, kind: &LogEventKind, at: LogTime) -> (LabState, Option<LabGame>) {
    match kind {
        LogEventKind::SeriesStarted { kind, series } => (LabState { session: open_session(kind, series) }, None),
        LogEventKind::GameEnded { .. } | LogEventKind::PauseChanged { .. } => {
            // The same rules as an open series; the end then ends the session.
            s.closing = false;
            let (next, game) = step(keep(s), LabInput::Line(kind), at);
            match next.session {
                Some(mut still) if still.open.is_some() => {
                    still.closing = true;
                    (keep(still), game)
                }
                Some(_) | None => (LabState::default(), game),
            }
        }
        LogEventKind::GameStarted { .. } => (LabState::default(), None),
        LogEventKind::ChampionSelected { .. }
        | LogEventKind::ModifierSelected { .. }
        | LogEventKind::RunbackSelected { .. }
        | LogEventKind::PhaseChanged(_)
        | LogEventKind::SeriesEndedNotice
        | LogEventKind::ConnectionClosed
        | LogEventKind::BotController
        | LogEventKind::Unrecognized { .. } => (keep(s), None),
    }
}

/// The series closed. With a game open, that game's end still counts and then ends the session. With a
/// game held, the very next event decides it (a bot line releases it). Otherwise the session is over.
fn close(mut s: Session) -> (LabState, Option<LabGame>) {
    if s.open.is_some() {
        s.closing = true;
        (keep(s), None)
    } else if s.held.is_some() {
        s.after_close = true;
        (keep(s), None)
    } else {
        (LabState::default(), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::GameResult;

    fn sid(s: &str) -> SeriesId {
        SeriesId(s.to_string())
    }
    fn gid(s: &str) -> GameId {
        GameId(s.to_string())
    }
    fn guid(n: u8) -> Guid {
        Guid::parse(&format!("{n:032x}")).unwrap()
    }
    const LUX: u8 = 1;
    const THRESH: u8 = 2;
    const SETT: u8 = 3;
    const FUSE: u8 = 9;

    fn training(id: &str) -> LogEventKind {
        LogEventKind::SeriesStarted { kind: SeriesKind::Offline(Ruleset::Training), series: sid(id) }
    }
    fn online(id: &str) -> LogEventKind {
        LogEventKind::SeriesStarted { kind: SeriesKind::Online, series: sid(id) }
    }
    fn pick(slot: Slot, n: u8) -> LogEventKind {
        LogEventKind::ChampionSelected { slot, champion: guid(n) }
    }
    fn fuse(slot: Slot, n: u8) -> LogEventKind {
        LogEventKind::ModifierSelected { slot, modifier: guid(n) }
    }
    fn start(id: &str) -> LogEventKind {
        LogEventKind::GameStarted { game: gid(id) }
    }
    fn end(id: &str) -> LogEventKind {
        LogEventKind::GameEnded { game: gid(id), result: GameResult::EndRequested }
    }
    fn pause() -> LogEventKind {
        LogEventKind::PauseChanged { paused: true }
    }
    fn unpause() -> LogEventKind {
        LogEventKind::PauseChanged { paused: false }
    }
    fn idle() -> LogEventKind {
        LogEventKind::PhaseChanged(Phase::Idle)
    }
    fn bot() -> LogEventKind {
        LogEventKind::BotController
    }

    /// Feeds `(seconds, event)` pairs from `state`; `None` is a rotation. Returns the end state and every game.
    fn run_from(mut state: LabState, events: Vec<(i64, Option<LogEventKind>)>) -> (LabState, Vec<LabGame>) {
        let mut out = Vec::new();
        for (sec, kind) in events {
            let at = LogTime(sec * 1000);
            let (next, game) = match &kind {
                Some(k) => step(state, LabInput::Line(k), at),
                None => step(state, LabInput::Rotated, at),
            };
            state = next;
            out.extend(game);
        }
        (state, out)
    }
    fn run(events: Vec<(i64, LogEventKind)>) -> (LabState, Vec<LabGame>) {
        run_from(LabState::default(), events.into_iter().map(|(t, k)| (t, Some(k))).collect())
    }
    /// A training series with Lux / Thresh / the fuse picked before second 0.
    fn picked(series: LogEventKind) -> Vec<(i64, LogEventKind)> {
        vec![
            (-5, series),
            (-4, pick(Slot::LeftPoint, LUX)),
            (-3, pick(Slot::LeftAssist, THRESH)),
            (-2, fuse(Slot::LeftPoint, FUSE)),
        ]
    }
    fn with(mut head: Vec<(i64, LogEventKind)>, tail: Vec<(i64, LogEventKind)>) -> Vec<(i64, LogEventKind)> {
        head.extend(tail);
        head
    }

    #[test]
    fn one_game_with_one_pause() {
        let (state, games) =
            run(with(picked(training("t1")), vec![(0, start("g1")), (10, pause()), (25, unpause()), (60, end("g1"))]));
        assert_eq!(
            games,
            vec![LabGame {
                series: sid("t1"),
                game: gid("g1"),
                started_at: LogTime(0),
                ended_at: LogTime(60_000),
                wall_ms: 60_000,
                active_ms: 45_000,
                point: Some(guid(LUX)),
                assist: Some(guid(THRESH)),
                fuse: Some(guid(FUSE)),
            }]
        );
        assert_ne!(state, LabState::default(), "the session stays open until Idle");
    }

    #[test]
    fn a_pause_open_at_the_end_closes_there() {
        let (_, games) = run(with(picked(training("t1")), vec![(0, start("g1")), (50, pause()), (60, end("g1"))]));
        assert_eq!(games[0].active_ms, 50_000);
    }

    #[test]
    fn pause_twice_and_unpause_alone() {
        let (_, games) = run(with(
            picked(training("t1")),
            vec![(0, start("g1")), (5, unpause()), (10, pause()), (20, pause()), (30, unpause()), (40, unpause()), (60, end("g1"))],
        ));
        assert_eq!(games[0].active_ms, 50_000, "the second PAUSE restarts the pause; lone UNPAUSEs count nothing");
    }

    #[test]
    fn a_pause_with_no_game_open_counts_nothing() {
        let (_, games) = run(with(picked(training("t1")), vec![(-1, pause()), (0, start("g1")), (60, end("g1"))]));
        assert_eq!(games[0].active_ms, 60_000);
    }

    #[test]
    fn the_end_after_the_series_closes_still_counts() {
        let (state, games) = run(with(
            picked(training("t1")),
            vec![(0, start("g1")), (50, idle()), (60, end("g1")), (70, pause()), (80, end("g1")), (90, start("g2")), (95, end("g2"))],
        ));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].wall_ms, 60_000);
        assert_eq!(state, LabState::default(), "after that end the session is over");
    }

    #[test]
    fn idle_with_no_game_open_ends_the_session() {
        let (state, games) =
            run(with(picked(training("t1")), vec![(0, start("g1")), (60, end("g1")), (61, idle()), (70, start("g2")), (80, end("g2"))]));
        assert_eq!(games.len(), 1);
        assert_eq!(state, LabState::default());
    }

    #[test]
    fn a_late_series_ended_notice_never_ends_a_training_session() {
        // The previous series' notice can arrive seconds after the next series started.
        let (state, games) = run(with(
            picked(training("t1")),
            vec![(-1, LogEventKind::SeriesEndedNotice), (0, start("g1")), (60, end("g1")), (61, LogEventKind::SeriesEndedNotice), (70, start("g2")), (80, end("g2"))],
        ));
        assert_eq!(games.len(), 2, "{games:?}");
        assert_ne!(state, LabState::default(), "only Idle ends it");
    }

    #[test]
    fn a_new_series_drops_an_open_game() {
        for next in [
            training("t2"),
            online("o1"),
            LogEventKind::SeriesStarted { kind: SeriesKind::Spectated, series: sid("s1") },
            LogEventKind::SeriesStarted { kind: SeriesKind::Bots, series: sid("b1") },
            LogEventKind::SeriesStarted { kind: SeriesKind::Offline(Ruleset::Replay), series: sid("r1") },
        ] {
            let (_, games) = run(with(picked(training("t1")), vec![(0, start("g1")), (30, next), (60, end("g1"))]));
            assert!(games.is_empty(), "{games:?}");
        }
    }

    #[test]
    fn a_repeated_start_of_the_open_series_changes_nothing() {
        let (_, games) = run(with(picked(training("t1")), vec![(0, start("g1")), (10, training("t1")), (60, end("g1"))]));
        assert_eq!((games.len(), games[0].point.clone()), (1, Some(guid(LUX))));
        // The series machine keeps an online series online when its id starts again as training.
        let (_, games) = run(vec![(0, online("s1")), (1, training("s1")), (2, start("g1")), (3, end("g1"))]);
        assert!(games.is_empty(), "{games:?}");
    }

    #[test]
    fn spectated_bot_and_replay_series_are_no_session() {
        for series in [
            LogEventKind::SeriesStarted { kind: SeriesKind::Spectated, series: sid("s1") },
            LogEventKind::SeriesStarted { kind: SeriesKind::Bots, series: sid("b1") },
            LogEventKind::SeriesStarted { kind: SeriesKind::Offline(Ruleset::Replay), series: sid("r1") },
            LogEventKind::SeriesStarted { kind: SeriesKind::Offline(Ruleset::Other("X".into())), series: sid("x1") },
        ] {
            let (state, games) = run(with(picked(series), vec![(0, start("g1")), (60, end("g1")), (61, bot())]));
            assert!(games.is_empty(), "{games:?}");
            assert_eq!(state, LabState::default());
        }
    }

    #[test]
    fn a_rotation_drops_an_open_game() {
        let mut events: Vec<(i64, Option<LogEventKind>)> = picked(training("t1")).into_iter().map(|(t, k)| (t, Some(k))).collect();
        events.extend([(0, Some(start("g1"))), (30, None), (60, Some(end("g1")))]);
        let (state, games) = run_from(LabState::default(), events);
        assert!(games.is_empty());
        assert_eq!(state, LabState::default());
    }

    #[test]
    fn a_missing_assist_is_none() {
        let (_, games) = run(vec![(-5, training("t1")), (-4, pick(Slot::LeftPoint, SETT)), (0, start("g1")), (60, end("g1"))]);
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].point.clone(), games[0].assist.clone(), games[0].fuse.clone()), (Some(guid(SETT)), None, None));
    }

    #[test]
    fn the_right_side_picks_are_not_the_team() {
        let (_, games) = run(with(
            picked(training("t1")),
            vec![(-1, pick(Slot::RightPoint, SETT)), (-1, fuse(Slot::RightPoint, 8)), (0, start("g1")), (60, end("g1"))],
        ));
        assert_eq!((games[0].point.clone(), games[0].assist.clone(), games[0].fuse.clone()), (Some(guid(LUX)), Some(guid(THRESH)), Some(guid(FUSE))));
    }

    #[test]
    fn picks_carry_over_inside_a_series_and_reset_with_a_new_one() {
        let (_, games) = run(with(
            picked(training("t1")),
            vec![
                (0, start("g1")),
                (10, end("g1")),
                (11, pick(Slot::LeftAssist, SETT)),
                (20, start("g2")),
                (30, end("g2")),
                (40, idle()),
                (50, training("t2")),
                (60, start("g3")),
                (70, end("g3")),
            ],
        ));
        let teams: Vec<_> = games.iter().map(|g| (g.point.clone(), g.assist.clone(), g.fuse.clone())).collect();
        assert_eq!(
            teams,
            vec![
                (Some(guid(LUX)), Some(guid(THRESH)), Some(guid(FUSE))),
                (Some(guid(LUX)), Some(guid(SETT)), Some(guid(FUSE))),
                (None, None, None),
            ]
        );
    }

    #[test]
    fn a_pick_during_a_game_changes_the_next_game_only() {
        let (_, games) = run(with(
            picked(training("t1")),
            vec![(0, start("g1")), (5, pick(Slot::LeftPoint, SETT)), (10, end("g1")), (20, start("g2")), (30, end("g2"))],
        ));
        assert_eq!(games[0].point, Some(guid(LUX)));
        assert_eq!(games[1].point, Some(guid(SETT)));
    }

    #[test]
    fn a_second_game_start_replaces_the_open_one() {
        let (_, games) =
            run(with(picked(training("t1")), vec![(0, start("g1")), (20, start("g2")), (60, end("g1"))]));
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].game.clone(), games[0].started_at, games[0].wall_ms), (gid("g2"), LogTime(20_000), 40_000));
    }

    #[test]
    fn active_is_never_negative() {
        // A pause carried over a restarted game (as the earlier prototype keeps it) can be longer than the new game.
        let (_, games) =
            run(with(picked(training("t1")), vec![(0, start("g1")), (5, pause()), (50, start("g2")), (60, end("g2"))]));
        assert_eq!(games[0].wall_ms, 10_000);
        assert_eq!(games[0].active_ms, 0);
    }

    #[test]
    fn an_end_with_no_game_open_is_ignored() {
        let (_, games) = run(with(picked(training("t1")), vec![(10, end("g1"))]));
        assert!(games.is_empty());
    }

    // ---- cabinet training (an online series) ----

    fn cabinet_game(id: &str, from: i64) -> Vec<(i64, LogEventKind)> {
        vec![
            (from, start(id)),
            (from + 10, pause()),
            (from + 20, unpause()),
            (from + 60, end(id)),
            (from + 61, LogEventKind::PhaseChanged(Phase::PostMatch)),
            (from + 62, bot()),
            (from + 63, bot()),
        ]
    }

    #[test]
    fn cabinet_training_counts() {
        let mut events = picked(online("o1"));
        for (i, id) in ["c1", "c2", "c3"].into_iter().enumerate() {
            events.extend(cabinet_game(id, 100 * i as i64));
        }
        events.push((300, idle()));
        let (state, games) = run(events);
        let got: Vec<_> = games.iter().map(|g| (g.game.0.as_str(), g.wall_ms, g.active_ms, g.ended_at)).collect();
        assert_eq!(
            got,
            vec![("c1", 60_000, 50_000, LogTime(60_000)), ("c2", 60_000, 50_000, LogTime(160_000)), ("c3", 60_000, 50_000, LogTime(260_000))]
        );
        assert!(games.iter().all(|g| g.series == sid("o1") && g.point == Some(guid(LUX))));
        assert_eq!(state, LabState::default());
    }

    #[test]
    fn an_online_game_is_held_until_the_bot_line() {
        // The end alone gives nothing; the bot line releases the held game.
        let (state, games) = run(with(picked(online("o1")), vec![(0, start("c1")), (60, end("c1"))]));
        assert!(games.is_empty());
        let (_, games) = step(state, LabInput::Line(&bot()), LogTime(61_000));
        assert_eq!(games.map(|g| (g.game, g.ended_at)), Some((gid("c1"), LogTime(60_000))));

        // A game start, a series start or a rotation before any bot line drops the held game (Idle: the
        // `lab_*_after_idle` tests).
        for next in [Some(start("c2")), Some(online("o2")), Some(training("t2")), None] {
            let mut events: Vec<(i64, Option<LogEventKind>)> =
                picked(online("o1")).into_iter().map(|(t, k)| (t, Some(k))).collect();
            events.extend([(0, Some(start("c1"))), (60, Some(end("c1"))), (61, next.clone()), (62, Some(bot())), (70, Some(end("c2")))]);
            let (_, games) = run_from(LabState::default(), events);
            assert!(!games.iter().any(|g| g.game == gid("c1")), "{next:?}: {games:?}");
        }
    }

    #[test]
    fn a_real_online_set_is_never_lab_time() {
        let mut events = picked(online("o1"));
        for (i, id) in ["r1", "r2", "r3"].into_iter().enumerate() {
            let from = 100 * i as i64;
            events.extend([(from, start(id)), (from + 60, end(id)), (from + 61, LogEventKind::PhaseChanged(Phase::PostMatch))]);
        }
        // In the real order: Idle, then the notice a few seconds later. A real set writes no bot line; one
        // that came after the notice would not be this series'.
        events.extend([(300, idle()), (301, LogEventKind::SeriesEndedNotice), (302, bot()), (303, bot())]);
        let (state, games) = run(events);
        assert!(games.is_empty(), "{games:?}");
        assert_eq!(state, LabState::default());
    }

    #[test]
    fn a_bot_line_before_any_online_game_ended_changes_nothing() {
        // Offline training writes its bot lines just after its own Idle; a new online series can start inside that gap.
        let (_, games) = run(with(
            picked(online("o1")),
            vec![(-1, bot()), (0, start("r1")), (60, end("r1")), (70, start("r2")), (130, end("r2")), (131, idle())],
        ));
        assert!(games.is_empty());
    }

    #[test]
    fn once_practice_later_games_count_at_their_end() {
        let mut events = picked(online("o1"));
        events.extend(cabinet_game("c1", 0));
        events.extend([(100, start("c2")), (160, end("c2"))]);
        let (state, games) = run(events);
        assert_eq!(games.iter().map(|g| g.game.0.as_str()).collect::<Vec<_>>(), vec!["c1", "c2"]);
        // its own bot lines emit nothing twice
        let (state, again) = step(state, LabInput::Line(&bot()), LogTime(161_000));
        assert_eq!(again, None);
        let (_, again) = step(state, LabInput::Line(&bot()), LogTime(162_000));
        assert_eq!(again, None);
    }

    #[test]
    fn an_online_end_after_idle_is_dropped_unless_practice() {
        // A real set closed mid-game: the late end is not lab time.
        let (state, games) = run(with(picked(online("o1")), vec![(0, start("r1")), (50, idle()), (60, end("r1")), (61, bot())]));
        assert!(games.is_empty());
        assert_eq!(state, LabState::default());
        // Cabinet training already shown as practice: the late end counts.
        let mut events = picked(online("o1"));
        events.extend(cabinet_game("c1", 0));
        events.extend([(100, start("c2")), (150, idle()), (160, end("c2"))]);
        let (state, games) = run(events);
        assert_eq!(games.len(), 2);
        assert_eq!(state, LabState::default());
    }

    #[test]
    fn an_online_end_must_name_the_open_game() {
        let (_, games) = run(with(picked(online("o1")), vec![(0, start("c1")), (60, end("c9")), (61, bot()), (70, end("c1"))]));
        assert!(games.is_empty(), "the series machine saw no game end before the bot line: {games:?}");
        let (_, games) = run(with(picked(training("t1")), vec![(0, start("g1")), (60, end("g9"))]));
        assert_eq!(games.len(), 1, "offline, any end closes the open game");
    }

    #[test]
    fn a_closing_session_waits_only_for_its_game_end() {
        // Idle during a game, then a bot line: the series machine has no series, so this is no practice.
        let (state, games) = run(with(
            picked(online("o1")),
            vec![(0, start("r1")), (60, end("r1")), (70, start("r2")), (80, idle()), (81, bot()), (90, online("o1")), (100, start("r3")), (160, end("r3")), (161, bot())],
        ));
        assert_eq!(games.iter().map(|g| g.game.0.as_str()).collect::<Vec<_>>(), vec!["r3"], "only r3, released by its own bot line");
        assert_ne!(state, LabState::default());
        // A game start while closing ends the session with no game.
        let (state, games) =
            run(with(picked(training("t1")), vec![(0, start("g1")), (50, idle()), (55, start("g2")), (60, end("g2"))]));
        assert!(games.is_empty());
        assert_eq!(state, LabState::default());
        // Pauses still count while closing.
        let (_, games) = run(with(
            picked(training("t1")),
            vec![(0, start("g1")), (50, idle()), (51, pause()), (52, idle()), (55, unpause()), (60, end("g1"))],
        ));
        assert_eq!(games[0].active_ms, 56_000);
    }

    #[test]
    fn lab_bot_after_idle_releases_the_held_game() {
        // One game of cabinet training quit without a reset: end, Idle, then the bot pair.
        let (state, games) = run(with(picked(online("o1")), vec![(0, start("c1")), (10, pause()), (20, unpause()), (60, end("c1")), (61, idle()), (61, idle()), (62, bot()), (63, bot())]));
        assert_eq!(games.iter().map(|g| (g.game.0.as_str(), g.active_ms)).collect::<Vec<_>>(), vec![("c1", 50_000)]);
        assert_eq!(state, LabState::default());
    }

    #[test]
    fn lab_other_after_idle_drops_the_held_game() {
        for next in [LogEventKind::SeriesEndedNotice, LogEventKind::ConnectionClosed, start("c2")] {
            let (state, games) = run(with(picked(online("o1")), vec![(0, start("c1")), (60, end("c1")), (61, idle()), (62, next.clone()), (63, bot())]));
            assert!(games.is_empty(), "{next:?}: {games:?}");
            assert_eq!(state, LabState::default(), "{next:?}");
        }
        // A new series right after is opened as usual.
        let (state, games) = run(with(picked(online("o1")), vec![(0, start("c1")), (60, end("c1")), (61, idle()), (62, training("t2"))]));
        assert!(games.is_empty());
        assert_eq!(state_label(&state), "Training, no game open");
    }

    #[test]
    fn a_cabinet_player_on_the_right_keeps_his_team() {
        // Online logs carry the local player's picks only, on whichever side they sit.
        let mut events = vec![
            (-5, online("o1")),
            (-4, pick(Slot::RightPoint, SETT)),
            (-3, pick(Slot::RightAssist, LUX)),
            (-2, fuse(Slot::RightPoint, FUSE)),
        ];
        events.extend(cabinet_game("c1", 0));
        let (_, games) = run(events);
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].point.clone(), games[0].assist.clone(), games[0].fuse.clone()), (Some(guid(SETT)), Some(guid(LUX)), Some(guid(FUSE))));
        // A fuse picked for the left dummy, with no left champions, still leaves the right side as the team.
        let mut events = vec![
            (-5, online("o3")),
            (-4, fuse(Slot::LeftPoint, 8)),
            (-3, pick(Slot::RightPoint, LUX)),
            (-2, pick(Slot::RightAssist, THRESH)),
            (-1, fuse(Slot::RightPoint, FUSE)),
        ];
        events.extend(cabinet_game("c3", 0));
        let (_, games) = run(events);
        assert_eq!((games[0].point.clone(), games[0].assist.clone(), games[0].fuse.clone()), (Some(guid(LUX)), Some(guid(THRESH)), Some(guid(FUSE))), "lab-right-side-left-fuse");
        // With picks on both sides the left ones are the team, as offline.
        let mut events = vec![(-6, online("o2")), (-5, pick(Slot::LeftPoint, THRESH)), (-4, pick(Slot::RightPoint, SETT))];
        events.extend(cabinet_game("c2", 0));
        let (_, games) = run(events);
        assert_eq!(games[0].point, Some(guid(THRESH)));
    }

    #[test]
    fn the_notice_does_not_close_an_online_session() {
        let mut events = picked(online("o1"));
        events.extend([(0, start("c1")), (60, end("c1")), (61, LogEventKind::SeriesEndedNotice), (62, bot())]);
        let (_, games) = run(events);
        assert_eq!(games.len(), 1);
    }

    // ---- the generated table ----

    fn state_samples() -> Vec<(&'static str, LabState)> {
        let at = |events: Vec<(i64, LogEventKind)>| run(events).0;
        vec![
            ("No session", LabState::default()),
            ("Training, no game open", at(picked(training("t1")))),
            ("Training, game open", at(with(picked(training("t1")), vec![(0, start("g1"))]))),
            ("Training, game open and paused", at(with(picked(training("t1")), vec![(0, start("g1")), (10, pause())]))),
            ("Training, closing (Idle came during the game)", at(with(picked(training("t1")), vec![(0, start("g1")), (10, idle())]))),
            ("Online, no game ended yet", at(picked(online("o1")))),
            ("Online, game open", at(with(picked(online("o1")), vec![(0, start("c1"))]))),
            ("Online, game held (ended, no bot line yet)", at(with(picked(online("o1")), vec![(0, start("c1")), (60, end("c1"))]))),
            ("Online, game held, after close (Idle came after the end)", at(with(picked(online("o1")), vec![(0, start("c1")), (60, end("c1")), (61, idle())]))),
            ("Online practice, game open", at(with(with(picked(online("o1")), cabinet_game("c1", 0)), vec![(100, start("c2"))]))),
        ]
    }

    fn input_samples() -> Vec<(&'static str, Option<LogEventKind>)> {
        vec![
            ("SeriesStarted(Training)", Some(training("t9"))),
            ("SeriesStarted(Online)", Some(online("o9"))),
            ("SeriesStarted(Spectated, Bots, Replay)", Some(LogEventKind::SeriesStarted { kind: SeriesKind::Spectated, series: sid("s9") })),
            ("ChampionSelected(LeftPoint or LeftAssist)", Some(pick(Slot::LeftPoint, SETT))),
            ("ModifierSelected(LeftPoint)", Some(fuse(Slot::LeftPoint, 8))),
            ("GameStarted", Some(start("g9"))),
            ("PauseChanged(PAUSE)", Some(pause())),
            ("PauseChanged(UNPAUSE)", Some(unpause())),
            ("GameEnded", Some(end("g9"))),
            ("BotController", Some(bot())),
            ("PhaseChanged(Idle)", Some(idle())),
            ("SeriesEndedNotice", Some(LogEventKind::SeriesEndedNotice)),
            ("Rotated", None),
        ]
    }

    fn state_label(state: &LabState) -> String {
        let Some(s) = &state.session else { return "No session".to_string() };
        let mut label = if s.online {
            if s.practice { "Online practice".to_string() } else { "Online".to_string() }
        } else {
            "Training".to_string()
        };
        match (&s.open, &s.held) {
            (Some(_), _) => label.push_str(", game open"),
            (None, Some(_)) => label.push_str(", game held"),
            (None, None) => label.push_str(", no game open"),
        }
        if s.paused_at.is_some() {
            label.push_str(", paused");
        }
        if s.closing {
            label.push_str(", closing");
        }
        if s.after_close {
            label.push_str(", after close");
        }
        label
    }

    const LEGEND: &str = "\
States: no session; a training session (offline `DA_LionTrainingRuleset`); an online session, which is
cabinet training only once a bot-controller line follows one of its ended games (`Online practice`).
Other series kinds (spectated, bots, replays) open no session.

Outputs: `LabGame` is one finished training game with its wall and active time (wall minus pauses).

Rules (the reference timings the tests hold):

- Picks are the `LeftPoint` and `LeftAssist` champions and the `LeftPoint` fuse; they carry over inside a
  series and reset with a new one. A game takes a copy of them when it starts. Online (cabinet training), when
  the left side has no picks the right side's are the team: online logs carry the local player's picks only.
- A pause counts only while a game is open. A second PAUSE restarts the pause; an UNPAUSE with no PAUSE
  counts nothing; a pause still open at the game's end is closed there. Active time is never below zero.
- Offline, a game's end closes the open game whatever its id; online, it must name the open game (as the
  series machine requires). A second start replaces the open game.
- Idle with no game open ends the session (not the `Series ended` notice, which can arrive late). With a game
  open, that game's end still counts and then ends the session.
- A new series or a rotation drops an open game.

Cabinet training: an online game's end is held; the bot line that follows releases it, and from then on
the series' games count at their end. A game start, a new series or a rotation before any bot line drops
the held game, so a real online set never yields lab time. Idle with a game held waits one event: a bot line
as the very next event releases it (training quit after one game writes it ~140 ms after Idle); a repeated
Idle keeps it waiting; anything else drops it and is handled as with no session.
";

    fn render_table() -> String {
        let mut out = String::new();
        out.push_str("# Lab machine: transition table\n\n");
        out.push_str(
            "Generated from `crates/core/src/machine/lab.rs` by the `transition_table_matches_docs` test. \
             Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.\n\n",
        );
        out.push_str(LEGEND);
        for (name, state) in state_samples() {
            out.push_str(&format!("\n## {name}\n\n| Input | Next state | Output |\n|---|---|---|\n"));
            for (input_name, input) in input_samples() {
                let at = LogTime(100_000);
                let (next, game) = match &input {
                    Some(k) => step(state.clone(), LabInput::Line(k), at),
                    None => step(state.clone(), LabInput::Rotated, at),
                };
                let output = match game {
                    Some(g) => format!("LabGame({})", g.game.0),
                    None => "(none)".to_string(),
                };
                out.push_str(&format!("| {input_name} | {} | {output} |\n", state_label(&next)));
            }
        }
        out
    }

    #[test]
    fn transition_table_matches_docs() {
        let rendered = render_table();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/machines/lab.md");
        if std::env::var("UPDATE_TABLES").as_deref() == Ok("1") {
            std::fs::write(&path, &rendered).unwrap();
            return;
        }
        let on_disk = std::fs::read_to_string(&path)
            .expect("docs/machines/lab.md is missing: regenerate it (see the command in its first lines)")
            .replace("\r\n", "\n");
        assert_eq!(on_disk, rendered, "docs/machines/lab.md is stale: regenerate it (see the command in its first lines)");
    }

    #[test]
    fn the_sample_states_have_the_labels_they_claim() {
        for (name, state) in state_samples() {
            let label = state_label(&state);
            let first_word = name.split(',').next().unwrap();
            assert!(label.starts_with(first_word), "{name} -> {label}");
        }
    }
}
