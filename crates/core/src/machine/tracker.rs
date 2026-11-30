//! Tracker: wires the series machine to the set machine, runs the lab machine beside them, and stamps
//! every outgoing story with a time.

use serde::Serialize;

use crate::ids::{GameId, LogTime, SeriesId};
use crate::log::{GameResult, LogEvent};
use crate::machine::lab::{self, LabGame, LabInput, LabState};
use crate::machine::series::{self, Picks, SeriesEffect, SeriesInput, SeriesState};
use crate::machine::set::{self, is_online, ClosedSet, SetEffect, SetState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Story {
    pub at: LogTime,
    pub kind: StoryKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum StoryKind {
    GameStarted { series: SeriesId, game: GameId, index: u32, picks: Picks },
    GameEnded { series: SeriesId, game: GameId, result: GameResult },
    FetchWanted { game: GameId },
    SetClosed(ClosedSet),
    SetAbandoned { series: SeriesId },
    /// The set turned out to be cabinet training: remove it and cancel its fetches.
    SetDropped { series: SeriesId, games: Vec<GameId> },
    Anomaly { machine: &'static str, state: &'static str, input: String },
    /// One finished training game (offline training or cabinet training). The story's `at` is the game's end.
    LabGame(LabGame),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracker {
    series: SeriesState,
    set: SetState,
    lab: LabState,
}

impl Default for Tracker {
    fn default() -> Self {
        Tracker { series: SeriesState::None, set: SetState::NoSet, lab: LabState::default() }
    }
}

/// The story that mirrors a series effect itself, if the tracker forwards it.
fn series_story(effect: &SeriesEffect) -> Option<StoryKind> {
    match effect {
        SeriesEffect::GameStarted { series, kind, game, index, picks } if is_online(kind) => {
            Some(StoryKind::GameStarted {
                series: series.clone(),
                game: game.clone(),
                index: *index,
                picks: picks.clone(),
            })
        }
        SeriesEffect::GameEnded { series, kind, game, result } if is_online(kind) => {
            Some(StoryKind::GameEnded { series: series.clone(), game: game.clone(), result: result.clone() })
        }
        SeriesEffect::Anomaly { state, input } => {
            Some(StoryKind::Anomaly { machine: "series", state, input: input.clone() })
        }
        SeriesEffect::GameStarted { .. }
        | SeriesEffect::GameEnded { .. }
        | SeriesEffect::Opened { .. }
        | SeriesEffect::OptionsChanged { .. }
        | SeriesEffect::BecamePractice { .. }
        | SeriesEffect::PracticeAfterClose { .. }
        | SeriesEffect::Closed { .. } => None,
    }
}

fn set_story(effect: SetEffect) -> StoryKind {
    match effect {
        SetEffect::FetchWanted { game } => StoryKind::FetchWanted { game },
        SetEffect::SetClosed(closed) => StoryKind::SetClosed(closed),
        SetEffect::SetAbandoned { series } => StoryKind::SetAbandoned { series },
        SetEffect::SetDropped { series, games } => StoryKind::SetDropped { series, games },
        SetEffect::Anomaly { state, input } => StoryKind::Anomaly { machine: "set", state, input },
    }
}

impl Tracker {
    pub fn new() -> Self {
        Tracker::default()
    }

    pub fn feed(self, event: LogEvent) -> (Self, Vec<Story>) {
        let Tracker { series, set, lab } = self;
        let lab_waited = lab.waits_after_close();
        let (lab, lab_game) = lab::step(lab, LabInput::Line(&event.kind), event.at);
        Tracker { series, set, lab }.run(SeriesInput::Line(event.kind), event.at, lab_game, lab_waited)
    }

    pub fn rotated(self, at: LogTime) -> (Self, Vec<Story>) {
        let Tracker { series, set, lab } = self;
        let (lab, lab_game) = lab::step(lab, LabInput::Rotated, at);
        Tracker { series, set, lab }.run(SeriesInput::Rotated, at, lab_game, false)
    }

    /// `lab_waited`: the lab machine was waiting after a close when this event came.
    fn run(self, input: SeriesInput, at: LogTime, lab_game: Option<LabGame>, lab_waited: bool) -> (Self, Vec<Story>) {
        let (series_state, mut series_effects) = series::step(self.series, input);
        // A bot line right after a close is practice only when both machines were waiting for it: otherwise
        // (only on repeated lines) the close stands and its game is no lab time.
        let late_practice = series_effects.iter().any(|e| matches!(e, SeriesEffect::PracticeAfterClose { .. }));
        let lab_released = lab_waited && lab_game.is_some();
        let lab_game = if lab_waited && !late_practice { None } else { lab_game };
        if late_practice && !lab_released {
            series_effects.retain(|e| !matches!(e, SeriesEffect::PracticeAfterClose { .. }));
        }
        let mut set_state = self.set;
        let mut stories = Vec::new();
        for effect in series_effects {
            if let Some(kind) = series_story(&effect) {
                stories.push(Story { at, kind });
            }
            let (next, set_effects) = set::step(set_state, &effect);
            set_state = next;
            stories.extend(set_effects.into_iter().map(|e| Story { at, kind: set_story(e) }));
        }
        if let Some(game) = lab_game {
            stories.push(Story { at: game.ended_at, kind: StoryKind::LabGame(game) });
        }
        (Tracker { series: series_state, set: set_state, lab: self.lab }, stories)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Guid;
    use crate::log::{LogEventKind, Phase, Ruleset, RunbackChoice, SeriesKind, Slot};
    use crate::machine::set::{SetEnd, SetGame};

    fn sid(s: &str) -> SeriesId {
        SeriesId(s.to_string())
    }
    fn gid(s: &str) -> GameId {
        GameId(s.to_string())
    }
    fn champ(n: u8) -> Guid {
        Guid::parse(&format!("{n:032x}")).unwrap()
    }
    fn picks() -> Picks {
        let mut p = Picks::default();
        p.champions.insert(Slot::LeftPoint, champ(1));
        p
    }

    /// Feeds events with increasing times (1000, 2000, ...). Returns the tracker and, per event, its stories.
    fn feed_all(kinds: Vec<LogEventKind>) -> (Tracker, Vec<Story>) {
        let mut tracker = Tracker::new();
        let mut all = Vec::new();
        for (i, kind) in kinds.into_iter().enumerate() {
            let at = LogTime(1000 * (i as i64 + 1));
            let (next, stories) = tracker.feed(LogEvent { at, kind });
            tracker = next;
            for s in &stories {
                // A lab story carries its game's end instead (a held cabinet game is released later).
                if !matches!(s.kind, StoryKind::LabGame(_)) {
                    assert_eq!(s.at, at, "every story carries its event's time");
                }
            }
            all.extend(stories);
        }
        (tracker, all)
    }

    fn started(kind: SeriesKind) -> LogEventKind {
        LogEventKind::SeriesStarted { kind, series: sid("s1") }
    }
    fn phase(p: Phase) -> LogEventKind {
        LogEventKind::PhaseChanged(p)
    }
    fn game_started(id: &str) -> LogEventKind {
        LogEventKind::GameStarted { game: gid(id) }
    }
    fn game_ended(id: &str, result: GameResult) -> LogEventKind {
        LogEventKind::GameEnded { game: gid(id), result }
    }
    fn kinds_of(stories: &[Story]) -> Vec<StoryKind> {
        stories.iter().map(|s| s.kind.clone()).collect()
    }

    #[test]
    fn a_set_with_a_swap_and_a_disconnect() {
        let (_, stories) = feed_all(vec![
            started(SeriesKind::Online),
            phase(Phase::Pregame),
            LogEventKind::ChampionSelected { slot: Slot::LeftPoint, champion: champ(1) },
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::Complete),
            phase(Phase::PostMatch),
            LogEventKind::RunbackSelected { slot: Slot::LeftPoint, choice: RunbackChoice::Accepted },
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g2"),
            game_ended("g2", GameResult::Disconnect),
            phase(Phase::Idle),
        ]);
        let kinds = kinds_of(&stories);
        let closed = match kinds.last() {
            Some(StoryKind::SetClosed(c)) => c.clone(),
            other => panic!("expected SetClosed last, got {other:?}"),
        };
        assert_eq!(closed.series, sid("s1"));
        assert_eq!(closed.end, SetEnd::MidGame);
        assert_eq!(closed.games.len(), 2);
        assert!(!closed.games[0].options_changed_before);
        assert!(closed.games[1].options_changed_before);
        let games: Vec<SetGame> = closed.games.clone();
        assert_eq!(
            kinds,
            vec![
                StoryKind::GameStarted { series: sid("s1"), game: gid("g1"), index: 1, picks: picks() },
                StoryKind::GameEnded { series: sid("s1"), game: gid("g1"), result: GameResult::Complete },
                StoryKind::FetchWanted { game: gid("g1") },
                StoryKind::GameStarted { series: sid("s1"), game: gid("g2"), index: 2, picks: picks() },
                StoryKind::GameEnded { series: sid("s1"), game: gid("g2"), result: GameResult::Disconnect },
                StoryKind::FetchWanted { game: gid("g2") },
                StoryKind::SetClosed(ClosedSet { series: sid("s1"), end: SetEnd::MidGame, games }),
            ]
        );
        // Stories carry the time of the event that caused them: g1 started on the 5th event.
        assert_eq!(stories[0].at, LogTime(5000));
        assert_eq!(stories[1].at, LogTime(6000));
        assert_eq!(stories[2].at, LogTime(6000));
        assert_eq!(stories[6].at, LogTime(13000));
    }

    #[test]
    fn replaying_a_block_with_a_character_select_hop_marks_only_the_right_game() {
        let accepted = LogEventKind::RunbackSelected { slot: Slot::LeftPoint, choice: RunbackChoice::Accepted };
        let rejected = LogEventKind::RunbackSelected { slot: Slot::LeftPoint, choice: RunbackChoice::Rejected };
        let (_, stories) = feed_all(vec![
            started(SeriesKind::Online),
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::Complete),
            phase(Phase::PostMatch),
            accepted.clone(),
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g2"),
            // the same block again, delivered a second time
            phase(Phase::PostMatch),
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g2"),
            game_ended("g2", GameResult::Complete),
            phase(Phase::PostMatch),
            accepted,
            phase(Phase::InGame),
            game_started("g3"),
            game_ended("g3", GameResult::Complete),
            phase(Phase::PostMatch),
            rejected,
            phase(Phase::Idle),
        ]);
        let closed = match stories.last().map(|s| &s.kind) {
            Some(StoryKind::SetClosed(c)) => c.clone(),
            other => panic!("expected SetClosed last, got {other:?}"),
        };
        assert_eq!(closed.games.len(), 3);
        let flags: Vec<bool> = closed.games.iter().map(|g| g.options_changed_before).collect();
        assert_eq!(flags, vec![false, true, false]);
        let g2_starts = stories
            .iter()
            .filter(|s| matches!(&s.kind, StoryKind::GameStarted { game, .. } if *game == gid("g2")))
            .count();
        assert_eq!(g2_starts, 1);
        assert!(!stories.iter().any(|s| matches!(s.kind, StoryKind::Anomaly { .. })));
    }

    #[test]
    fn a_training_game_tells_one_lab_story() {
        let (tracker, stories) = feed_all(vec![
            started(SeriesKind::Offline(Ruleset::Training)),
            LogEventKind::ChampionSelected { slot: Slot::LeftPoint, champion: champ(1) },
            phase(Phase::InGame),
            game_started("g1"),
            LogEventKind::PauseChanged { paused: true },
            LogEventKind::PauseChanged { paused: false },
            game_ended("g1", GameResult::EndRequested),
            phase(Phase::Idle),
        ]);
        assert_eq!(
            stories,
            vec![Story {
                at: LogTime(7000),
                kind: StoryKind::LabGame(LabGame {
                    series: sid("s1"),
                    game: gid("g1"),
                    started_at: LogTime(4000),
                    ended_at: LogTime(7000),
                    wall_ms: 3000,
                    active_ms: 2000,
                    point: Some(champ(1)),
                    assist: None,
                    fuse: None,
                }),
            }]
        );
        assert_eq!(tracker, Tracker::new());
    }

    #[test]
    fn a_held_cabinet_game_is_stamped_with_its_end() {
        let (_, stories) = feed_all(vec![
            started(SeriesKind::Online),
            game_started("g1"),
            game_ended("g1", GameResult::EndRequested),
            LogEventKind::BotController,
        ]);
        let lab: Vec<&Story> = stories.iter().filter(|s| matches!(s.kind, StoryKind::LabGame(_))).collect();
        assert_eq!(lab.len(), 1);
        assert_eq!(lab[0].at, LogTime(3000));
    }

    #[test]
    fn training_and_spectated_series_produce_no_set_stories() {
        for kind in [SeriesKind::Offline(Ruleset::Training), SeriesKind::Spectated, SeriesKind::Bots] {
            let training = kind == SeriesKind::Offline(Ruleset::Training);
            let (tracker, stories) = feed_all(vec![
                started(kind),
                phase(Phase::Pregame),
                phase(Phase::InGame),
                game_started("g1"),
                game_ended("g1", GameResult::Complete),
                phase(Phase::PostMatch),
                phase(Phase::Pregame),
                phase(Phase::InGame),
                game_started("g2"),
                game_ended("g2", GameResult::Disconnect),
                phase(Phase::Idle),
            ]);
            let lab = stories.iter().filter(|s| matches!(s.kind, StoryKind::LabGame(_))).count();
            assert_eq!(lab, if training { 2 } else { 0 });
            assert_eq!(lab, stories.len(), "no other story: {stories:?}");
            assert_eq!(tracker, Tracker::new());
        }
    }

    const BOT_LINES: [&str; 10] = [
        "[2026.11.21-04.50.29:937][163]LogLionSeriesManager: starting new online series from ruleset 995111AD-4CE3-75C2-D553-80A15603A6C1",
        "[2026.11.21-04.50.33:470][375]LogLionSeriesManager: Started series for ruleset 995111AD-4CE3-75C2-D553-80A15603A6C1.  Waiting for RMS notification containing connect info.",
        "[2026.11.21-04.50.33:701][389]LogLionSeriesManager: creating series object for online series (ruleset:DA_LionBotChallengeRuleset series:66666666-7777-4888-8999-aaaaaaaaaaaa)",
        "[2026.11.21-04.50.39:436][733]LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]",
        "[2026.11.21-04.50.42:604][916]LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::LeftPoint, champion: E2B4108F7FF94AF19EEB337BAC08B922]",
        "[2026.11.21-04.50.43:178][948]LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::LeftAssist, champion: 311B672550B8468BB40E9A33F25323AF]",
        "[2026.11.21-04.50.43:994][996]LogLionSeriesManager: Processing PlayerSelectedModifier [slot: ELionPregameSlot::LeftPoint, modifier: 1D04483F432F0B99F01CC6B5ABBFD4FD]",
        "[2026.11.21-04.50.44:124][  3]LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]",
        "[2026.11.21-04.50.54:485][558]LogLionSeriesManager: game started [game-id: 11111111-2222-4333-8444-555555555555]",
        "[2026.11.21-04.52.26:495][ 37]LogLionGameMode: Completed ProcessEndOfGame for 11111111-2222-4333-8444-555555555555: Result:ELionMegaPacketOutcomeResult::unhandled_tick_manager_shutdown",
    ];

    fn feed_lines(mut tracker: Tracker, lines: &[&str]) -> (Tracker, Vec<Story>) {
        let mut all = Vec::new();
        for line in lines {
            if let Some(event) = crate::log::parse_line(line) {
                let (next, stories) = tracker.feed(event);
                tracker = next;
                all.extend(stories);
            }
        }
        (tracker, all)
    }

    #[test]
    fn a_bot_match_makes_no_set_no_fetch_and_no_anomaly() {
        let (_, stories) = feed_lines(Tracker::new(), &BOT_LINES);
        assert_eq!(stories, Vec::<Story>::new());
    }

    #[test]
    fn a_bot_match_after_an_online_set_leaves_that_set_alone() {
        let (tracker, mut stories) = feed_all(vec![
            started(SeriesKind::Online),
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::Complete),
            phase(Phase::PostMatch),
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g2"),
            game_ended("g2", GameResult::Complete),
            phase(Phase::PostMatch),
            phase(Phase::Idle),
        ]);
        let (_, bot_stories) = feed_lines(tracker, &BOT_LINES);
        stories.extend(bot_stories);
        let closed: Vec<usize> = stories
            .iter()
            .filter_map(|s| if let StoryKind::SetClosed(c) = &s.kind { Some(c.games.len()) } else { None })
            .collect();
        assert_eq!(closed, vec![2]);
        assert!(!stories.iter().any(|s| matches!(s.kind, StoryKind::Anomaly { .. })));
    }

    /// Cabinet training in a private lobby, in the session's line shapes (ids made up, address masked
    /// like the fixtures): an ordinary online series whose every game is followed by the bot lines.
    fn cabinet_lines(first_result: &str) -> Vec<String> {
        let games = [
            ("0a0a0a0a-1111-4222-8333-444444444441", "18.52.10", "18.55.00", first_result),
            ("0a0a0a0a-1111-4222-8333-444444444442", "18.55.20", "18.58.40", "end_requested"),
            ("0a0a0a0a-1111-4222-8333-444444444443", "18.59.00", "19.03.10", "end_requested"),
        ];
        let mut v = vec![
            "[2026.11.21-18.51.30:100][  1]LogLionSeriesManager: starting new online series 5a5a5a5a-6b6b-4c7c-8d8d-9e9e9e9e9e9e from 203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]".to_string(),
            "[2026.11.21-18.51.31:200][  2]LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]".to_string(),
            "[2026.11.21-18.51.40:300][  3]LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::LeftPoint, champion: E2B4108F7FF94AF19EEB337BAC08B922]".to_string(),
            "[2026.11.21-18.51.41:400][  4]LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::LeftAssist, champion: 311B672550B8468BB40E9A33F25323AF]".to_string(),
            "[2026.11.21-18.51.50:500][  5]LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]".to_string(),
        ];
        for (id, start, end, result) in games {
            v.push(format!("[2026.11.21-{start}:000][ 10]LogLionSeriesManager: game started [game-id: {id}]"));
            v.push(format!("[2026.11.21-{start}:500][ 11]LogLionPauseManager: Pause state changed event: PAUSE [current-frame:10 target-frame:11 player-index:0 menu-tag:None]"));
            v.push(format!("[2026.11.21-{end}:000][ 12]LogLionGameMode: Completed ProcessEndOfGame for {id}: Result:ELionMegaPacketOutcomeResult::{result}"));
            v.push(format!("[2026.11.21-{end}:001][ 12]LogLionSeries: StartOnlineGame ELionSeriesState::PostMatch"));
            v.push(format!("[2026.11.21-{end}:100][ 13]LogLionGameMode: Destroy BotController"));
            v.push(format!("[2026.11.21-{end}:101][ 13]LogLionGameMode: Destroy MLBotController"));
        }
        v.push("[2026.11.21-19.03.30:000][ 20]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]".to_string());
        v
    }

    fn kinds_and_games(stories: &[Story]) -> Vec<String> {
        stories
            .iter()
            .map(|s| match &s.kind {
                StoryKind::GameStarted { game, .. } => format!("GameStarted {}", &game.0[game.0.len() - 1..]),
                StoryKind::GameEnded { game, .. } => format!("GameEnded {}", &game.0[game.0.len() - 1..]),
                StoryKind::FetchWanted { game } => format!("FetchWanted {}", &game.0[game.0.len() - 1..]),
                StoryKind::SetDropped { games, .. } => format!(
                    "SetDropped [{}]",
                    games.iter().map(|g| g.0[g.0.len() - 1..].to_string()).collect::<Vec<_>>().join(",")
                ),
                StoryKind::LabGame(g) => format!("LabGame {} {}", &g.game.0[g.game.0.len() - 1..], g.active_ms),
                other @ (StoryKind::SetClosed(_) | StoryKind::SetAbandoned { .. } | StoryKind::Anomaly { .. }) => {
                    format!("{other:?}")
                }
            })
            .collect()
    }

    #[test]
    fn cabinet_training_makes_no_set() {
        let lines = cabinet_lines("end_requested");
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (tracker, stories) = feed_lines(Tracker::new(), &refs);
        // The lines pause half a second into each game and never unpause: active is that half second.
        assert_eq!(
            kinds_and_games(&stories),
            vec!["GameStarted 1", "GameEnded 1", "SetDropped [1]", "LabGame 1 500", "LabGame 2 500", "LabGame 3 500"]
        );
        assert_eq!(tracker, Tracker::new());
    }

    /// Cabinet training quit after one game, no reset, in the session's line shapes (ids made up, address
    /// masked): the series goes Idle first and the bot lines come ~140 ms later.
    fn one_game_cabinet_quit_lines() -> Vec<String> {
        let id = "0a0a0a0a-1111-4222-8333-444444444441";
        vec![
            "[2026.11.30-00.27.47:584][510]LogLionSeriesManager: starting new online series 5a5a5a5a-6b6b-4c7c-8d8d-9e9e9e9e9e9e from 203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]".to_string(),
            "[2026.11.30-00.27.47:805][524]LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]".to_string(),
            "[2026.11.30-00.27.51:706][757]LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::LeftPoint, champion: 311B672550B8468BB40E9A33F25323AF]".to_string(),
            "[2026.11.30-00.28.06:872][664]LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]".to_string(),
            format!("[2026.11.30-00.28.15:934][151]LogLionSeriesManager: game started [game-id: {id}]"),
            "[2026.11.30-00.28.16:434][152]LogLionPauseManager: Pause state changed event: PAUSE [current-frame:10 target-frame:11 player-index:0 menu-tag:None]".to_string(),
            format!("[2026.11.30-00.29.40:397][186]LogLionGameMode: Completed ProcessEndOfGame for {id}: Result:ELionMegaPacketOutcomeResult::end_requested"),
            "[2026.11.30-00.29.40:400][186]LogLionSeries: series finished with incomplete outcome [outcome: ELionMegaPacketOutcomeResult::end_requested]".to_string(),
            "[2026.11.30-00.29.40:409][186]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]".to_string(),
            "[2026.11.30-00.29.40:547][187]LogLionGameMode: ALionGameManager::DestroyAllControllers. ManagedLocalPlayers: 0, LocalPlayers: 1".to_string(),
            "[2026.11.30-00.29.40:547][187]LogLionGameMode: Destroy BotController".to_string(),
            "[2026.11.30-00.29.40:548][187]LogLionGameMode: Destroy MLBotController".to_string(),
            "[2026.11.30-00.29.45:190][431]LogLionSeriesManager: Series ended, trimming allocator caches.".to_string(),
        ]
    }

    #[test]
    fn trk_one_game_cabinet_quit_is_dropped_and_counts_as_lab_time() {
        let lines = one_game_cabinet_quit_lines();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (tracker, stories) = feed_lines(Tracker::new(), &refs);
        let got = kinds_and_games(&stories);
        assert!(got[2].starts_with("SetClosed("), "{got:?}");
        assert_eq!(
            [&got[..2], &got[3..]].concat(),
            vec!["GameStarted 1", "GameEnded 1", "SetDropped [1]", "LabGame 1 500"]
        );
        assert_eq!(tracker, Tracker::new());
    }

    fn late_bot_outcome(stories: &[Story]) -> (bool, bool, bool) {
        let closed = stories.iter().any(|s| matches!(s.kind, StoryKind::SetClosed(_)));
        let dropped = stories.iter().any(|s| matches!(s.kind, StoryKind::SetDropped { .. }));
        let lab = stories.iter().any(|s| matches!(s.kind, StoryKind::LabGame(_)));
        (closed, dropped, lab)
    }

    #[test]
    fn trk_late_bot_both_machines_must_agree_lab_waiting_alone_keeps_the_set() {
        // A repeated start makes the lab machine hold g1 at Idle while the series machine's last game (g2)
        // never ended: the series closes for good, so g1 must not also become lab time.
        let (_, stories) = feed_all(vec![
            started(SeriesKind::Online),
            phase(Phase::InGame),
            game_started("g1"),
            game_started("g2"),
            game_started("g1"),
            game_ended("g1", GameResult::EndRequested),
            phase(Phase::Idle),
            LogEventKind::BotController,
        ]);
        assert_eq!(late_bot_outcome(&stories), (true, false, false), "closed, not dropped, no lab: {stories:?}");
    }

    #[test]
    fn trk_late_bot_both_machines_must_agree_series_waiting_alone_keeps_the_set() {
        // The reverse: the series machine waits (its last game ended) while the lab machine has g1 open again.
        let (_, stories) = feed_all(vec![
            started(SeriesKind::Online),
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::EndRequested),
            game_started("g2"),
            game_ended("g2", GameResult::EndRequested),
            game_started("g1"),
            phase(Phase::Idle),
            LogEventKind::BotController,
        ]);
        assert_eq!(late_bot_outcome(&stories), (true, false, false), "closed, not dropped, no lab: {stories:?}");
    }

    #[test]
    fn a_late_training_bot_line_never_drops_the_next_real_set() {
        let (_, stories) = feed_all(vec![
            started(SeriesKind::Online),
            LogEventKind::BotController,
            LogEventKind::BotController,
            phase(Phase::Pregame),
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::Complete),
            phase(Phase::PostMatch),
            phase(Phase::Idle),
        ]);
        assert!(matches!(stories.last().map(|s| &s.kind), Some(StoryKind::SetClosed(c)) if c.games.len() == 1), "{stories:?}");
        assert!(!stories.iter().any(|s| matches!(s.kind, StoryKind::SetDropped { .. })));
    }

    #[test]
    fn a_practice_game_that_ends_complete() {
        let lines = cabinet_lines("complete");
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (_, stories) = feed_lines(Tracker::new(), &refs);
        assert_eq!(
            kinds_and_games(&stories),
            vec!["GameStarted 1", "GameEnded 1", "FetchWanted 1", "SetDropped [1]", "LabGame 1 500", "LabGame 2 500", "LabGame 3 500"]
        );
    }

    #[test]
    fn char_select_disconnect_is_abandoned() {
        let (_, stories) = feed_all(vec![started(SeriesKind::Online), phase(Phase::Pregame), phase(Phase::Idle)]);
        assert_eq!(
            stories,
            vec![Story { at: LogTime(3000), kind: StoryKind::SetAbandoned { series: sid("s1") } }]
        );
    }

    #[test]
    fn rotation_closes_an_open_set_as_interrupted() {
        let (tracker, stories) = feed_all(vec![
            started(SeriesKind::Online),
            phase(Phase::Pregame),
            LogEventKind::ChampionSelected { slot: Slot::LeftPoint, champion: champ(1) },
            phase(Phase::InGame),
            game_started("g1"),
            game_ended("g1", GameResult::Complete),
            phase(Phase::PostMatch),
        ]);
        assert_eq!(stories.len(), 3);
        let (tracker, rotated) = tracker.rotated(LogTime(99_000));
        assert_eq!(
            rotated,
            vec![Story {
                at: LogTime(99_000),
                kind: StoryKind::SetClosed(ClosedSet {
                    series: sid("s1"),
                    end: SetEnd::Interrupted,
                    games: vec![SetGame {
                        game: gid("g1"),
                        index: 1,
                        picks: picks(),
                        result: Some(GameResult::Complete),
                        options_changed_before: false,
                    }],
                }),
            }]
        );
        assert_eq!(tracker, Tracker::new());
    }

    #[test]
    fn series_anomalies_are_forwarded_with_the_machine_name() {
        let (_, stories) = feed_all(vec![game_started("g1")]);
        assert_eq!(
            stories,
            vec![Story {
                at: LogTime(1000),
                kind: StoryKind::Anomaly { machine: "series", state: "None", input: "GameStarted".to_string() },
            }]
        );
    }

    #[test]
    fn set_anomalies_are_forwarded_with_the_machine_name() {
        // A tracker whose set machine is out of step with its series machine: a bug we want to see.
        let mut tracker = Tracker::new();
        let (t, _) = tracker.feed(LogEvent { at: LogTime(1), kind: started(SeriesKind::Online) });
        tracker = t;
        tracker.set = SetState::NoSet;
        let (_, stories) = tracker.feed(LogEvent { at: LogTime(2), kind: game_started("g1") });
        assert_eq!(
            kinds_of(&stories),
            vec![
                StoryKind::GameStarted { series: sid("s1"), game: gid("g1"), index: 1, picks: Picks::default() },
                StoryKind::Anomaly { machine: "set", state: "NoSet", input: "GameStarted".to_string() },
            ]
        );
    }

    #[test]
    fn replaying_a_game_end_yields_one_fetch() {
        let (_, stories) = feed_all(vec![
            started(SeriesKind::Online),
            game_started("g1"),
            game_ended("g1", GameResult::Complete),
            game_ended("g1", GameResult::Complete),
        ]);
        let fetches = stories.iter().filter(|s| matches!(s.kind, StoryKind::FetchWanted { .. })).count();
        assert_eq!(fetches, 1);
    }

    #[test]
    fn a_game_started_event_fed_twice_yields_one_story() {
        let (_, stories) = feed_all(vec![started(SeriesKind::Online), game_started("g1"), game_started("g1")]);
        assert_eq!(
            kinds_of(&stories),
            vec![StoryKind::GameStarted { series: sid("s1"), game: gid("g1"), index: 1, picks: Picks::default() }]
        );
    }

    #[test]
    fn rotating_twice_yields_stories_only_the_first_time() {
        let (tracker, _) = feed_all(vec![started(SeriesKind::Online), game_started("g1")]);
        let (tracker, first) = tracker.rotated(LogTime(50_000));
        assert_eq!(first.len(), 1);
        let (_, second) = tracker.rotated(LogTime(60_000));
        assert!(second.is_empty());
    }

    #[test]
    fn a_second_idle_after_the_set_closed_yields_nothing() {
        let (tracker, stories) = feed_all(vec![
            started(SeriesKind::Online),
            phase(Phase::Pregame),
            game_started("g1"),
            game_ended("g1", GameResult::Complete),
            phase(Phase::PostMatch),
            phase(Phase::Idle),
        ]);
        assert!(matches!(stories.last().map(|s| &s.kind), Some(StoryKind::SetClosed(_))));
        let (_, again) = tracker.feed(LogEvent { at: LogTime(99_000), kind: phase(Phase::Idle) });
        assert!(again.is_empty());
    }
}
