//! Pipeline-level equivalence: the ways the live app reaches the journal (a summary applied twice, a restart's
//! settle of Done jobs, a run replayed from its start after a restart, summaries applied while the log is still
//! being read) all end where a fresh rebuild of the same data folder ends, and the kept totals always equal a
//! recount from the rows.

mod common;

use common::{fixture_data_dir, log_files, FIXTURE_SELF};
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

/// Everything a rebuild derives, as text, and the kept totals.
#[derive(Debug, PartialEq)]
struct Snapshot {
    kept: KeptTotals,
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

/// The journal at `data` as it stands; its kept totals must equal a recount from its rows.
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
        ("lab_games", "game_id"),
    ]
    .iter()
    .map(|(t, o)| (t.to_string(), dump(&conn, t, o)))
    .collect();
    Snapshot { kept, tables }
}

fn state_of(data: &DataDir) -> StateDb {
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
    state
}

/// A fresh rebuild of the same folder, with the same state.db.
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

/// How the live journal gets its summaries while the logs are fed.
#[derive(Clone, Copy, PartialEq)]
enum Summaries {
    /// After every log is fed.
    AtTheEnd,
    /// Each one as soon as its game asks for a fetch, as the live app does.
    WhenFetched,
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
    let identities = vec![FIXTURE_SELF.to_string()];
    let roster = Roster::bundled();
    let have = summaries(data);
    let mut journal = Journal::create(&data.journal_db()).unwrap();
    for (index, path) in log_files().iter().enumerate() {
        let lines = lines_of(path);
        let first = journal_core::log::line_time(&lines[0]).unwrap();
        let last = journal_core::log::line_time(&lines[lines.len() - 1]).unwrap();
        let header = RunHeader { file_id: index as u64 + 1, start: 0, opened_at: first };
        let run = format!("run-{index}");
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
    if summaries_when == Summaries::AtTheEnd {
        for game in have.iter().filter(|g| Some(*g) != skip) {
            apply_summary(&mut journal, data, game, &identities, &roster).unwrap();
        }
    }
    journal
}

fn apply_all(journal: &mut Journal, data: &DataDir) {
    let identities = vec![FIXTURE_SELF.to_string()];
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
        state.add_job(&game, LogTime(0), &FetchState::Done).unwrap();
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
