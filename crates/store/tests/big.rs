//! The generated large journal adds up. The full size is built by the `big_data_dir` example.

#[path = "common/big.rs"]
mod big;

use big::{opponents_of, write_big, write_live_set, BigSpec, BIG_END_MS, BIG_SECOND, BIG_SELF, DAY_MS, FULL, FULL_SPLIT, Showcase};
use journal_core::ids::LogTime;
use journal_store::paths::DataDir;
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::runlog::{RunHeader, RunLog, RunSink};
use journal_store::totals::{read_kept, recompute_from_rows};
use rusqlite::Connection;

#[test]
fn a_small_big_journal_adds_up() {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::at(tmp.path());
    let counts =
        write_big(&data, &BigSpec { sets: 60, games: 200, teams: 8, lab_sessions: 30, seed: 1, ..FULL });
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
    // Eight pairs, and at most one Juggernaut team for each.
    let pairs = kept.teams.iter().filter(|t| t.team.contains('+')).count();
    assert!(pairs > 0 && pairs <= 8 && kept.teams.len() - pairs <= 8, "{pairs} pairs of {} teams", kept.teams.len());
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

/// BLK-demo: generated games vary BlockedHitsTaken instead of repeating the template's.
#[test]
fn blk_demo_generated_games_vary_blocked_hits() {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::at(tmp.path());
    write_big(&data, &BigSpec { sets: 4, games: 12, teams: 2, lab_sessions: 0, seed: 3, ..FULL });
    let mut seen = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(data.summaries_dir()).unwrap() {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(entry.unwrap().path()).unwrap()).unwrap();
        for player in v["Stats"]["PlayerData"].as_array().unwrap() {
            for champ in player["ChampionData"].as_array().unwrap() {
                seen.insert(champ["CombatStats"]["BlockedHitsTaken"].as_u64().unwrap());
            }
        }
    }
    assert!(seen.len() > 10, "only {} different blocked counts: {seen:?}", seen.len());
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
    let spec = BigSpec { sets: 60, games: 200, teams: 8, lab_sessions: 30, seed: 1, second_account_from_day: Some(10), ..FULL };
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

/// SHOW-names: a showcase journal has no Rival#### name and shows the given player name; its days end where it says.
#[test]
fn show_names_a_showcase_journal_has_no_rival_name_and_shows_the_given_player() {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::at(tmp.path());
    let until = BIG_END_MS + 40 * DAY_MS;
    let spec = BigSpec { sets: 400, games: 900, teams: 8, lab_sessions: 30, seed: 1, showcase: Some(Showcase { until_ms: until, player: "Player One" }), ..FULL };
    let counts = write_big(&data, &spec);
    assert!(counts.last_set_at < until && counts.last_set_at >= until - DAY_MS, "last set at {}", counts.last_set_at);
    assert_eq!(counts.pending, 0, "a showcase has every summary");
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(BIG_SELF, LogTime(0)).unwrap();
    drop(rebuild(&data, &state).unwrap());

    let conn = Connection::open(data.journal_db()).unwrap();
    let names: Vec<(String, String)> = {
        let mut stmt = conn.prepare("SELECT DISTINCT puuid, name FROM names WHERE puuid <> ?1").unwrap();
        let rows = stmt.query_map([BIG_SELF], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    let opponents: std::collections::BTreeSet<_> = names.iter().map(|(id, _)| id).collect();
    let shown: std::collections::BTreeSet<_> = names.iter().map(|(_, name)| name).collect();
    assert!(opponents.len() > 60, "{} opponents, enough to reuse the tag list", opponents.len());
    assert_eq!(shown.len(), opponents.len(), "every opponent has a name of its own");
    let rivals: Vec<_> = shown.iter().filter(|n| n.starts_with("Rival")).collect();
    assert!(rivals.is_empty(), "Rival names in a showcase: {rivals:?}");
    let reader = journal_store::views::Reader::open(&data.journal_db()).unwrap().unwrap();
    let labels: Vec<String> = reader.accounts().unwrap().into_iter().map(|a| a.label).collect();
    assert_eq!(labels, ["Player One"]);
}

/// SHOW-long: a showcase's newest set, the one History opens on, is a long one: 3-2 over five games.
#[test]
fn show_long_a_showcase_opens_history_on_a_five_game_set() {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::at(tmp.path());
    let spec = BigSpec { sets: 60, games: 120, teams: 4, lab_sessions: 5, seed: 3, showcase: Some(Showcase { until_ms: BIG_END_MS, player: "Player One" }), ..FULL };
    write_big(&data, &spec);
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(BIG_SELF, LogTime(0)).unwrap();
    drop(rebuild(&data, &state).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    let newest: (String, i64, i64) =
        conn.query_row("SELECT series_id, wins, losses FROM sets ORDER BY started_at DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!((newest.1, newest.2), (3, 2), "the newest set's score");
    let mut stmt = conn.prepare("SELECT won FROM games WHERE series_id = ?1 ORDER BY idx").unwrap();
    let won: Vec<bool> = stmt.query_map([&newest.0], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
    assert_eq!(won, [true, false, false, true, true], "the newest set, game by game");
}

/// SHOW-live: the live set's game log, fed as the app stores it, reads as an open set at 1-1 with its third game playing.
#[test]
fn show_live_the_live_set_reads_as_an_open_set_at_one_all() {
    let tmp = tempfile::tempdir().unwrap();
    let side = tmp.path().join("live");
    let spec = BigSpec { showcase: Some(Showcase { until_ms: BIG_END_MS, player: "Player One" }), ..FULL };
    write_live_set(&side, &spec, BIG_END_MS + 3_600_000);
    let bytes = std::fs::read(side.join("Lion.log")).unwrap();
    assert!(bytes.starts_with(b"\xEF\xBB\xBF"), "the game's log starts with a BOM");
    let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
    assert!(text.ends_with("\r\n") && !text.replace("\r\n", "").contains('\n'), "CRLF line ends");

    let data = DataDir::at(tmp.path().join("data"));
    data.create().unwrap();
    for (from, to) in [(DataDir::at(&side).summaries_dir(), data.summaries_dir()), (DataDir::at(&side).names_dir(), data.names_dir())] {
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
    let mut log = RunLog::open(&data.logs()).unwrap();
    log.start(RunHeader { file_id: 1, start: 0, opened_at: LogTime(BIG_END_MS) }).unwrap();
    let mut end = 0u64;
    for line in text.split("\r\n").filter(|l| !l.is_empty()) {
        end += line.len() as u64 + 2;
        log.append(end, line).unwrap();
    }
    log.sync().unwrap();
    drop(log);
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(BIG_SELF, LogTime(0)).unwrap();
    drop(rebuild(&data, &state).unwrap());

    let conn = Connection::open(data.journal_db()).unwrap();
    let open: Vec<(String, i64, i64)> = {
        let mut stmt = conn.prepare("SELECT series_id, wins, losses FROM sets WHERE closed_at IS NULL").unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    assert_eq!(open.iter().map(|s| (s.1, s.2)).collect::<Vec<_>>(), [(1, 1)], "one open set at 1-1");
    let games: Vec<(Option<i64>, String)> = {
        let mut stmt = conn.prepare("SELECT ended_at, summary FROM games WHERE series_id = ?1 ORDER BY idx").unwrap();
        let rows = stmt.query_map([&open[0].0], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    assert_eq!(games.len(), 3, "three games: {games:?}");
    assert!(games[2].0.is_none(), "the third game is still playing: {games:?}");
}
