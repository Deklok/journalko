//! Property tests: random event sequences never break the tracker's promises.

use std::collections::HashSet;

use journal_core::ids::{GameId, Guid, LogTime, SeriesId};
use journal_core::log::{
    GameResult, LogEvent, LogEventKind, Phase, Ruleset, RunbackChoice, SeriesKind, Slot,
};
use journal_core::machine::fetch::{
    new_job, step as fetch_step, FetchEffect, FetchInput, FetchState, Outcome, CLIENT_RECHECK_MS,
    MAX_REQUESTS,
};
use journal_core::machine::tracker::{Story, StoryKind, Tracker};
use proptest::prelude::*;

fn series_id() -> impl Strategy<Value = SeriesId> {
    (0..3u8).prop_map(|n| SeriesId(format!("series-{n}")))
}

fn game_id() -> impl Strategy<Value = GameId> {
    (0..4u8).prop_map(|n| GameId(format!("game-{n}")))
}

fn guid() -> impl Strategy<Value = Guid> {
    (1..4u8).prop_map(|n| Guid::parse(&format!("{n:032x}")).unwrap())
}

fn slot() -> impl Strategy<Value = Slot> {
    prop_oneof![
        Just(Slot::LeftPoint),
        Just(Slot::LeftAssist),
        Just(Slot::RightPoint),
        Just(Slot::RightAssist),
    ]
}

fn phase() -> impl Strategy<Value = Phase> {
    prop_oneof![Just(Phase::Idle), Just(Phase::Pregame), Just(Phase::InGame), Just(Phase::PostMatch)]
}

fn result() -> impl Strategy<Value = GameResult> {
    prop_oneof![
        Just(GameResult::Complete),
        Just(GameResult::Disconnect),
        Just(GameResult::EndRequested),
        Just(GameResult::SpectateCleanup),
        Just(GameResult::UnhandledTickManagerShutdown),
        Just(GameResult::GvsFailure),
        Just(GameResult::Other("odd".to_string())),
    ]
}

fn series_kind() -> impl Strategy<Value = SeriesKind> {
    prop_oneof![
        Just(SeriesKind::Online),
        Just(SeriesKind::Spectated),
        Just(SeriesKind::Bots),
        Just(SeriesKind::Offline(Ruleset::Training)),
        Just(SeriesKind::Offline(Ruleset::Replay)),
    ]
}

fn runback() -> impl Strategy<Value = RunbackChoice> {
    prop_oneof![
        Just(RunbackChoice::Accepted),
        Just(RunbackChoice::AcceptedChangeOptions),
        Just(RunbackChoice::Rejected),
    ]
}

fn kind() -> impl Strategy<Value = LogEventKind> {
    // The bot line is rare (one draw in about a hundred), so most sequences still reach a closed set.
    prop_oneof![
        10 => (series_kind(), series_id()).prop_map(|(kind, series)| LogEventKind::SeriesStarted { kind, series }),
        10 => phase().prop_map(LogEventKind::PhaseChanged),
        10 => game_id().prop_map(|game| LogEventKind::GameStarted { game }),
        10 => (game_id(), result()).prop_map(|(game, result)| LogEventKind::GameEnded { game, result }),
        10 => (slot(), guid()).prop_map(|(slot, champion)| LogEventKind::ChampionSelected { slot, champion }),
        10 => (slot(), guid()).prop_map(|(slot, modifier)| LogEventKind::ModifierSelected { slot, modifier }),
        10 => (slot(), runback()).prop_map(|(slot, choice)| LogEventKind::RunbackSelected { slot, choice }),
        10 => Just(LogEventKind::SeriesEndedNotice),
        10 => Just(LogEventKind::ConnectionClosed),
        10 => Just(LogEventKind::Unrecognized { line: "noise".to_string() }),
        10 => any::<bool>().prop_map(|paused| LogEventKind::PauseChanged { paused }),
        1 => Just(LogEventKind::BotController),
    ]
}

/// The game says a game id names one game of one series, and never reuses it. The strategy draws
/// from 4 game ids, so each one is made unique per series start (the Nth `SeriesStarted` in the
/// sequence): "game-1" in the first series is not "game-1" in the second.
fn scoped_to_series_starts(kinds: Vec<LogEventKind>) -> Vec<LogEventKind> {
    let mut starts = 0;
    let scope = |starts: u32, game: GameId| GameId(format!("s{starts}-{}", game.0));
    kinds
        .into_iter()
        .map(|kind| match kind {
            LogEventKind::SeriesStarted { .. } => {
                starts += 1;
                kind
            }
            LogEventKind::GameStarted { game } => LogEventKind::GameStarted { game: scope(starts, game) },
            LogEventKind::GameEnded { game, result } => {
                LogEventKind::GameEnded { game: scope(starts, game), result }
            }
            other @ (LogEventKind::PhaseChanged(_)
            | LogEventKind::ChampionSelected { .. }
            | LogEventKind::ModifierSelected { .. }
            | LogEventKind::RunbackSelected { .. }
            | LogEventKind::SeriesEndedNotice
            | LogEventKind::ConnectionClosed
            | LogEventKind::BotController
            | LogEventKind::PauseChanged { .. }
            | LogEventKind::Unrecognized { .. }) => other,
        })
        .collect()
}

/// The game names each series with a fresh random id, so one id never starts as two kinds. The strategy
/// draws from 3 ids: give every later start of an id the kind of its first start.
fn one_kind_per_series_id(kinds: Vec<LogEventKind>) -> Vec<LogEventKind> {
    let mut first: std::collections::HashMap<SeriesId, SeriesKind> = std::collections::HashMap::new();
    kinds
        .into_iter()
        .map(|kind| match kind {
            LogEventKind::SeriesStarted { kind, series } => {
                let kind = first.entry(series.clone()).or_insert(kind).clone();
                LogEventKind::SeriesStarted { kind, series }
            }
            other => other,
        })
        .collect()
}

fn events() -> impl Strategy<Value = Vec<LogEventKind>> {
    prop::collection::vec(kind(), 0..=200).prop_map(scoped_to_series_starts)
}

fn at(i: usize) -> LogTime {
    LogTime(1000 * (i as i64 + 1))
}

/// Feeds the events with increasing times; `copies` is how many times each event is fed in a row.
fn run_with(events: &[LogEventKind], copies: usize) -> Vec<Story> {
    let mut tracker = Tracker::new();
    let mut stories = Vec::new();
    for (i, kind) in events.iter().enumerate() {
        for _ in 0..copies {
            let (next, out) = tracker.feed(LogEvent { at: at(i), kind: kind.clone() });
            tracker = next;
            stories.extend(out);
        }
    }
    stories
}

/// How one set ended: its series, its games, and whether it was dropped (cabinet training).
struct SetEnding<'a> {
    series: &'a SeriesId,
    games: Vec<&'a GameId>,
    dropped: bool,
}

/// Each set's final ending, in order. A set closed just before its late bot line is then dropped: that
/// drop (same series, same games, the very next story) replaces the close.
fn set_endings(stories: &[Story]) -> Vec<SetEnding<'_>> {
    let mut endings: Vec<SetEnding> = Vec::new();
    let mut previous_was_close = false;
    for story in stories {
        let is_close = matches!(story.kind, StoryKind::SetClosed(_));
        match &story.kind {
            StoryKind::SetClosed(c) => {
                endings.push(SetEnding { series: &c.series, games: c.games.iter().map(|g| &g.game).collect(), dropped: false })
            }
            StoryKind::SetDropped { series, games } => {
                let games: Vec<&GameId> = games.iter().collect();
                if previous_was_close && endings.last().is_some_and(|e| e.series == series && e.games == games) {
                    endings.pop();
                }
                endings.push(SetEnding { series, games, dropped: true });
            }
            StoryKind::GameStarted { .. }
            | StoryKind::GameEnded { .. }
            | StoryKind::FetchWanted { .. }
            | StoryKind::SetAbandoned { .. }
            | StoryKind::LabGame(_)
            | StoryKind::Anomaly { .. } => {}
        }
        previous_was_close = is_close;
    }
    endings
}

fn run(events: Vec<LogEventKind>) -> Vec<Story> {
    run_with(&events, 1)
}

proptest! {
    #[test]
    fn never_panics(events in events()) {
        run(events);
    }

    #[test]
    fn fetch_wanted_at_most_once_per_game(events in events()) {
        let mut seen = HashSet::new();
        for story in run(events) {
            if let StoryKind::FetchWanted { game } = story.kind {
                prop_assert!(seen.insert(game.clone()), "{:?} fetched twice", game);
            }
        }
    }

    #[test]
    fn closed_sets_have_games(events in events()) {
        // SetAbandoned carries only a series id, so "no games" holds for it by construction; this
        // checks the closed side.
        for story in run(events) {
            if let StoryKind::SetClosed(c) = story.kind {
                prop_assert!(!c.games.is_empty(), "closed set {:?} has no games", c.series);
            }
        }
    }

    #[test]
    fn game_indexes_count_up_from_one(events in events()) {
        for story in run(events) {
            if let StoryKind::SetClosed(c) = story.kind {
                for (i, g) in c.games.iter().enumerate() {
                    prop_assert_eq!(g.index as usize, i + 1);
                }
            }
        }
    }

    #[test]
    fn feeding_every_event_twice_gives_the_same_stories(events in events()) {
        // An Anomaly is a count of lines the machine had no rule for, so a repeated unexpected line
        // is counted again by design. Everything else (the stories that change what the journal
        // holds) must be identical.
        let without_anomalies = |stories: Vec<Story>| -> Vec<Story> {
            stories.into_iter().filter(|s| !matches!(s.kind, StoryKind::Anomaly { .. })).collect()
        };
        prop_assert_eq!(without_anomalies(run_with(&events, 1)), without_anomalies(run_with(&events, 2)));
    }

    // Why there is no "replay a block and nothing changes" property.
    //
    // (a) The machines do not guarantee that an arbitrary re-delivered block changes nothing, even
    //     inside one series. Counterexamples found by such a property:
    // (b) 1. A game end delivered before its own start, then the block repeated:
    //        `SeriesStarted, GameEnded(g), GameStarted(g)` then `GameEnded(g), GameStarted(g)`
    //        again. The first end is an anomaly; the repeated end follows the start and counts as
    //        the real one. The real log never writes an end before its start.
    //     2. A block holding a character-select hop plus the end of the game after it, repeated:
    //        `PostMatch, Pregame, g2 start, g2 end`, twice, then g3 starts. The repeated hop sees
    //        g2 already ended, looks exactly like a real hop, and flags g3. Every line in this
    //        block is one the real game writes.
    // (c) The guarantee the project relies on instead is exactly-once delivery of every log line,
    //     a requirement on the watcher. A block that spans the end of a
    //     series is outside even the partial handling below.
    // (d) The repeats the machines DO handle are covered by deterministic tests:
    //     `replaying_a_block_with_a_character_select_hop_marks_only_the_right_game` (tracker.rs),
    //     `replaying_a_block_that_spans_two_games_changes_nothing` (series.rs), and the property
    //     `feeding_every_event_twice_gives_the_same_stories` above.

    #[test]
    fn no_game_is_both_in_a_set_and_lab_time(events in events()) {
        let events = one_kind_per_series_id(events);
        let mut tracker = Tracker::new();
        let mut stories = Vec::new();
        for (i, kind) in events.iter().enumerate() {
            let (next, out) = tracker.feed(LogEvent { at: at(i), kind: kind.clone() });
            tracker = next;
            stories.extend(out);
        }
        stories.extend(tracker.rotated(at(events.len())).1);
        let in_sets: HashSet<&GameId> =
            set_endings(&stories).into_iter().filter(|e| !e.dropped).flat_map(|e| e.games).collect();
        // A game id that starts again after its end can tell a second lab story: the journal keeps lab
        // games by id, so that is stored once (and the real log never reuses a game id).
        for story in &stories {
            if let StoryKind::LabGame(g) = &story.kind {
                prop_assert!(!in_sets.contains(&g.game), "{:?} is in a set and lab time", g.game);
                prop_assert!(g.active_ms >= 0 && g.active_ms <= g.wall_ms, "{:?}", g);
                prop_assert_eq!(story.at, g.ended_at);
            }
        }
    }

    #[test]
    fn every_set_ends_closed_abandoned_or_dropped(events in events()) {
        let mut tracker = Tracker::new();
        let mut stories = Vec::new();
        for (i, kind) in events.iter().enumerate() {
            let (next, out) = tracker.feed(LogEvent { at: at(i), kind: kind.clone() });
            tracker = next;
            stories.extend(out);
        }
        let (tracker, out) = tracker.rotated(at(events.len()));
        stories.extend(out);
        prop_assert_eq!(tracker, Tracker::new());
        let endings = set_endings(&stories);
        for story in &stories {
            if let StoryKind::GameStarted { series, game, .. } = &story.kind {
                let holding = endings.iter().filter(|e| e.series == series && e.games.contains(&game)).count();
                prop_assert_eq!(holding, 1, "game {:?} of {:?} is in {} closed or dropped sets", game, series, holding);
            }
        }
    }
}

/// A coverage check on the strategy itself: random sequences must often get as far as a closed
/// set, or the properties above prove little.
#[test]
fn strategy_reaches_closed_sets() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    let mut runner = TestRunner::new_with_rng(
        Config::default(),
        TestRng::from_seed(RngAlgorithm::ChaCha, &[7u8; 32]),
    );
    let strategy = events();
    let cases = 256;
    let mut with_closed = 0;
    for _ in 0..cases {
        let events = strategy.new_tree(&mut runner).unwrap().current();
        if run(events).iter().any(|s| matches!(s.kind, StoryKind::SetClosed(_))) {
            with_closed += 1;
        }
    }
    eprintln!("strategy_reaches_closed_sets: {with_closed} of {cases} cases contain a SetClosed");
    assert!(with_closed * 4 >= cases, "only {with_closed} of {cases} cases contain a SetClosed");
}

fn outcome() -> impl Strategy<Value = Outcome> {
    prop_oneof![
        Just(Outcome::Saved),
        Just(Outcome::NotPublished),
        Just(Outcome::Unauthorized),
        Just(Outcome::ServerError),
        Just(Outcome::Unreachable),
        any::<u16>().prop_map(Outcome::Rejected),
        Just(Outcome::NoClient),
        Just(Outcome::UnsupportedRegion),
    ]
}

/// A fetch input with the time as a step forward from the previous one (so times never go back).
fn fetch_input() -> impl Strategy<Value = (i64, FetchInput)> {
    // Steps run from 0 to about 3 h, so a sequence of 40 can pass the 24 h mark.
    let step = prop_oneof![Just(0i64), 0i64..10_000, 0i64..3 * 3_600_000];
    (
        step,
        prop_oneof![
            any::<bool>().prop_map(|client_present| FetchInput::Tick { now: LogTime(0), client_present }),
            outcome().prop_map(|outcome| FetchInput::Finished { now: LogTime(0), outcome }),
            Just(FetchInput::Restarted),
            Just(FetchInput::Retry { requests: 0 }),
        ],
    )
}

fn requests_of(state: &FetchState) -> u8 {
    match state {
        FetchState::Scheduled { requests, .. }
        | FetchState::WaitingForClient { requests }
        | FetchState::InFlight { requests } => *requests,
        FetchState::Done | FetchState::GaveUp(_) => 0,
    }
}

proptest! {
    #[test]
    fn fetch_never_exceeds_five_attempts(
        ended in 0i64..1_000_000,
        inputs in proptest::collection::vec(fetch_input(), 0..40),
    ) {
        let ended_at = LogTime(ended);
        let mut state = new_job(ended_at);
        let mut now = ended;
        let mut starts: i64 = 0;
        let mut given_back: i64 = 0;
        // What `state.db` keeps for a given-up job: the last count it had.
        let mut stored: u8 = 0;
        for (advance, input) in inputs {
            now += advance;
            let input = match input {
                FetchInput::Tick { client_present, .. } => FetchInput::Tick { now: LogTime(now), client_present },
                FetchInput::Finished { outcome, .. } => FetchInput::Finished { now: LogTime(now), outcome },
                FetchInput::Restarted => FetchInput::Restarted,
                FetchInput::Retry { .. } => FetchInput::Retry { requests: stored },
            };
            let retry = matches!(input, FetchInput::Retry { .. });
            let accepted_no_client = matches!(state, FetchState::InFlight { .. })
                && matches!(input, FetchInput::Finished { outcome: Outcome::NoClient, .. });
            let before = state.clone();
            let (next, effects) = fetch_step(state, ended_at, input);
            starts += effects.iter().filter(|e| matches!(e, FetchEffect::Start)).count() as i64;
            if accepted_no_client {
                given_back += 1;
            }
            prop_assert!(requests_of(&next) <= MAX_REQUESTS, "{:?} has too many requests", next);
            prop_assert!(starts - given_back <= i64::from(MAX_REQUESTS), "{} starts, {} given back", starts, given_back);
            if matches!(before, FetchState::Done | FetchState::GaveUp(_)) && !retry {
                prop_assert_eq!(&next, &before);
            }
            if !matches!(next, FetchState::Done | FetchState::GaveUp(_)) {
                stored = requests_of(&next);
            }
            state = next;
        }
    }
}

proptest! {
    /// After a `NoClient` that was accepted in flight, no attempt starts for a full re-check period.
    #[test]
    fn no_back_to_back_attempts_after_no_client(
        ended in 0i64..1_000_000,
        inputs in proptest::collection::vec(fetch_input(), 0..40),
    ) {
        let ended_at = LogTime(ended);
        let mut state = new_job(ended_at);
        let mut now = ended;
        let mut quiet_until: Option<i64> = None;
        for (advance, input) in inputs {
            now += advance;
            let input = match input {
                FetchInput::Tick { client_present, .. } => FetchInput::Tick { now: LogTime(now), client_present },
                FetchInput::Finished { outcome, .. } => FetchInput::Finished { now: LogTime(now), outcome },
                FetchInput::Restarted => FetchInput::Restarted,
                FetchInput::Retry { requests } => FetchInput::Retry { requests },
            };
            let retry = matches!(input, FetchInput::Retry { .. });
            let accepted_no_client = matches!(state, FetchState::InFlight { .. })
                && matches!(input, FetchInput::Finished { outcome: Outcome::NoClient, .. });
            let (next, effects) = fetch_step(state, ended_at, input);
            if retry && effects.contains(&FetchEffect::Start) {
                // A retry is taken only at a start, once per run: a new start may ask the client again.
                quiet_until = None;
            }
            if let Some(until) = quiet_until {
                if now < until {
                    prop_assert!(
                        !effects.iter().any(|e| matches!(e, FetchEffect::Start)),
                        "started at {} but quiet until {}", now, until
                    );
                }
            }
            if accepted_no_client {
                quiet_until = Some(now + CLIENT_RECHECK_MS);
            }
            state = next;
        }
    }
}
