//! The generated large journal adds up. The full size is built by the `big_data_dir` example.

#[path = "common/big.rs"]
mod big;

use big::{opponents_of, write_big, BigSpec, BIG_SECOND, BIG_SELF, FULL, FULL_SPLIT};
use journal_core::ids::LogTime;
use journal_store::paths::DataDir;
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::totals::{read_kept, recompute_from_rows};
use rusqlite::Connection;

#[test]
fn a_small_big_journal_adds_up() {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::at(tmp.path());
    let counts =
        write_big(&data, &BigSpec { sets: 60, games: 200, teams: 8, lab_sessions: 30, seed: 1, second_account_from_day: None });
    assert_eq!((counts.sets, counts.games), (60, 200));
    assert!(counts.pending > 0, "the last day leaves some games pending");
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(BIG_SELF, LogTime(0)).unwrap();
    let report = rebuild(&data, &state).unwrap().report(&[]).unwrap();
    let recorded = 200 - counts.pending;
    let head = format!(
        "sets: 60  games: 200  recorded: {recorded}  pending: {}  log-only: 0  unreadable: 0",
        counts.pending
    );
    assert!(report.contains(&head), "{}", report.lines().take(3).collect::<Vec<_>>().join("\n"));
    assert!(report.contains("anomalies: 0 tracking, 0 cold start, 0 summary, 0 store"), "{}", report.lines().take(3).collect::<Vec<_>>().join("\n"));

    let conn = Connection::open(data.journal_db()).unwrap();
    let kept = read_kept(&conn).unwrap();
    assert_eq!(kept, recompute_from_rows(&conn).unwrap());
    let kept = journal_store::totals::single(&kept);
    assert!(!kept.teams.is_empty() && kept.teams.len() <= 8, "{} teams", kept.teams.len());
    let team_games: i64 = kept.teams.iter().map(|t| t.games_won + t.games_lost).sum();
    assert_eq!(team_games, i64::from(recorded));
    let swaps: i64 = conn.query_row("SELECT count(*) FROM games WHERE swap = 1", [], |r| r.get(0)).unwrap();
    assert!(swaps > 0, "some sets have a swap");
    let names: i64 = conn.query_row("SELECT count(*) FROM names WHERE name LIKE 'Rival%'", [], |r| r.get(0)).unwrap();
    assert!(names > 0);

    let lab: i64 = conn.query_row("SELECT count(*) FROM lab_games", [], |r| r.get(0)).unwrap();
    assert_eq!(lab, 30);
    let lab_only: i64 = conn
        .query_row("SELECT count(*) FROM lab_team_totals WHERE team NOT IN (SELECT team FROM team_totals)", [], |r| r.get(0))
        .unwrap();
    assert!(lab_only > 0, "at least one team was labbed but never played in a match");
    assert!(report.contains("lab: 30 sessions, "), "{}", report.lines().take(4).collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_opponents_have_a_long_tail() {
    let mut per: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for o in opponents_of(&FULL) {
        *per.entry(o).or_default() += 1;
    }
    let total = per.len();
    let once = per.values().filter(|&&n| n == 1).count();
    let three = per.values().filter(|&&n| n >= 3).count();
    let big = per.values().filter(|&&n| n >= 25).count();
    let top = per.values().max().copied().unwrap_or(0);
    println!("opponents {total}, once {once}, >=3 {three}, >=25 {big}, top {top}");
    assert!(once * 100 >= total * 60, "{once} of {total} opponents have one set");
    assert!((20..=80).contains(&three), "{three} opponents have 3 or more sets");
    assert!(big >= 3, "{big} opponents have 25 or more sets");
}

/// The same journal played by two accounts: the days from the tenth on are the second account's.
#[test]
fn a_split_journal_keeps_its_totals_per_account() {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::at(tmp.path());
    let spec = BigSpec { sets: 60, games: 200, teams: 8, lab_sessions: 30, seed: 1, second_account_from_day: Some(10) };
    let counts = write_big(&data, &spec);
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(BIG_SELF, LogTime(0)).unwrap();
    state.add_identity(BIG_SECOND, LogTime(0)).unwrap();
    drop(rebuild(&data, &state).unwrap());

    let conn = Connection::open(data.journal_db()).unwrap();
    let kept = read_kept(&conn).unwrap();
    assert_eq!(kept, recompute_from_rows(&conn).unwrap());
    assert_eq!(kept.keys().map(String::as_str).collect::<Vec<_>>(), [BIG_SELF, BIG_SECOND]);
    let sets_of = |account: &str| -> u32 {
        conn.query_row("SELECT count(*) FROM sets WHERE account = ?1", [account], |r| r.get(0)).unwrap()
    };
    let (first, second) = (sets_of(BIG_SELF), sets_of(BIG_SECOND));
    assert!(first > 0 && second > 0, "{first} and {second} sets");
    assert_eq!(first + second, counts.sets);
    // Every run is one account's, and the split falls on a day boundary.
    let runs: Vec<String> = {
        let mut stmt = conn.prepare("SELECT account FROM runs ORDER BY run").unwrap();
        let rows = stmt.query_map([], |r| r.get(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    let turn = runs.iter().position(|a| a == BIG_SECOND).unwrap();
    assert!(runs[..turn].iter().all(|a| a == BIG_SELF) && runs[turn..].iter().all(|a| a == BIG_SECOND), "{runs:?}");
    let reader = journal_store::views::Reader::open(&data.journal_db()).unwrap().unwrap();
    let accounts = reader.accounts().unwrap();
    // Each run names its region; the second account has no name yet, so its region is its label.
    assert_eq!(
        accounts.iter().map(|a| (a.id.as_str(), a.label.as_str(), a.tag.as_deref())).collect::<Vec<_>>(),
        [(BIG_SECOND, "EU account", Some("EU")), (BIG_SELF, "Owner", Some("NA"))]
    );
}

/// The full-size split is the full journal with its last third played by the second account.
#[test]
fn the_full_split_is_the_full_journal_split() {
    assert_eq!(BigSpec { second_account_from_day: None, ..FULL_SPLIT }, FULL);
    assert!(FULL_SPLIT.second_account_from_day.is_some());
}
