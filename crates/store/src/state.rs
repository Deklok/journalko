//! `state.db`: fetch jobs with their attempt counts, the player's own ids, and a few settings.
//! The attempt count lives here and nowhere else. This file is never deleted by a rebuild.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use journal_core::ids::{GameId, LogTime};
use journal_core::machine::fetch::{FetchState, GiveUp, MAX_REQUESTS};
use journal_core::region::RegionKey;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};

use crate::db::Db;
use crate::{marks, merges, Result, StoreError};

const SCHEMA_VERSION: i64 = 1;

const SCHEMA_V1: &str = "
CREATE TABLE fetch_jobs(
  game_id  TEXT PRIMARY KEY,
  ended_at INTEGER NOT NULL,
  state    TEXT NOT NULL,
  requests INTEGER NOT NULL,
  due      INTEGER,
  detail   TEXT
);
CREATE TABLE identity(puuid TEXT PRIMARY KEY, first_seen INTEGER NOT NULL);
";

/// Created at every open, so a `state.db` from an earlier version gains it without a version change (an older build ignores the table).
const SETTINGS: &str = "CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);";

/// Created at every open as well. `pc_link`: what the server said of each account in the journal. `sent_sets` and
/// `sent_lab`: each set and each training game as the server has it. All hold only for the setting `LINK`.
const LINK_TABLES: &str = "
CREATE TABLE IF NOT EXISTS pc_link(account TEXT PRIMARY KEY, whose TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sent_sets(series_id TEXT PRIMARY KEY, body TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sent_lab(game_id TEXT PRIMARY KEY, body TEXT NOT NULL);
";

/// What a linked PC sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Sets,
    Lab,
}

impl Sent {
    /// Its table in `LINK_TABLES`, and that table's key.
    fn table(self) -> (&'static str, &'static str) {
        match self {
            Sent::Sets => ("sent_sets", "series_id"),
            Sent::Lab => ("sent_lab", "game_id"),
        }
    }
}

/// The setting that holds the link to a web account, as its user writes it.
const LINK: &str = "link";
/// The setting that says how many past games the player was told of. It goes with the link.
pub const PAST_TOLD: &str = "past_games_told";

/// Added at open when missing, without a version change: an older build names its six columns in every statement and never sees this one, so it can still open the file after a roll-back. The region key of the run the game was played in, or NULL.
const REGION_COLUMN_EXISTS: &str = "SELECT EXISTS(SELECT 1 FROM pragma_table_info('fetch_jobs') WHERE name = 'region')";
const ADD_REGION_COLUMN: &str = "ALTER TABLE fetch_jobs ADD COLUMN region TEXT";

const JOB_COLUMNS: &str = "game_id, ended_at, state, requests, due, detail, region";

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Db(e.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub game: GameId,
    pub ended_at: LogTime,
    pub state: FetchState,
    /// The region of the run the game was played in. `None`: the run had none.
    pub region: Option<RegionKey>,
}

pub struct StateDb {
    conn: Connection,
}

/// The columns a state is stored in. `requests` is `None` for states that carry no count
/// (the row keeps the value it already has).
struct Columns {
    state: &'static str,
    requests: Option<u8>,
    due: Option<i64>,
    detail: Option<String>,
}

fn to_columns(state: &FetchState) -> Columns {
    match state {
        FetchState::Scheduled { requests, due } => {
            Columns { state: "scheduled", requests: Some(*requests), due: Some(due.0), detail: None }
        }
        FetchState::WaitingForClient { requests } => {
            Columns { state: "waiting", requests: Some(*requests), due: None, detail: None }
        }
        FetchState::InFlight { requests } => {
            Columns { state: "in_flight", requests: Some(*requests), due: None, detail: None }
        }
        FetchState::Done => Columns { state: "done", requests: None, due: None, detail: None },
        FetchState::GaveUp(why) => {
            let detail = match why {
                GiveUp::TooOld => "too_old".to_string(),
                GiveUp::OutOfAttempts => "out_of_attempts".to_string(),
                GiveUp::Rejected(code) => format!("rejected:{code}"),
                GiveUp::Region => "region".to_string(),
            };
            Columns { state: "gave_up", requests: None, due: None, detail: Some(detail) }
        }
    }
}

fn corrupt(what: &str, game: &str) -> StoreError {
    StoreError::Other(format!("state.db: bad {what} in job {game}"))
}

fn job_from_row(row: &Row<'_>) -> Result<Job> {
    let game: String = row.get(0)?;
    let ended_at: i64 = row.get(1)?;
    let state: String = row.get(2)?;
    let requests: i64 = row.get(3)?;
    let due: Option<i64> = row.get(4)?;
    let detail: Option<String> = row.get(5)?;
    // Text that is not a key reads as no region: the job then falls back to the Riot Client's answer.
    let region = row.get::<_, Option<String>>(6)?.as_deref().and_then(RegionKey::parse);
    let count = u8::try_from(requests).map_err(|_| corrupt("requests", &game))?;
    let state = match state.as_str() {
        "scheduled" => FetchState::Scheduled {
            requests: count,
            due: LogTime(due.ok_or_else(|| corrupt("due", &game))?),
        },
        "waiting" => FetchState::WaitingForClient { requests: count },
        "in_flight" => FetchState::InFlight { requests: count },
        "done" => FetchState::Done,
        "gave_up" => FetchState::GaveUp(match detail.as_deref() {
            Some("too_old") => GiveUp::TooOld,
            Some("out_of_attempts") => GiveUp::OutOfAttempts,
            Some("region") => GiveUp::Region,
            Some(d) => match d.strip_prefix("rejected:").and_then(|c| c.parse::<u16>().ok()) {
                Some(code) => GiveUp::Rejected(code),
                None => return Err(corrupt("detail", &game)),
            },
            None => return Err(corrupt("detail", &game)),
        }),
        _ => return Err(corrupt("state", &game)),
    };
    Ok(Job { game: GameId(game), ended_at: LogTime(ended_at), state, region })
}

const LOCK_WAIT: Duration = Duration::from_millis(2000);

/// Two threads may open a new file at once (the watcher and the start-with-Windows check). Turning
/// a new file to WAL needs it to itself, and SQLite then answers "busy" at once instead of waiting,
/// so this waits here, two seconds in all, like every other lock.
fn set_wal(conn: &Connection) -> Result<()> {
    let deadline = Instant::now() + LOCK_WAIT;
    let result = loop {
        // An attempt may itself wait in SQLite's busy handler: never past the deadline.
        conn.busy_timeout(deadline.saturating_duration_since(Instant::now()))?;
        match conn.pragma_update(None, "journal_mode", "WAL") {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => break other,
        }
    };
    conn.busy_timeout(LOCK_WAIT)?;
    Ok(result?)
}

/// Two threads may open the file at once: the write lock is taken first and the column looked for
/// under it, so only one of them adds it.
fn add_columns(conn: &mut Connection, exist: &str, add: &str) -> Result<()> {
    if conn.query_row(exist, [], |r| r.get::<_, bool>(0))? {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !tx.query_row(exist, [], |r| r.get::<_, bool>(0))? {
        tx.execute_batch(add)?;
    }
    tx.commit()?;
    Ok(())
}

fn link_in(conn: &Connection) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM settings WHERE key = ?1", [LINK], |r| r.get(0)).optional()?)
}

impl StateDb {
    pub fn open(path: &Path) -> Result<StateDb> {
        let mut conn = Connection::open(path)?;
        set_wal(&conn)?;
        // A counted attempt must survive a power cut: it is saved before the request goes out.
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "cache_size", -crate::PAGE_CACHE_KIB)?;
        let mut version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version == 0 {
            // Another thread may be creating the tables right now: the write lock is taken first
            // and the version read again under it.
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            version = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if version == 0 {
                tx.execute_batch(SCHEMA_V1)?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                version = SCHEMA_VERSION;
            }
            tx.commit()?;
        }
        if version != SCHEMA_VERSION {
            return Err(StoreError::Other(format!(
                "state.db has schema version {version}, this build knows up to {SCHEMA_VERSION}"
            )));
        }
        conn.execute_batch(SETTINGS)?;
        conn.execute_batch(LINK_TABLES)?;
        conn.execute_batch(marks::TABLE)?;
        conn.execute_batch(merges::TABLE)?;
        add_columns(&mut conn, REGION_COLUMN_EXISTS, ADD_REGION_COLUMN)?;
        for (exist, add) in marks::COLUMN_STEPS {
            add_columns(&mut conn, exist, add)?;
        }
        Ok(StateDb { conn })
    }

    /// Adds a job with the region of the run its game was played in. Returns false, touching nothing, when a job for this game already exists. A later save never changes the region.
    pub fn add_job(
        &mut self,
        game: &GameId,
        ended_at: LogTime,
        state: &FetchState,
        region: Option<&RegionKey>,
    ) -> Result<bool> {
        let c = to_columns(state);
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO fetch_jobs(game_id, ended_at, state, requests, due, detail, region) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                game.0,
                ended_at.0,
                c.state,
                i64::from(c.requests.unwrap_or(0)),
                c.due,
                c.detail,
                region.map(RegionKey::as_str)
            ],
        )?;
        Ok(n == 1)
    }

    /// Saves a new state for an existing job. `Done` and `GaveUp` keep the stored request count.
    pub fn save_job(&mut self, game: &GameId, state: &FetchState) -> Result<()> {
        let c = to_columns(state);
        let n = self.conn.execute(
            "UPDATE fetch_jobs SET state = ?2, requests = COALESCE(?3, requests), due = ?4, detail = ?5 \
             WHERE game_id = ?1",
            params![game.0, c.state, c.requests.map(i64::from), c.due, c.detail],
        )?;
        if n == 0 {
            return Err(StoreError::Other(format!("state.db: no job for game {}", game.0)));
        }
        Ok(())
    }

    /// `GaveUp(why)` with `requests` stored, in one statement: a retry given back keeps its tries left, and no crash
    /// can leave it scheduled as a live attempt.
    pub fn save_given_up(&mut self, game: &GameId, why: GiveUp, requests: u8) -> Result<()> {
        let c = to_columns(&FetchState::GaveUp(why));
        let n = self.conn.execute(
            "UPDATE fetch_jobs SET state = ?2, requests = ?3, due = NULL, detail = ?4 WHERE game_id = ?1",
            params![game.0, c.state, i64::from(requests), c.detail],
        )?;
        if n == 0 {
            return Err(StoreError::Other(format!("state.db: no job for game {}", game.0)));
        }
        Ok(())
    }

    /// Removes the jobs of `games` that are not `Done` (a set that turned out to be cabinet training); returns how many.
    pub fn drop_open_jobs(&mut self, games: &[GameId]) -> Result<u32> {
        let mut stmt = self.conn.prepare_cached("DELETE FROM fetch_jobs WHERE game_id = ?1 AND state <> 'done'")?;
        let mut n = 0;
        for game in games {
            n += stmt.execute([&game.0])?;
        }
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    pub fn job(&self, game: &GameId) -> Result<Option<Job>> {
        let sql = format!("SELECT {JOB_COLUMNS} FROM fetch_jobs WHERE game_id = ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let row = stmt.query_row(params![game.0], |r| Ok(job_from_row(r))).optional()?;
        row.transpose()
    }

    /// Jobs that are not `Done` and not `GaveUp`, ordered by game end then game id.
    pub fn open_jobs(&self) -> Result<Vec<Job>> {
        self.jobs("WHERE state NOT IN ('done', 'gave_up') ORDER BY ended_at, game_id")
    }

    /// Jobs given up as `too_old` or `region` with attempts left, oldest first, each with its stored
    /// count: the games a `FetchInput::Retry` may try once more.
    pub fn retry_candidates(&self) -> Result<Vec<(Job, u8)>> {
        let sql = format!(
            "SELECT {JOB_COLUMNS} FROM fetch_jobs WHERE state = 'gave_up' AND detail IN ('too_old', 'region') \
             AND requests < {MAX_REQUESTS} ORDER BY ended_at, game_id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| Ok((job_from_row(r), r.get::<_, i64>(3)?)))?;
        rows.map(|row| {
            let (job, requests) = row?;
            let job = job?;
            let requests = u8::try_from(requests).map_err(|_| corrupt("requests", &job.game.0))?;
            Ok((job, requests))
        })
        .collect()
    }

    pub fn all_jobs(&self) -> Result<Vec<Job>> {
        self.jobs("ORDER BY ended_at, game_id")
    }

    fn jobs(&self, tail: &str) -> Result<Vec<Job>> {
        let sql = format!("SELECT {JOB_COLUMNS} FROM fetch_jobs {tail}");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| Ok(job_from_row(r)))?;
        rows.map(|r| r?).collect()
    }

    /// Remembers a player id. The first `seen_at` is kept.
    pub fn add_identity(&mut self, puuid: &str, seen_at: LogTime) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO identity(puuid, first_seen) VALUES (?1, ?2)",
            params![puuid, seen_at.0],
        )?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        let value = self.conn.query_row("SELECT value FROM settings WHERE key = ?1", params![key], |r| r.get(0)).optional()?;
        Ok(value)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn unset_setting(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    /// For the bracket sets of `marks`.
    pub fn db(&self) -> &dyn Db {
        &self.conn
    }

    /// Runs `work` whole or not at all, with no other writer in between what it reads and what it writes.
    pub fn alone<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let done = work()?;
        tx.commit()?;
        Ok(done)
    }

    pub fn link(&self) -> Result<Option<String>> {
        self.setting(LINK)
    }

    /// The link's sealed key. `None` too for a link the server does not take anymore.
    pub fn link_key(&self) -> Result<Option<String>> {
        #[derive(serde::Deserialize)]
        struct Key {
            key: Option<String>,
        }
        Ok(self.link()?.and_then(|link| serde_json::from_str::<Key>(&link).ok()?.key))
    }

    /// Takes `link`, or none, in place of the one there is: nothing is sent yet, and no account is known. `instead_of`:
    /// only while that one still is the link. Answers whether it was taken.
    pub fn set_link(&mut self, link: Option<&str>, instead_of: Option<&str>) -> Result<bool> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if instead_of.is_some() && link_in(&tx)?.as_deref() != instead_of {
            return Ok(false);
        }
        tx.execute_batch("DELETE FROM pc_link; DELETE FROM sent_sets; DELETE FROM sent_lab;")?;
        tx.execute("DELETE FROM settings WHERE key IN (?1, ?2)", [LINK, PAST_TOLD])?;
        if let Some(link) = link {
            tx.execute("INSERT INTO settings(key, value) VALUES (?1, ?2)", [LINK, link])?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// What the server said of each account, by account.
    pub fn whose(&self) -> Result<HashMap<String, String>> {
        self.pairs("SELECT account, whose FROM pc_link")
    }

    /// What the server has of `what`, by id.
    pub fn sent(&self, what: Sent) -> Result<HashMap<String, String>> {
        let (table, key) = what.table();
        self.pairs(&format!("SELECT {key}, body FROM {table}"))
    }

    fn pairs(&self, sql: &str) -> Result<HashMap<String, String>> {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Keeps what the server answered: the link as it is now, whose an account is, and what it took of `what` (no body:
    /// taken back). Keeps nothing and answers false when `link` is not the link anymore.
    pub fn put_sent(&mut self, (link, now): (&str, &str), whose: Option<(&str, &str)>, what: Sent, sent: &[(String, Option<String>)]) -> Result<bool> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if link_in(&tx)?.as_deref() != Some(link) {
            return Ok(false);
        }
        tx.execute("UPDATE settings SET value = ?2 WHERE key = ?1", [LINK, now])?;
        if let Some((account, whose)) = whose {
            tx.execute("INSERT OR REPLACE INTO pc_link(account, whose) VALUES (?1, ?2)", [account, whose])?;
        }
        let (table, key) = what.table();
        for (id, body) in sent {
            match body {
                Some(body) => tx.execute(&format!("INSERT OR REPLACE INTO {table}({key}, body) VALUES (?1, ?2)"), [id, body])?,
                None => tx.execute(&format!("DELETE FROM {table} WHERE {key} = ?1"), [id])?,
            };
        }
        tx.commit()?;
        Ok(true)
    }

    /// Player ids, oldest first.
    pub fn identities(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT puuid FROM identity ORDER BY first_seen, puuid")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(s: &str) -> GameId {
        GameId(s.to_string())
    }

    fn open_tmp() -> (tempfile::TempDir, StateDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = StateDb::open(&dir.path().join("state.db")).unwrap();
        (dir, db)
    }

    #[test]
    fn state_db_has_a_bounded_page_cache() {
        let (_dir, db) = open_tmp();
        let cache: i64 = db.conn.pragma_query_value(None, "cache_size", |r| r.get(0)).unwrap();
        assert_eq!(cache, -crate::PAGE_CACHE_KIB);
    }

    #[test]
    fn state_db_is_durable_and_waits_for_locks() {
        let (_d, db) = open_tmp();
        let mode: String = db.conn.pragma_query_value(None, "journal_mode", |r| r.get(0)).unwrap();
        let sync: i64 = db.conn.pragma_query_value(None, "synchronous", |r| r.get(0)).unwrap();
        let busy: i64 = db.conn.pragma_query_value(None, "busy_timeout", |r| r.get(0)).unwrap();
        assert_eq!((mode.as_str(), sync, busy), ("wal", 2, 2000));
    }

    #[test]
    fn every_fetch_state_round_trips() {
        let (_d, mut db) = open_tmp();
        let states = [
            FetchState::Scheduled { requests: 2, due: LogTime(9_000) },
            FetchState::WaitingForClient { requests: 1 },
            FetchState::InFlight { requests: 4 },
            FetchState::Done,
            FetchState::GaveUp(GiveUp::TooOld),
            FetchState::GaveUp(GiveUp::OutOfAttempts),
            FetchState::GaveUp(GiveUp::Rejected(403)),
            FetchState::GaveUp(GiveUp::Rejected(0)),
            FetchState::GaveUp(GiveUp::Region),
        ];
        let game = g("game-1");
        db.add_job(&game, LogTime(100), &FetchState::Scheduled { requests: 0, due: LogTime(1) }, None).unwrap();
        for s in states {
            db.save_job(&game, &s).unwrap();
            let job = db.job(&game).unwrap().unwrap();
            assert_eq!(job.state, s);
            assert_eq!(job.ended_at, LogTime(100));
            assert_eq!(job.game, game);
        }
        assert_eq!(db.job(&g("nope")).unwrap(), None);
    }

    #[test]
    fn drop_open_jobs_removes_only_unfinished_jobs_of_those_games() {
        let (_d, mut db) = open_tmp();
        let sched = FetchState::Scheduled { requests: 0, due: LogTime(0) };
        db.add_job(&g("a"), LogTime(1), &sched, None).unwrap();
        db.add_job(&g("b"), LogTime(2), &FetchState::Done, None).unwrap();
        db.add_job(&g("c"), LogTime(3), &FetchState::WaitingForClient { requests: 1 }, None).unwrap();
        db.add_job(&g("other"), LogTime(4), &sched, None).unwrap();
        assert_eq!(db.drop_open_jobs(&[g("a"), g("b"), g("c"), g("missing")]).unwrap(), 2);
        let left: Vec<String> = db.all_jobs().unwrap().into_iter().map(|j| j.game.0).collect();
        assert_eq!(left, ["b", "other"]);
        assert_eq!(db.drop_open_jobs(&[]).unwrap(), 0);
    }

    #[test]
    fn add_job_never_replaces_an_existing_job() {
        let (_d, mut db) = open_tmp();
        let game = g("game-1");
        let first = FetchState::Scheduled { requests: 0, due: LogTime(5) };
        assert!(db.add_job(&game, LogTime(1), &first, None).unwrap());
        db.save_job(&game, &FetchState::InFlight { requests: 2 }).unwrap();
        assert!(!db.add_job(&game, LogTime(99), &first, None).unwrap());
        let job = db.job(&game).unwrap().unwrap();
        assert_eq!(job.state, FetchState::InFlight { requests: 2 });
        assert_eq!(job.ended_at, LogTime(1));
    }

    #[test]
    fn send_new_link_empties_what_was_sent_and_an_answer_to_an_older_one_is_not_kept() {
        let (_d, mut db) = open_tmp();
        let sent = [("s".to_string(), Some("body".to_string()))];
        let both = [Sent::Sets, Sent::Lab];
        let held = |db: &StateDb| both.map(|what| db.sent(what).unwrap().len());
        assert!(!db.put_sent(("one", "one"), None, Sent::Sets, &sent).unwrap(), "no link");
        assert!(db.set_link(Some("one"), None).unwrap());
        assert!(db.put_sent(("one", "one"), Some(("me", "yours")), Sent::Sets, &sent).unwrap());
        assert_eq!((db.whose().unwrap().len(), db.sent(Sent::Sets).unwrap()["s"].as_str(), held(&db)), (1, "body", [1, 0]));
        assert!(db.put_sent(("one", "one"), None, Sent::Lab, &sent).unwrap());
        assert_eq!(held(&db), [1, 1]);
        assert!(db.set_link(Some("two"), None).unwrap());
        assert!(!db.put_sent(("one", "one"), Some(("me", "yours")), Sent::Lab, &sent).unwrap());
        assert!(!db.set_link(None, Some("one")).unwrap());
        assert_eq!((db.link().unwrap().as_deref(), db.whose().unwrap().len(), held(&db)), (Some("two"), 0, [0, 0]));
        for what in both {
            assert!(db.put_sent(("two", "too"), None, what, &sent).unwrap() && db.put_sent(("too", "two"), None, what, &[("s".into(), None)]).unwrap());
        }
        assert_eq!(held(&db), [0, 0]);
        assert!(db.set_link(None, Some("two")).unwrap());
        assert_eq!(db.link().unwrap(), None);
    }

    #[test]
    fn jobs_survive_reopening_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        {
            let mut db = StateDb::open(&path).unwrap();
            db.add_job(&g("a"), LogTime(10), &FetchState::InFlight { requests: 3 }, None).unwrap();
            db.add_identity("p1", LogTime(5)).unwrap();
        }
        let db = StateDb::open(&path).unwrap();
        let job = db.job(&g("a")).unwrap().unwrap();
        assert_eq!(job.state, FetchState::InFlight { requests: 3 });
        assert_eq!(db.identities().unwrap(), vec!["p1".to_string()]);
    }

    #[test]
    fn a_newer_schema_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        drop(StateDb::open(&path).unwrap());
        rusqlite::Connection::open(&path).unwrap().pragma_update(None, "user_version", 2).unwrap();
        assert!(matches!(StateDb::open(&path), Err(crate::StoreError::Other(_))));
    }

    #[test]
    fn retry_which_candidates_are_too_old_or_region_give_ups_with_attempts_left() {
        let (_d, mut db) = open_tmp();
        let rows: [(&str, i64, FetchState, u8); 7] = [
            ("region-1", 3, FetchState::GaveUp(GiveUp::Region), 1),
            ("old-4", 1, FetchState::GaveUp(GiveUp::TooOld), 4),
            ("region-5", 2, FetchState::GaveUp(GiveUp::Region), 5),
            ("out-5", 4, FetchState::GaveUp(GiveUp::OutOfAttempts), 5),
            ("out-3", 4, FetchState::GaveUp(GiveUp::OutOfAttempts), 3),
            ("rejected-1", 5, FetchState::GaveUp(GiveUp::Rejected(403)), 1),
            ("done-1", 6, FetchState::Done, 1),
        ];
        for (game, ended, end, used) in rows {
            db.add_job(&g(game), LogTime(ended), &FetchState::Scheduled { requests: 0, due: LogTime(0) }, None).unwrap();
            db.save_job(&g(game), &FetchState::InFlight { requests: used }).unwrap();
            db.save_job(&g(game), &end).unwrap();
        }
        let found: Vec<(String, u8)> = db.retry_candidates().unwrap().into_iter().map(|(j, n)| (j.game.0, n)).collect();
        assert_eq!(found, [("old-4".to_string(), 4), ("region-1".to_string(), 1)], "RETRY-which");
    }

    #[test]
    fn the_request_count_is_kept_when_a_job_ends() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let mut db = StateDb::open(&path).unwrap();
        let game = g("a");
        db.add_job(&game, LogTime(1), &FetchState::Scheduled { requests: 0, due: LogTime(2) }, None).unwrap();
        db.save_job(&game, &FetchState::InFlight { requests: 3 }).unwrap();
        db.save_job(&game, &FetchState::Done).unwrap();
        let raw = rusqlite::Connection::open(&path).unwrap();
        let n: i64 = raw.query_row("SELECT requests FROM fetch_jobs WHERE game_id='a'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 3);
        db.save_job(&game, &FetchState::GaveUp(GiveUp::Region)).unwrap();
        let n: i64 = raw.query_row("SELECT requests FROM fetch_jobs WHERE game_id='a'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 3);
    }

    #[test]
    fn open_jobs_skips_finished_ones_and_orders_by_game_end() {
        let (_d, mut db) = open_tmp();
        let sched = FetchState::Scheduled { requests: 0, due: LogTime(0) };
        db.add_job(&g("c"), LogTime(30), &sched, None).unwrap();
        db.add_job(&g("b"), LogTime(10), &sched, None).unwrap();
        db.add_job(&g("a"), LogTime(10), &sched, None).unwrap();
        db.add_job(&g("d"), LogTime(5), &FetchState::Done, None).unwrap();
        db.add_job(&g("e"), LogTime(6), &FetchState::GaveUp(GiveUp::TooOld), None).unwrap();
        db.add_job(&g("f"), LogTime(20), &FetchState::WaitingForClient { requests: 1 }, None).unwrap();
        let open: Vec<String> = db.open_jobs().unwrap().into_iter().map(|j| j.game.0).collect();
        assert_eq!(open, ["a", "b", "f", "c"]);
        assert_eq!(db.all_jobs().unwrap().len(), 6);
    }

    #[test]
    fn identities_are_kept_once_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let mut db = StateDb::open(&path).unwrap();
        db.add_identity("late", LogTime(200)).unwrap();
        db.add_identity("early", LogTime(100)).unwrap();
        db.add_identity("late", LogTime(1)).unwrap();
        assert_eq!(db.identities().unwrap(), ["early", "late"]);
        let n: i64 = rusqlite::Connection::open(&path).unwrap().query_row("SELECT first_seen FROM identity WHERE puuid='late'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 200);
    }

    #[test]
    fn settings_survive_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        {
            let db = StateDb::open(&path).unwrap();
            assert_eq!(db.setting("startup_offered").unwrap(), None);
            db.set_setting("startup_offered", "0").unwrap();
            db.set_setting("startup_offered", "1").unwrap();
        }
        let db = StateDb::open(&path).unwrap();
        assert_eq!(db.setting("startup_offered").unwrap().as_deref(), Some("1"));
        assert_eq!(db.setting("other").unwrap(), None);
    }

    #[test]
    fn an_old_state_db_gains_the_settings_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        // A state.db as the builds before the settings table wrote it.
        {
            let old = rusqlite::Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V1).unwrap();
            old.pragma_update(None, "user_version", 1).unwrap();
            old.execute("INSERT INTO identity(puuid, first_seen) VALUES ('p1', 5)", []).unwrap();
        }
        let db = StateDb::open(&path).unwrap();
        db.set_setting("startup_offered", "1").unwrap();
        assert_eq!(db.setting("startup_offered").unwrap().as_deref(), Some("1"));
        assert_eq!(db.identities().unwrap(), ["p1"]);
    }

    #[test]
    fn a_new_file_opened_by_two_threads_at_once_works_for_both() {
        for _ in 0..20 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("state.db");
            let barrier = std::sync::Barrier::new(4);
            std::thread::scope(|s| {
                let opens: Vec<_> = (0..4)
                    .map(|_| {
                        s.spawn(|| {
                            barrier.wait();
                            StateDb::open(&path).map(drop)
                        })
                    })
                    .collect();
                for open in opens {
                    open.join().unwrap().unwrap();
                }
            });
        }
    }

    #[test]
    fn a_lock_held_on_a_new_file_fails_the_open_within_the_wait() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let holder = rusqlite::Connection::open(&path).unwrap();
        holder.execute_batch("BEGIN EXCLUSIVE; CREATE TABLE t(x);").unwrap();
        let started = std::time::Instant::now();
        assert!(StateDb::open(&path).is_err());
        // SQLite counts its two seconds in requested sleeps, which Windows rounds up: measured
        // about 3.2 s. A retry counted in attempts could wait that long up to 100 times.
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(1500) && waited < Duration::from_millis(5000), "{waited:?}");
    }

    fn eu() -> RegionKey {
        RegionKey::parse("eu").unwrap()
    }

    #[test]
    fn a_job_keeps_its_region_through_every_state() {
        let (_d, mut db) = open_tmp();
        db.add_job(&g("a"), LogTime(0), &FetchState::Scheduled { requests: 0, due: LogTime(15_000) }, Some(&eu())).unwrap();
        for state in [
            FetchState::InFlight { requests: 1 },
            FetchState::Scheduled { requests: 1, due: LogTime(45_000) },
            FetchState::Done,
        ] {
            db.save_job(&g("a"), &state).unwrap();
            assert_eq!(db.job(&g("a")).unwrap().unwrap().region, Some(eu()), "{state:?}");
        }
        assert_eq!(db.all_jobs().unwrap()[0].region, Some(eu()));
        db.add_job(&g("b"), LogTime(1), &FetchState::WaitingForClient { requests: 0 }, Some(&eu())).unwrap();
        assert_eq!(db.open_jobs().unwrap()[0].region, Some(eu()));
    }

    #[test]
    fn a_job_without_a_region_reads_none() {
        let (_d, mut db) = open_tmp();
        db.add_job(&g("a"), LogTime(0), &FetchState::Done, None).unwrap();
        assert_eq!(db.job(&g("a")).unwrap().unwrap().region, None);
    }

    /// The two statements an older build runs against `fetch_jobs`, word for word.
    const OLD_INSERT: &str = "INSERT OR IGNORE INTO fetch_jobs(game_id, ended_at, state, requests, due, detail) \
                              VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
    const OLD_SELECT: &str = "SELECT game_id, ended_at, state, requests, due, detail FROM fetch_jobs WHERE game_id = ?1";

    #[test]
    fn a_state_db_made_by_0_9_0_gains_the_column_and_keeps_its_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        {
            let old = rusqlite::Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V1).unwrap();
            old.pragma_update(None, "user_version", 1).unwrap();
            old.execute(OLD_INSERT, params!["a", 100, "scheduled", 2, 45_000, Option::<String>::None]).unwrap();
        }
        let mut db = StateDb::open(&path).unwrap();
        let job = db.job(&g("a")).unwrap().unwrap();
        assert_eq!(job.state, FetchState::Scheduled { requests: 2, due: LogTime(45_000) });
        assert_eq!((job.ended_at, job.region), (LogTime(100), None));
        let apac = RegionKey::parse("apac").unwrap();
        assert!(db.add_job(&g("b"), LogTime(200), &FetchState::Done, Some(&apac)).unwrap());
        assert_eq!(db.job(&g("b")).unwrap().unwrap().region, Some(apac));
        let version: i64 = db.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, 1);
        drop(db);
        let db = StateDb::open(&path).unwrap();
        assert_eq!(db.all_jobs().unwrap().len(), 2);
    }

    /// BRK-event, TOUR-carry: a `web_tourney` made before the event columns, and one made before the placement, get what they
    /// lack at one open, in the order a new one has, and keep their marks.
    #[test]
    fn tour_carry_brk_event_an_older_web_tourney_gains_every_column_at_open() {
        let columns = |db: &StateDb| -> String { db.conn.query_row("SELECT group_concat(name) FROM pragma_table_info('web_tourney')", [], |r| r.get(0)).unwrap() };
        for events in ["", ", event TEXT, event_id INTEGER"] {
            let (dir, db) = open_tmp();
            let new = columns(&db);
            let old = format!(
                "DROP TABLE web_tourney; CREATE TABLE web_tourney(bracket_set INTEGER PRIMARY KEY, removed_at INTEGER, games TEXT, \
                 series_key TEXT, series_name TEXT, tourney TEXT, round TEXT, url TEXT, at INTEGER{events}); \
                 INSERT INTO web_tourney(bracket_set, games) VALUES (7, '[]');"
            );
            db.conn.execute_batch(&old).unwrap();
            drop(db);
            let db = StateDb::open(&dir.path().join("state.db")).unwrap();
            assert_eq!(columns(&db), new, "TOUR-carry: a table made without{events} did not get every column at open");
            let kept: (i64, Option<String>) = db.conn.query_row("SELECT bracket_set, icon FROM web_tourney", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            assert_eq!(kept, (7, None), "TOUR-carry: the mark was not kept");
            drop(db);
            StateDb::open(&dir.path().join("state.db")).expect("TOUR-carry: a second open fails on the columns already there");
        }
    }

    #[test]
    fn the_0_9_0_statements_still_work_on_the_new_file() {
        let (dir, mut db) = open_tmp();
        db.add_job(&g("new"), LogTime(1), &FetchState::Done, Some(&eu())).unwrap();
        drop(db);
        let old = rusqlite::Connection::open(dir.path().join("state.db")).unwrap();
        let version: i64 = old.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, 1, "0.9.0 refuses any other version");
        assert_eq!(old.execute(OLD_INSERT, params!["old", 5, "done", 0, Option::<i64>::None, Option::<String>::None]).unwrap(), 1);
        for game in ["old", "new"] {
            let state: String = old.query_row(OLD_SELECT, params![game], |r| r.get(2)).unwrap();
            assert_eq!(state, "done");
        }
    }

    #[test]
    fn a_stored_region_that_is_not_a_key_reads_none() {
        let (_d, mut db) = open_tmp();
        db.add_job(&g("a"), LogTime(0), &FetchState::Done, Some(&eu())).unwrap();
        db.conn.execute("UPDATE fetch_jobs SET region = 'not a key!'", []).unwrap();
        assert_eq!(db.job(&g("a")).unwrap().unwrap().region, None);
    }
}
