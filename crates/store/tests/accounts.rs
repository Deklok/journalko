//! The views of a journal that holds two accounts: each view shows one account and nothing of the other.

mod common;

use common::{
    fixture_data_dir, fixtures_home_window, fixtures_training_window, two_account_data_dir, DAY, FIXTURE_SECOND, FIXTURE_SELF, SUNDAY,
};
use journal_core::ids::LogTime;
use journal_store::journal::Journal;
use journal_store::paths::DataDir;
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::views::{CharSort, HistoryFilter, Range, Reader, RivalSort};
use rusqlite::Connection;

fn rebuilt(data: &DataDir) {
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
    state.add_identity(FIXTURE_SECOND, LogTime(0)).unwrap();
    drop(rebuild(data, &state).unwrap());
}

fn reader(data: &DataDir) -> Reader {
    Reader::open(&data.journal_db()).unwrap().expect("the rebuilt journal opens")
}

fn strings(data: &DataDir, sql: &str, account: &str) -> Vec<String> {
    let conn = Connection::open(data.journal_db()).unwrap();
    let mut stmt = conn.prepare(sql).unwrap();
    let rows = stmt.query_map([account], |r| r.get(0)).unwrap();
    rows.map(|r| r.unwrap()).collect()
}

fn count(data: &DataDir, sql: &str, account: &str) -> u32 {
    Connection::open(data.journal_db()).unwrap().query_row(sql, [account], |r| r.get(0)).unwrap()
}

/// Every list view the reader has, as one JSON text, for whatever account it is on.
fn everything(reader: &Reader) -> String {
    let now = LogTime(SUNDAY + DAY);
    let (window, training_window) = (fixtures_home_window(), fixtures_training_window());
    let history = reader.history_page(None, u32::MAX - 1, LogTime(i64::MAX / 2), &HistoryFilter::default()).unwrap();
    let characters = reader.characters(CharSort::Games, None).unwrap();
    let details: Vec<_> =
        characters.roster.iter().map(|c| reader.character_detail(&c.key, Range::All, now, None).unwrap()).collect();
    let rivals = reader.rivals(RivalSort::Games, true, None, None).unwrap();
    let rival_details: Vec<_> = rivals.rivals.iter().map(|r| reader.rival_detail(&r.id, Range::All, now, None).unwrap()).collect();
    serde_json::to_string(&serde_json::json!({
        "history": history,
        "home": reader.home(&window, None, now).unwrap(),
        "teams": reader.team_list(None).unwrap(),
        "characters": characters,
        "details": details,
        "rivals": rivals,
        "rivalDetails": rival_details,
        "training": reader.training(Range::All, &training_window, None, now, LogTime(0)).unwrap(),
        "labSessions": reader.lab_sessions(None, u32::MAX - 1).unwrap(),
    }))
    .unwrap()
}

#[test]
fn each_view_holds_only_its_account() {
    let (_tmp, data) = two_account_data_dir();
    rebuilt(&data);
    let sets_of = |a: &str| strings(&data, "SELECT series_id FROM sets WHERE account = ?1", a);
    let labs_of = |a: &str| strings(&data, "SELECT DISTINCT series_id FROM lab_games WHERE account = ?1", a);
    let reader = reader(&data);
    for (mine, other) in [(FIXTURE_SELF, FIXTURE_SECOND), (FIXTURE_SECOND, FIXTURE_SELF)] {
        reader.use_account(mine).unwrap();
        let text = everything(&reader);
        assert!(!sets_of(mine).is_empty() && !sets_of(other).is_empty(), "both accounts have sets");
        for set in sets_of(mine) {
            assert!(text.contains(&set), "{mine}: its own set {set} is missing");
        }
        for set in sets_of(other).iter().chain(&labs_of(other)) {
            assert!(!text.contains(set), "{mine}: shows {set}, which is the other account's");
        }
        let shell = reader.shell_facts().unwrap();
        assert_eq!(shell.sets, count(&data, "SELECT count(*) FROM sets WHERE account = ?1", mine));
        let first: i64 =
            Connection::open(data.journal_db()).unwrap().query_row("SELECT min(started_at) FROM sets WHERE account = ?1", [mine], |r| r.get(0)).unwrap();
        assert_eq!(shell.since_ms, Some(first));
        let sessions = reader.lab_sessions(None, u32::MAX - 1).unwrap();
        assert_eq!(
            sessions.rows.len() as u32,
            count(&data, "SELECT count(*) FROM (SELECT 1 FROM lab_games WHERE account = ?1 GROUP BY series_id, team)", mine),
            "{mine}: lab sessions"
        );
        let played = reader.characters(CharSort::Games, None).unwrap().roster.iter().filter(|c| c.played).count() as u32;
        assert_eq!(played, count(&data, "SELECT count(*) FROM char_totals WHERE account = ?1", mine), "{mine}: characters played");
    }
}

#[test]
fn trn_chars_a_mode_counts_one_account() {
    let (_tmp, data) = two_account_data_dir();
    rebuilt(&data);
    let reader = reader(&data);
    for account in [FIXTURE_SELF, FIXTURE_SECOND] {
        reader.use_account(account).unwrap();
        let rows = "SELECT count(*) FROM game_champs c JOIN sets s ON s.series_id = c.series_id \
                    WHERE c.account = ?1 AND s.lobby IN ('casual', 'private')";
        let listed = ["casual", "private"].map(|mode| {
            let roster = reader.characters(CharSort::Games, Some(mode)).unwrap().roster;
            roster.iter().filter_map(|c| c.badge.as_ref()).map(|games| games.parse::<u32>().unwrap()).sum::<u32>()
        });
        assert_eq!(listed.iter().sum::<u32>(), count(&data, rows, account), "{account}");
        assert!(listed.iter().sum::<u32>() > 0, "{account} played something");
    }
}

#[test]
fn accounts_are_listed_last_played_first() {
    let (_tmp, data) = two_account_data_dir();
    rebuilt(&data);
    let accounts = reader(&data).accounts().unwrap();
    assert_eq!(accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [FIXTURE_SECOND, FIXTURE_SELF]);
    assert!(accounts[0].last_played_ms > accounts[1].last_played_ms);
    // The fixture runs have no region line and nobody has a name: both are plain accounts.
    assert_eq!((accounts[0].tag.as_deref(), accounts[0].name.as_deref(), accounts[0].label.as_str()), (None, None, "Account"));

    // A region on its newest run gives the tag; with no name the tag is the label.
    let mut journal = Journal::open(&data.journal_db()).unwrap().unwrap();
    let last_run = strings(&data, "SELECT run FROM runs WHERE account = ?1 ORDER BY run DESC LIMIT 1", FIXTURE_SECOND).remove(0);
    journal.set_run_facts(&last_run, Some("eu"), None).unwrap();
    drop(journal);
    let accounts = reader(&data).accounts().unwrap();
    assert_eq!((accounts[0].tag.as_deref(), accounts[0].label.as_str()), (Some("EU"), "EU account"));
    assert_eq!(accounts[1].label, "Account");
}

#[test]
fn a_reader_opens_on_the_account_that_played_last() {
    let (_tmp, data) = two_account_data_dir();
    rebuilt(&data);
    let reader = reader(&data);
    assert_eq!(reader.account().unwrap(), FIXTURE_SECOND);
    assert_eq!(reader.resolve_account(None).unwrap(), FIXTURE_SECOND);
    assert_eq!(reader.resolve_account(Some(FIXTURE_SELF)).unwrap(), FIXTURE_SELF);
    assert_eq!(reader.resolve_account(Some("nobody")).unwrap(), FIXTURE_SECOND);
    assert_eq!(reader.resolve_account(Some("")).unwrap(), FIXTURE_SECOND);
}

#[test]
fn a_set_names_its_own_account() {
    let (_tmp, data) = two_account_data_dir();
    rebuilt(&data);
    let reader = reader(&data);
    reader.use_account(FIXTURE_SELF).unwrap();
    let theirs = strings(&data, "SELECT series_id FROM sets WHERE account = ?1 LIMIT 1", FIXTURE_SECOND).remove(0);
    let mine = strings(&data, "SELECT series_id FROM sets WHERE account = ?1 LIMIT 1", FIXTURE_SELF).remove(0);
    let detail = reader.set_detail(&theirs).unwrap().expect("a set opens whatever account is on screen");
    assert_eq!(detail.account, FIXTURE_SECOND);
    assert!(!detail.tiles.is_empty());
    assert_eq!(reader.set_detail(&mine).unwrap().unwrap().account, FIXTURE_SELF);
    // Opening it did not change the account the reader is on.
    assert_eq!(reader.account().unwrap(), FIXTURE_SELF);
}

#[test]
fn a_journal_with_one_account_reads_as_before() {
    let (_tmp, data) = fixture_data_dir();
    rebuilt(&data);
    let reader = reader(&data);
    let accounts = reader.accounts().unwrap();
    assert_eq!(accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [FIXTURE_SELF]);
    assert_eq!(reader.account().unwrap(), FIXTURE_SELF);
    let all_sets: u32 = Connection::open(data.journal_db()).unwrap().query_row("SELECT count(*) FROM sets", [], |r| r.get(0)).unwrap();
    assert_eq!(reader.shell_facts().unwrap().sets, all_sets);
}

#[test]
fn a_journal_with_no_rows_has_no_account() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("journal.db");
    drop(Journal::create(&path).unwrap());
    let reader = Reader::open(&path).unwrap().unwrap();
    assert!(reader.accounts().unwrap().is_empty());
    assert_eq!(reader.account().unwrap(), "");
    assert_eq!(reader.shell_facts().unwrap().sets, 0);
}
