//! The one code path from a stored log line (or a raw summary) to `journal.db` rows.
//! The live app and `rebuild` both go through here.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::GzDecoder;
use journal_core::ids::{GameId, LogTime};
use journal_core::log::{parse_line, run_fact, LogEventKind};
use journal_core::machine::fetch::FetchState;
use journal_core::machine::run::{self, RunFacts};
use journal_core::machine::tracker::{Story, Tracker};
use journal_core::roster::Roster;
use journal_core::summary::{normalize_summary, GameRecord, NormalizeError};

use crate::journal::{AnomalyClass, Journal, SummaryState};
use crate::paths::DataDir;
use crate::record::record_game;
use crate::runlog::RunHeader;
use crate::state::Job;
use crate::Result;

pub struct Pipeline {
    tracker: Tracker,
    run: String,
    start: u64,
    series_seen: bool,
    facts: RunFacts,
    opened_at: LogTime,
    run_put: bool,
}

impl Pipeline {
    pub fn new(run: &str, header: &RunHeader) -> Pipeline {
        Pipeline {
            tracker: Tracker::new(),
            run: run.to_string(),
            start: header.start,
            series_seen: false,
            // A run that does not start at the top of the game's log was joined late.
            facts: RunFacts::new(header.start > 0),
            opened_at: header.opened_at,
            run_put: false,
        }
    }

    /// Anomalies of a run that began mid-log, before its first series start, are expected noise.
    fn class(&self, starts_series: bool) -> AnomalyClass {
        if self.start > 0 && !self.series_seen && !starts_series {
            AnomalyClass::ColdStart
        } else {
            AnomalyClass::Tracking
        }
    }

    pub fn facts(&self) -> &RunFacts {
        &self.facts
    }

    /// Records the run in the journal the first time anything of it is applied, so every row a run
    /// writes finds its run, live and in a rebuild alike.
    fn ensure_run(&mut self, journal: &mut Journal) -> Result<()> {
        if !self.run_put {
            journal.put_run(&self.run, self.opened_at, self.start > 0)?;
            self.run_put = true;
        }
        Ok(())
    }

    /// Parses and feeds one stored line (`end` is where it ended in the game's log) and writes the
    /// stories it produced. A line that is not an event produces none. A line that states a fact
    /// about the run is taken into `facts`, produces no story and writes nothing.
    pub fn line(&mut self, journal: &mut Journal, end: u64, text: &str) -> Result<Vec<Story>> {
        self.ensure_run(journal)?;
        if let Some(fact) = run_fact(text) {
            let facts = run::step(self.facts.clone(), fact);
            if facts != self.facts {
                let player_taken = facts.player() != self.facts.player();
                journal.batch(|j| {
                    j.set_run_facts(&self.run, facts.region().map(|k| k.as_str()), facts.player())?;
                    if player_taken {
                        // The run now says who played it: it and the runs that follow it may change account.
                        j.settle_accounts()?;
                    }
                    Ok(())
                })?;
                // Only after the write, as for a tracked line.
                self.facts = facts;
            }
            return Ok(Vec::new());
        }
        let Some(event) = parse_line(text) else { return Ok(Vec::new()) };
        let starts_series = matches!(event.kind, LogEventKind::SeriesStarted { .. });
        let (tracker, stories) = self.tracker.clone().feed(event);
        let class = self.class(starts_series);
        let pos = i64::try_from(end).unwrap_or(i64::MAX);
        self.write(journal, pos, class, &stories)?;
        // Only after the write: a failed write leaves the pipeline as it was, so the line can be retried.
        self.tracker = tracker;
        self.series_seen |= starts_series;
        Ok(stories)
    }

    /// The run ended (the game's log rotated): the open set, if any, closes at `at`.
    pub fn closed(&mut self, journal: &mut Journal, at: LogTime) -> Result<Vec<Story>> {
        self.ensure_run(journal)?;
        let (tracker, stories) = self.tracker.clone().rotated(at);
        let class = self.class(false);
        self.write(journal, -1, class, &stories)?;
        self.tracker = tracker;
        Ok(stories)
    }

    fn write(&self, journal: &mut Journal, pos: i64, class: AnomalyClass, stories: &[Story]) -> Result<()> {
        if stories.is_empty() {
            return Ok(());
        }
        journal.batch(|j| {
            for (ord, story) in stories.iter().enumerate() {
                j.apply(&self.run, pos, ord as u32, story, class)?;
            }
            Ok(())
        })
    }
}

/// Decodes one raw summary: gunzips it when it starts with `1f 8b`, then normalizes it as each
/// identity in turn. Returns the record and the identity it was read as, `None` for a game that never
/// started. The error is text for the anomaly row.
fn decode(
    bytes: &[u8],
    game: &GameId,
    identities: &[String],
    roster: &Roster,
) -> std::result::Result<Option<(GameRecord, String)>, String> {
    let mut plain = Vec::new();
    let json: &[u8] = if bytes.starts_with(&[0x1f, 0x8b]) {
        GzDecoder::new(bytes).read_to_end(&mut plain).map_err(|e| format!("summary does not gunzip: {e}"))?;
        &plain
    } else {
        bytes
    };
    let json = std::str::from_utf8(json).map_err(|_| "summary is not text".to_string())?;
    let mut error = "no identity known".to_string();
    let mut seen_real_error = false;
    for identity in identities {
        match normalize_summary(json, identity, roster) {
            Ok(record) if record.game == *game => return Ok(Some((record, identity.clone()))),
            Ok(_) => return Err("summary names another game".to_string()),
            Err(NormalizeError::NotAGame) => return Ok(None),
            Err(NormalizeError::SelfNotInGame) => {
                if !seen_real_error {
                    error = NormalizeError::SelfNotInGame.to_string();
                }
            }
            Err(other) => {
                seen_real_error = true;
                error = other.to_string();
            }
        }
    }
    Err(error)
}

/// Reads `raw/summaries/<game>.summary`, records the game and refreshes its set. A game that
/// never started leaves the journal. Returns the state it left the game in. A missing file, or a game
/// the log never showed, changes nothing.
pub fn apply_summary(
    journal: &mut Journal,
    data: &DataDir,
    game: &GameId,
    identities: &[String],
    roster: &Roster,
) -> Result<SummaryState> {
    let Some(row) = journal.game_row(game)? else { return Ok(SummaryState::None) };
    // A file that exists but cannot be read is as unusable as garbage: flag it, never fail the caller.
    let decoded = match std::fs::read(data.summary(game)) {
        Ok(bytes) => decode(&bytes, game, identities, roster),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(row.state),
        Err(e) => Err(format!("summary could not be read: {}", e.kind())),
    };
    journal.batch(|j| {
        match decoded {
            Err(why) => {
                j.add_anomaly(
                    &format!("summary:{}", game.0),
                    0,
                    0,
                    row.started_at,
                    AnomalyClass::Summary,
                    "summary",
                    &game.0,
                    &why,
                )?;
                j.set_summary_state(game, SummaryState::Unreadable)?;
            }
            Ok(None) => j.remove_game(game, &row.series)?,
            Ok(Some((record, self_id))) => {
                // Every recorded game of the set is read again from its raw file. A past one has none.
                let load = |j: &Journal, id: &GameId| {
                    let bytes = std::fs::read(data.summary(id)).ok();
                    let read = bytes.and_then(|b| decode(&b, id, identities, roster).ok().flatten()).map(|(record, _self_id)| record);
                    read.map_or_else(|| j.stored_record(id), |record| Ok(Some(record)))
                };
                record_game(j, game, &row.series, &record, &self_id, &load)?;
            }
        }
        Ok(j.game_row(game)?.map_or(SummaryState::None, |r| r.state))
    })
}

/// Reads `raw/names/<game>.json` (player id to name) and keeps each name as the player's latest,
/// dated by when the game started. No file, no such game, or a file that does not parse: nothing
/// is written.
pub fn apply_names(journal: &mut Journal, data: &DataDir, game: &GameId) -> Result<()> {
    let Some(row) = journal.game_row(game)? else { return Ok(()) };
    let Ok(bytes) = std::fs::read(data.names(game)) else { return Ok(()) };
    let Ok(names) = serde_json::from_slice::<BTreeMap<String, String>>(&bytes) else { return Ok(()) };
    journal.batch(|j| {
        for (puuid, name) in &names {
            j.put_name(puuid, name, row.started_at)?;
        }
        Ok(())
    })
}

/// Brings every game's summary state in line with its fetch job, the way a restart or a rebuild
/// needs it. A `Done` job whose game is not yet recorded or flagged has its summary applied (the
/// process may have died between saving the job and applying the file); any other job mirrors its
/// state. A game that is already `recorded` or `unreadable` is left alone and its file is not read.
pub fn settle_jobs(
    journal: &mut Journal,
    data: &DataDir,
    jobs: &[Job],
    identities: &[String],
    roster: &Roster,
) -> Result<()> {
    for job in jobs {
        let Some(row) = journal.game_row(&job.game)? else { continue };
        if matches!(row.state, SummaryState::Recorded | SummaryState::Unreadable) {
            continue;
        }
        if job.state == FetchState::Done {
            apply_summary(journal, data, &job.game, identities, roster)?;
        } else {
            journal.set_summary_state(&job.game, job_summary_state(&job.state))?;
        }
    }
    Ok(())
}

pub fn job_summary_state(state: &FetchState) -> SummaryState {
    match state {
        FetchState::Scheduled { .. } | FetchState::WaitingForClient { .. } | FetchState::InFlight { .. } => {
            SummaryState::Pending
        }
        FetchState::GaveUp(_) => SummaryState::LogOnly,
        // The summary file decides; until it is read the game is still waiting for it.
        FetchState::Done => SummaryState::Pending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::Path;

    use crate::db::OptionalExtension;
    use rusqlite::Connection;
    use tempfile::TempDir;

    const SELF_ID: &str = "00000000-0000-5000-8000-000000000001";
    const STRANGER: &str = "00000000-0000-5000-8000-0000000000ff";
    const G1: &str = "aac8a886-58b3-4398-896c-37056bd73123";
    const G2: &str = "da702a8d-d171-49e2-83a0-b3fb57eea3ad";
    const SERIES: &str = "e248ef72-f362-4f66-8621-2769e35a3178";

    const SET_LINES: [&str; 15] = [
        "[2026.11.08-15.23.16:871][606]LogLionSeriesManager: starting new online series e248ef72-f362-4f66-8621-2769e35a3178 from 203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]",
        "[2026.11.08-15.23.20:496][944]LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]",
        "[2026.11.08-15.23.23:588][288]LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::RightPoint, champion: 311B672550B8468BB40E9A33F25323AF]",
        "[2026.11.08-15.23.48:522][128]LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]",
        "[2026.11.08-15.23.55:888][800]LogLionSeriesManager: game started [game-id: aac8a886-58b3-4398-896c-37056bd73123]",
        "[2026.11.08-15.27.39:749][ 32]LogLionGameMode: Completed ProcessEndOfGame for aac8a886-58b3-4398-896c-37056bd73123: Result:ELionMegaPacketOutcomeResult::complete",
        "[2026.11.08-15.27.39:750][ 32]LogLionSeriesManager: Update state [State:ELionSeriesState::PostMatch]",
        "[2026.11.08-15.27.41:005][124]LogLionSeriesManager: Processing PlayerSelectedRunbackChoice [slot: ELionPregameSlot::RightPoint, choice ELionPostsetRunbackChoice::Accepted]",
        "[2026.11.08-15.27.42:759][333]LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]",
        "[2026.11.08-15.27.46:843][686]LogLionSeriesManager: game started [game-id: da702a8d-d171-49e2-83a0-b3fb57eea3ad]",
        "[2026.11.08-15.30.10:536][178]LogLionGameMode: Completed ProcessEndOfGame for da702a8d-d171-49e2-83a0-b3fb57eea3ad: Result:ELionMegaPacketOutcomeResult::complete",
        "[2026.11.08-15.30.10:537][178]LogLionSeriesManager: Update state [State:ELionSeriesState::PostMatch]",
        "[2026.11.08-15.30.13:309][475]LogLionSeriesManager: Processing PlayerSelectedRunbackChoice [slot: ELionPregameSlot::RightPoint, choice ELionPostsetRunbackChoice::Rejected]",
        "[2026.11.08-15.30.13:313][475]LogLionSeries: cleaning up series",
        "[2026.11.08-15.30.13:321][475]LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]",
    ];
    const RUN: &str = "run-1";

    fn header(start: u64) -> RunHeader {
        RunHeader { file_id: 1, start, opened_at: LogTime(1) }
    }

    #[test]
    fn a_run_fact_line_sets_the_region_and_writes_nothing() {
        let tmp = TempDir::new().unwrap();
        let mut journal = Journal::create(&tmp.path().join("journal.db")).unwrap();
        let mut pipeline = Pipeline::new(RUN, &header(0));
        assert_eq!(pipeline.facts().region(), None);
        let line = r#"[2026.11.08-15.20.00:000][ 12]LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "eu" in client config"#;
        let stories = pipeline.line(&mut journal, 100, line).unwrap();
        assert!(stories.is_empty());
        assert_eq!(pipeline.facts().region().map(|k| k.as_str()), Some("eu"));
        assert_eq!(journal.tracking_anomalies(RUN).unwrap(), 0);
        let mut all = Vec::new();
        for (i, text) in SET_LINES.iter().enumerate() {
            all.extend(pipeline.line(&mut journal, 200 + i as u64 * 100, text).unwrap());
        }
        assert!(all.iter().any(|s| matches!(s.kind, journal_core::machine::tracker::StoryKind::FetchWanted { .. })));
        assert_eq!(pipeline.facts().region().map(|k| k.as_str()), Some("eu"));
    }

    const EU_LINE: &str =
        r#"[2026.11.08-15.20.00:000][ 12]LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "eu" in client config"#;
    const PHOTO_LINE: &str = "[2026.11.08-15.20.02:000][ 40]LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo [00000000-0000-5000-8000-000000000001X=150.000 Y=150.000]";

    type RunRow = (i64, i64, Option<String>, Option<String>, String);
    fn run_row(journal: &Journal, run: &str) -> Option<RunRow> {
        journal
            .connection()
            .query_row("SELECT opened_at, late, region, line_id, account FROM runs WHERE run = ?1", [run], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()
            .unwrap()
    }

    #[test]
    fn a_run_fact_line_is_written_to_the_run_row() {
        let (_t, _data, mut journal) = fresh();
        let mut pipeline = Pipeline::new(RUN, &header(0));
        pipeline.line(&mut journal, 100, EU_LINE).unwrap();
        assert_eq!(run_row(&journal, RUN), Some((1, 0, Some("eu".into()), None, String::new())));
        pipeline.line(&mut journal, 200, PHOTO_LINE).unwrap();
        assert_eq!(run_row(&journal, RUN), Some((1, 0, Some("eu".into()), Some(SELF_ID.into()), SELF_ID.to_string())));

        // A run the app joined late takes a region and no player line. With no clue of its own it
        // is on the account of the run before it.
        let mut late = Pipeline::new("run-2", &header(4096));
        late.line(&mut journal, 5000, EU_LINE).unwrap();
        late.line(&mut journal, 5100, PHOTO_LINE).unwrap();
        assert_eq!(run_row(&journal, "run-2"), Some((1, 1, Some("eu".into()), None, SELF_ID.to_string())));
    }

    #[test]
    fn a_run_with_only_lifecycle_lines_still_has_its_row_and_its_set_names_it() {
        let (_t, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        assert_eq!(run_row(&journal, RUN), Some((1, 0, None, None, String::new())));
        assert_eq!(query::<String>(&data, "SELECT run FROM sets"), RUN);
    }

    #[test]
    fn a_recorded_game_stores_who_it_was_read_as() {
        let (_t, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        put_summary(&data, G1, &fixture_summary(G1));
        // The second identity is the game's player, given in capitals: it is stored lower case.
        let identities = ids(&[STRANGER, &SELF_ID.to_uppercase()]);
        apply_summary(&mut journal, &data, &game(G1), &identities, &Roster::bundled()).unwrap();
        assert_eq!(query::<Option<String>>(&data, &format!("SELECT self_id FROM games WHERE game_id = '{G1}'")), Some(SELF_ID.to_string()));
        assert_eq!(query::<Option<String>>(&data, &format!("SELECT self_id FROM games WHERE game_id = '{G2}'")), None);
    }

    fn fresh() -> (TempDir, DataDir, Journal) {
        let tmp = TempDir::new().unwrap();
        let data = DataDir::at(tmp.path());
        data.create().unwrap();
        let journal = Journal::create(&data.journal_db()).unwrap();
        (tmp, data, journal)
    }

    fn feed(journal: &mut Journal, lines: &[&str], start: u64) {
        let mut pipeline = Pipeline::new(RUN, &header(start));
        for (i, line) in lines.iter().enumerate() {
            pipeline.line(journal, (i as u64 + 1) * 100, line).unwrap();
        }
    }

    fn put_summary(data: &DataDir, game: &str, bytes: &[u8]) {
        std::fs::write(data.summary(&GameId(game.to_string())), bytes).unwrap();
    }

    fn fixture_summary(game: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/summaries").join(format!("{game}.json"));
        std::fs::read(path).unwrap()
    }

    fn query<T: rusqlite::types::FromSql>(data: &DataDir, sql: &str) -> T {
        Connection::open(data.journal_db()).unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn game(id: &str) -> GameId {
        GameId(id.to_string())
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// The fixture summary of `game`, over after `frames` by a disconnect with no round won.
    fn disconnected(game: &str, frames: u32) -> Vec<u8> {
        let mut summary: serde_json::Value = serde_json::from_slice(&fixture_summary(game)).unwrap();
        summary["Stats"]["GameDurationFrames"] = frames.into();
        summary["Outcome"]["Result"] = "disconnect".into();
        for player in summary["Stats"]["PlayerData"].as_array_mut().unwrap() {
            player["RoundsWon"] = 0.into();
            player["RoundsLost"] = 0.into();
        }
        serde_json::to_vec(&summary).unwrap()
    }

    #[test]
    fn nvs_alone_a_set_whose_only_game_never_started_is_not_there() {
        for summary_first in [true, false] {
            let (_tmp, data, mut journal) = fresh();
            let mut pipeline = Pipeline::new(RUN, &header(0));
            for (i, line) in SET_LINES[..7].iter().enumerate() {
                pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
            }
            put_summary(&data, G1, &disconnected(G1, 0));
            let apply = |j: &mut Journal| apply_summary(j, &data, &game(G1), &ids(&[SELF_ID]), &Roster::bundled()).unwrap();
            if summary_first {
                assert_eq!(apply(&mut journal), SummaryState::None);
            }
            pipeline.closed(&mut journal, LogTime(42)).unwrap();
            if !summary_first {
                assert_eq!(apply(&mut journal), SummaryState::None);
            }
            for table in ["sets", "games", "anomalies", "set_summary", "set_tags", "team_totals"] {
                assert_eq!(query::<i64>(&data, &format!("SELECT count(*) FROM {table}")), 0, "{table}, summary first: {summary_first}");
            }
            assert!(data.summary(&game(G1)).exists());
        }
    }

    #[test]
    fn nvs_inside_only_the_game_that_never_started_goes() {
        for (gone, stays) in [(G1, G2), (G2, G1)] {
            let (_tmp, data, mut journal) = fresh();
            feed(&mut journal, &SET_LINES, 0);
            put_summary(&data, gone, &disconnected(gone, 0));
            put_summary(&data, stays, &fixture_summary(stays));
            for g in [stays, gone] {
                apply_summary(&mut journal, &data, &game(g), &ids(&[SELF_ID]), &Roster::bundled()).unwrap();
            }
            assert_eq!(query::<String>(&data, "SELECT group_concat(game_id) FROM games"), stays);
            assert_eq!(query::<i64>(&data, "SELECT wins + losses FROM sets"), 1);
            assert_eq!(query::<i64>(&data, "SELECT sum(games_won + games_lost) FROM team_totals"), 1);
            for table in ["sets", "set_summary"] {
                let late = format!("SELECT count(*) FROM {table} WHERE started_at <> (SELECT started_at FROM games)");
                assert_eq!(query::<i64>(&data, &late), 0, "{table} starts with the game that is left");
            }
            drop(journal);
            let reader = crate::views::Reader::open(&data.journal_db()).unwrap().unwrap();
            let shown = reader.set_detail(SERIES).unwrap().unwrap();
            let meta = &shown.boards[1].as_ref().unwrap().meta;
            assert!(shown.tiles.len() == 1 && meta.starts_with("Game 1 of 1"), "{meta}");
        }
    }

    #[test]
    fn nvs_began_a_disconnect_in_the_fight_counts_as_riot_counts_it() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        put_summary(&data, G1, &disconnected(G1, 4200));
        let state = apply_summary(&mut journal, &data, &game(G1), &ids(&[SELF_ID]), &Roster::bundled()).unwrap();
        assert_eq!((state, query::<i64>(&data, "SELECT wins + losses FROM sets")), (SummaryState::Recorded, 1));
    }

    fn two_game_set(second_opponent: &str) -> (TempDir, DataDir, Journal) {
        let (tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        let g2 = String::from_utf8(fixture_summary(G2)).unwrap().replace("00000000-0000-5000-8000-000000000103", second_opponent);
        put_summary(&data, G1, &fixture_summary(G1));
        put_summary(&data, G2, g2.as_bytes());
        let (roster, identities) = (Roster::bundled(), ids(&[SELF_ID]));
        apply_summary(&mut journal, &data, &game(G1), &identities, &roster).unwrap();
        apply_summary(&mut journal, &data, &game(G2), &identities, &roster).unwrap();
        (tmp, data, journal)
    }

    #[test]
    fn a_set_against_two_players_is_flagged() {
        let (_tmp, data, mut journal) = two_game_set("00000000-0000-5000-8000-000000000104");
        let flagged = format!("SELECT count(*) FROM anomalies WHERE class = 'summary' AND run = 'opponents:{SERIES}'");
        assert_eq!(query::<i64>(&data, &flagged), 1);
        assert_eq!(query::<String>(&data, "SELECT input FROM anomalies WHERE run LIKE 'opponents:%'"), "opponent changed within the set");
        apply_summary(&mut journal, &data, &game(G2), &ids(&[SELF_ID]), &Roster::bundled()).unwrap();
        assert_eq!(query::<i64>(&data, &flagged), 1);
        assert_eq!(query::<i64>(&data, "SELECT count(DISTINCT puuid) FROM game_opps"), 2);
    }

    #[test]
    fn a_set_against_one_player_is_not_flagged() {
        let (_tmp, data, _journal) = two_game_set("00000000-0000-5000-8000-000000000103");
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM anomalies WHERE run LIKE 'opponents:%'"), 0);
        assert_eq!(query::<i64>(&data, "SELECT count(DISTINCT puuid) FROM game_opps"), 1);
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM game_opps"), 2);
    }

    #[test]
    fn applying_a_run_twice_changes_nothing() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        let once = journal.report(&[]).unwrap();
        let games: i64 = query(&data, "SELECT count(*) FROM games");
        let sets: i64 = query(&data, "SELECT count(*) FROM sets");
        assert_eq!((sets, games), (1, 2));
        feed(&mut journal, &SET_LINES, 0);
        assert_eq!(journal.report(&[]).unwrap(), once);
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM games"), 2);
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM sets"), 1);
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM anomalies"), 0);
    }

    #[test]
    fn a_recorded_game_is_never_set_back_to_pending() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        put_summary(&data, G1, &fixture_summary(G1));
        let state = apply_summary(&mut journal, &data, &game(G1), &ids(&[SELF_ID]), &Roster::bundled()).unwrap();
        assert_eq!(state, SummaryState::Recorded);
        // The log is replayed (FetchWanted again) and a job still looks open.
        feed(&mut journal, &SET_LINES, 0);
        journal.set_summary_state(&game(G1), SummaryState::Pending).unwrap();
        journal.set_summary_state(&game(G1), SummaryState::LogOnly).unwrap();
        let summary: String = query(&data, &format!("SELECT summary FROM games WHERE game_id = '{G1}'"));
        assert_eq!(summary, "recorded");
        let other: String = query(&data, &format!("SELECT summary FROM games WHERE game_id = '{G2}'"));
        assert_eq!(other, "pending");
    }

    #[test]
    fn anomalies_before_the_first_series_of_a_late_run_are_cold_start() {
        let line = "[2026.11.08-15.23.55:888][800]LogLionSeriesManager: game started [game-id: aac8a886-58b3-4398-896c-37056bd73123]";
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &[line], 500);
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM anomalies"), 1);
        let class: String = query(&data, "SELECT class FROM anomalies");
        assert_eq!(class, "cold_start");
        assert_eq!(journal.tracking_anomalies(RUN).unwrap(), 0);

        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &[line], 0);
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM anomalies"), 1);
        let class: String = query(&data, "SELECT class FROM anomalies");
        assert_eq!(class, "tracking");
        assert_eq!(journal.tracking_anomalies(RUN).unwrap(), 1);
    }

    #[test]
    fn a_rotation_closes_the_open_set_at_the_given_time() {
        let (_tmp, data, mut journal) = fresh();
        // Up to the end of the first game and the post-match screen: the set is open between games.
        let mut pipeline = Pipeline::new(RUN, &header(0));
        for (i, line) in SET_LINES[..7].iter().enumerate() {
            pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
        }
        let stories = pipeline.closed(&mut journal, LogTime(42)).unwrap();
        assert_eq!(stories.len(), 1);
        let end: String = query(&data, &format!("SELECT end FROM sets WHERE series_id = '{SERIES}'"));
        assert_eq!(end, "interrupted");
        let closed_at: i64 = query(&data, &format!("SELECT closed_at FROM sets WHERE series_id = '{SERIES}'"));
        assert_eq!(closed_at, 42);
    }

    #[test]
    fn an_unreadable_summary_is_flagged_not_fatal() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        put_summary(&data, G1, b"<html>nope</html>");
        put_summary(&data, G2, &fixture_summary(G2));
        let roster = Roster::bundled();
        let identities = ids(&[SELF_ID]);
        assert_eq!(
            apply_summary(&mut journal, &data, &game(G1), &identities, &roster).unwrap(),
            SummaryState::Unreadable
        );
        assert_eq!(
            apply_summary(&mut journal, &data, &game(G2), &identities, &roster).unwrap(),
            SummaryState::Recorded
        );
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM anomalies WHERE class = 'summary'"), 1);
        let (run, pos, ord, machine, state): (String, i64, i64, String, String) = Connection::open(data.journal_db())
            .unwrap()
            .query_row("SELECT run, pos, ord, machine, state FROM anomalies", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap();
        assert_eq!((run, pos, ord, machine, state), (format!("summary:{G1}"), 0, 0, "summary".to_string(), G1.to_string()));
        let score: (i64, i64) = Connection::open(data.journal_db())
            .unwrap()
            .query_row("SELECT wins, losses FROM sets", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(score, (1, 0));
        apply_summary(&mut journal, &data, &game(G1), &identities, &roster).unwrap();
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM anomalies"), 1);
    }

    #[test]
    fn a_summary_from_another_account_is_tried_against_every_identity() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        put_summary(&data, G1, &fixture_summary(G1));
        let state =
            apply_summary(&mut journal, &data, &game(G1), &ids(&[STRANGER, SELF_ID]), &Roster::bundled()).unwrap();
        assert_eq!(state, SummaryState::Recorded);
        let state = apply_summary(&mut journal, &data, &game(G2), &ids(&[STRANGER]), &Roster::bundled()).unwrap();
        assert_eq!(state, SummaryState::Pending, "no file for it: untouched");
    }

    #[test]
    fn a_gzipped_summary_is_read_like_a_plain_one() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&fixture_summary(G1)).unwrap();
        put_summary(&data, G1, &gz.finish().unwrap());
        let state = apply_summary(&mut journal, &data, &game(G1), &ids(&[SELF_ID]), &Roster::bundled()).unwrap();
        assert_eq!(state, SummaryState::Recorded);
        let won: bool = query(&data, &format!("SELECT won FROM games WHERE game_id = '{G1}'"));
        assert!(won);
    }

    #[test]
    fn a_summary_that_cannot_be_read_is_flagged_not_fatal() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        // A directory where the file should be: reading it fails with something other than NotFound.
        std::fs::create_dir(data.summary(&game(G1))).unwrap();
        let state = apply_summary(&mut journal, &data, &game(G1), &ids(&[SELF_ID]), &Roster::bundled()).unwrap();
        assert_eq!(state, SummaryState::Unreadable);
        assert_eq!(query::<i64>(&data, "SELECT count(*) FROM anomalies WHERE class = 'summary'"), 1);
        let input: String = query(&data, "SELECT input FROM anomalies");
        assert!(input.starts_with("summary could not be read: "), "{input}");
        assert!(!input.contains("raw"), "no path in the anomaly: {input}");
    }

    fn put_names(data: &DataDir, game: &str, bytes: &[u8]) {
        std::fs::write(data.names(&GameId(game.to_string())), bytes).unwrap();
    }

    fn names_table(data: &DataDir) -> Vec<(String, String, i64)> {
        let conn = Connection::open(data.journal_db()).unwrap();
        let mut stmt = conn.prepare("SELECT puuid, name, at FROM names ORDER BY puuid").unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    #[test]
    fn a_recorded_game_keeps_its_record() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        put_summary(&data, G1, &fixture_summary(G1));
        apply_summary(&mut journal, &data, &game(G1), &ids(&[SELF_ID]), &Roster::bundled()).unwrap();
        let stored: String = query(&data, &format!("SELECT record FROM games WHERE game_id = '{G1}'"));
        let stored: GameRecord = serde_json::from_str(&stored).unwrap();
        let expected =
            normalize_summary(std::str::from_utf8(&fixture_summary(G1)).unwrap(), SELF_ID, &Roster::bundled()).unwrap();
        assert_eq!(stored, expected);
        let other: Option<String> = query(&data, &format!("SELECT record FROM games WHERE game_id = '{G2}'"));
        assert!(other.is_none(), "a game without a summary has no record");
    }

    fn tags(data: &DataDir) -> Vec<(String, String, String)> {
        let conn = Connection::open(data.journal_db()).unwrap();
        let mut stmt = conn.prepare("SELECT series_id, kind, value FROM set_tags ORDER BY series_id, kind, value").unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    #[test]
    fn a_recorded_game_tags_its_set_with_every_champion_its_owner_s_and_opponent() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        assert!(tags(&data).is_empty(), "the log alone tags nothing");
        let roster = Roster::bundled();
        let mut expected = std::collections::BTreeSet::new();
        for g in [G1, G2] {
            put_summary(&data, g, &fixture_summary(g));
            apply_summary(&mut journal, &data, &game(g), &ids(&[SELF_ID]), &roster).unwrap();
            let record = normalize_summary(std::str::from_utf8(&fixture_summary(g)).unwrap(), SELF_ID, &roster).unwrap();
            for c in record.me.played().chain(record.them.played()) {
                if let journal_core::roster::Named::Known { slug, .. } = &c.champ {
                    expected.insert((SERIES.to_string(), "champ".to_string(), slug.clone()));
                }
            }
            for c in record.my_champs() {
                expected.insert((SERIES.to_string(), "mine".to_string(), journal_core::summary::champ_key(&c.champ)));
            }
            for p in &record.them.players {
                expected.insert((SERIES.to_string(), "opp".to_string(), p.puuid.to_lowercase()));
            }
        }
        let found = tags(&data);
        assert_eq!(found, expected.into_iter().collect::<Vec<_>>());
        assert_eq!(found.iter().filter(|t| t.1 == "opp").count(), 1, "one opponent");
        assert!(found.iter().filter(|t| t.1 == "champ").count() >= 2);
        apply_summary(&mut journal, &data, &game(G1), &ids(&[SELF_ID]), &roster).unwrap();
        assert_eq!(tags(&data), found);
    }

    #[test]
    fn the_newest_name_wins_in_any_order() {
        const RIVAL: &str = "00000000-0000-5000-8000-000000000002";
        for order in [[G1, G2], [G2, G1]] {
            let (_tmp, data, mut journal) = fresh();
            feed(&mut journal, &SET_LINES, 0);
            put_names(&data, G1, format!("{{\"{RIVAL}\":\"Old\"}}").as_bytes());
            put_names(&data, G2, format!("{{\"{RIVAL}\":\"New\"}}").as_bytes());
            for g in order {
                apply_names(&mut journal, &data, &game(g)).unwrap();
            }
            let rows = names_table(&data);
            assert_eq!(rows.len(), 1);
            assert_eq!((rows[0].0.as_str(), rows[0].1.as_str()), (RIVAL, "New"), "order {order:?}");
        }
    }

    #[test]
    fn a_name_seen_at_the_same_time_resolves_the_same_in_any_order() {
        const RIVAL: &str = "00000000-0000-5000-8000-000000000002";
        let at = LogTime(5);
        let mut results = Vec::new();
        for order in [["Old", "New"], ["New", "Old"]] {
            let (_tmp, data, mut journal) = fresh();
            for name in order {
                journal.put_name(RIVAL, name, at).unwrap();
            }
            results.push(names_table(&data));
        }
        assert_eq!(results[0], results[1]);
        assert_eq!(results[0][0].1, "Old", "the name that sorts last wins: 'Old' > 'New'");
    }

    #[test]
    fn a_names_file_that_does_not_parse_changes_nothing() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        put_names(&data, G1, &[0xff, 0x00, b'{', 0x80]);
        apply_names(&mut journal, &data, &game(G1)).unwrap();
        put_names(&data, G2, b"[1,2]");
        apply_names(&mut journal, &data, &game(G2)).unwrap();
        assert!(names_table(&data).is_empty());
    }

    #[test]
    fn a_game_without_a_names_file_changes_nothing() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        apply_names(&mut journal, &data, &game(G1)).unwrap();
        assert!(names_table(&data).is_empty());
    }

    #[test]
    fn a_names_file_for_a_game_with_no_row_changes_nothing() {
        let (_tmp, data, mut journal) = fresh();
        feed(&mut journal, &SET_LINES, 0);
        let unknown = "0a1b2c3d-0000-4000-8000-000000000001";
        put_names(&data, unknown, br#"{"00000000-0000-5000-8000-000000000002":"Old"}"#);
        apply_names(&mut journal, &data, &game(unknown)).unwrap();
        assert!(names_table(&data).is_empty());
    }

    #[test]
    fn a_failed_write_leaves_the_pipeline_unchanged() {
        let (_tmp, data, mut journal) = fresh();
        let mut pipeline = Pipeline::new(RUN, &header(0));
        for (i, line) in SET_LINES[..4].iter().enumerate() {
            pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
        }
        Connection::open(data.journal_db()).unwrap().execute("DROP TABLE games", []).unwrap();
        let before = pipeline.tracker.clone();
        assert!(pipeline.line(&mut journal, 500, SET_LINES[4]).is_err());
        assert!(pipeline.tracker == before, "the tracker did not move");
    }
}
