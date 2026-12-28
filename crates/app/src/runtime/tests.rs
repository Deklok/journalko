use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use journal_core::ids::{GameId, LogTime};
use journal_core::machine::fetch::{FetchState, GiveUp};
use journal_core::machine::run::RunRegion;
use journal_core::region::RegionKey;
use journal_core::machine::tracker::{Story, StoryKind};
use journal_store::journal::Journal;
use journal_store::pipeline::Pipeline;
use journal_store::runlog::{Position, RunHeader, RunLog, RunSink};
use journal_store::state::{Job, StateDb};
use proptest::prelude::*;

use super::*;
use crate::testkit::*;

const A: &str = "01.39.51"; // series a77ea608 (5 games), plus a spectated and an offline series
const B: &str = "06.07.16"; // series ed8451e9 (22 games)
const C: &str = "Lion-live"; // series 04aa6bc5 and three more with summaries
const SLOTS_MS: [i64; 5] = [15_000, 45_000, 120_000, 300_000, 900_000];

fn served() -> std::collections::HashMap<String, Vec<u8>> {
    fixture_summaries()
}

/// What each line of `lines` makes the machines say, by line index. Lines that say nothing are left out.
fn story_lines(lines: &[String]) -> Vec<(usize, Vec<Story>)> {
    let tmp = tempfile::tempdir().unwrap();
    let mut journal = Journal::create(&tmp.path().join("journal.db")).unwrap();
    let header = RunHeader { file_id: 1, start: 0, opened_at: time_of(&lines[0]) };
    let mut pipeline = Pipeline::new("scan", &header);
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let stories = pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
        if !stories.is_empty() {
            out.push((i, stories));
        }
    }
    out
}

/// Index of the first line that makes the machines say something matching `wanted`.
fn first_line_with(lines: &[String], wanted: impl Fn(&StoryKind) -> bool) -> usize {
    story_lines(lines).into_iter().find(|(_, stories)| stories.iter().any(|s| wanted(&s.kind))).expect("no such story").0
}

fn game_ids(lines: &[String], wanted: fn(&StoryKind) -> Option<&GameId>) -> Vec<GameId> {
    let mut ids = Vec::new();
    for (_, stories) in story_lines(lines) {
        ids.extend(stories.iter().filter_map(|s| wanted(&s.kind)).cloned());
    }
    ids
}

fn started(kind: &StoryKind) -> Option<&GameId> {
    match kind {
        StoryKind::GameStarted { game, .. } => Some(game),
        _ => None,
    }
}

fn ended(kind: &StoryKind) -> Option<&GameId> {
    match kind {
        StoryKind::GameEnded { game, .. } => Some(game),
        _ => None,
    }
}

fn is_fetch_wanted(kind: &StoryKind) -> bool {
    matches!(kind, StoryKind::FetchWanted { .. })
}

/// The report of playing `lines` uninterrupted, and the world it ran in.
fn uninterrupted(lines: &[String]) -> (String, Rig) {
    let mut rig = Rig::new(served());
    rig.play_all(lines);
    (rig.report(), rig)
}

fn reference(part: &str) -> String {
    uninterrupted(&fixture_lines(part)).0
}

fn finish_time(lines: &[String]) -> LogTime {
    LogTime(last_time(lines).0 + 1_000_000)
}

fn names_replay(game: &GameId) -> Vec<u8> {
    format!("junk {{\"gameID\": \"{}\"}} \"puuid\": \"p-one\", \"gameName\": \"Name One\" junk", game.0).into_bytes()
}

#[test]
fn a_set_is_tracked_from_start_to_summary() {
    let lines = fixture_lines(A);
    let (report, rig) = uninterrupted(&lines);
    assert!(report.contains("5-0  5 games  after_game"), "{report}");
    assert!(report.contains("a77ea608"), "{report}");
    assert!(report.contains("sets: 1  games: 5  recorded: 5"), "{report}");

    let series = summaries_of_series("a77ea608");
    assert_eq!(series.len(), 5);
    for (game, bytes) in &series {
        assert_eq!(rig.riot.calls_for(&GameId(game.clone())), 1, "calls for {game}");
        let stored = std::fs::read(rig.places.data.summary(&GameId(game.clone()))).unwrap();
        assert_eq!(&stored, bytes, "stored bytes of {game}");
    }
    assert_eq!(rig.riot.total_calls(), 5);
    let files = std::fs::read_dir(rig.places.data.summaries_dir()).unwrap().count();
    assert_eq!(files, 5);
}

#[test]
fn a_finished_game_is_fetched_at_fifteen_seconds() {
    let lines = fixture_lines(A);
    let mut rig = Rig::new(served());
    rig.play(&lines, 1);
    let jobs = rig.jobs();
    assert_eq!(jobs.len(), 5);
    for job in jobs {
        assert_eq!(rig.riot.call_times(&job.game), vec![job.ended_at.0 + 15_000], "game {}", job.game.0);
    }
}

#[test]
fn misses_retry_on_the_slots_then_the_game_is_log_only() {
    let lines = fixture_lines(A);
    let mut rig = Rig::new(Default::default());
    rig.play(&lines, 1);
    rig.drive_until(finish_time(&lines));
    let jobs = rig.jobs();
    assert_eq!(jobs.len(), 5);
    for job in &jobs {
        let want: Vec<i64> = SLOTS_MS.iter().map(|s| job.ended_at.0 + s).collect();
        assert_eq!(rig.riot.call_times(&job.game), want, "game {}", job.game.0);
        assert_eq!(job.state, FetchState::GaveUp(GiveUp::OutOfAttempts));
    }
    assert!(rig.report().contains("recorded: 0  pending: 0  log-only: 5"), "{}", rig.report());
}

#[test]
fn no_riot_client_uses_no_attempt_and_resumes_when_it_returns() {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.riot.set_client(false);
    rig.play(&lines[..=upto], 1);
    rig.drive_for(3_600_000);
    assert_eq!(rig.riot.total_calls(), 0);
    let jobs = rig.jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].state, FetchState::WaitingForClient { requests: 0 });

    rig.riot.set_client(true);
    let turn = rig.rt().handle(Wake::Lockfile).unwrap();
    assert_eq!(turn.start_fetch.as_ref().map(|o| &o.game), Some(&jobs[0].game));
    rig.set_turn(turn);
    rig.drive_for(0);
    assert_eq!(rig.riot.total_calls(), 1);
    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    assert!(rig.report().contains("recorded: 1"), "{}", rig.report());
}

#[test]
fn a_client_that_is_present_but_not_answering_is_retried_once_a_minute() {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.riot.set_silent(true);
    rig.play(&lines[..=upto], 1);
    let job = rig.jobs().remove(0);
    let end = job.ended_at.0 + 3_600_000;

    let mut events = Vec::new();
    let mut turn = rig.rt().handle(Wake::Timer).unwrap();
    loop {
        events.extend(std::mem::take(&mut turn.events));
        if let Some(FetchOrder { game, region, retry }) = turn.start_fetch.take() {
            let result = rig.riot.fetch_summary(&game, region.as_ref(), retry);
            turn = rig.rt().handle(Wake::FetchDone { game, result }).unwrap();
            // The attempt was given back and is not retried in this same turn.
            assert_ne!(turn.status, Status::Fetching);
            assert!(matches!(
                rig.jobs()[0].state,
                FetchState::Scheduled { requests: 0, .. } | FetchState::WaitingForClient { requests: 0 }
            ), "{:?}", rig.jobs()[0].state);
            assert!(turn.start_fetch.is_none(), "an attempt started right after a NoClient");
        } else if turn.next_wake.0 <= end {
            rig.clock.advance_to(turn.next_wake);
            turn = rig.rt().handle(Wake::Timer).unwrap();
        } else {
            break;
        }
    }
    let calls = rig.riot.calls_for(&job.game);
    assert!((55..=61).contains(&calls), "{calls} calls in an hour");
    let times = rig.riot.call_times(&job.game);
    assert!(times.windows(2).all(|w| w[1] - w[0] >= 60_000), "attempts closer than a minute: {times:?}");

    // The client answers again: one attempt, one counted request.
    rig.riot.set_silent(false);
    rig.clock.advance_to(LogTime(end + 60_000));
    turn = rig.rt().handle(Wake::Timer).unwrap();
    loop {
        events.extend(std::mem::take(&mut turn.events));
        if let Some(FetchOrder { game, region, retry }) = turn.start_fetch.take() {
            let result = rig.riot.fetch_summary(&game, region.as_ref(), retry);
            turn = rig.rt().handle(Wake::FetchDone { game, result }).unwrap();
        } else {
            break;
        }
    }
    events.extend(std::mem::take(&mut turn.events));
    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    assert!(rig.report().contains("recorded: 1"), "{}", rig.report());
    assert_eq!(rig.riot.calls_for(&job.game), calls + 1);
    let saved: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::FetchFinished { outcome: Outcome::Saved, requests, .. } => Some(*requests),
            _ => None,
        })
        .collect();
    assert_eq!(saved, vec![1]);
}

#[test]
fn a_log_that_cannot_be_read_for_a_minute_is_a_problem_until_it_can() {
    let mut rig = Rig::unstarted(served());
    // A folder where Lion.log should be: opening it fails with something other than "not found".
    let live = rig.places.log_dir.join("Lion.log");
    std::fs::create_dir(&live).unwrap();
    rig.restart();
    assert_ne!(rig.turn().status, Status::problem(ProblemKind::GameLog));
    let problem = Status::problem(ProblemKind::GameLog);

    rig.clock.advance_to(LogTime(rig.clock.get().0 + 59_000));
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert_ne!(turn.status, problem);
    assert!(!turn.events.contains(&Event::LogUnreadable));

    rig.clock.advance_to(LogTime(rig.clock.get().0 + 2_000));
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert_eq!(turn.status, problem);
    assert_eq!(turn.events.iter().filter(|e| **e == Event::LogUnreadable).count(), 1);
    rig.clock.advance_to(LogTime(rig.clock.get().0 + 10_000));
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert_eq!(turn.status, problem);
    assert!(!turn.events.contains(&Event::LogUnreadable));

    std::fs::remove_dir(&live).unwrap();
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert_ne!(turn.status, problem);
}

#[test]
fn blocked_for_a_minute_is_a_pure_function_of_since_and_now() {
    assert!(!blocked_long_enough(None, LogTime(1_000_000)));
    assert!(!blocked_long_enough(Some(LogTime(0)), LogTime(59_999)));
    assert!(blocked_long_enough(Some(LogTime(0)), LogTime(60_000)));
}

#[test]
fn dropped_lines_and_skipped_run_files_are_reported() {
    let mut rig = Rig::unstarted(served());
    // An old, closed run whose compression cannot happen: a folder sits where the .gz goes.
    let logs = rig.places.data.logs();
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(
        logs.join("run-0000000001000.log"),
        "#run v1 file_id=0000000000000abc start=0 opened_at=1000\n60\tx\n#closed at=2000 drained=0\n",
    )
    .unwrap();
    std::fs::create_dir(logs.join("run-0000000001000.log.gz")).unwrap();
    rig.restart();
    assert!(rig.turn().events.contains(&Event::RunFilesSkipped { count: 1 }), "{:?}", rig.turn().events);

    // A line over the size limit is dropped by the tailer and counted.
    let mut bytes = b"\xEF\xBB\xBF".to_vec();
    bytes.extend(std::iter::repeat_n(b'x', (1 << 20) + 10)); // no line end: the buffer overflows
    std::fs::write(rig.places.log_dir.join("Lion.log"), bytes).unwrap();
    let turn = rig.rt().handle(Wake::Log).unwrap();
    assert!(turn.events.contains(&Event::LinesDropped { total: 1 }), "{:?}", turn.events);
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert!(!turn.events.iter().any(|e| matches!(e, Event::LinesDropped { .. })));
}

#[test]
fn the_request_count_survives_a_restart() {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(Default::default());
    rig.play(&lines[..=upto], 1);
    let job = rig.jobs().remove(0);
    rig.drive_until(LogTime(job.ended_at.0 + 200_000));
    assert_eq!(rig.riot.calls_for(&job.game), 3);

    rig.restart();
    rig.drive_until(LogTime(job.ended_at.0 + 2_000_000));
    assert_eq!(rig.riot.calls_for(&job.game), 5);
    assert_eq!(rig.jobs()[0].state, FetchState::GaveUp(GiveUp::OutOfAttempts));
}

#[test]
fn an_attempt_in_flight_during_a_crash_is_counted() {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.play(&lines[..=upto], 1);
    let job = rig.jobs().remove(0);
    rig.drive_until(LogTime(job.ended_at.0 + 14_999));
    rig.clock.set(LogTime(job.ended_at.0 + 15_000));
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert_eq!(turn.start_fetch.as_ref().map(|o| &o.game), Some(&job.game));
    assert_eq!(rig.jobs()[0].state, FetchState::InFlight { requests: 1 });

    rig.kill();
    rig.restart();
    let state = rig.jobs().remove(0).state;
    assert_eq!(state, FetchState::Scheduled { requests: 1, due: LogTime(job.ended_at.0 + 45_000) });
    assert_eq!(rig.riot.total_calls(), 0);
}

#[test]
fn only_one_fetch_runs_at_a_time() {
    let lines = fixture_lines(A);
    let mut rig = Rig::new(served());
    // Everything arrives in one chunk, so all five games are due at once.
    rig.game.append(&lines);
    rig.clock.set(last_time(&lines));
    let first = rig.rt().handle(Wake::Log).unwrap();
    let game = first.start_fetch.clone().expect("the first game is due").game;
    assert_eq!(first.status, Status::Fetching);

    for wake in [Wake::Timer, Wake::Log, Wake::Lockfile] {
        let turn = rig.rt().handle(wake).unwrap();
        assert_eq!(turn.start_fetch, None, "a second fetch started while one is in flight");
        assert_eq!(turn.status, Status::Fetching);
    }
    let result = rig.riot.fetch_summary(&game, None, false);
    let next = rig.rt().handle(Wake::FetchDone { game: game.clone(), result }).unwrap();
    let second = next.start_fetch.expect("the next game starts after the first finished").game;
    assert_ne!(second, game);
}

#[test]
fn a_game_that_ended_more_than_a_day_ago_is_not_fetched() {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.game.append(&lines[..=upto]);
    rig.clock.set(LogTime(time_of(&lines[upto]).0 + 25 * 3_600_000));
    let turn = rig.rt().handle(Wake::Log).unwrap();
    assert_eq!(turn.start_fetch, None);
    assert_eq!(rig.jobs()[0].state, FetchState::GaveUp(GiveUp::TooOld));
    assert_eq!(rig.riot.total_calls(), 0);
    assert!(rig.report().contains("log-only: 1"), "{}", rig.report());
}

#[test]
fn a_garbage_summary_is_stored_and_flagged_unreadable() {
    let lines = fixture_lines(A);
    let first = game_ids(&lines, started).remove(0);
    let mut all = served();
    all.insert(first.0.clone(), b"<html>".to_vec());
    let mut rig = Rig::new(all);
    rig.play_all(&lines);
    assert_eq!(std::fs::read(rig.places.data.summary(&first)).unwrap(), b"<html>");
    let report = rig.report();
    assert!(report.contains("games: 5  recorded: 4  pending: 0  log-only: 0  unreadable: 1"), "{report}");
    assert!(report.contains("5 games"), "{report}");
}

#[test]
fn spectated_and_training_games_are_never_fetched() {
    // Three online series next to spectated and offline ones.
    let lines = fixture_lines("11.03-02.57.10");
    assert!(lines.iter().any(|l| l.contains("starting new spectated series")));
    assert!(lines.iter().any(|l| l.contains("starting new offline series")));
    let (_, rig) = uninterrupted(&lines);
    let online: Vec<String> = game_ids(&lines, started).into_iter().map(|g| g.0).collect();
    let called = rig.riot.called_games();
    assert!(!called.is_empty());
    assert!(called.iter().all(|g| online.contains(g)), "a game that is not online was fetched");
}

#[test]
fn names_are_captured_only_from_a_replay_that_names_the_game() {
    let lines = fixture_lines(A);
    let ends = game_ids(&lines, ended);
    let (game_a, game_b) = (ends[0].clone(), ends[1].clone());
    let end_a = first_line_with(&lines, |k| ended(k) == Some(&game_a));
    let mut rig = Rig::new(served());
    std::fs::create_dir_all(rig.places.replay_file.parent().unwrap()).unwrap();
    std::fs::write(&rig.places.replay_file, names_replay(&game_a)).unwrap();

    rig.play(&lines[..=end_a], 1);
    assert!(!rig.places.data.names(&game_a).exists(), "not before the delay");
    rig.drive_for(NAMES_DELAY_MS);
    let stored = std::fs::read_to_string(rig.places.data.names(&game_a)).unwrap();
    assert!(stored.contains("Name One"), "{stored}");

    rig.play(&lines[end_a + 1..], 1);
    rig.drive_until(finish_time(&lines));
    assert!(!rig.places.data.names(&game_b).exists());
}

const RIVAL: &str = "00000000-0000-5000-8000-000000000002";

/// A rig that tracked the first game of fixture A, killed, with a names file for it that was never applied.
fn rig_with_unapplied_names(age: Option<std::time::Duration>) -> Rig {
    let lines = fixture_lines(A);
    let ends = game_ids(&lines, ended);
    let end = first_line_with(&lines, |k| ended(k) == Some(&ends[0]));
    let mut rig = Rig::new(served());
    rig.play(&lines[..=end], 1000);
    rig.kill();
    let path = rig.places.data.names(&ends[0]);
    std::fs::write(&path, format!("{{\"{RIVAL}\":\"Rival One\"}}")).unwrap();
    if let Some(age) = age {
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(std::time::SystemTime::now() - age).unwrap();
    }
    rig
}

fn name_in_journal(rig: &Rig) -> Option<String> {
    Journal::open(&rig.places.data.journal_db()).unwrap().unwrap().latest_name(RIVAL).unwrap()
}

#[test]
fn a_names_file_left_unapplied_is_applied_at_the_next_start() {
    let mut rig = rig_with_unapplied_names(None);
    rig.restart();
    assert_eq!(name_in_journal(&rig).as_deref(), Some("Rival One"));
}

#[test]
fn an_old_names_file_is_not_reread_at_start() {
    let mut rig = rig_with_unapplied_names(Some(std::time::Duration::from_secs(3 * 24 * 3600)));
    rig.restart();
    assert_eq!(name_in_journal(&rig), None);
}

#[test]
fn restarting_the_app_changes_nothing() {
    let lines = fixture_lines(A);
    let (before, mut rig) = uninterrupted(&lines);
    let calls = rig.riot.total_calls();
    rig.restart();
    rig.drive_for(3_600_000);
    assert_eq!(rig.report(), before);
    assert_eq!(rig.riot.total_calls(), calls);
}

/// Plays `lines[..cut]`, restarts, plays the rest. Checks the journal against `want` and that every
/// served game was asked for exactly once.
fn restart_at(lines: &[String], cut: usize, want: &str) {
    let mut rig = Rig::new(served());
    if cut > 0 {
        rig.play(&lines[..cut], cut);
    }
    rig.restart();
    if cut < lines.len() {
        rig.play(&lines[cut..], lines.len() - cut);
    }
    rig.drive_until(finish_time(lines));
    assert_eq!(rig.report(), want, "report differs after restarting at line {cut}");
    for job in rig.jobs() {
        if rig.riot.serves(&job.game.0) {
            assert_eq!(rig.riot.calls_for(&job.game), 1, "calls for {} after restarting at line {cut}", job.game.0);
        }
    }
}

/// Every restart point of the check below: each line of `A`, and each line of `B` where the machines
/// say something, plus the line after it.
fn restart_cuts() -> Vec<(&'static str, usize)> {
    let mut cuts: Vec<(&'static str, usize)> = (0..=fixture_lines(A).len()).map(|cut| (A, cut)).collect();
    let mut story = std::collections::BTreeSet::new();
    for (i, _) in story_lines(&fixture_lines(B)) {
        story.insert(i);
        story.insert(i + 1);
    }
    cuts.extend(story.into_iter().map(|cut| (B, cut)));
    cuts
}

/// The check runs as this many tests, so the test threads share it.
const RESTART_SLICES: usize = 4;

/// Every `RESTART_SLICES`-th cut starting at `slice`: interleaved, the slices take about as long each.
fn restart_slice(cuts: &[(&'static str, usize)], slice: usize) -> Vec<(&'static str, usize)> {
    cuts.iter().copied().skip(slice).step_by(RESTART_SLICES).collect()
}

/// Restarting at any line gives the same journal: the cuts of one slice.
fn restarting_at_the_cuts_of_slice(slice: usize) {
    let lines_a = fixture_lines(A);
    let (want_a, rig) = uninterrupted(&lines_a);
    assert_eq!(rig.riot.total_calls(), 5);
    let lines_b = fixture_lines(B);
    let (want_b, rig) = uninterrupted(&lines_b);
    assert_eq!(rig.riot.total_calls(), 22);
    for (part, cut) in restart_slice(&restart_cuts(), slice) {
        let (lines, want) = if part == A { (&lines_a, &want_a) } else { (&lines_b, &want_b) };
        restart_at(lines, cut, want);
    }
}

#[test]
fn the_restart_slices_cover_every_cut_exactly_once() {
    assert_eq!(RESTART_SLICES, 4, "one test per slice follows");
    let cuts = restart_cuts();
    let mut unique = cuts.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), cuts.len(), "a cut is listed twice");
    assert_eq!(cuts.iter().filter(|(part, _)| *part == A).count(), fixture_lines(A).len() + 1);
    let mut covered: Vec<_> = (0..RESTART_SLICES).flat_map(|slice| restart_slice(&cuts, slice)).collect();
    covered.sort();
    assert_eq!(covered, unique);
}

#[test]
fn restarting_at_any_line_gives_the_same_journal_slice_1_of_4() {
    restarting_at_the_cuts_of_slice(0);
}

#[test]
fn restarting_at_any_line_gives_the_same_journal_slice_2_of_4() {
    restarting_at_the_cuts_of_slice(1);
}

#[test]
fn restarting_at_any_line_gives_the_same_journal_slice_3_of_4() {
    restarting_at_the_cuts_of_slice(2);
}

#[test]
fn restarting_at_any_line_gives_the_same_journal_slice_4_of_4() {
    restarting_at_the_cuts_of_slice(3);
}

#[test]
fn lines_stored_but_never_applied_are_applied_on_restart() {
    let lines = fixture_lines(A);
    let want = reference(A);
    let closing = first_line_with(&lines, |k| matches!(k, StoryKind::SetClosed(_)));
    let tail = &lines[closing..(closing + 3).min(lines.len())];

    let mut rig = Rig::new(served());
    rig.play(&lines[..closing], closing);
    let ends = rig.game.append(tail);
    rig.kill();
    // What a process that died right after the sync would have left in the run file.
    let mut log = RunLog::open(&rig.places.data.logs()).unwrap();
    for (line, end) in tail.iter().zip(&ends) {
        assert!(log.append(*end, line).unwrap(), "the line was not stored yet");
    }
    log.sync().unwrap();
    drop(log);

    rig.restart();
    rig.play(&lines[closing + tail.len()..], 1000);
    rig.drive_until(finish_time(&lines));
    assert_eq!(rig.report(), want);
}

#[test]
fn a_relaunch_of_the_game_closes_the_set_and_starts_a_new_run() {
    let lines = fixture_lines(A);
    let second_start = game_ids(&lines, started)[1].clone();
    let mid_game = first_line_with(&lines, |k| started(k) == Some(&second_start));
    let mut rig = Rig::new(served());
    rig.play(&lines[..=mid_game], mid_game + 1);
    rig.game.relaunch();
    rig.drive_for(120_000);

    let report = rig.report();
    assert!(report.contains("interrupted"), "{report}");
    let names: Vec<String> = std::fs::read_dir(rig.places.data.logs())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.iter().filter(|n| n.ends_with(".log.gz")).count(), 1, "{names:?}");
    assert_eq!(names.iter().filter(|n| n.ends_with(".log")).count(), 1, "{names:?}");
}

/// A run log that can be told to fail: `sync` always while the flag is up, `append` too when asked.
struct FailingSink {
    inner: RunLog,
    broken: Arc<AtomicBool>,
    refuse_append: bool,
}

impl FailingSink {
    fn error() -> io::Error {
        io::Error::other("the disk says no")
    }
}

impl RunSink for FailingSink {
    fn start(&mut self, header: RunHeader) -> io::Result<()> {
        self.inner.start(header)
    }
    fn append(&mut self, end: u64, text: &str) -> io::Result<bool> {
        if self.refuse_append && self.broken.load(Ordering::SeqCst) {
            return Err(FailingSink::error());
        }
        self.inner.append(end, text)
    }
    fn sync(&mut self) -> io::Result<()> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(FailingSink::error());
        }
        self.inner.sync()
    }
    fn close(&mut self, at: LogTime, drained: bool) -> io::Result<()> {
        self.inner.close(at, drained)
    }
    fn position(&self) -> Option<Position> {
        self.inner.position()
    }
    fn open_run(&self) -> Option<String> {
        self.inner.open_run()
    }
}

#[test]
fn a_failed_raw_write_feeds_nothing_and_a_restart_recovers() {
    let lines = fixture_lines(A);
    let want = reference(A);
    let start = first_line_with(&lines, |k| matches!(k, StoryKind::GameStarted { .. }));
    let end = first_line_with(&lines, |k| matches!(k, StoryKind::GameEnded { .. }));
    let game = game_ids(&lines, started).remove(0);

    for refuse_append in [true, false] {
        let broken = Arc::new(AtomicBool::new(false));
        let mut rig = Rig::unstarted(served());
        let flag = broken.clone();
        rig.restart_with(move |inner| Box::new(FailingSink { inner, broken: flag, refuse_append }));
        rig.play(&lines[..start], start);
        let before = rig.report();

        broken.store(true, Ordering::SeqCst);
        rig.game.append(&lines[start..=end]);
        rig.clock.advance_to(time_of(&lines[end]));
        assert!(rig.rt().handle(Wake::Log).is_err(), "the failed write must come back as an error");
        assert_eq!(rig.report(), before, "nothing was fed (refuse_append = {refuse_append})");
        assert!(rig.jobs().is_empty(), "no job yet (refuse_append = {refuse_append})");

        rig.kill();
        broken.store(false, Ordering::SeqCst);
        rig.restart();
        rig.play(&lines[end + 1..], 1000);
        rig.drive_until(finish_time(&lines));
        assert_eq!(rig.report(), want, "refuse_append = {refuse_append}");
        assert_eq!(rig.jobs().iter().filter(|j| j.game == game).count(), 1);
        assert_eq!(rig.riot.calls_for(&game), 1);
    }
}

/// Plays the first game of fixture A to its fetch wanted line, then takes the turn that starts
/// the attempt (the job is now `InFlight` on disk). Returns the rig, the game and the line index.
fn rig_with_attempt_in_flight(lines: &[String]) -> (Rig, GameId, usize) {
    let upto = first_line_with(lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.play(&lines[..=upto], 1);
    let job = rig.jobs().remove(0);
    rig.drive_until(LogTime(job.ended_at.0 + 14_999));
    rig.clock.set(LogTime(job.ended_at.0 + 15_000));
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert_eq!(turn.start_fetch.as_ref().map(|o| &o.game), Some(&job.game));
    (rig, job.game, upto)
}

/// What a process that died right after it got the bytes would have left on disk.
fn leave_bytes_on_disk(rig: &Rig, game: &GameId) {
    rig.riot.set_client(true);
    let bytes = fixture_summaries().remove(&game.0).unwrap();
    journal_store::rawfiles::write_if_absent(&rig.places.data.summary(game), &bytes).unwrap();
    StateDb::open(&rig.places.data.state_db()).unwrap().add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
}

#[test]
fn a_job_marked_done_but_never_applied_is_applied_on_restart() {
    let lines = fixture_lines(A);
    let want = reference(A);
    let (mut rig, game, upto) = rig_with_attempt_in_flight(&lines);
    rig.kill();
    leave_bytes_on_disk(&rig, &game);
    StateDb::open(&rig.places.data.state_db()).unwrap().save_job(&game, &FetchState::Done).unwrap();

    rig.restart();
    rig.play(&lines[upto + 1..], 1000);
    rig.drive_until(finish_time(&lines));
    assert_eq!(rig.report(), want);
    assert_eq!(rig.riot.calls_for(&game), 0);
}

#[test]
fn an_attempt_whose_bytes_are_already_on_disk_is_not_repeated() {
    let lines = fixture_lines(A);
    let want = reference(A);
    let (mut rig, game, upto) = rig_with_attempt_in_flight(&lines);
    rig.kill();
    leave_bytes_on_disk(&rig, &game);
    assert_eq!(rig.jobs()[0].state, FetchState::InFlight { requests: 1 });

    rig.restart();
    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    assert!(rig.report().contains("recorded: 1"), "{}", rig.report());
    rig.play(&lines[upto + 1..], 1000);
    rig.drive_until(finish_time(&lines));
    assert_eq!(rig.report(), want);
    assert_eq!(rig.riot.calls_for(&game), 0);
}

/// A run log whose `close` fails while the flag is up: either without touching the run (the process
/// died just before closing it) or after closing it (the error came after the sync).
struct CloseFails {
    inner: RunLog,
    failing: Arc<AtomicBool>,
    close_first: bool,
}

impl RunSink for CloseFails {
    fn start(&mut self, header: RunHeader) -> io::Result<()> {
        self.inner.start(header)
    }
    fn append(&mut self, end: u64, text: &str) -> io::Result<bool> {
        self.inner.append(end, text)
    }
    fn sync(&mut self) -> io::Result<()> {
        self.inner.sync()
    }
    fn close(&mut self, at: LogTime, drained: bool) -> io::Result<()> {
        if self.failing.load(Ordering::SeqCst) {
            if self.close_first {
                self.inner.close(at, drained)?;
            }
            return Err(io::Error::other("the disk says no"));
        }
        self.inner.close(at, drained)
    }
    fn position(&self) -> Option<Position> {
        self.inner.position()
    }
    fn open_run(&self) -> Option<String> {
        self.inner.open_run()
    }
}

fn run_file_names(rig: &Rig) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(rig.places.data.logs())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .map(|n| if n.ends_with(".gz") { "closed".to_string() } else { "open".to_string() })
        .collect();
    names.sort();
    names
}

#[test]
fn a_crash_between_closing_the_set_and_closing_the_run_changes_nothing() {
    let lines = fixture_lines(A);
    let second = game_ids(&lines, started)[1].clone();
    let mid_game = first_line_with(&lines, |k| started(k) == Some(&second));

    let mut clean = Rig::new(served());
    clean.play(&lines[..=mid_game], mid_game + 1);
    clean.game.relaunch();
    clean.drive_for(120_000);
    let (want, want_files) = (clean.report(), run_file_names(&clean));
    assert_eq!(want_files, ["closed", "open"]);

    for close_first in [false, true] {
        let failing = Arc::new(AtomicBool::new(false));
        let mut rig = Rig::unstarted(served());
        let flag = failing.clone();
        rig.restart_with(move |inner| Box::new(CloseFails { inner, failing: flag, close_first }));
        rig.play(&lines[..=mid_game], mid_game + 1);
        failing.store(true, Ordering::SeqCst);
        rig.game.relaunch();
        assert!(rig.rt().handle(Wake::Timer).is_err(), "close_first = {close_first}");

        rig.kill();
        failing.store(false, Ordering::SeqCst);
        rig.restart();
        rig.drive_for(120_000);
        assert_eq!(rig.report(), want, "close_first = {close_first}");
        assert_eq!(run_file_names(&rig), want_files, "close_first = {close_first}");
    }
}

#[test]
fn a_fetch_result_without_an_attempt_in_flight_is_ignored() {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.play(&lines[..=upto], 1);
    let job = rig.jobs().remove(0);
    assert!(matches!(job.state, FetchState::Scheduled { .. }));
    let before = rig.report();

    let stray = GameId("00000000-0000-4000-8000-0000000000ff".into());
    for game in [stray, job.game.clone()] {
        let result = FetchResult {
            body: Some(b"not a summary".to_vec()),
            ..FetchResult::of(journal_core::machine::fetch::Outcome::Saved)
        };
        rig.rt().handle(Wake::FetchDone { game, result }).unwrap();
    }
    assert_eq!(rig.report(), before);
    assert_eq!(rig.jobs()[0], job);
    assert!(!rig.places.data.summary(&job.game).exists());
}

#[test]
fn a_corrupt_journal_is_rebuilt_on_start() {
    let lines = fixture_lines(A);
    let (before, mut rig) = uninterrupted(&lines);
    rig.kill();
    std::fs::write(rig.places.data.journal_db(), b"this is not a database, not even close").unwrap();
    rig.restart();
    assert_eq!(rig.report(), before);
}

#[test]
fn the_rebuild_wake_gives_the_same_report() {
    let lines = fixture_lines(A);
    let (before, mut rig) = uninterrupted(&lines);
    let turn = rig.rt().handle(Wake::Rebuild).unwrap();
    rig.set_turn(turn);
    assert_eq!(rig.report(), before);
}

#[test]
fn status_follows_what_is_happening() {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    assert_eq!(rig.turn().status, Status::Watching);

    rig.play(&lines[..upto], 1);
    assert_eq!(rig.turn().status, Status::GameRunning);
    rig.play(&lines[upto..=upto], 1);
    let job = rig.jobs().remove(0);

    rig.drive_until(LogTime(job.ended_at.0 + 14_999));
    rig.clock.set(LogTime(job.ended_at.0 + 15_000));
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert_eq!(turn.status, Status::Fetching);
    let game = turn.start_fetch.clone().unwrap().game;
    let result = rig.riot.fetch_summary(&game, None, false);
    let turn = rig.rt().handle(Wake::FetchDone { game, result }).unwrap();
    assert_eq!(turn.status, Status::GameRunning);

    let quiet = LogTime(time_of(&lines[upto]).0 + 61_000);
    rig.clock.advance_to(quiet);
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert_eq!(turn.status, Status::Watching);
}

/// Plays the first half of fixture A up to its first fetch, then stops the app while the game writes
/// the rest of that stretch: those lines wait in `Lion.log` for the next start.
fn rig_with_unread_lines() -> Rig {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.play(&lines[..upto / 2], 1);
    rig.kill();
    rig.game.append(&lines[upto / 2..upto]);
    rig
}

/// Sets the live log's write time `age_ms` before the rig's clock.
fn set_log_age(rig: &Rig, age_ms: i64) {
    let at = UNIX_EPOCH + std::time::Duration::from_millis(u64::try_from(rig.clock.get().0 - age_ms).unwrap());
    let file = std::fs::File::options().write(true).open(rig.places.log_dir.join("Lion.log")).unwrap();
    file.set_modified(at).unwrap();
}

#[test]
fn rt_backlog_quiet_lines_left_from_a_closed_game_do_not_say_game_running() {
    let mut rig = rig_with_unread_lines();
    set_log_age(&rig, 600_000);
    rig.restart();
    assert_eq!(rig.turn().status, Status::Watching, "RT-backlog-quiet");

    // After the first read, new bytes alone say a game is active: the write time is not asked again.
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    rig.game.append(&lines[upto..=upto]);
    set_log_age(&rig, 600_000);
    let turn = rig.rt().handle(Wake::Log).unwrap();
    assert_eq!(turn.status, Status::GameRunning, "RT-backlog-quiet: new lines after the start");
}

#[test]
fn rt_backlog_live_lines_the_game_just_wrote_say_game_running() {
    let mut rig = rig_with_unread_lines();
    set_log_age(&rig, 0);
    rig.restart();
    assert_eq!(rig.turn().status, Status::GameRunning, "RT-backlog-live");
}

#[test]
fn rt_backlog_rotated_an_old_log_read_from_its_backup_does_not_say_game_running() {
    let mut rig = rig_with_unread_lines();
    rig.game.relaunch();
    set_log_age(&rig, 600_000);
    rig.restart();
    assert_eq!(rig.turn().status, Status::Watching, "RT-backlog-rotated");
}

#[test]
fn rt_backlog_blocked_a_blocked_first_read_leaves_the_backlog_check_to_the_next_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut rig = rig_with_unread_lines();
    set_log_age(&rig, 600_000);
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(rig.places.log_dir.join("Lion.log")).unwrap();
    rig.restart();
    drop(lock);
    let turn = rig.rt().handle(Wake::Log).unwrap();
    assert_eq!(turn.status, Status::Watching, "RT-backlog-blocked");
}

#[test]
fn idle_wakes_are_a_minute_apart() {
    let rig = Rig::new(served());
    assert_eq!(rig.turn().next_wake.0 - rig.clock.get().0, IDLE_POLL_MS);
    assert_eq!(rig.turn().status, Status::Watching);
}

#[test]
fn restamp_moves_every_line_by_the_same_amount() {
    let lines = fixture_lines(A);
    let target = LogTime(1_800_000_000_123);
    let moved = restamp(&lines, target);
    assert_eq!(last_time(&moved), target);
    let shift = target.0 - last_time(&lines).0;
    for (old, new) in lines.iter().zip(&moved) {
        assert_eq!(time_of(new).0, time_of(old).0 + shift);
        assert_eq!(old[25..], new[25..]);
    }
}

#[test]
fn a_wake_never_prints_a_result() {
    let result = FetchResult {
        body: Some(b"secret body".to_vec()),
        self_puuid: Some("secret player".into()),
        ..FetchResult::of(journal_core::machine::fetch::Outcome::Saved)
    };
    let text = format!("{:?}", Wake::FetchDone { game: GameId("g1".into()), result });
    assert_eq!(text, "FetchDone(g1, Saved)");
}

fn reference_c() -> &'static str {
    static REPORT: OnceLock<String> = OnceLock::new();
    REPORT.get_or_init(|| reference(C))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn random_restarts_never_change_the_journal(cuts in prop::collection::btree_set(1usize..1078, 1..=6)) {
        let lines = fixture_lines(C);
        let mut rig = Rig::new(served());
        let mut from = 0;
        for cut in cuts {
            rig.play(&lines[from..cut], cut - from);
            rig.restart();
            from = cut;
        }
        rig.play(&lines[from..], lines.len() - from);
        rig.drive_until(finish_time(&lines));
        prop_assert_eq!(rig.report(), reference_c());
        for job in rig.jobs() {
            if rig.riot.serves(&job.game.0) {
                prop_assert_eq!(rig.riot.calls_for(&job.game), 1);
            }
        }
    }
}

/// Fixture A played to its first fetch, the game relaunched (the run closes, so no replay at start adds
/// the job back), then the job removed: a `pending` game with no job, as a rebuild leaves an old gvs game.
fn rig_with_a_jobless_pending_game() -> (Rig, Job) {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.play(&lines[..=upto], 1);
    let job = rig.jobs().remove(0);
    rig.game.relaunch();
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    rig.set_turn(turn);
    rig.kill();
    assert_eq!(StateDb::open(&rig.places.data.state_db()).unwrap().drop_open_jobs(std::slice::from_ref(&job.game)).unwrap(), 1);
    assert!(rig.jobs().is_empty());
    assert!(rig.report().contains("pending: 1"), "{}", rig.report());
    assert_eq!(rig.riot.total_calls(), 0);
    (rig, job)
}

#[test]
fn gvs_jobless_a_pending_game_with_no_job_gets_one_job_at_start_and_keeps_it() {
    let (mut rig, lost) = rig_with_a_jobless_pending_game();
    rig.restart();
    let jobs = rig.jobs();
    assert_eq!(jobs.len(), 1, "GVS-jobless: the pending game got no job");
    assert_eq!((&jobs[0].game, jobs[0].ended_at, &jobs[0].state), (&lost.game, lost.ended_at, &lost.state));
    rig.restart();
    assert_eq!(rig.jobs(), jobs);
}

#[test]
fn gvs_jobless_a_rebuild_while_running_queues_the_job_too() {
    let (mut rig, lost) = rig_with_a_jobless_pending_game();
    rig.restart();
    StateDb::open(&rig.places.data.state_db()).unwrap().drop_open_jobs(std::slice::from_ref(&lost.game)).unwrap();
    let turn = rig.rt().handle(Wake::Rebuild).unwrap();
    rig.set_turn(turn);
    assert_eq!(rig.jobs().len(), 1, "GVS-jobless: a rebuild left the pending game with no job");
}

/// A world with set A in it, and a mark in `state.db` for it.
fn rig_with_a_mark() -> Rig {
    let (_, rig) = uninterrupted(&fixture_lines(A));
    let games: Vec<String> = summaries_of_series("a77ea608").into_keys().collect();
    let sql = format!(
        "INSERT INTO web_tourney(bracket_set, games, series_key, series_name, tourney, round, url, at) \
           VALUES (7, '{}', 'cup', 'Cup', 'Cup #1', 'Final', 'https://www.start.gg/x', 20); \
         INSERT INTO settings(key, value) VALUES ('startgg_user', 'a1b2c3d4'), ('startgg_player', '77')",
        serde_json::to_string(&games).unwrap()
    );
    open_state(&rig).db().execute_batch(&sql).unwrap();
    rig
}

fn open_state(rig: &Rig) -> StateDb {
    StateDb::open(&rig.places.data.state_db()).unwrap()
}

/// The sets with a mark in the journal.
fn marked_sets(rig: &Rig) -> Vec<String> {
    let journal = journal_store::views::Reader::open_whole(&rig.places.data.journal_db()).unwrap().unwrap();
    journal.rows("SELECT substr(series_id, 1, 8) || ' ' || bracket_set FROM set_tourney", [], |r| r.get(0)).unwrap()
}

#[test]
fn wsg_again_the_marks_are_put_in_the_journal_when_told_and_at_every_start() {
    let mut rig = rig_with_a_mark();
    assert!(marked_sets(&rig).is_empty());
    let turn = rig.rt().handle(Wake::Marks).unwrap();
    assert!(turn.changed);
    assert_eq!(marked_sets(&rig), ["a77ea608 7"]);
    let turn = rig.rt().handle(Wake::Marks).unwrap();
    assert!(!turn.changed, "nothing to write");
    rig.kill();
    std::fs::remove_file(rig.places.data.journal_db()).unwrap();
    rig.restart();
    assert_eq!(marked_sets(&rig), ["a77ea608 7"], "a journal made again");
}

/// TOUR-stamp: a placement that came with no new game reaches the journal.
#[test]
fn tour_stamp_a_mark_whose_placement_alone_changed_is_written() {
    let mut rig = rig_with_a_mark();
    rig.rt().handle(Wake::Marks).unwrap();
    open_state(&rig).db().execute_batch("UPDATE web_tourney SET placement = 5").unwrap();
    assert!(rig.rt().handle(Wake::Marks).unwrap().changed, "TOUR-stamp: the journal was not written");
    let journal = journal_store::views::Reader::open_whole(&rig.places.data.journal_db()).unwrap().unwrap();
    let placement: Option<i64> = journal.query_row("SELECT placement FROM set_tourney", [], |r| r.get(0)).unwrap();
    assert_eq!(placement, Some(5), "TOUR-stamp: the journal has the placement of before");
}

#[test]
fn tour_rule_a_journal_of_the_version_before_is_made_again_with_its_marks() {
    let mut rig = rig_with_a_mark();
    rig.restart();
    rig.kill();
    let old = format!(
        "ATTACH '{}' AS j; UPDATE j.meta SET value = '15' WHERE key = 'schema_version'; UPDATE j.set_tourney SET round = 'old'",
        rig.places.data.journal_db().display()
    );
    open_state(&rig).db().execute_batch(&old).unwrap();
    rig.restart();
    let journal = journal_store::views::Reader::open_whole(&rig.places.data.journal_db()).unwrap().expect("TOUR-rule: not made again");
    let marks: Vec<String> = journal.rows("SELECT bracket_set || ' ' || round FROM set_tourney", [], |r| r.get(0)).unwrap();
    assert_eq!(marks, ["7 Final"], "TOUR-rule: the marks were not kept");
}

#[test]
fn wsg_again_a_rebuild_keeps_the_marks() {
    let mut rig = rig_with_a_mark();
    rig.restart();
    rig.rt().handle(Wake::Rebuild).unwrap();
    assert_eq!(marked_sets(&rig), ["a77ea608 7"]);
}

#[test]
fn wsg_again_a_mark_whose_games_are_not_one_set_goes_and_is_looked_for_again() {
    let mut rig = rig_with_a_mark();
    let one_less = "UPDATE web_tourney SET games = json_remove(games, '$[0]')";
    open_state(&rig).db().execute_batch(one_less).unwrap();
    rig.rt().handle(Wake::Marks).unwrap();
    assert!(marked_sets(&rig).is_empty());
    let count = |sql: &str| -> i64 { open_state(&rig).db().query_row(sql, [], |r| r.get(0)).unwrap() };
    assert_eq!(count("SELECT count(*) FROM web_tourney"), 0);
    assert_eq!(count("SELECT json_array_length(value) FROM settings WHERE key = 'startgg_looks'"), 1);
}

/// MRG-rebuild: a merge the journal does not hold yet (made while the app was closed, or by the site) is made at the next
/// start, and kept by a rebuild.
#[test]
fn mrg_rebuild_a_start_brings_the_journal_to_a_merge_it_lacks() {
    let (_, mut rig) = uninterrupted(&fixture_lines(C));
    let sets = |rig: &Rig| -> Vec<(String, String)> {
        let journal = journal_store::views::Reader::open_whole(&rig.places.data.journal_db()).unwrap().unwrap();
        let sql = "SELECT s.series_id, (SELECT json_group_array(game_id) FROM (SELECT game_id FROM games g WHERE g.series_id = s.series_id \
                   ORDER BY started_at, game_id)) FROM sets s ORDER BY s.started_at";
        journal.rows(sql, [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
    };
    let before = sets(&rig);
    assert!(before.len() >= 2);
    let groups: Vec<Vec<String>> = before[..2].iter().map(|(_, games)| serde_json::from_str(games).unwrap()).collect();
    rig.kill();
    let merge = journal_store::merges::Choice { at: 1, kind: journal_store::merges::Kind::Merge, by: journal_store::merges::By::Hand, groups: groups.clone() };
    journal_store::merges::add(open_state(&rig).db(), &merge, false).unwrap();
    rig.restart();
    let after = sets(&rig);
    assert_eq!(after.len(), before.len() - 1, "MRG-rebuild: the start did not make the merge");
    assert_eq!((after[0].0.as_str(), serde_json::from_str::<Vec<String>>(&after[0].1).unwrap()), (before[0].0.as_str(), groups.concat()));
    rig.rt().handle(Wake::Rebuild).unwrap();
    assert_eq!(sets(&rig), after, "MRG-rebuild: a rebuild undid the merge");
}

/// The past games of the linked player, all of them the PC never saw.
fn past_site(sets: u32) -> site::Site {
    let set = |site: site::Site, n: u32| site.with(n, &[site::won(2 * n, -100 * i64::from(n)), site::lost(2 * n + 1, 4 - 100 * i64::from(n))]);
    (1..=sets).fold(site::Site::new(FIXTURE_SELF), set)
}

fn past_in(rig: &Rig) -> i64 {
    let journal = Reader::open_whole(&rig.places.data.journal_db()).unwrap().unwrap();
    journal.query_row("SELECT count(*) FROM games WHERE past = 1", [], |r| r.get(0)).unwrap()
}

/// Whether the journal was made again because of it.
fn settle_past(rig: &mut Rig) -> bool {
    let turn = rig.rt().handle(Wake::Past).unwrap();
    let made = turn.events.iter().any(|e| matches!(e, Event::Rebuilt { .. }));
    rig.set_turn(turn);
    made
}

/// PST-stamp: the journal is made again when the link has other past games for it, and only then.
#[test]
fn pst_stamp_the_journal_follows_what_the_link_gave() {
    let (alone, mut rig) = uninterrupted(&fixture_lines(A));
    assert!(!settle_past(&mut rig), "no link, nothing to do");
    site::link(&mut open_state(&rig), site::SEALED);
    let mut site = past_site(2);
    site.keep(&rig.places.data);
    assert!(settle_past(&mut rig));
    assert!(rig.turn().changed);
    assert_eq!(past_in(&rig), 4);
    assert!(!settle_past(&mut rig), "it has them");
    site.past.rev = 2;
    site.keep(&rig.places.data);
    assert!(!settle_past(&mut rig), "a newer list with the same games");

    // At a start, before anything is read.
    rig.kill();
    past_site(3).keep(&rig.places.data);
    rig.restart();
    assert_eq!(past_in(&rig), 6);
    let went = Went { new: 6, filled: 0, clashes: 0 };
    assert!(rig.turn().events.contains(&Event::PastGames(went)), "{:?}", rig.turn().events);
    rig.restart();
    assert!(!rig.turn().events.iter().any(|e| matches!(e, Event::PastGames(_))), "made once");

    assert!(open_state(&rig).set_link(None, None).unwrap());
    assert!(settle_past(&mut rig));
    assert_eq!(past_in(&rig), 0);
    assert_eq!(std::fs::read_dir(rig.places.data.past()).unwrap().count(), 0, "gone from the disk");
    assert_eq!(rig.report(), alone);
}

/// PST-fill: the site's stats of a game come in when this PC gives up on its own, without another list.
#[test]
fn pst_fill_a_game_this_pc_gives_up_on_gets_the_sites_stats() {
    let lines = fixture_lines(A);
    let (_, whole) = uninterrupted(&lines);
    let last = whole.jobs().pop().unwrap().game;
    let mut served = served();
    let summary: serde_json::Value = serde_json::from_slice(&served.remove(&last.0).unwrap()).unwrap();
    let mut rig = Rig::new(served);
    rig.play(&lines, 1);
    let job = rig.jobs().pop().unwrap();
    assert_eq!(job.game, last);
    let mut site = site::Site::new(FIXTURE_SELF);
    let players = summary["GameInfo"]["Teams"].as_array().unwrap().iter().flat_map(|team| team["Players"].as_array().unwrap());
    let mut players: Vec<String> = players.map(|player| player["PUUID"].as_str().unwrap().to_lowercase()).collect();
    players.sort_by_key(|player| player != FIXTURE_SELF);
    let players = players.iter().map(|player| site::site_id(player)).collect();
    site.copies.insert(job.game.0.clone(), site::as_copy(&summary, &site::riot_id).to_string());
    let game = past::PastGame { id: job.game.0.clone(), players };
    site.past.sets.push(past::PastSet { id: summary["SeriesInfo"]["SeriesID"].as_str().unwrap().into(), games: vec![game] });
    site::link(&mut open_state(&rig), site::SEALED);
    site.keep(&rig.places.data);
    assert!(!settle_past(&mut rig), "it is still asked for");

    rig.drive_until(LogTime(job.ended_at.0 + 2_000_000));
    assert_eq!(rig.jobs().pop().unwrap().state, FetchState::GaveUp(GiveUp::OutOfAttempts));
    assert!(rig.report().contains("pending: 0  log-only: 0"), "{}", rig.report());
}

/// PST-playing: not while a game is played. It is done at the first wake after it.
#[test]
fn pst_playing_the_recount_waits_for_the_game_to_end() {
    let lines = fixture_lines(A);
    let (alone, _) = uninterrupted(&lines);
    let second_start = story_lines(&lines).into_iter().filter(|(_, s)| s.iter().any(|s| started(&s.kind).is_some())).nth(1).unwrap().0;
    let mut rig = Rig::new(served());
    site::link(&mut open_state(&rig), site::SEALED);
    past_site(2).keep(&rig.places.data);
    rig.play(&lines[..=second_start], 1);
    rig.drive_for(60_000);
    assert!(!settle_past(&mut rig), "a game is on");
    rig.drive_for(30_000);
    assert_eq!(past_in(&rig), 0);
    rig.play(&lines[second_start + 1..], 1);
    rig.drive_until(finish_time(&lines));
    assert_eq!(past_in(&rig), 4);
    assert_eq!(rig.report(), alone.replace("past games: 0", "past games: 4"), "nothing of the set that was on is lost");
}

#[test]
fn gvs_old_a_jobless_game_ended_days_ago_gets_one_last_try_at_once() {
    let (mut rig, lost) = rig_with_a_jobless_pending_game();
    rig.clock.set(LogTime(lost.ended_at.0 + 3 * 86_400_000));
    rig.restart();
    rig.drive_for(3_600_000);
    assert_eq!(rig.riot.total_calls(), 1, "GVS-old: a game past the 24 h limit gets one last try, at this start");
    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    assert!(rig.report().contains("pending: 0  log-only: 0"), "{}", rig.report());
    // When Riot no longer serves it, that one try ends it: log-only, never asked again.
    let (mut rig, lost) = rig_with_a_jobless_pending_game();
    rig.riot.set_answer(Some(Outcome::NotPublished));
    rig.clock.set(LogTime(lost.ended_at.0 + 3 * 86_400_000));
    rig.restart();
    rig.drive_for(3_600_000);
    assert_eq!(rig.riot.total_calls(), 1, "GVS-old");
    assert_eq!(rig.jobs()[0].state, FetchState::GaveUp(GiveUp::OutOfAttempts));
    assert!(rig.report().contains("pending: 0  log-only: 1"), "{}", rig.report());
    rig.kill();
    rig.restart();
    rig.drive_for(3_600_000);
    assert_eq!(rig.riot.total_calls(), 1, "GVS-old: never asked again");
}

#[test]
fn gvs_recent_a_jobless_game_ended_minutes_ago_gets_its_one_lookup() {
    let (mut rig, lost) = rig_with_a_jobless_pending_game();
    rig.clock.set(LogTime(lost.ended_at.0 + 600_000));
    rig.restart();
    rig.drive_for(3_600_000);
    assert_eq!(rig.riot.calls_for(&lost.game), 1, "GVS-recent: a game under 24 h was not looked up once");
    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    assert!(rig.report().contains("recorded: 1  pending: 0"), "{}", rig.report());
}

#[test]
fn every_fixture_through_the_runtime_matches_the_oracle() {
    let mut rig = Rig::new(served());
    for (i, name) in fixture_names().iter().enumerate() {
        if i > 0 {
            rig.game.relaunch();
        }
        let lines = fixture_lines(&name.replace(".kept.log.gz", ""));
        rig.play(&lines, 500);
        rig.drive_until(finish_time(&lines));
    }
    let report = rig.report();
    assert!(report.contains("sets: 33  games: 148  recorded: 60  pending: 0  log-only: 88  unreadable: 0"), "{report}");
    assert!(report.contains("anomalies: 0 tracking"), "{report}");
    let jobs = rig.jobs();
    assert_eq!(jobs.iter().filter(|j| j.state == FetchState::Done).count(), 60);
    assert_eq!(jobs.iter().filter(|j| j.state == FetchState::GaveUp(GiveUp::OutOfAttempts)).count(), 88);
    assert_eq!(jobs.len(), 148);
    assert_eq!(rig.riot.total_calls(), 60 + 88 * 5);
}

#[test]
fn a_job_whose_summary_is_already_on_disk_makes_no_request() {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.play(&lines[..=upto], 1);
    let job = rig.jobs().remove(0);
    rig.drive_until(LogTime(job.ended_at.0 + 14_999));
    assert_eq!(rig.riot.total_calls(), 0);
    // The bytes of a result that arrived late are on disk when the job comes due.
    leave_bytes_on_disk(&rig, &job.game);
    rig.clock.set(LogTime(job.ended_at.0 + 15_000));
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert!(turn.start_fetch.is_none(), "an attempt started for a game whose summary is on disk");
    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    assert!(rig.report().contains("recorded: 1"), "{}", rig.report());
    assert_eq!(rig.riot.total_calls(), 0);
}

#[test]
fn one_client_check_per_minute_however_many_jobs_wait() {
    let lines = fixture_lines(A);
    let third = story_lines(&lines)
        .into_iter()
        .filter(|(_, stories)| stories.iter().any(|s| is_fetch_wanted(&s.kind)))
        .nth(2)
        .expect("fixture A has more than two games")
        .0;
    let mut rig = Rig::new(served());
    rig.riot.set_client(false);
    rig.play(&lines[..=third], 1);
    rig.drive_for(3_600_000);
    assert_eq!(rig.jobs().len(), 3);
    assert!(rig.jobs().iter().all(|j| j.state == FetchState::WaitingForClient { requests: 0 }));

    rig.riot.set_client(true);
    rig.riot.set_silent(true);
    let start = rig.clock.get().0;
    let turn = rig.rt().handle(Wake::Lockfile).unwrap();
    rig.set_turn(turn);
    // Wakes at +0, +60 s and +120 s: three checks in three minutes, not one per job per minute.
    rig.drive_until(LogTime(start + 179_999));
    assert_eq!(rig.riot.total_calls(), 3);
    assert!(rig.jobs().iter().all(|j| !matches!(j.state, FetchState::GaveUp(_) | FetchState::Done)));
}

#[test]
fn a_locked_leftover_tmp_file_does_not_stop_the_start() {
    use std::os::windows::fs::OpenOptionsExt;
    let rig = Rig::unstarted(served());
    let data = &rig.places.data;
    data.create().unwrap();
    let mut held = Vec::new();
    for dir in [data.logs(), data.summaries_dir(), data.names_dir()] {
        let path = dir.join("x.tmp");
        std::fs::write(&path, b"junk").unwrap();
        held.push(std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap());
    }
    let (_rt, turn) =
        Runtime::start_with_sink(rig.places.clone(), Box::new(rig.clock.clone()), rig.riot.clone(), |log| Box::new(log))
            .expect("a locked leftover must not stop the start");
    assert!(turn.events.contains(&Event::RunFilesSkipped { count: 1 }), "{:?}", turn.events);
    assert!(turn.events.contains(&Event::LeftoversKept { count: 2 }), "{:?}", turn.events);
}

#[test]
fn a_run_closed_by_repair_at_start_reaches_the_journal() {
    let lines = fixture_lines(A);
    let mut rig = Rig::unstarted(served());
    // A first start leaves a usable, empty journal.db: only a repair can make the next start rebuild.
    rig.restart();
    rig.kill();
    let logs = rig.places.data.logs();
    // An old run that was never closed (the app died), holding the whole first fixture.
    let opened = time_of(&lines[0]).0;
    let mut old = format!("#run v1 file_id=0000000000000abc start=0 opened_at={opened}\n");
    for (i, line) in lines.iter().enumerate() {
        old.push_str(&format!("{}\t{line}\n", (i as u64 + 1) * 100));
    }
    std::fs::write(logs.join(format!("run-{opened:013}.log")), old).unwrap();
    // A newer run is present, so the old one is not the one to keep following.
    let newer = opened + 1_000_000_000;
    std::fs::write(
        logs.join(format!("run-{newer:013}.log")),
        format!("#run v1 file_id=0000000000000def start=0 opened_at={newer}\n"),
    )
    .unwrap();

    rig.restart();
    let counts = rig.report().lines().nth(1).unwrap().to_string();
    assert!(!counts.starts_with("sets: 0"), "{counts}");
}

#[test]
fn a_turn_that_stores_a_game_reports_a_change() {
    let lines = fixture_lines(A);
    let start = first_line_with(&lines, |k| matches!(k, StoryKind::GameStarted { .. }));
    let mut rig = Rig::new(served());
    assert!(rig.turn().changed, "the first turn reads as changed");
    rig.play(&lines[..start], start.max(1));
    rig.game.append(&lines[start..=start]);
    rig.clock.advance_to(time_of(&lines[start]));
    let turn = rig.rt().handle(Wake::Log).unwrap();
    assert!(turn.changed);
}

#[test]
fn an_idle_timer_turn_reports_no_change() {
    let mut rig = Rig::new(served());
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert!(!turn.changed);
}

/// Cabinet training in a private lobby (ids made up, address masked): an online series whose games
/// are each followed by the bot lines. G1 ends `complete`, so a fetch is wanted before the bot line.
fn cabinet_lines() -> Vec<String> {
    let games = [
        ("0a0a0a0a-1111-4222-8333-444444444441", "18.52.10", "18.55.00", "complete"),
        ("0a0a0a0a-1111-4222-8333-444444444442", "18.55.20", "18.58.40", "end_requested"),
    ];
    let mut v = vec![
        "[2026.11.21-18.51.30:100][  1]LogLionSeriesManager: starting new online series 5a5a5a5a-6b6b-4c7c-8d8d-9e9e9e9e9e9e from 203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]".to_string(),
        "[2026.11.21-18.51.31:200][  2]LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]".to_string(),
        "[2026.11.21-18.51.50:500][  5]LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]".to_string(),
    ];
    for (id, start, end, result) in games {
        v.push(format!("[2026.11.21-{start}:000][ 10]LogLionSeriesManager: game started [game-id: {id}]"));
        v.push(format!("[2026.11.21-{end}:000][ 12]LogLionGameMode: Completed ProcessEndOfGame for {id}: Result:ELionMegaPacketOutcomeResult::{result}"));
        v.push(format!("[2026.11.21-{end}:001][ 12]LogLionSeries: StartOnlineGame ELionSeriesState::PostMatch"));
        v.push(format!("[2026.11.21-{end}:100][ 13]LogLionGameMode: Destroy BotController"));
        v.push(format!("[2026.11.21-{end}:101][ 13]LogLionGameMode: Destroy MLBotController"));
    }
    v.push("[2026.11.21-18.59.00:000][ 20]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]".to_string());
    v
}

#[test]
fn a_dropped_set_makes_no_request() {
    let lines = cabinet_lines();
    let end = lines.iter().position(|l| l.contains("::complete")).unwrap();
    let mut rig = Rig::new(served());
    rig.play(&lines[..=end], 1);
    assert_eq!(rig.jobs().len(), 1, "the complete end asked for a fetch");
    let bot = lines.iter().position(|l| l.contains("Destroy BotController")).unwrap();
    rig.play(&lines[end + 1..=bot], bot - end);
    assert!(
        rig.turn().events.contains(&Event::SetDropped { series: "5a5a5a5a-6b6b-4c7c-8d8d-9e9e9e9e9e9e".into(), games: 1 }),
        "a dropped set is told to app.log: {:?}",
        rig.turn().events
    );
    rig.play(&lines[bot + 1..], 1);
    assert!(rig.jobs().is_empty(), "the bot line dropped the job before its first attempt");
    rig.drive_until(finish_time(&lines));
    assert_eq!(rig.riot.total_calls(), 0);
    let report = rig.report();
    assert!(report.contains("sets: 0  games: 0"), "{report}");
    assert!(report.contains("anomalies: 0 tracking"), "{report}");
}

/// Cabinet training quit after one game with no reset (ids made up, address masked): the series goes
/// Idle before its bot lines. The end is `complete` here, so a fetch is wanted before the bot line.
fn one_game_cabinet_lines() -> Vec<String> {
    let id = "0a0a0a0a-1111-4222-8333-444444444441";
    vec![
        "[2026.11.21-18.51.30:100][  1]LogLionSeriesManager: starting new online series 5a5a5a5a-6b6b-4c7c-8d8d-9e9e9e9e9e9e from 203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]".to_string(),
        "[2026.11.21-18.51.31:200][  2]LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]".to_string(),
        "[2026.11.21-18.51.50:500][  5]LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]".to_string(),
        format!("[2026.11.21-18.52.10:000][ 10]LogLionSeriesManager: game started [game-id: {id}]"),
        format!("[2026.11.21-18.55.00:000][ 12]LogLionGameMode: Completed ProcessEndOfGame for {id}: Result:ELionMegaPacketOutcomeResult::complete"),
        "[2026.11.21-18.55.00:010][ 12]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]".to_string(),
        "[2026.11.21-18.55.00:150][ 13]LogLionGameMode: Destroy BotController".to_string(),
        "[2026.11.21-18.55.00:151][ 13]LogLionGameMode: Destroy MLBotController".to_string(),
        "[2026.11.21-18.55.05:000][ 20]LogLionSeriesManager: Series ended, trimming allocator caches.".to_string(),
    ]
}

#[test]
fn a_set_closed_just_before_its_bot_line_is_dropped_with_its_fetch() {
    let lines = one_game_cabinet_lines();
    let idle = lines.iter().position(|l| l.contains("State::Idle")).unwrap();
    let mut rig = Rig::new(served());
    rig.play(&lines[..=idle], 1);
    assert_eq!(rig.jobs().len(), 1, "the complete end asked for a fetch");
    let bot = idle + 1;
    rig.play(&lines[bot..=bot], 1);
    assert!(
        rig.turn().events.contains(&Event::SetDropped { series: "5a5a5a5a-6b6b-4c7c-8d8d-9e9e9e9e9e9e".into(), games: 1 }),
        "a dropped set is told to app.log: {:?}",
        rig.turn().events
    );
    assert!(rig.jobs().is_empty(), "the late bot line dropped the job before its first attempt");
    rig.play(&lines[bot + 1..], 1);
    rig.drive_until(finish_time(&lines));
    assert_eq!(rig.riot.total_calls(), 0);
    let report = rig.report();
    assert!(report.contains("sets: 0  games: 0"), "{report}");
    assert!(report.contains("anomalies: 0 tracking"), "{report}");
}

// ---- regions ---------------------------------------------------------------------------------

fn region_key(s: &str) -> RegionKey {
    RegionKey::parse(s).unwrap()
}

/// Fixture A up to and including the first line that wants a fetch: one online game.
fn one_game() -> Vec<String> {
    let lines = fixture_lines(A);
    let upto = first_line_with(&lines, is_fetch_wanted);
    lines[..=upto].to_vec()
}

/// `one_game()` with a region line in front, as a run the app saw from its first line.
fn with_region(key: &str) -> Vec<String> {
    let game = one_game();
    let mut lines = vec![region_line(key, &game[0])];
    lines.extend(game);
    lines
}

fn regions_asked(rig: &Rig) -> Vec<Option<String>> {
    let jobs = rig.jobs();
    assert_eq!(jobs.len(), 1, "one game, one job");
    rig.riot.regions_for(&jobs[0].game)
}

#[test]
fn a_europe_run_fetches_with_region_eu() {
    let mut rig = Rig::new(served());
    rig.play_all(&with_region("eu"));
    let jobs = rig.jobs();
    assert_eq!(jobs[0].region, Some(region_key("eu")));
    assert_eq!(jobs[0].state, FetchState::Done);
    assert_eq!(regions_asked(&rig), vec![Some("eu".to_string())]);
}

#[test]
fn a_run_without_a_region_line_fetches_with_none() {
    let mut rig = Rig::new(served());
    rig.play_all(&one_game());
    assert_eq!(rig.jobs()[0].region, None);
    assert_eq!(regions_asked(&rig), vec![None]);
}

/// The game wrote `lines` before the app started; the app starts at `at` while `Lion.log` is fresh.
fn start_late(lines: &[String], at: LogTime) -> Rig {
    let mut rig = Rig::unstarted(served());
    rig.game.append(lines);
    rig.clock.set(at);
    rig.restart();
    rig
}

#[test]
fn late_region_an_app_started_mid_session_fetches_with_the_sessions_region() {
    let lines = with_region("eu");
    let mut rig = start_late(&lines, last_time(&lines));
    rig.drive_until(finish_time(&lines));
    let regions = rig.jobs().into_iter().map(|j| j.region).collect::<Vec<_>>();
    assert_eq!(regions, vec![Some(region_key("eu"))], "LATE-region");
    assert_eq!(regions_asked(&rig), vec![Some("eu".to_string())], "LATE-region");
}

#[test]
fn late_catchup_games_played_before_the_app_started_are_recorded_and_fetched_once() {
    let lines = fixture_lines(A);
    let (want, clean) = uninterrupted(&lines);
    let mut rig = start_late(&lines, LogTime(last_time(&lines).0 + 300_000));
    rig.drive_until(finish_time(&lines));
    let games = |rig: &Rig| rig.jobs().into_iter().map(|j| j.game).collect::<Vec<_>>();
    assert_eq!(games(&rig), games(&clean), "LATE-catchup: the same games want a lookup as when the app was open");
    for job in rig.jobs() {
        assert_eq!(job.state, FetchState::Done, "LATE-catchup");
        assert_eq!(rig.riot.calls_for(&job.game), 1, "LATE-catchup");
    }
    assert_eq!(rig.report(), want, "LATE-catchup");
}

/// The app closes in the middle of a session. The session ends, the game starts again and its log grows past the
/// saved position before the app opens.
#[test]
fn session_late_a_longer_new_session_is_recorded_from_its_first_game() {
    let (old, new) = (fixture_lines(B), fixture_lines(C));
    let last = game_ids(&old, started).pop().unwrap();
    let cut = first_line_with(&old, |k| started(k) == Some(&last));
    let games = |rig: &Rig| rig.jobs().into_iter().map(|j| j.game).collect::<Vec<_>>();
    let log_len = |rig: &Rig| std::fs::metadata(rig.places.log_dir.join("Lion.log")).unwrap().len();

    let mut clean = Rig::new(served());
    clean.play_all(&old);
    clean.game.relaunch();
    clean.play_all(&new);

    let mut rig = Rig::new(served());
    rig.play(&old[..cut], cut);
    let saved_end = log_len(&rig);
    rig.kill();
    rig.game.append(&old[cut..]);
    rig.game.relaunch();
    rig.game.append(&new);
    assert!(log_len(&rig) > saved_end, "the new log is longer than the saved position");
    rig.clock.set(LogTime(last_time(&new).0 + 300_000));
    rig.restart();
    rig.drive_until(finish_time(&new));

    let recorded = games(&rig);
    let lost: Vec<GameId> = game_ids(&new, ended).into_iter().filter(|g| !recorded.contains(g)).collect();
    assert_eq!(lost, vec![], "SESSION-late: games of the new session never recorded");
    assert_eq!(recorded, games(&clean), "SESSION-late: the same games want a lookup as when the app was open");
    for job in rig.jobs().iter().filter(|job| rig.riot.serves(&job.game.0)) {
        assert_eq!(job.state, FetchState::Done, "SESSION-late: {}", job.game.0);
        assert_eq!(rig.riot.calls_for(&job.game), 1, "SESSION-late: {}", job.game.0);
    }
    assert_eq!(rig.report(), clean.report(), "SESSION-late");
}

#[test]
fn a_pending_fetch_keeps_its_region_when_the_game_is_reopened_elsewhere() {
    let mut rig = Rig::new(served());
    rig.riot.set_client(false);
    let first = with_region("eu");
    rig.play(&first, first.len());
    let game = rig.jobs().remove(0).game;
    assert_eq!(rig.riot.calls_for(&game), 0, "no client, no attempt yet");

    // The game is closed and opened again on an Americas account before the result was fetched.
    rig.game.relaunch();
    let elsewhere = restamp(&[region_line("am", &first[0])], LogTime(last_time(&first).0 + 60_000));
    rig.play(&elsewhere, 1);
    rig.riot.set_client(true);
    rig.drive_for(3_600_000);

    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    assert_eq!(rig.riot.regions_for(&game), vec![Some("eu".to_string())]);
}

#[test]
fn a_restart_in_the_middle_of_a_run_keeps_the_region() {
    let lines = with_region("eu");
    let (head, last) = lines.split_at(lines.len() - 1);
    let mut rig = Rig::new(served());
    rig.play(head, head.len());
    assert!(rig.jobs().is_empty(), "the game has not ended yet");
    rig.restart();
    rig.play_all(last);
    assert_eq!(rig.jobs()[0].region, Some(region_key("eu")));
    assert_eq!(regions_asked(&rig), vec![Some("eu".to_string())]);
}

#[test]
fn two_region_lines_that_disagree_mean_none() {
    let game = one_game();
    let mut lines = vec![region_line("am", &game[0]), region_line("eu", &game[0])];
    lines.extend(game);
    let mut rig = Rig::new(served());
    rig.play_all(&lines);
    assert_eq!(rig.jobs()[0].region, None);
    assert_eq!(regions_asked(&rig), vec![None]);
}

/// Writes `lines` in one go and drives the runtime by hand, collecting every event.
fn events_of(rig: &mut Rig, lines: &[String]) -> Vec<Event> {
    rig.clock.advance_to(last_time(lines));
    rig.game.append(lines);
    let end = last_time(lines).0 + 1_000_000;
    let mut events = Vec::new();
    let mut turn = rig.rt().handle(Wake::Log).unwrap();
    loop {
        events.extend(std::mem::take(&mut turn.events));
        if let Some(FetchOrder { game, region, retry }) = turn.start_fetch.take() {
            let result = rig.riot.fetch_summary(&game, region.as_ref(), retry);
            turn = rig.rt().handle(Wake::FetchDone { game, result }).unwrap();
        } else if turn.next_wake.0 <= end {
            rig.clock.advance_to(turn.next_wake);
            turn = rig.rt().handle(Wake::Timer).unwrap();
        } else {
            return events;
        }
    }
}

fn run_regions(events: &[Event]) -> Vec<RunRegion> {
    events.iter().filter_map(|e| if let Event::RunRegion(r) = e { Some(r.clone()) } else { None }).collect()
}

#[test]
fn the_run_and_the_fetch_report_their_region() {
    let mut rig = Rig::new(served());
    let events = events_of(&mut rig, &with_region("eu"));
    assert_eq!(run_regions(&events), vec![RunRegion::Known(region_key("eu"))]);
    let fetched: Vec<&Event> = events.iter().filter(|e| matches!(e, Event::FetchFinished { .. })).collect();
    assert_eq!(fetched.len(), 1);
    assert!(
        matches!(fetched[0], Event::FetchFinished { region: Some(r), outcome: Outcome::Saved, .. } if *r == region_key("eu")),
        "{:?}",
        fetched[0]
    );
}

#[test]
fn a_run_with_no_region_says_so_once_when_it_ends() {
    let mut rig = Rig::new(served());
    let lines = one_game();
    let mut events = events_of(&mut rig, &lines);
    assert_eq!(run_regions(&events), vec![], "nothing is said while the run may still show its region");
    rig.game.relaunch();
    events.extend(rig.rt().handle(Wake::Log).unwrap().events);
    assert_eq!(run_regions(&events), vec![RunRegion::Unknown]);
    assert!(events.iter().any(|e| matches!(e, Event::FetchFinished { region: None, .. })));
}

#[test]
fn a_run_with_two_regions_reports_the_conflict() {
    let game = one_game();
    let mut lines = vec![region_line("am", &game[0]), region_line("eu", &game[0])];
    lines.extend(game);
    let mut rig = Rig::new(served());
    let events = events_of(&mut rig, &lines);
    assert_eq!(run_regions(&events).last(), Some(&RunRegion::Conflicted));
}

// ---- accounts --------------------------------------------------------------------------------

const OTHER_PLAYER: &str = "00000000-0000-5000-8000-0000000000aa";

/// The icon generator's line that carries a player id, with the `[stamp][frame]` of `like`.
fn player_line(id: &str, like: &str) -> String {
    let prefix = region_line("x", like);
    let prefix = &prefix[..prefix.find("LogLionOnlinePlatformSubsystem").unwrap()];
    format!("{prefix}LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo [{id}X=150.000 Y=150.000]")
}

/// The account of every run the journal knows, oldest first.
fn run_accounts(rig: &Rig) -> Vec<String> {
    let journal = Journal::open(&rig.places.data.journal_db()).unwrap().expect("journal.db is usable");
    journal_store::runlog::run_files(&rig.places.data.logs())
        .unwrap()
        .iter()
        .map(|path| journal_store::runlog::RunReader::open(path).unwrap().name().to_string())
        .map(|run| journal.run_account(&run).unwrap())
        .collect()
}

#[test]
fn a_player_line_names_the_runs_account_and_never_adds_an_identity() {
    let game = one_game();
    let mut rig = Rig::new(served());
    rig.riot.set_client(false);
    // The run's first player line, then a friend's: only the first counts, and only it is stored.
    let lines = vec![player_line(OTHER_PLAYER, &game[0]), player_line(FIXTURE_SELF, &game[0])];
    rig.play(&lines, lines.len());
    assert_eq!(run_accounts(&rig), [OTHER_PLAYER]);
    assert_eq!(StateDb::open(&rig.places.data.state_db()).unwrap().identities().unwrap(), Vec::<String>::new());
    let stored = std::fs::read_dir(rig.places.data.logs())
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect::<String>();
    assert!(stored.contains(OTHER_PLAYER) && !stored.contains(FIXTURE_SELF), "only the first player line is on disk");
}

#[test]
fn late_player_a_session_read_at_start_takes_its_first_player_line() {
    let game = one_game();
    let lines = vec![player_line(FIXTURE_SELF, &game[0]), player_line(OTHER_PLAYER, &game[0])];
    let mut rig = Rig::unstarted(served());
    rig.riot.set_client(false);
    rig.game.append(&lines);
    rig.restart();
    assert_eq!(run_accounts(&rig), [FIXTURE_SELF], "LATE-player");
    let stored = std::fs::read_dir(rig.places.data.logs())
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect::<String>();
    assert!(stored.contains(FIXTURE_SELF) && !stored.contains(OTHER_PLAYER), "LATE-player: only the first player line is on disk");
}

#[test]
fn a_fetched_summary_outranks_the_player_line() {
    let game = one_game();
    let mut lines = vec![player_line(OTHER_PLAYER, &game[0])];
    lines.extend(game);
    let mut rig = Rig::new(served());
    rig.play_all(&lines);
    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    // The summary was read as the fixture player: the run is that account's, and the line's
    // other answer is counted as one disagreement.
    assert_eq!(run_accounts(&rig), [FIXTURE_SELF]);
    assert!(rig.report().contains("0 store, 1 account"), "{}", rig.report());
}

/// "Rebuild journal" while a run is open that has stored nothing yet: the rebuild finds no line of
/// it, and the run must still be known to the new journal, or everything played in it afterwards
/// would belong to no account.
#[test]
fn a_rebuild_under_a_run_with_no_lines_keeps_the_run() {
    let game = one_game();
    let mut rig = Rig::new(served());
    rig.riot.set_client(false);
    rig.game.relaunch();
    rig.rt().handle(Wake::Log).unwrap();
    assert_eq!(run_accounts(&rig), [""]);
    rig.rt().handle(Wake::Rebuild).unwrap();
    let line = vec![player_line(OTHER_PLAYER, &game[0])];
    rig.play(&line, 1);
    assert_eq!(run_accounts(&rig), [OTHER_PLAYER]);
}


#[test]
fn nudge_gaveup_a_live_fetch_that_riot_refuses_notes_its_reason() {
    let lines = fixture_lines(A);
    let mut rig = Rig::new(served());
    rig.riot.set_answer(Some(Outcome::UnsupportedRegion));
    rig.play_all(&lines);
    assert_eq!(rig.trouble().as_deref(), Some("the app couldn't find where to look up a game"));
    let mut rig = Rig::new(served());
    rig.riot.set_answer(Some(Outcome::Rejected(403)));
    rig.play_all(&lines);
    assert_eq!(rig.trouble().as_deref(), Some("Riot's service refused a game's stats (403)"));
    // Code 0 is the app's own allowlist refusing an address: nothing Riot said.
    let mut rig = Rig::new(served());
    rig.riot.set_answer(Some(Outcome::Rejected(0)));
    rig.play_all(&lines);
    assert_eq!(rig.trouble(), None, "NUDGE-gaveup: the app's own refusal was blamed on Riot");
}

#[test]
fn nudge_gate_a_log_that_cannot_be_read_but_is_still_written_counts_as_a_game() {
    let mut rig = Rig::unstarted(served());
    // A folder where Lion.log should be: reading fails, and its write time is just now.
    std::fs::create_dir(rig.places.log_dir.join("Lion.log")).unwrap();
    let now = SystemClock.now();
    rig.clock.set(now);
    rig.restart();
    rig.rt().handle(Wake::Timer).unwrap();
    assert!(rig.rt().game_active(now), "NUDGE-gate: a blocked log being written did not count as a game");
    let later = LogTime(now.0 + 120_000);
    assert!(!rig.rt().game_active(later));
}


#[test]
fn nudge_unreadable_a_live_fetch_that_reads_garbage_notes_it() {
    let lines = fixture_lines(A);
    let first = game_ids(&lines, started).remove(0);
    let mut all = served();
    all.insert(first.0.clone(), b"<html>".to_vec());
    let mut rig = Rig::new(all);
    rig.play_all(&lines);
    assert_eq!(rig.trouble().as_deref(), Some("a game's summary couldn't be read"), "NUDGE-unreadable");
    rig.forget_trouble();
    let turn = rig.rt().handle(Wake::Rebuild).unwrap();
    rig.set_turn(turn);
    assert!(rig.report().contains("unreadable: 1"), "{}", rig.report());
    assert_eq!(rig.trouble(), None, "NUDGE-quiet: a rebuild noted trouble");
}

#[test]
fn nudge_quiet_normal_give_ups_note_nothing() {
    let lines = fixture_lines(A);
    let mut rig = Rig::new(Default::default());
    rig.play_all(&lines);
    assert!(rig.jobs().iter().all(|j| j.state == FetchState::GaveUp(GiveUp::OutOfAttempts)));
    assert_eq!(rig.trouble(), None, "NUDGE-quiet: out of attempts noted trouble");
    // Too old: the game ended more than a day before the app saw it.
    let upto = first_line_with(&lines, is_fetch_wanted);
    let mut rig = Rig::new(served());
    rig.game.append(&lines[..=upto]);
    rig.clock.set(LogTime(time_of(&lines[upto]).0 + 25 * 3_600_000));
    rig.rt().handle(Wake::Log).unwrap();
    assert_eq!(rig.jobs()[0].state, FetchState::GaveUp(GiveUp::TooOld));
    assert_eq!(rig.trouble(), None, "NUDGE-quiet: too old noted trouble");
    // A gvs game with no job whose one last try Riot no longer answers: log-only.
    let (mut rig, lost) = rig_with_a_jobless_pending_game();
    rig.riot.set_answer(Some(Outcome::NotPublished));
    rig.clock.set(LogTime(lost.ended_at.0 + 3 * 86_400_000));
    rig.restart();
    rig.drive_for(3_600_000);
    assert!(rig.report().contains("log-only: 1"), "{}", rig.report());
    assert_eq!(rig.trouble(), None, "NUDGE-quiet: a log-only gvs game noted trouble");
}

// ---- last tries for games given up ----------------------------------------------------------

const DAY_MS: i64 = 86_400_000;

/// `lines` played with Riot answering `why` to the live attempt, so the game is given up; then the
/// app is closed, the strip is forgotten and Riot answers normally again.
fn given_up(lines: &[String], why: Outcome) -> (Rig, GameId) {
    let mut rig = Rig::new(served());
    rig.riot.set_answer(Some(why));
    rig.play_all(lines);
    let job = rig.jobs().remove(0);
    assert!(matches!(job.state, FetchState::GaveUp(_)), "{:?}", job.state);
    rig.forget_trouble();
    rig.kill();
    rig.riot.set_answer(None);
    (rig, job.game)
}

/// Starts the app `days` after the last line and drives until every attempt is answered.
fn start_after(rig: &mut Rig, lines: &[String], days: i64) {
    rig.clock.set(LogTime(last_time(lines).0 + days * DAY_MS));
    rig.restart();
    rig.drive_for(600_000);
}

fn is_candidate(rig: &Rig, game: &GameId) -> bool {
    StateDb::open(&rig.places.data.state_db()).unwrap().retry_candidates().unwrap().iter().any(|(job, _)| job.game == *game)
}

#[test]
fn retry_once_a_region_give_up_gets_one_more_attempt_and_never_another() {
    let lines = one_game();
    let (mut rig, game) = given_up(&lines, Outcome::UnsupportedRegion);
    assert_eq!(rig.riot.calls_for(&game), 1);
    rig.riot.set_answer(Some(Outcome::NotPublished));
    rig.riot.set_client_answer(Some("EUW1"));
    start_after(&mut rig, &lines, 3);
    assert_eq!(rig.riot.calls_for(&game), 2, "RETRY-once");
    assert_eq!(rig.jobs()[0].state, FetchState::GaveUp(GiveUp::OutOfAttempts), "RETRY-once");
    assert!(!is_candidate(&rig, &game), "RETRY-once");
    rig.kill();
    start_after(&mut rig, &lines, 4);
    assert_eq!(rig.riot.calls_for(&game), 2, "RETRY-once: the next start sends none");
}

#[test]
fn retry_once_a_start_with_nothing_to_retry_says_so_once() {
    let mut rig = Rig::new(served());
    assert!(rig.turn().events.contains(&Event::RetryRound { games: 0, saved: 0 }));
    let turn = rig.rt().handle(Wake::Timer).unwrap();
    assert!(!turn.events.iter().any(|e| matches!(e, Event::RetryRound { .. })));
}

#[test]
fn retry_once_a_retry_riot_serves_gets_its_stats_and_one_log_line() {
    let lines = one_game();
    let (mut rig, game) = given_up(&lines, Outcome::UnsupportedRegion);
    rig.clock.set(LogTime(last_time(&lines).0 + 3 * DAY_MS));
    rig.restart();
    let order = rig.turn().start_fetch.clone().expect("the retry starts at once");
    assert_eq!((&order.game, order.retry), (&game, true));
    assert!(!rig.turn().events.iter().any(|e| matches!(e, Event::RetryRound { .. })), "not before it is answered");
    let result = rig.riot.fetch_summary(&order.game, order.region.as_ref(), order.retry);
    let turn = rig.rt().handle(Wake::FetchDone { game: order.game, result }).unwrap();
    assert!(turn.events.contains(&Event::RetryRound { games: 1, saved: 1 }), "{:?}", turn.events);
    assert_eq!(rig.jobs()[0].state, FetchState::Done);
    assert!(Journal::open(&rig.places.data.journal_db()).unwrap().unwrap().is_recorded(&game).unwrap());
}

#[test]
fn retry_filled_a_game_the_journal_already_has_stats_for_sends_nothing() {
    let lines = one_game();
    let (mut rig, game) = given_up(&lines, Outcome::UnsupportedRegion);
    let mut journal = Journal::open(&rig.places.data.journal_db()).unwrap().unwrap();
    journal.set_summary_state(&game, journal_store::journal::SummaryState::Recorded).unwrap();
    drop(journal);
    start_after(&mut rig, &lines, 3);
    assert_eq!(rig.riot.calls_for(&game), 1, "RETRY-filled");
}

#[test]
fn retry_noclient_a_retry_the_client_does_not_answer_is_tried_at_the_next_start() {
    let lines = one_game();
    let (mut rig, game) = given_up(&lines, Outcome::UnsupportedRegion);
    rig.riot.set_silent(true);
    start_after(&mut rig, &lines, 3);
    assert_eq!(rig.riot.calls_for(&game), 2);
    assert_eq!(rig.jobs()[0].state, FetchState::GaveUp(GiveUp::Region), "RETRY-noclient: back to its give-up");
    assert!(is_candidate(&rig, &game), "RETRY-noclient");
    rig.kill();
    rig.riot.set_silent(false);
    start_after(&mut rig, &lines, 4);
    assert_eq!((rig.riot.calls_for(&game), &rig.jobs()[0].state), (3, &FetchState::Done), "RETRY-noclient");
}

#[test]
fn retry_live_first_a_live_job_due_at_the_same_moment_goes_first() {
    let lines = fixture_lines(A);
    let wanted: Vec<usize> = story_lines(&lines)
        .into_iter()
        .filter(|(_, stories)| stories.iter().any(|s| is_fetch_wanted(&s.kind)))
        .map(|(i, _)| i)
        .collect();
    let (first, second) = (wanted[0], wanted[1]);
    let (mut rig, old) = given_up(&lines[..=first], Outcome::UnsupportedRegion);
    rig.game.append(&lines[first + 1..=second]);
    rig.clock.set(LogTime(time_of(&lines[second]).0 + 15_000));
    rig.restart();
    let order = rig.turn().start_fetch.clone().expect("an attempt starts");
    assert!(order.game != old && !order.retry, "RETRY-live-first: {order:?}");
    rig.drive_for(600_000);
    assert_eq!(rig.riot.calls_for(&old), 2, "the retry follows the live attempt");
}

#[test]
fn retry_account_a_retry_with_a_region_waits_while_the_client_routes_elsewhere() {
    let lines = with_region("am");
    let (mut rig, game) = given_up(&lines, Outcome::UnsupportedRegion);
    rig.riot.set_client_answer(Some("EUW1"));
    start_after(&mut rig, &lines, 3);
    assert_eq!(rig.riot.calls_for(&game), 1, "RETRY-account: nothing sent for another server");
    assert!(is_candidate(&rig, &game), "RETRY-account: {:?}", rig.jobs()[0].state);
    rig.kill();
    rig.riot.set_client_answer(Some("NA"));
    start_after(&mut rig, &lines, 4);
    assert_eq!(rig.jobs()[0].state, FetchState::Done, "RETRY-account");
}

#[test]
fn retry_account_a_recent_give_up_held_back_never_becomes_a_live_attempt() {
    // Inside 24 h the given-back attempt would otherwise be scheduled as a live one, which skips the same-server rule.
    let lines = with_region("am");
    let (mut rig, game) = given_up(&lines, Outcome::UnsupportedRegion);
    rig.riot.set_client_answer(Some("EUW1"));
    rig.clock.set(LogTime(last_time(&lines).0 + 3_600_000));
    rig.restart();
    rig.drive_for(3_600_000);
    assert_eq!(rig.riot.calls_for(&game), 1, "RETRY-account: no live attempt for another server");
    assert_eq!(rig.jobs()[0].state, FetchState::GaveUp(GiveUp::Region), "RETRY-account");
}

#[test]
fn retry_quiet_a_failed_retry_raises_no_strip() {
    let lines = one_game();
    for why in [Outcome::UnsupportedRegion, Outcome::Rejected(403)] {
        let (mut rig, game) = given_up(&lines, Outcome::UnsupportedRegion);
        rig.riot.set_answer(Some(why));
        start_after(&mut rig, &lines, 3);
        assert_eq!(rig.riot.calls_for(&game), 2);
        assert_eq!(rig.trouble(), None, "RETRY-quiet: {why:?}");
    }
}

#[test]
fn retry_account_a_retry_held_back_for_another_server_does_not_silence_the_client() {
    let mut lines = vec![region_line("am", &fixture_lines(A)[0])];
    lines.extend(fixture_lines(A));
    let wanted: Vec<usize> = story_lines(&lines)
        .into_iter()
        .filter(|(_, stories)| stories.iter().any(|s| is_fetch_wanted(&s.kind)))
        .map(|(i, _)| i)
        .collect();
    let (first, second) = (wanted[0], wanted[1]);
    let (mut rig, old) = given_up(&lines[..=first], Outcome::UnsupportedRegion);
    rig.riot.set_client_answer(Some("EUW1"));
    rig.game.append(&lines[first + 1..=second]);
    let ended = time_of(&lines[second]).0;
    rig.clock.set(LogTime(ended + 5_000));
    rig.restart();
    rig.drive_for(600_000);
    let live = rig.jobs().into_iter().find(|j| j.game != old).expect("the second game's job");
    assert_eq!(rig.riot.calls_for(&old), 1, "held back: only the live give-up's call");
    assert_eq!(rig.riot.call_times(&live.game).first().copied(), Some(live.ended_at.0 + 15_000), "RETRY-account: the live job is not delayed");
}

#[test]
fn retry_once_an_open_job_that_passed_24_h_while_the_app_was_closed_is_tried_at_this_start() {
    let lines = one_game();
    let mut rig = Rig::new(served());
    rig.riot.set_answer(Some(Outcome::NotPublished));
    rig.play(&lines, lines.len());
    let job = rig.jobs().remove(0);
    rig.drive_until(LogTime(job.ended_at.0 + 20_000));
    assert!(matches!(rig.jobs()[0].state, FetchState::Scheduled { requests: 1, .. }), "{:?}", rig.jobs()[0].state);
    rig.kill();
    rig.riot.set_answer(None);
    start_after(&mut rig, &lines, 2);
    assert_eq!((rig.riot.calls_for(&job.game), &rig.jobs()[0].state), (2, &FetchState::Done), "RETRY-once: this start, not the next");
}
