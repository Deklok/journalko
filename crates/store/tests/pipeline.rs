//! Pipeline-level equivalence: the ways the live app reaches the journal (a summary applied twice, a restart's
//! settle of Done jobs, a run replayed from its start after a restart, summaries applied while the log is still
//! being read) all end where a fresh rebuild of the same data folder ends, and the kept totals always equal a
//! recount from the rows.

mod common;

use common::{fixture_data_dir, log_files, two_account_data_dir, FIXTURE_SECOND, FIXTURE_SELF, PLAYER_LINES};
use journal_core::ids::{GameId, LogTime};
use journal_core::machine::fetch::FetchState;
use journal_core::machine::tracker::StoryKind;
use journal_core::roster::Roster;
use journal_store::journal::Journal;
use journal_store::paths::DataDir;
use journal_store::pipeline::{apply_summary, settle_jobs, Pipeline};
use journal_store::rebuild::rebuild;
use journal_store::runlog::RunHeader;
use journal_store::state::StateDb;
use journal_store::totals::{read_kept, recompute_from_rows, KeptTotals};
use rusqlite::types::Value;
use rusqlite::Connection;

/// The fixture run cut and replayed: it opens with two training series, then a one-game set and a six-game set.
const REPLAYED: &str = "Lion-backup-2026.11.07-21.11.42.kept.log.gz";
/// Lines fed before the cut, inside the first training game (lines 75 to 676 of the run).
const CUT_MID_TRAINING: usize = 400;
/// Lines fed before the cut, inside set 6306d3e5: its first game ended (line 864), its second (739edd44) started
/// (line 876) and not ended (881).
const CUT_MID_SET: usize = 880;
const CUT_TRAINING_GAME: &str = "1529e5ed-41a4-f78c-f549-4ab885aa8a9b";

#[derive(Debug, PartialEq)]
struct Snapshot {
    kept: std::collections::BTreeMap<String, KeptTotals>,
    tables: Vec<(String, Vec<String>)>,
}

fn dump(conn: &Connection, table: &str, order: &str) -> Vec<String> {
    let mut stmt = conn.prepare(&format!("SELECT * FROM {table} ORDER BY {order}")).unwrap();
    let n = stmt.column_count();
    stmt.query_map([], |r| {
        let cols: Vec<String> = (0..n).map(|i| format!("{:?}", r.get::<_, Value>(i).unwrap())).collect();
        Ok(cols.join(" | "))
    })
    .unwrap()
    .map(|r| r.unwrap())
    .collect()
}

fn snapshot(data: &DataDir) -> Snapshot {
    let conn = Connection::open(data.journal_db()).unwrap();
    let kept = read_kept(&conn).unwrap();
    assert_eq!(kept, recompute_from_rows(&conn).unwrap(), "kept totals equal the rows");
    let tables = [
        ("sets", "series_id"),
        ("games", "game_id"),
        ("set_tags", "series_id, kind, value"),
        ("set_summary", "series_id"),
        ("game_champs", "game_id, champ"),
        ("game_versus", "game_id, champ, their_champ"),
        ("game_special", "game_id, champ, name"),
        ("game_opps", "game_id, puuid"),
        ("lab_games", "game_id"),
        ("runs", "run"),
        ("anomalies", "run, pos, ord"),
    ]
    .iter()
    .map(|(t, o)| (t.to_string(), dump(&conn, t, o)))
    .collect();
    Snapshot { kept, tables }
}

/// The own player ids the Riot Client has reported, oldest first. The second one plays nothing in the
/// one-account fixtures.
fn identities() -> Vec<String> {
    vec![FIXTURE_SELF.to_string(), FIXTURE_SECOND.to_string()]
}

fn state_of(data: &DataDir) -> StateDb {
    let mut state = StateDb::open(&data.state_db()).unwrap();
    for identity in identities() {
        state.add_identity(&identity, LogTime(0)).unwrap();
    }
    state
}

fn rebuilt(data: &DataDir) -> Snapshot {
    let state = state_of(data);
    drop(rebuild(data, &state).unwrap());
    snapshot(data)
}

fn lines_of(path: &std::path::Path) -> Vec<String> {
    let mut text = String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()), &mut text).unwrap();
    text.split('\n').filter(|l| !l.is_empty()).map(str::to_string).collect()
}

fn summaries(data: &DataDir) -> Vec<GameId> {
    let mut games: Vec<GameId> = std::fs::read_dir(data.summaries_dir())
        .unwrap()
        .map(|e| GameId(e.unwrap().file_name().to_string_lossy().trim_end_matches(".summary").to_string()))
        .collect();
    games.sort_by(|a, b| a.0.cmp(&b.0));
    games
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Summaries {
    /// After every log is fed.
    AtTheEnd,
    /// Each one as soon as its game asks for a fetch, as the live app does.
    WhenFetched,
    /// After every log is fed, newest game id first.
    AtTheEndReversed,
}

/// Feeds every fixture run through a `Pipeline` as the live app does. `replay_cut`: the `REPLAYED` run is fed up
/// to that line, left open (the app stopped), then fed again from its start by a fresh pipeline (the restart
/// replays the current run) and closed.
fn live(data: &DataDir, summaries_when: Summaries, replay_cut: Option<usize>, skip: Option<&GameId>) -> Journal {
    live_checked(data, summaries_when, replay_cut, skip, &|_| {})
}

/// `live`, with `at_cut` called on the journal file when the cut run stops, before it is replayed.
fn live_checked(
    data: &DataDir,
    summaries_when: Summaries,
    replay_cut: Option<usize>,
    skip: Option<&GameId>,
    at_cut: &dyn Fn(&Connection),
) -> Journal {
    let identities = identities();
    let roster = Roster::bundled();
    let have = summaries(data);
    let mut journal = Journal::create(&data.journal_db()).unwrap();
    // The live app names a run after its run file, and rows carry that name.
    let run_names: Vec<String> = journal_store::runlog::run_files(&data.logs())
        .unwrap()
        .iter()
        .map(|p| journal_store::runlog::RunReader::open(p).unwrap().name().to_string())
        .collect();
    for (index, path) in log_files().iter().enumerate() {
        let lines = common::run_lines(index, path);
        let first = journal_core::log::line_time(&lines[0]).unwrap();
        let last = journal_core::log::line_time(&lines[lines.len() - 1]).unwrap();
        let header = RunHeader { file_id: index as u64 + 1, start: 0, opened_at: first };
        let run = run_names[index].clone();
        let replayed = path.file_name().unwrap().to_string_lossy() == REPLAYED;
        if let (true, Some(cut)) = (replayed, replay_cut) {
            let mut before = Pipeline::new(&run, &header);
            for (i, line) in lines.iter().take(cut).enumerate() {
                before.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
            }
            at_cut(&Connection::open(data.journal_db()).unwrap());
        }
        let mut pipeline = Pipeline::new(&run, &header);
        for (i, line) in lines.iter().enumerate() {
            let stories = pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
            if summaries_when == Summaries::WhenFetched {
                for s in stories {
                    if let StoryKind::FetchWanted { game } = s.kind {
                        if have.contains(&game) && Some(&game) != skip {
                            apply_summary(&mut journal, data, &game, &identities, &roster).unwrap();
                        }
                    }
                }
            }
        }
        pipeline.closed(&mut journal, LogTime(last.0 + 1)).unwrap();
    }
    if summaries_when != Summaries::WhenFetched {
        let mut late: Vec<&GameId> = have.iter().filter(|g| Some(*g) != skip).collect();
        if summaries_when == Summaries::AtTheEndReversed {
            late.reverse();
        }
        for game in late {
            apply_summary(&mut journal, data, game, &identities, &roster).unwrap();
        }
    }
    journal
}

fn apply_all(journal: &mut Journal, data: &DataDir) {
    let identities = identities();
    let roster = Roster::bundled();
    for game in summaries(data) {
        apply_summary(journal, data, &game, &identities, &roster).unwrap();
    }
}

#[test]
fn applying_every_summary_twice_changes_nothing() {
    let (_tmp, data) = fixture_data_dir();
    drop(state_of(&data));
    let mut journal = live(&data, Summaries::AtTheEnd, None, None);
    apply_all(&mut journal, &data);
    drop(journal);
    let twice = snapshot(&data);
    assert_eq!(twice, rebuilt(&data));
}

#[test]
fn settling_done_jobs_after_the_summaries_changes_nothing() {
    let (_tmp, data) = fixture_data_dir();
    let mut state = state_of(&data);
    for game in summaries(&data) {
        state.add_job(&game, LogTime(0), &FetchState::Done, None).unwrap();
    }
    let jobs = state.all_jobs().unwrap();
    assert_eq!(jobs.len(), 60);
    drop(state);
    let mut journal = live(&data, Summaries::AtTheEnd, None, None);
    let identities = vec![FIXTURE_SELF.to_string()];
    let roster = Roster::bundled();
    for _ in 0..2 {
        settle_jobs(&mut journal, &data, &jobs, &identities, &roster).unwrap();
    }
    drop(journal);
    let settled = snapshot(&data);
    assert_eq!(settled, rebuilt(&data));
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn a_run_replayed_after_a_cut_mid_set_changes_nothing() {
    let (_tmp, data) = fixture_data_dir();
    drop(state_of(&data));
    let journal = live_checked(&data, Summaries::AtTheEnd, Some(CUT_MID_SET), None, &|conn| {
        // Really half-recorded: the set is open with two of its games, the training before it is counted.
        assert_eq!(count(conn, "SELECT count(*) FROM sets WHERE closed_at IS NULL AND series_id LIKE '6306d3e5%'"), 1);
        assert_eq!(count(conn, "SELECT count(*) FROM games WHERE series_id LIKE '6306d3e5%'"), 2);
        assert_eq!(count(conn, &format!("SELECT count(*) FROM lab_games WHERE game_id = '{CUT_TRAINING_GAME}'")), 1);
    });
    drop(journal);
    let replayed = snapshot(&data);
    assert_eq!(replayed, rebuilt(&data));
}

#[test]
fn a_run_replayed_after_a_cut_mid_training_changes_nothing() {
    let (_tmp, data) = fixture_data_dir();
    drop(state_of(&data));
    let journal = live_checked(&data, Summaries::AtTheEnd, Some(CUT_MID_TRAINING), None, &|conn| {
        // Really mid-game: the training game is open, nothing of it counted yet.
        assert_eq!(count(conn, &format!("SELECT count(*) FROM lab_games WHERE game_id = '{CUT_TRAINING_GAME}'")), 0);
    });
    drop(journal);
    let replayed = snapshot(&data);
    assert_eq!(count(&Connection::open(data.journal_db()).unwrap(), &format!("SELECT count(*) FROM lab_games WHERE game_id = '{CUT_TRAINING_GAME}'")), 1);
    assert_eq!(replayed, rebuilt(&data));
}

#[test]
fn live_order_equals_a_rebuild() {
    let (_tmp, data) = fixture_data_dir();
    drop(state_of(&data));
    let journal = live(&data, Summaries::WhenFetched, None, None);
    drop(journal);
    let as_played = snapshot(&data);
    assert_eq!(as_played, rebuilt(&data));
}

/// The comparison can fail: a summary the live journal never applied shows up against the rebuild.
#[test]
fn a_missing_summary_is_seen() {
    let (_tmp, data) = fixture_data_dir();
    drop(state_of(&data));
    let skipped = summaries(&data)[0].clone();
    let journal = live(&data, Summaries::WhenFetched, None, Some(&skipped));
    drop(journal);
    let short = snapshot(&data);
    assert_ne!(short, rebuilt(&data));
}

fn run_accounts(data: &DataDir) -> Vec<String> {
    let conn = Connection::open(data.journal_db()).unwrap();
    let mut stmt = conn.prepare("SELECT account FROM runs ORDER BY run").unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(|r| r.unwrap()).collect()
}

#[test]
fn two_accounts_live_in_any_order_equal_a_rebuild() {
    let mut seen = Vec::new();
    for when in [Summaries::WhenFetched, Summaries::AtTheEnd, Summaries::AtTheEndReversed] {
        let (_tmp, data) = two_account_data_dir();
        drop(state_of(&data));
        drop(live(&data, when, None, None));
        let lived = snapshot(&data);
        let accounts = run_accounts(&data);
        assert_eq!(lived, rebuilt(&data), "summaries {when:?}");
        assert_eq!(accounts, run_accounts(&data), "summaries {when:?}");

        // The last log's games were read as the second player, so its run is that account's; every
        // run before it has no clue of that player's and is the first account's.
        let (last, earlier) = accounts.split_last().unwrap();
        assert_eq!(last, FIXTURE_SECOND);
        assert!(earlier.iter().all(|a| a == FIXTURE_SELF), "{accounts:?}");
        assert_eq!(lived.kept.keys().map(String::as_str).collect::<Vec<_>>(), [FIXTURE_SELF, FIXTURE_SECOND]);
        seen.push(lived);
    }
    // And the three orders agree with each other.
    assert!(seen.windows(2).all(|w| w[0] == w[1]));
}

#[test]
fn one_account_ends_up_on_the_fixture_player() {
    let (_tmp, data) = fixture_data_dir();
    let snap = rebuilt(&data);
    assert!(run_accounts(&data).iter().all(|a| a == FIXTURE_SELF));
    assert_eq!(snap.kept.keys().map(String::as_str).collect::<Vec<_>>(), [FIXTURE_SELF]);
}

/// Player lines and summaries together, across accounts that take turns: runs known by their line
/// only, runs with no clue between two accounts, and a run whose line names another player than its
/// summaries. Whatever order the summaries arrive in, live tracking ends where a rebuild does.
#[test]
fn player_lines_and_summaries_settle_the_same_live_and_rebuilt() {
    use journal_core::accounts::{assign_accounts, disagrees, RunClues};

    let logs = log_files();
    let games: Vec<String> = std::fs::read_dir(common::repo_root().join("fixtures").join("summaries"))
        .unwrap()
        .map(|e| e.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    let has_summaries: Vec<bool> = logs.iter().map(|path| lines_of(path).iter().any(|l| games.iter().any(|g| l.contains(g)))).collect();
    let last = logs.len() - 1;
    // The first run with summaries that is not the last one: its games stay the first player's.
    let conflict = (0..last).find(|i| has_summaries[*i]).expect("an earlier run has summaries");

    // Runs 0 to 3 open with the first player's line, runs 4 to 6 with the second's; the run with the
    // first player's summaries opens with the second player's line.
    let mut plan: Vec<Option<&'static str>> = vec![None; logs.len()];
    for (i, slot) in plan.iter_mut().enumerate().take(7) {
        *slot = Some(if i < 4 { FIXTURE_SELF } else { FIXTURE_SECOND });
    }
    plan[conflict] = Some(FIXTURE_SECOND);
    PLAYER_LINES.with(|p| *p.borrow_mut() = plan.clone());

    let clues: Vec<RunClues> = (0..logs.len())
        .map(|i| RunClues {
            summary: has_summaries[i].then(|| if i == last { FIXTURE_SECOND } else { FIXTURE_SELF }.to_string()),
            line: plan[i].map(str::to_string),
        })
        .collect();
    let expected = assign_accounts(&clues);
    let turns = expected.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(turns >= 3, "the accounts take turns: {expected:?}");
    let disagreeing = clues.iter().filter(|c| disagrees(c)).count() as i64;
    assert!(disagreeing >= 1);

    for when in [Summaries::WhenFetched, Summaries::AtTheEnd, Summaries::AtTheEndReversed] {
        let (_tmp, data) = two_account_data_dir();
        drop(state_of(&data));
        drop(live(&data, when, None, None));
        let lived = snapshot(&data);
        assert_eq!(run_accounts(&data), expected, "live, summaries {when:?}");
        assert_eq!(lived, rebuilt(&data), "summaries {when:?}");
        assert_eq!(run_accounts(&data), expected, "rebuilt, summaries {when:?}");
        let conn = Connection::open(data.journal_db()).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM anomalies WHERE class = 'account'"), disagreeing);
        // The raw copy of each run that opened with a player line holds exactly that one.
        let stored: i64 = count(&conn, "SELECT count(*) FROM runs WHERE line_id IS NOT NULL");
        assert_eq!(stored, plan.iter().filter(|p| p.is_some()).count() as i64);
    }
}

/// The matches that never started: the only game of one set, and the first of a set with more.
fn never_started(data: &DataDir) -> Vec<GameId> {
    drop(rebuild(data, &state_of(data)).unwrap());
    let conn = Connection::open(data.journal_db()).unwrap();
    let one = |and: &str| {
        let sql = format!(
            "SELECT game_id FROM games g WHERE {and} (SELECT count(*) FROM games o WHERE o.series_id = g.series_id) ORDER BY game_id LIMIT 1"
        );
        GameId(conn.query_row(&sql, [], |r| r.get(0)).unwrap())
    };
    let games = vec![one("summary = 'pending' AND 1 ="), one("summary = 'recorded' AND idx = 1 AND 1 <")];
    for game in &games {
        std::fs::write(data.summary(game), r#"{"Version":"2","Stats":{"GameDurationFrames":0}}"#).unwrap();
    }
    games
}

#[test]
fn nvs_again_a_match_that_never_started_stays_away_live_rebuilt_and_after_a_restart() {
    let (_tmp, data) = fixture_data_dir();
    let before = rebuilt(&data);
    let games = never_started(&data);
    let derived = rebuilt(&data);
    let rows = |snapshot: &Snapshot, table: &str| snapshot.tables.iter().find(|(name, _)| name == table).unwrap().1.len();
    assert_eq!((rows(&derived, "games"), rows(&derived, "sets")), (rows(&before, "games") - 2, rows(&before, "sets") - 1));

    for when in [Summaries::WhenFetched, Summaries::AtTheEnd, Summaries::AtTheEndReversed] {
        drop(live(&data, when, None, None));
        assert_eq!(snapshot(&data), derived, "live, summaries {when:?}");
    }

    // A restart feeds the run again, and then settles what was fetched before.
    let mut state = state_of(&data);
    for game in &games {
        state.add_job(game, LogTime(0), &FetchState::Done, None).unwrap();
    }
    let mut journal = Journal::open(&data.journal_db()).unwrap().unwrap();
    feed_again(&mut journal, &data);
    assert_ne!(snapshot_rows(&data, "games"), rows(&derived, "games"), "the log shows them again");
    settle_jobs(&mut journal, &data, &state.all_jobs().unwrap(), &identities(), &Roster::bundled()).unwrap();
    drop(journal);
    assert_eq!(snapshot(&data), derived, "after a restart");
}

fn snapshot_rows(data: &DataDir, table: &str) -> usize {
    dump(&Connection::open(data.journal_db()).unwrap(), table, "1").len()
}

fn feed_again(journal: &mut Journal, data: &DataDir) {
    for (index, path) in journal_store::runlog::run_files(&data.logs()).unwrap().iter().enumerate() {
        let run = journal_store::runlog::RunReader::open(path).unwrap().name().to_string();
        let lines = common::run_lines(index, &log_files()[index]);
        let first = journal_core::log::line_time(&lines[0]).unwrap();
        let last = journal_core::log::line_time(&lines[lines.len() - 1]).unwrap();
        let mut pipeline = Pipeline::new(&run, &RunHeader { file_id: index as u64 + 1, start: 0, opened_at: first });
        for (i, line) in lines.iter().enumerate() {
            pipeline.line(journal, (i as u64 + 1) * 100, line).unwrap();
        }
        pipeline.closed(journal, LogTime(last.0 + 1)).unwrap();
    }
}
