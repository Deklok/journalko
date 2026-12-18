//! Rebuilds `journal.db` from every captured log and summary and checks it against the expected results.

mod common;

use common::{fixture_data_dir, fixtures_home_window, fixtures_training_window, log_files, FIXTURE_SELF};
use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::machine::series::Picks;
use journal_core::machine::tracker::{Story, StoryKind};
use journal_core::machine::fetch::{FetchState, GiveUp};
use journal_core::roster::Roster;
use journal_store::paths::DataDir;
use journal_store::journal::{AnomalyClass, Journal};
use journal_store::views::{HistoryFilter, Reader, ResultFilter};
use journal_store::pipeline::{apply_names, apply_summary, Pipeline};
use journal_store::rebuild::rebuild;
use journal_store::runlog::RunHeader;
use journal_store::state::StateDb;
use rusqlite::Connection;

fn state_with_identity(data: &DataDir) -> StateDb {
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
    state
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn score_of(conn: &Connection, prefix: &str) -> (i64, i64) {
    conn.query_row(
        "SELECT wins, losses FROM sets WHERE series_id LIKE ?1 || '%'",
        [prefix],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

#[test]
fn rebuilding_every_fixture_matches_the_oracle() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    let journal = rebuild(&data, &state).unwrap();
    drop(journal);
    let conn = Connection::open(data.journal_db()).unwrap();

    assert_eq!(count(&conn, "SELECT count(*) FROM sets"), 33);
    assert_eq!(count(&conn, "SELECT count(*) FROM games"), 148);
    let by_summary = |s: &str| count(&conn, &format!("SELECT count(*) FROM games WHERE summary = '{s}'"));
    assert_eq!(by_summary("recorded"), 60);
    assert_eq!(by_summary("pending"), 88);
    assert_eq!(by_summary("none"), 0);
    assert_eq!(by_summary("unreadable"), 0);
    let by_end = |s: &str| count(&conn, &format!("SELECT count(*) FROM sets WHERE end = '{s}'"));
    assert_eq!(by_end("after_game"), 31);
    assert_eq!(by_end("mid_game"), 2);
    assert_eq!(by_end("interrupted"), 0);
    assert_eq!(count(&conn, "SELECT count(*) FROM anomalies WHERE class = 'tracking'"), 0);

    for (prefix, expected) in [
        ("a77ea608", (5, 0)),
        ("ed8451e9", (9, 13)),
        ("e248ef72", (2, 0)),
        ("d64f49f6", (3, 1)),
        ("04aa6bc5", (6, 5)),
        ("38be9dd0", (8, 8)),
    ] {
        assert_eq!(score_of(&conn, prefix), expected, "score of the set starting {prefix}");
    }

    assert_eq!(count(&conn, "SELECT count(*) FROM games WHERE swap = 1"), 1);
    let swapped: (String, i64) = conn
        .query_row("SELECT series_id, idx FROM games WHERE swap = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert!(swapped.0.starts_with("ed8451e9"), "the swap is in the set starting ed8451e9");
    assert_eq!(swapped.1, 4);
}

#[test]
fn rebuilding_twice_gives_the_same_report() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    let first = rebuild(&data, &state).unwrap().report(&[]).unwrap();
    let second = rebuild(&data, &state).unwrap().report(&[]).unwrap();
    assert_eq!(first, second);
}

#[test]
fn the_report_matches_its_snapshot() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    let report = rebuild(&data, &state).unwrap().report(&[]).unwrap();
    insta::assert_snapshot!(report);
}

#[test]
fn jobs_decide_between_pending_and_log_only() {
    let (_tmp, data) = fixture_data_dir();
    let mut state = state_with_identity(&data);
    let pending: Vec<String> = {
        let journal = rebuild(&data, &state).unwrap();
        drop(journal);
        let conn = Connection::open(data.journal_db()).unwrap();
        let mut stmt = conn
            .prepare("SELECT game_id FROM games WHERE summary = 'pending' ORDER BY game_id LIMIT 2")
            .unwrap();
        let rows = stmt.query_map([], |r| r.get(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    assert_eq!(pending.len(), 2);
    for game in &pending {
        state.add_job(&GameId(game.clone()), LogTime(0), &FetchState::GaveUp(GiveUp::OutOfAttempts), None).unwrap();
    }
    drop(rebuild(&data, &state).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    assert_eq!(count(&conn, "SELECT count(*) FROM games WHERE summary = 'pending'"), 86);
    assert_eq!(count(&conn, "SELECT count(*) FROM games WHERE summary = 'log_only'"), 2);
    for game in &pending {
        let s: String =
            conn.query_row("SELECT summary FROM games WHERE game_id = ?1", [game], |r| r.get(0)).unwrap();
        assert_eq!(s, "log_only");
    }
}

#[test]
fn a_rebuild_that_fails_midway_leaves_a_journal_that_needs_rebuilding() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    // A job row this build cannot read makes the last step of the rebuild fail, after all the data was written.
    Connection::open(data.state_db())
        .unwrap()
        .execute("INSERT INTO fetch_jobs(game_id, ended_at, state, requests) VALUES ('bad', 0, 'bogus', 0)", [])
        .unwrap();
    assert!(rebuild(&data, &state).is_err());
    assert!(journal_store::journal::Journal::open(&data.journal_db()).unwrap().is_none());

    Connection::open(data.state_db()).unwrap().execute("DELETE FROM fetch_jobs", []).unwrap();
    let journal = rebuild(&data, &state).unwrap();
    drop(journal);
    let conn = Connection::open(data.journal_db()).unwrap();
    assert_eq!(count(&conn, "SELECT count(*) FROM sets"), 33);
    assert!(journal_store::journal::Journal::open(&data.journal_db()).unwrap().is_some());
}

/// Two recorded games of the fixtures get a names file each (made-up names, fake ids).
fn write_two_names_files(data: &DataDir) -> Vec<GameId> {
    let mut games: Vec<String> = std::fs::read_dir(data.summaries_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().trim_end_matches(".summary").to_string())
        .collect();
    games.sort();
    let games: Vec<GameId> = games.into_iter().take(2).map(GameId).collect();
    let one = r#"{"00000000-0000-5000-8000-000000000002":"Rival One","00000000-0000-5000-8000-000000000003":"Rival Two"}"#;
    let two = r#"{"00000000-0000-5000-8000-000000000002":"Rival Two"}"#;
    std::fs::write(data.names(&games[0]), one).unwrap();
    std::fs::write(data.names(&games[1]), two).unwrap();
    games
}

/// JUG-past: the journal of the version before this rule, with a Juggernaut game it counted for both champions, is
/// made again once and equals one counted from nothing.
#[test]
fn jug_past_the_journal_of_the_version_before_is_counted_again_once() {
    let (_tmp, data) = fixture_data_dir();
    let (assist, juggernaut) = ("c85914c1-4777-b88c-7fb7-dab2b46bb149", "82748ba9-4ffe-f536-5766-c7a80661709a");
    let game = data.summaries_dir().join("0388aecd-c80d-4663-aebe-07b4607b78fb.summary");
    let summary = std::fs::read_to_string(&game).unwrap();
    assert!(summary.contains(assist));
    std::fs::write(&game, summary.replace(assist, juggernaut)).unwrap();
    let state = state_with_identity(&data);
    let dump = || {
        let conn = Connection::open(data.journal_db()).unwrap();
        let kept = journal_store::totals::read_kept(&conn).unwrap();
        assert_eq!(kept, journal_store::totals::recompute_from_rows(&conn).unwrap());
        kept
    };
    drop(rebuild(&data, &state).unwrap());
    let fresh = dump();
    let teams = &fresh.values().next().unwrap().teams;
    assert!(teams.iter().any(|t| t.team == "lux" && t.games_won + t.games_lost == 1), "{teams:?}");

    Connection::open(data.journal_db())
        .unwrap()
        .execute_batch("UPDATE team_totals SET team = 'lux+old' WHERE team = 'lux'; UPDATE meta SET value = '10' WHERE key = 'schema_version';")
        .unwrap();
    assert!(Journal::open(&data.journal_db()).unwrap().is_none(), "counted under the old rule");
    drop(rebuild(&data, &state).unwrap());
    assert_eq!(dump(), fresh);
    assert!(Journal::open(&data.journal_db()).unwrap().is_some(), "once");
}

type Records = Vec<(String, Option<String>)>;
type Names = Vec<(String, String, i64)>;

fn records_and_names(data: &DataDir) -> (Records, Names) {
    let conn = Connection::open(data.journal_db()).unwrap();
    let mut stmt = conn.prepare("SELECT game_id, record FROM games ORDER BY game_id").unwrap();
    let records = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
    let mut stmt = conn.prepare("SELECT puuid, name, at FROM names ORDER BY puuid").unwrap();
    let names = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect();
    (records, names)
}

/// Feeds every fixture log line by line, then applies summaries and names the way the live app
/// does, the names in the opposite order to a rebuild's.
fn live_journal(data: &DataDir, games: &[GameId]) -> Journal {
    let mut journal = Journal::create(&data.journal_db()).unwrap();
    for (index, path) in log_files().iter().enumerate() {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()), &mut text)
            .unwrap();
        let lines: Vec<&str> = text.split('\n').filter(|l| !l.is_empty()).collect();
        let first = journal_core::log::line_time(lines[0]).unwrap();
        let last = journal_core::log::line_time(lines[lines.len() - 1]).unwrap();
        let mut pipeline = Pipeline::new(
            &format!("run-{index}"),
            &RunHeader { file_id: index as u64 + 1, start: 0, opened_at: first },
        );
        for (i, line) in lines.iter().enumerate() {
            pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
        }
        pipeline.closed(&mut journal, LogTime(last.0 + 1)).unwrap();
    }
    let roster = Roster::bundled();
    let identities = vec![FIXTURE_SELF.to_string()];
    for entry in std::fs::read_dir(data.summaries_dir()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        let game = GameId(name.trim_end_matches(".summary").to_string());
        apply_summary(&mut journal, data, &game, &identities, &roster).unwrap();
    }
    for game in games.iter().rev() {
        apply_names(&mut journal, data, game).unwrap();
    }
    journal
}

#[test]
fn rebuild_and_live_agree_on_records_and_names() {
    let (_tmp, data) = fixture_data_dir();
    let games = write_two_names_files(&data);
    drop(live_journal(&data, &games));
    let live = records_and_names(&data);

    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let rebuilt = records_and_names(&data);

    assert_eq!(live.0.iter().filter(|(_, r)| r.is_some()).count(), 60, "every recorded game has its record");
    assert_eq!(rebuilt.1.len(), 2, "two players have a name");
    // Player ...02 is named in both files; the game that started later (by its stored time) wins.
    let started = |g: &GameId| -> i64 {
        Connection::open(data.journal_db())
            .unwrap()
            .query_row("SELECT started_at FROM games WHERE game_id = ?1", [&g.0], |r| r.get(0))
            .unwrap()
    };
    let (earlier, later) = if started(&games[0]) <= started(&games[1]) { (0, 1) } else { (1, 0) };
    assert_ne!(started(&games[earlier]), started(&games[later]), "the two games must not tie");
    let expected = if later == 1 { "Rival Two" } else { "Rival One" };
    let stored = rebuilt.1.iter().find(|(p, _, _)| p.ends_with("0002")).unwrap();
    assert_eq!(stored.1, expected);
    assert_eq!(live, rebuilt);
}

#[test]
fn the_report_holds_no_names() {
    let (_tmp, data) = fixture_data_dir();
    write_two_names_files(&data);
    let state = state_with_identity(&data);
    let report = rebuild(&data, &state).unwrap().report(&[]).unwrap();
    assert_eq!(records_and_names(&data).1.len(), 2);
    assert!(!report.contains("Rival One") && !report.contains("Rival Two"));
}

const NOW: LogTime = LogTime(1_800_000_000_000);

fn fixture_reader() -> (tempfile::TempDir, Reader) {
    let (tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let reader = Reader::open(&data.journal_db()).unwrap().expect("a rebuilt journal opens");
    (tmp, reader)
}

#[test]
fn the_fixture_history_is_33_sets_newest_first() {
    let (_tmp, reader) = fixture_reader();
    let page = reader.history_page(None, 100, NOW, &HistoryFilter::default()).unwrap();
    assert_eq!(page.rows.len(), 33);
    assert!(page.rows.windows(2).all(|w| w[0].started_at_ms > w[1].started_at_ms));
    assert_eq!(page.next_before, None);
    assert!(page.banner.is_none() && !page.rebuilding);
    assert_eq!(page.rows.iter().filter(|r| r.score.is_some()).count(), 6);
    assert_eq!(page.rows.iter().map(|r| r.games).sum::<u32>(), 148);
}

#[test]
fn pages_do_not_overlap_or_skip() {
    let (_tmp, reader) = fixture_reader();
    let whole: Vec<String> =
        reader.history_page(None, 100, NOW, &HistoryFilter::default()).unwrap().rows.into_iter().map(|r| r.series_id).collect();
    let mut seen = Vec::new();
    let mut before = None;
    loop {
        let page = reader.history_page(before, 10, NOW, &HistoryFilter::default()).unwrap();
        assert!(page.rows.len() <= 10);
        seen.extend(page.rows.into_iter().map(|r| r.series_id));
        match page.next_before {
            Some(b) => before = Some(b),
            None => break,
        }
    }
    assert_eq!(seen.len(), 33);
    assert_eq!(seen, whole);
}

#[test]
fn a_missing_or_unfinished_journal_reads_as_rebuilding() {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("journal.db");
    assert!(Reader::open(&path).unwrap().is_none());
    // A rebuild that has not finished: the tables exist, the schema_version row does not.
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL)").unwrap();
    assert!(Reader::open(&path).unwrap().is_none());
    assert!(journal_store::views::HistoryPage::rebuilding().rebuilding);
}

#[test]
fn set_detail_of_an_unknown_series_is_none() {
    let (_tmp, reader) = fixture_reader();
    assert!(reader.set_detail("nope").unwrap().is_none());
    let first = reader.history_page(None, 1, NOW, &HistoryFilter::default()).unwrap().rows.remove(0);
    let detail = reader.set_detail(&first.series_id).unwrap().unwrap();
    assert_eq!(detail.series_id, first.series_id);
}

#[test]
fn a_recent_tracking_anomaly_raises_the_banner() {
    const DAY: i64 = 86_400_000;
    for (age_days, banner) in [(6, true), (8, false)] {
        let tmp = tempfile::TempDir::new().unwrap();
        let path = tmp.path().join("journal.db");
        let mut journal = Journal::create(&path).unwrap();
        journal
            .add_anomaly("run", 1, 0, LogTime(NOW.0 - age_days * DAY), AnomalyClass::Tracking, "m", "s", "i")
            .unwrap();
        // Other classes inside the window do not count.
        journal.add_anomaly("run", 2, 0, LogTime(NOW.0 - DAY), AnomalyClass::Summary, "m", "s", "i").unwrap();
        journal.add_anomaly("run", 3, 0, LogTime(NOW.0 - DAY), AnomalyClass::ColdStart, "m", "s", "i").unwrap();
        drop(journal);
        let page = Reader::open(&path).unwrap().unwrap().history_page(None, 10, NOW, &HistoryFilter::default()).unwrap();
        match (banner, page.banner) {
            (true, Some(b)) => assert!(b.text.contains("1 log lines"), "{}", b.text),
            (false, None) => {}
            (expected, got) => panic!("banner expected {expected}, got {got:?}"),
        }
    }
}

#[test]
fn a_reader_does_not_stop_a_writer() {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("journal.db");
    let mut journal = Journal::create(&path).unwrap();
    let first = Reader::open(&path).unwrap().unwrap();
    assert!(first.history_page(None, 10, NOW, &HistoryFilter::default()).unwrap().rows.is_empty());
    let story = Story {
        at: LogTime(NOW.0 - 1000),
        kind: StoryKind::GameStarted {
            series: SeriesId("s1".into()),
            game: GameId("g1".into()),
            index: 1,
            picks: Picks::default(),
        },
    };
    journal.apply("run", 1, 0, &story, AnomalyClass::Tracking).unwrap();
    let second = Reader::open(&path).unwrap().unwrap();
    let rows = second.history_page(None, 10, NOW, &HistoryFilter::default()).unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].series_id, "s1");
    assert!(rows[0].live);
}

/// A fixture journal opened for writing by a plain connection, and a reader on the same file.
fn fixture_journal_path() -> (tempfile::TempDir, std::path::PathBuf) {
    let (tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let path = data.journal_db();
    (tmp, path)
}

#[test]
fn a_game_with_an_unparsable_record_is_shown_as_unreadable() {
    let (_tmp, path) = fixture_journal_path();
    let (series, idx): (String, i64) = {
        let conn = Connection::open(&path).unwrap();
        let hit = conn
            .query_row("SELECT series_id, idx FROM games WHERE record IS NOT NULL LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        conn.execute("UPDATE games SET record = 'not json' WHERE series_id = ?1 AND idx = ?2", rusqlite::params![hit.0, hit.1])
            .unwrap();
        hit
    };
    let reader = Reader::open(&path).unwrap().unwrap();
    assert_eq!(reader.history_page(None, 100, NOW, &HistoryFilter::default()).unwrap().rows.len(), 33);
    let detail = reader.set_detail(&series).unwrap().unwrap();
    let tile = detail.tiles.iter().find(|t| t.label == format!("G{idx}")).unwrap();
    assert_eq!(tile.state, journal_store::views::TileState::Unreadable);
    assert!(reader.bad_rows() >= 1);
}

#[test]
fn a_game_with_unparsable_picks_or_state_does_not_fail_the_page() {
    let (_tmp, path) = fixture_journal_path();
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute("UPDATE games SET picks = 'x' WHERE rowid IN (SELECT rowid FROM games LIMIT 3)", []).unwrap();
        conn.execute(
            "UPDATE games SET summary = 'weird' WHERE rowid IN (SELECT rowid FROM games ORDER BY rowid DESC LIMIT 3)",
            [],
        )
        .unwrap();
    }
    let reader = Reader::open(&path).unwrap().unwrap();
    let page = reader.history_page(None, 100, NOW, &HistoryFilter::default()).unwrap();
    assert_eq!(page.rows.len(), 33);
    for row in &page.rows {
        assert!(reader.set_detail(&row.series_id).unwrap().is_some());
    }
    assert!(reader.bad_rows() >= 6);
}

#[test]
fn sets_that_start_at_the_same_time_are_never_split_across_pages() {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("journal.db");
    drop(Journal::create(&path).unwrap());
    {
        let conn = Connection::open(&path).unwrap();
        for (id, at) in [("a", 2000), ("b", 2000), ("c", 2000), ("old", 1000)] {
            conn.execute("INSERT INTO sets(series_id, started_at) VALUES (?1, ?2)", rusqlite::params![id, at]).unwrap();
        }
    }
    let reader = Reader::open(&path).unwrap().unwrap();
    let first = reader.history_page(None, 2, NOW, &HistoryFilter::default()).unwrap();
    let ids = |p: &journal_store::views::HistoryPage| p.rows.iter().map(|r| r.series_id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&first), ["a", "b", "c"]);
    assert_eq!(first.next_before, Some(2000));
    let second = reader.history_page(first.next_before, 2, NOW, &HistoryFilter::default()).unwrap();
    assert_eq!(ids(&second), ["old"]);
    assert_eq!(second.next_before, None);
}

#[test]
fn a_schema_1_journal_reads_as_none() {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("journal.db");
    drop(Journal::create(&path).unwrap());
    Connection::open(&path).unwrap().execute("UPDATE meta SET value = '1' WHERE key = 'schema_version'", []).unwrap();
    assert!(Reader::open(&path).unwrap().is_none());
}

fn tag_table(data: &DataDir) -> Vec<(String, String, String)> {
    let conn = Connection::open(data.journal_db()).unwrap();
    let mut stmt = conn.prepare("SELECT series_id, kind, value FROM set_tags ORDER BY series_id, kind, value").unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect()
}

#[test]
fn rebuild_and_live_agree_on_tags() {
    let (_tmp, data) = fixture_data_dir();
    let games = write_two_names_files(&data);
    drop(live_journal(&data, &games));
    let live = tag_table(&data);
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let rebuilt = tag_table(&data);
    assert!(!live.is_empty());
    assert_eq!(live, rebuilt);
}

#[test]
fn every_set_is_tagged_with_the_union_of_its_recorded_games() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    let mut stmt = conn.prepare("SELECT series_id, record, swap FROM games WHERE record IS NOT NULL").unwrap();
    let rows: Vec<(String, String, bool)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect();
    assert!(rows.iter().any(|r| r.2), "the fixtures hold at least one swap");
    let mut expected = std::collections::BTreeSet::new();
    for (series, record, _) in &rows {
        let record: journal_core::summary::GameRecord = serde_json::from_str(record).unwrap();
        for c in record.me.played().chain(record.them.played()) {
            if let journal_core::roster::Named::Known { slug, .. } = &c.champ {
                expected.insert((series.clone(), "champ".to_string(), slug.clone()));
            }
        }
        for c in record.my_champs() {
            expected.insert((series.clone(), "mine".to_string(), journal_core::summary::champ_key(&c.champ)));
        }
        for p in &record.them.players {
            expected.insert((series.clone(), "opp".to_string(), p.puuid.to_lowercase()));
        }
    }
    assert_eq!(tag_table(&data), expected.into_iter().collect::<Vec<_>>());
}

/// Six sets with tags and names, written straight into a fresh journal (no games: the filter reads
/// only sets, tags and names).
fn six_sets() -> (tempfile::TempDir, Reader) {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("journal.db");
    drop(Journal::create(&path).unwrap());
    {
        let conn = Connection::open(&path).unwrap();
        // id, started, closed, wins, losses, lobby, opponent id, champions
        type Row<'a> = (&'a str, i64, bool, i64, i64, &'a str, &'a str, &'a [&'a str]);
        let sets: [Row; 6] = [
            ("s1", 6000, true, 2, 0, "casual", "P1", &["lux", "thresh", "ahri"]),
            ("s2", 5000, true, 0, 2, "private", "p2", &["yasuo"]),
            ("s3", 4000, true, 1, 1, "casual", "p3", &["lux"]),
            ("s4", 3000, true, 2, 1, "casual", "p4", &["ekko"]),
            ("s5", 2000, false, 1, 0, "casual", "p5", &["lux"]),
            ("s6", 1000, true, 1, 2, "casual", "p1", &["ahri"]),
        ];
        for (id, at, closed, w, l, lobby, opp, champs) in sets {
            conn.execute(
                "INSERT INTO sets(series_id, started_at, closed_at, end, wins, losses, lobby) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![id, at, closed.then_some(at + 10), closed.then_some("after_game"), w, l, lobby],
            )
            .unwrap();
            conn.execute("INSERT INTO set_tags(series_id, kind, value) VALUES (?1, 'opp', ?2)", [id, &opp.to_lowercase()]).unwrap();
            for c in champs {
                conn.execute("INSERT INTO set_tags(series_id, kind, value) VALUES (?1, 'champ', ?2)", [id, c]).unwrap();
            }
        }
        for (puuid, name) in [("p1", "ÑandúMágico"), ("p2", "100%Real"), ("p3", "under_score"), ("p4", "O'Brien"), ("p5", "maestro")] {
            conn.execute("INSERT INTO names(puuid, name, at) VALUES (?1, ?2, 1)", [puuid, name]).unwrap();
        }
    }
    let reader = Reader::open(&path).unwrap().unwrap();
    (tmp, reader)
}

fn filtered(reader: &Reader, filter: &HistoryFilter) -> Vec<String> {
    reader.history_page(None, 100, NOW, filter).unwrap().rows.iter().map(|r| r.series_id.clone()).collect()
}

fn opponent(text: &str) -> HistoryFilter {
    HistoryFilter { opponent: Some(text.into()), ..HistoryFilter::default() }
}

#[test]
fn each_filter_field_alone() {
    let (_tmp, reader) = six_sets();
    assert_eq!(filtered(&reader, &HistoryFilter::default()), ["s1", "s2", "s3", "s4", "s5", "s6"]);
    let result = |r| HistoryFilter { result: Some(r), ..HistoryFilter::default() };
    // An open set is neither won nor lost; an even one neither.
    assert_eq!(filtered(&reader, &result(ResultFilter::Win)), ["s1", "s4"]);
    assert_eq!(filtered(&reader, &result(ResultFilter::Loss)), ["s2", "s6"]);
    let lobby = |l: &str| HistoryFilter { lobby: Some(l.into()), ..HistoryFilter::default() };
    assert_eq!(filtered(&reader, &lobby("private")), ["s2"]);
    assert_eq!(filtered(&reader, &lobby("casual")), ["s1", "s3", "s4", "s5", "s6"]);
    let character = |c: &str| HistoryFilter { character: Some(c.into()), ..HistoryFilter::default() };
    assert_eq!(filtered(&reader, &character("lux")), ["s1", "s3", "s5"]);
    assert_eq!(filtered(&reader, &character("ahri")), ["s1", "s6"]);
    assert!(filtered(&reader, &character("nobody")).is_empty());
    assert_eq!(filtered(&reader, &opponent("maestro")), ["s5"]);
}

#[test]
fn one_rival_by_id_not_by_name() {
    let (tmp, reader) = six_sets();
    drop(reader);
    {
        let conn = Connection::open(tmp.path().join("journal.db")).unwrap();
        conn.execute("INSERT INTO sets(series_id, started_at) VALUES ('s7', 500)", []).unwrap();
        conn.execute("INSERT INTO set_tags(series_id, kind, value) VALUES ('s7', 'opp', 'p6')", []).unwrap();
        conn.execute("INSERT INTO names(puuid, name, at) VALUES ('p6', 'maestro jr', 1)", []).unwrap();
    }
    let reader = Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap();
    // The text finds both names; the id finds one player.
    assert_eq!(filtered(&reader, &opponent("maestro")), ["s5", "s7"]);
    let by_id = |id: &str| HistoryFilter { opponent_id: Some(id.into()), ..HistoryFilter::default() };
    assert_eq!(filtered(&reader, &by_id("p5")), ["s5"]);
    assert_eq!(filtered(&reader, &by_id("P5")), ["s5"], "upper case still matches");
    assert_eq!(filtered(&reader, &by_id("p1")), ["s1", "s6"]);
    assert!(filtered(&reader, &by_id("nobody")).is_empty());
    // The id replaces the text; other fields still combine.
    let both = HistoryFilter { opponent: Some("nandu".into()), opponent_id: Some("p5".into()), ..HistoryFilter::default() };
    assert_eq!(filtered(&reader, &both), ["s5"]);
    let won = HistoryFilter { result: Some(ResultFilter::Win), ..by_id("p1") };
    assert_eq!(filtered(&reader, &won), ["s1"]);
}

#[test]
fn filter_fields_combine() {
    let (_tmp, reader) = six_sets();
    let lux_wins = HistoryFilter { character: Some("lux".into()), result: Some(ResultFilter::Win), ..HistoryFilter::default() };
    assert_eq!(filtered(&reader, &lux_wins), ["s1"]);
    let ahri_losses = HistoryFilter { character: Some("ahri".into()), result: Some(ResultFilter::Loss), ..HistoryFilter::default() };
    assert_eq!(filtered(&reader, &ahri_losses), ["s6"]);
    let won_vs = HistoryFilter { result: Some(ResultFilter::Win), ..opponent("ñandú") };
    assert_eq!(filtered(&reader, &won_vs), ["s1"]);
    let casual_lux_open = HistoryFilter { lobby: Some("casual".into()), character: Some("lux".into()), ..opponent("MAE") };
    assert_eq!(filtered(&reader, &casual_lux_open), ["s5"]);
}

#[test]
fn the_opponent_is_plain_text_in_any_case() {
    let (_tmp, reader) = six_sets();
    assert_eq!(filtered(&reader, &opponent("ñandú")), ["s1", "s6"]);
    assert_eq!(filtered(&reader, &opponent("ÑANDÚMÁGICO")), ["s1", "s6"]);
    assert_eq!(filtered(&reader, &opponent("MAESTRO")), ["s5"]);
    // Pattern characters are only themselves.
    assert_eq!(filtered(&reader, &opponent("%")), ["s2"]);
    assert_eq!(filtered(&reader, &opponent("_")), ["s3"]);
    assert_eq!(filtered(&reader, &opponent("'")), ["s4"]);
    assert_eq!(filtered(&reader, &opponent("\\")), Vec::<String>::new());
    assert_eq!(filtered(&reader, &opponent("nobody")), Vec::<String>::new());
    // Blank means no filter.
    for blank in ["", "   ", "\t"] {
        assert_eq!(filtered(&reader, &opponent(blank)).len(), 6, "{blank:?}");
    }
}

#[test]
fn pages_chain_under_a_filter() {
    let (_tmp, reader) = six_sets();
    let lux = HistoryFilter { character: Some("lux".into()), ..HistoryFilter::default() };
    let ids = |p: &journal_store::views::HistoryPage| p.rows.iter().map(|r| r.series_id.clone()).collect::<Vec<_>>();
    let first = reader.history_page(None, 2, NOW, &lux).unwrap();
    assert_eq!(ids(&first), ["s1", "s3"]);
    assert_eq!(first.next_before, Some(4000));
    let second = reader.history_page(first.next_before, 2, NOW, &lux).unwrap();
    assert_eq!(ids(&second), ["s5"]);
    assert_eq!(second.next_before, None, "nothing older matches");
    // The last page ends exactly where the matches end.
    let exact = reader.history_page(None, 3, NOW, &lux).unwrap();
    assert_eq!(ids(&exact), ["s1", "s3", "s5"]);
    assert_eq!(exact.next_before, None);
}

#[test]
fn sets_that_tie_are_not_split_under_a_filter() {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("journal.db");
    drop(Journal::create(&path).unwrap());
    {
        let conn = Connection::open(&path).unwrap();
        for (id, at, champ) in [("a", 2000, "lux"), ("b", 2000, "ekko"), ("c", 2000, "lux"), ("d", 1500, "ekko"), ("old", 1000, "lux")] {
            conn.execute("INSERT INTO sets(series_id, started_at) VALUES (?1, ?2)", rusqlite::params![id, at]).unwrap();
            conn.execute("INSERT INTO set_tags(series_id, kind, value) VALUES (?1, 'champ', ?2)", [id, champ]).unwrap();
        }
    }
    let reader = Reader::open(&path).unwrap().unwrap();
    let lux = HistoryFilter { character: Some("lux".into()), ..HistoryFilter::default() };
    let ids = |p: &journal_store::views::HistoryPage| p.rows.iter().map(|r| r.series_id.clone()).collect::<Vec<_>>();
    let first = reader.history_page(None, 1, NOW, &lux).unwrap();
    assert_eq!(ids(&first), ["a", "c"]);
    assert_eq!(first.next_before, Some(2000));
    let second = reader.history_page(first.next_before, 1, NOW, &lux).unwrap();
    assert_eq!(ids(&second), ["old"]);
    assert_eq!(second.next_before, None);
}

#[test]
fn shell_facts_of_an_empty_journal() {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("journal.db");
    drop(Journal::create(&path).unwrap());
    let facts = Reader::open(&path).unwrap().unwrap().shell_facts().unwrap();
    assert_eq!((facts.player, facts.since_ms, facts.sets), (None, None, 0));
    assert!(facts.roster.len() >= 10, "every champion of the roster");
    assert!(facts.roster.windows(2).all(|w| w[0].name <= w[1].name), "sorted by name");
    assert!(facts.roster.iter().any(|f| f.slug == "lux"));
    let mut slugs: Vec<_> = facts.roster.iter().map(|f| f.slug.clone()).collect();
    slugs.dedup();
    assert_eq!(slugs.len(), facts.roster.len());
}

#[test]
fn shell_facts_of_the_fixtures() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    let first: i64 = conn.query_row("SELECT min(started_at) FROM sets", [], |r| r.get(0)).unwrap();
    {
        let reader = Reader::open(&data.journal_db()).unwrap().unwrap();
        let facts = reader.shell_facts().unwrap();
        assert_eq!(facts.player, None, "no name stored for the owner yet");
        assert_eq!((facts.since_ms, facts.sets), (Some(first), 33));
    }
    // Once the player has a stored name, it is shown.
    conn.execute("INSERT INTO names(puuid, name, at) VALUES (?1, 'Self Name', 5)", [FIXTURE_SELF]).unwrap();
    let reader = Reader::open(&data.journal_db()).unwrap().unwrap();
    assert_eq!(reader.shell_facts().unwrap().player.as_deref(), Some("Self Name"));
}

#[test]
fn kept_totals_of_the_fixtures() {
    use journal_store::totals::{read_kept, recompute_from_rows};
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    let kept = read_kept(&conn).unwrap();
    assert_eq!(kept, recompute_from_rows(&conn).unwrap());
    let kept = journal_store::totals::single(&kept);

    // Every recorded game is in exactly one team, or it is a duo game.
    let team_games: i64 = kept.teams.iter().map(|t| t.games_won + t.games_lost).sum();
    let duo_games = count(&conn, "SELECT count(DISTINCT game_id) FROM game_champs WHERE team IS NULL");
    assert_eq!(team_games + duo_games, 60);
    // Every closed set with a recorded game is won, lost or even, once.
    let team_sets: i64 = kept.teams.iter().map(|t| t.sets_won + t.sets_lost).sum();
    let even = count(&conn, "SELECT count(*) FROM set_summary WHERE result = 'e'");
    let no_team = count(&conn, "SELECT count(*) FROM set_summary WHERE team IS NULL AND result IN ('w', 'l')");
    let with_recorded = count(&conn, "SELECT count(DISTINCT series_id) FROM games WHERE summary = 'recorded'");
    assert_eq!(team_sets + no_team + even, with_recorded);
    insta::assert_yaml_snapshot!(kept);
}

#[test]
fn home_of_the_fixtures() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let reader = Reader::open(&data.journal_db()).unwrap().unwrap();
    let home = reader.home(&fixtures_home_window(), None, LogTime(1_794_182_400_000)).unwrap();
    assert_eq!(home.sets_total, 33);
    assert_eq!(home.live, None);
    assert_eq!(home.main.as_ref().map(|m| m.share.as_str()), Some("60 of your 60 games"));
    insta::assert_yaml_snapshot!(home);
}

#[test]
fn characters_of_the_fixtures() {
    use journal_store::views::CharSort;
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let reader = Reader::open(&data.journal_db()).unwrap().unwrap();
    let mut all = std::collections::BTreeMap::new();
    for (name, sort) in [("games", CharSort::Games), ("sets", CharSort::Sets), ("winrate", CharSort::Winrate), ("time", CharSort::Time), ("recent", CharSort::Recent)] {
        let view = reader.characters(sort, None).unwrap();
        assert_eq!(view.roster.len(), 18);
        let played: Vec<String> = view
            .roster
            .iter()
            .filter(|e| e.played)
            .map(|e| format!("{} {}", e.face.slug, e.badge.as_deref().unwrap_or("-")))
            .collect();
        all.insert(name, played);
    }
    insta::assert_yaml_snapshot!(all);
}

#[test]
fn lux_detail_of_the_fixtures() {
    use journal_store::views::Range;
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let reader = Reader::open(&data.journal_db()).unwrap().unwrap();
    // The day after the fixtures' last day (2026-11-09T00:00Z).
    let now = LogTime(1_794_182_400_000);
    let mut all = std::collections::BTreeMap::new();
    for (name, range) in [("7d", Range::Days7), ("30d", Range::Days30), ("all", Range::All)] {
        all.insert(name, reader.character_detail("lux", range, now, None).unwrap().unwrap());
    }
    assert_eq!(all["all"].games, "33-27");
    assert_eq!(all["all"].sets, "4-1");
    insta::assert_yaml_snapshot!(all);
}

type LabRows = Vec<(String, String, i64, i64, i64, i64, Option<String>, Option<String>, Option<String>, String)>;

fn lab_rows(data: &DataDir) -> LabRows {
    let conn = Connection::open(data.journal_db()).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT game_id, series_id, started_at, ended_at, wall_ms, active_ms, point, assist, fuse, team \
             FROM lab_games ORDER BY game_id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?))
    })
    .unwrap()
    .map(|r| r.unwrap())
    .collect()
}

#[test]
fn the_fixture_lab_time_matches_labtime() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    assert_eq!(count(&conn, "SELECT count(*) FROM lab_games"), 15);
    assert_eq!(count(&conn, "SELECT sum(active_ms) FROM lab_games"), 12_860_108);
    let mut stmt = conn.prepare("SELECT team, active_ms, sessions FROM lab_team_totals ORDER BY active_ms DESC").unwrap();
    let teams: Vec<(String, i64, i64)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect();
    assert_eq!(
        teams,
        vec![
            // Sessions are series: eccc1984 (2 games), 348eb2b7 (3) and 59075bff (2) are one each.
            ("lux+thresh".to_string(), 9_066_522, 8),
            ("blitzcrank+jinx".to_string(), 2_475_016, 1),
            ("lux+yasuo".to_string(), 846_018, 1),
            ("?+sett".to_string(), 472_552, 1),
        ]
    );
    let kept = journal_store::totals::read_kept(&conn).unwrap();
    assert_eq!(kept, journal_store::totals::recompute_from_rows(&conn).unwrap());
}

#[test]
fn a_replayed_run_adds_no_lab_time() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let once = lab_rows(&data);
    let once_kept = journal_store::totals::read_kept(&Connection::open(data.journal_db()).unwrap()).unwrap();
    assert_eq!(once.len(), 15);

    // Every run fed twice, as a restart replays the current run from its start.
    let mut journal = Journal::create(&data.journal_db()).unwrap();
    for (index, path) in log_files().iter().enumerate() {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()), &mut text)
            .unwrap();
        let lines: Vec<&str> = text.split('\n').filter(|l| !l.is_empty()).collect();
        let first = journal_core::log::line_time(lines[0]).unwrap();
        let last = journal_core::log::line_time(lines[lines.len() - 1]).unwrap();
        for _ in 0..2 {
            let mut pipeline = Pipeline::new(
                &format!("run-{index}"),
                &RunHeader { file_id: index as u64 + 1, start: 0, opened_at: first },
            );
            for (i, line) in lines.iter().enumerate() {
                pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
            }
            pipeline.closed(&mut journal, LogTime(last.0 + 1)).unwrap();
        }
    }
    drop(journal);
    assert_eq!(lab_rows(&data), once);
    let conn = Connection::open(data.journal_db()).unwrap();
    let twice_kept = journal_store::totals::read_kept(&conn).unwrap();
    assert_eq!(twice_kept, journal_store::totals::recompute_from_rows(&conn).unwrap());
    // Whatever account each journal put them under, the lab totals are the same.
    let (twice_kept, once_kept) = (journal_store::totals::single(&twice_kept), journal_store::totals::single(&once_kept));
    assert_eq!(twice_kept.lab_teams, once_kept.lab_teams);
    assert_eq!(twice_kept.lab_fuses, once_kept.lab_fuses);
}

#[test]
fn training_of_the_fixtures() {
    use journal_store::views::Range;
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let reader = Reader::open(&data.journal_db()).unwrap().unwrap();
    // The day after the fixtures' last day.
    let now = LogTime(1_794_182_400_000);
    let window = fixtures_training_window();
    let mut all = std::collections::BTreeMap::new();
    for (name, range) in [("7d", Range::Days7), ("30d", Range::Days30), ("all", Range::All)] {
        all.insert(name, reader.training(range, &window, None, now, LogTime(0)).unwrap());
    }
    let cards: Vec<(&str, &str)> = all["all"].cards.iter().map(|c| (c.team.as_str(), c.lab.as_str())).collect();
    assert_eq!(cards, [("lux+thresh", "2h 31m"), ("blitzcrank+jinx", "41m")]);
    assert_eq!(all["all"].all_time, "3h 34m");
    assert_eq!(all["all"].sessions_total, 11, "15 training games in 11 series");
    insta::assert_yaml_snapshot!(all);
}

fn spanish_reader(data: &DataDir) -> Reader {
    let mut reader = Reader::open(&data.journal_db()).unwrap().unwrap();
    reader.use_lang(journal_store::views::words::Lang::Es);
    reader
}

#[test]
fn i18n_views_es_home_of_the_fixtures_in_spanish() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let home = spanish_reader(&data).home(&fixtures_home_window(), None, LogTime(1_794_182_400_000)).unwrap();
    assert_eq!(home.main.as_ref().map(|m| m.share.as_str()), Some("60 de tus 60 partidas"));
    insta::assert_yaml_snapshot!(home);
}

#[test]
fn i18n_views_es_lux_detail_of_the_fixtures_in_spanish() {
    use journal_store::views::Range;
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let reader = spanish_reader(&data);
    let detail = reader.character_detail("lux", Range::All, LogTime(1_794_182_400_000), None).unwrap().unwrap();
    let labels: Vec<&str> = detail.per_game.iter().take(6).map(|s| s.label.as_str()).collect();
    assert_eq!(labels, ["Daño", "Golpes", "Castigos", "Agarres", "Bloqueos", "Dyn. saves"]);
    insta::assert_yaml_snapshot!(detail);
}

#[test]
fn i18n_views_es_training_of_the_fixtures_in_spanish() {
    use journal_store::views::Range;
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let window = fixtures_training_window();
    let view = spanish_reader(&data).training(Range::All, &window, None, LogTime(1_794_182_400_000), LogTime(0)).unwrap();
    insta::assert_yaml_snapshot!(view);
}

#[test]
fn i18n_views_es_a_set_detail_in_spanish() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let reader = spanish_reader(&data);
    let rows = reader.history_page(None, 50, NOW, &HistoryFilter::default()).unwrap().rows;
    let row = rows.iter().find(|r| r.series_id.starts_with("e248ef72")).unwrap();
    assert_eq!(row.lobby_kind, Some(journal_store::views::LobbyKind::Casual));
    let detail = reader.set_detail(&row.series_id).unwrap().unwrap();
    let labels: Vec<&str> = detail.tiles.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels.first(), Some(&"P1"), "the set detail's tiles read in Spanish");
    let whole = detail.boards[0].as_ref().unwrap();
    assert_eq!(whole.rows.first().map(|r| r.label.as_str()), Some("Daño"));
    assert_eq!(whole.rows.last().map(|r| r.label.as_str()), Some("Tiempo activo"));
    insta::assert_yaml_snapshot!(detail);
}

/// MRG-rebuild: a merge kept beside the journal is made again by every rebuild from the logs.
#[test]
fn mrg_rebuild_a_merge_survives_a_rebuild_from_the_logs() {
    let (_tmp, data) = fixture_data_dir();
    let state = state_with_identity(&data);
    drop(rebuild(&data, &state).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    // Two sets of one account one after the other, with recorded games.
    let pair = "SELECT a.series_id, b.series_id FROM sets a JOIN sets b ON b.account = a.account AND b.started_at > a.started_at \
                WHERE NOT EXISTS (SELECT 1 FROM sets c WHERE c.started_at > a.started_at AND c.started_at < b.started_at) \
                AND (SELECT count(*) FROM games WHERE series_id = a.series_id AND record IS NOT NULL) > 0 \
                AND (SELECT count(*) FROM games WHERE series_id = b.series_id AND record IS NOT NULL) > 0 ORDER BY a.started_at LIMIT 1";
    let (first, second): (String, String) = conn.query_row(pair, [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let games_of = |series: &str| -> Vec<String> {
        let mut stmt = conn.prepare("SELECT game_id FROM games WHERE series_id = ?1 ORDER BY started_at, game_id").unwrap();
        stmt.query_map([series], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    let (sets_before, games) = (count(&conn, "SELECT count(*) FROM sets"), [games_of(&first), games_of(&second)]);
    drop(conn);
    let merge = journal_store::merges::Choice { at: 1, kind: journal_store::merges::Kind::Merge, by: journal_store::merges::By::Hand, groups: games.to_vec() };
    journal_store::merges::add(state.db(), &merge, false).unwrap();
    drop(rebuild(&data, &state).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    assert_eq!(count(&conn, "SELECT count(*) FROM sets"), sets_before - 1, "MRG-rebuild: the rebuild undid the merge");
    let merged: Vec<String> = {
        let mut stmt = conn.prepare("SELECT game_id FROM games WHERE series_id = ?1 ORDER BY started_at, game_id").unwrap();
        stmt.query_map([&first], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    assert_eq!(merged, games.concat(), "MRG-rebuild: the merged set does not hold both sets' games");
}
