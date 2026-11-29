//! `journal.db`: the derived database of sets, games and anomalies.
//! Nothing here is the source of truth. The file can be deleted and rebuilt from the run logs and
//! the raw summaries, so every write is keyed and applying the same input twice changes nothing.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::log::GameResult;
use journal_core::machine::fetch::FetchState;
use journal_core::machine::set::SetEnd;
use journal_core::machine::lab::LabGame;
use journal_core::machine::tracker::{Story, StoryKind};
use journal_core::roster::Roster;
use journal_core::summary::{champ_key, team_key, GameRecord};
use rusqlite::{params, Connection, OptionalExtension};

use crate::state::Job;
use crate::{Result, StoreError};

pub const SCHEMA_VERSION: i64 = 10;
// Schema 7: `lab_team_totals.sessions` and `lab_team_fuses.sessions` count series, no longer games, so a journal
// kept by an older build must be rebuilt once.
// Schema 8: `game_opps`, one row per opponent per game.
// Schema 9: accounts. A `runs` table, the run of every set and lab game, who a recorded game was read as,
// and an account on every row and in the key of every kept total.
// Schema 10: a gvs_failure game end asks for a fetch, so old journals rebuild once to mark those games `pending`.
const _: () = assert!(SCHEMA_VERSION >= 10);

/// Records bake in the names of `crates/core/roster.json`, so a change to it needs a rebuild:
/// bump `SCHEMA_VERSION` and update this hash (the test below prints the new one).
#[cfg(test)]
const ROSTER_HASH: u64 = 0x2568_01b5_4218_0f0e;

const SCHEMA: &str = "
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- One row per run of the game's log. `late`: the app joined the run after it began. `region` and `line_id` are what
-- the run's own lines said (its region key; the player id of its first player line). `account` is derived from all
-- runs together (see accounts.rs): an account is one own player id, lower case; '' while no run has any clue.
CREATE TABLE runs(run TEXT PRIMARY KEY, opened_at INTEGER NOT NULL, late INTEGER NOT NULL,
  region TEXT, line_id TEXT, account TEXT NOT NULL DEFAULT '') WITHOUT ROWID;
-- Every row below that belongs to one account carries it in `account`, the account of its run.
CREATE TABLE sets(
  series_id TEXT PRIMARY KEY, started_at INTEGER NOT NULL,
  closed_at INTEGER, end TEXT,
  wins INTEGER NOT NULL DEFAULT 0, losses INTEGER NOT NULL DEFAULT 0, lobby TEXT,
  run TEXT NOT NULL DEFAULT '', account TEXT NOT NULL DEFAULT '');
CREATE INDEX sets_by_start ON sets(account, started_at);
CREATE INDEX sets_by_run ON sets(run);
CREATE TABLE games(
  game_id TEXT PRIMARY KEY, series_id TEXT NOT NULL, idx INTEGER NOT NULL,
  started_at INTEGER NOT NULL, ended_at INTEGER, result TEXT, picks TEXT NOT NULL,
  summary TEXT NOT NULL DEFAULT 'none', won INTEGER, length_s INTEGER, swap INTEGER NOT NULL DEFAULT 0,
  record TEXT, account TEXT NOT NULL DEFAULT '',
  self_id TEXT);  -- the own player id the game's summary was read as, lower case; NULL until recorded
CREATE INDEX games_by_set ON games(series_id, idx);
CREATE INDEX games_by_account_set ON games(account, series_id);  -- an account's games in set order: counted per set without a sort
CREATE INDEX games_by_start ON games(account, started_at);
CREATE INDEX games_by_summary_start ON games(account, summary, started_at, game_id);
CREATE TABLE names(puuid TEXT PRIMARY KEY, name TEXT NOT NULL, at INTEGER NOT NULL);
CREATE TABLE anomalies(
  run TEXT NOT NULL, pos INTEGER NOT NULL, ord INTEGER NOT NULL, at INTEGER NOT NULL,
  class TEXT NOT NULL, machine TEXT NOT NULL, state TEXT NOT NULL, input TEXT NOT NULL,
  PRIMARY KEY(run, pos, ord));
CREATE TABLE set_tags(series_id TEXT NOT NULL, kind TEXT NOT NULL, value TEXT NOT NULL,
  PRIMARY KEY(series_id, kind, value)) WITHOUT ROWID;
CREATE INDEX set_tags_by_value ON set_tags(kind, value);
CREATE TABLE game_champs(game_id TEXT NOT NULL, series_id TEXT NOT NULL, started_at INTEGER NOT NULL,
  champ TEXT NOT NULL, team TEXT, partner TEXT, fuse TEXT, won INTEGER NOT NULL, seconds INTEGER NOT NULL,
  damage INTEGER NOT NULL, clean_hits INTEGER NOT NULL, punish_hits INTEGER NOT NULL, throws INTEGER NOT NULL,
  saves INTEGER NOT NULL, max_combo INTEGER NOT NULL, length_s INTEGER NOT NULL, account TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(game_id, champ)) WITHOUT ROWID;
CREATE INDEX game_champs_by_champ ON game_champs(account, champ, started_at);
CREATE INDEX game_champs_by_start ON game_champs(account, started_at);
CREATE INDEX game_champs_by_team ON game_champs(account, team, started_at);
CREATE TABLE game_versus(game_id TEXT NOT NULL, started_at INTEGER NOT NULL, champ TEXT NOT NULL,
  their_champ TEXT NOT NULL, won INTEGER NOT NULL, account TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(game_id, champ, their_champ)) WITHOUT ROWID;
CREATE INDEX game_versus_by_champ ON game_versus(account, champ, started_at);
CREATE TABLE game_special(game_id TEXT NOT NULL, started_at INTEGER NOT NULL, champ TEXT NOT NULL,
  name TEXT NOT NULL, value INTEGER NOT NULL, account TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(game_id, champ, name)) WITHOUT ROWID;
CREATE TABLE game_opps(game_id TEXT NOT NULL, series_id TEXT NOT NULL, started_at INTEGER NOT NULL,
  puuid TEXT NOT NULL, their_team TEXT, their_fuse TEXT, my_team TEXT, my_fuse TEXT, won INTEGER NOT NULL,
  account TEXT NOT NULL DEFAULT '', PRIMARY KEY(game_id, puuid)) WITHOUT ROWID;
CREATE INDEX game_opps_by_opp ON game_opps(account, puuid, started_at);
CREATE INDEX game_opps_by_team ON game_opps(account, puuid, their_team);
CREATE INDEX game_opps_by_set ON game_opps(series_id);
CREATE TABLE set_summary(series_id TEXT PRIMARY KEY, started_at INTEGER NOT NULL, team TEXT,
  result TEXT NOT NULL, account TEXT NOT NULL DEFAULT '');  -- 'w' | 'l' | 'e' once closed, 'o' while open
CREATE INDEX set_summary_by_start ON set_summary(account, started_at);
-- The kept totals: one set of rows per account.
CREATE TABLE team_totals(account TEXT NOT NULL, team TEXT NOT NULL, sets_won INTEGER NOT NULL, sets_lost INTEGER NOT NULL,
  games_won INTEGER NOT NULL, games_lost INTEGER NOT NULL, length_s INTEGER NOT NULL, last_at INTEGER NOT NULL,
  PRIMARY KEY(account, team)) WITHOUT ROWID;
CREATE TABLE team_fuses(account TEXT NOT NULL, team TEXT NOT NULL, fuse TEXT NOT NULL, games INTEGER NOT NULL,
  PRIMARY KEY(account, team, fuse)) WITHOUT ROWID;
CREATE TABLE char_totals(account TEXT NOT NULL, champ TEXT NOT NULL, sets_won INTEGER NOT NULL, sets_lost INTEGER NOT NULL,
  games_won INTEGER NOT NULL, games_lost INTEGER NOT NULL, seconds INTEGER NOT NULL, damage INTEGER NOT NULL,
  clean_hits INTEGER NOT NULL, punish_hits INTEGER NOT NULL, throws INTEGER NOT NULL, saves INTEGER NOT NULL,
  best_combo INTEGER NOT NULL, length_s INTEGER NOT NULL, last_at INTEGER NOT NULL,
  PRIMARY KEY(account, champ)) WITHOUT ROWID;
CREATE TABLE char_special(account TEXT NOT NULL, champ TEXT NOT NULL, name TEXT NOT NULL, total INTEGER NOT NULL,
  games INTEGER NOT NULL, PRIMARY KEY(account, champ, name)) WITHOUT ROWID;
CREATE TABLE partner_totals(account TEXT NOT NULL, champ TEXT NOT NULL, partner TEXT NOT NULL, games_won INTEGER NOT NULL,
  games_lost INTEGER NOT NULL, PRIMARY KEY(account, champ, partner)) WITHOUT ROWID;
CREATE TABLE versus_totals(account TEXT NOT NULL, champ TEXT NOT NULL, their_champ TEXT NOT NULL, games_won INTEGER NOT NULL,
  games_lost INTEGER NOT NULL, PRIMARY KEY(account, champ, their_champ)) WITHOUT ROWID;
CREATE TABLE set_contrib(series_id TEXT PRIMARY KEY, contrib TEXT NOT NULL);
CREATE TABLE lab_games(game_id TEXT PRIMARY KEY, series_id TEXT NOT NULL, started_at INTEGER NOT NULL,
  ended_at INTEGER NOT NULL, wall_ms INTEGER NOT NULL, active_ms INTEGER NOT NULL,
  point TEXT, assist TEXT, fuse TEXT, team TEXT NOT NULL,  -- point/assist/fuse: keys; NULL when not picked
  run TEXT NOT NULL DEFAULT '', account TEXT NOT NULL DEFAULT '');
CREATE INDEX lab_games_by_start ON lab_games(account, started_at);
CREATE INDEX lab_games_by_session ON lab_games(series_id, team);  -- a session: one series, one team
CREATE INDEX lab_games_by_run ON lab_games(run);
CREATE TABLE lab_team_totals(account TEXT NOT NULL, team TEXT NOT NULL, active_ms INTEGER NOT NULL, sessions INTEGER NOT NULL,
  last_at INTEGER NOT NULL, PRIMARY KEY(account, team)) WITHOUT ROWID;
CREATE TABLE lab_team_fuses(account TEXT NOT NULL, team TEXT NOT NULL, fuse TEXT NOT NULL, sessions INTEGER NOT NULL,
  PRIMARY KEY(account, team, fuse)) WITHOUT ROWID;
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryState {
    None,
    Pending,
    Recorded,
    LogOnly,
    Unreadable,
}

impl SummaryState {
    pub fn as_str(self) -> &'static str {
        match self {
            SummaryState::None => "none",
            SummaryState::Pending => "pending",
            SummaryState::Recorded => "recorded",
            SummaryState::LogOnly => "log_only",
            SummaryState::Unreadable => "unreadable",
        }
    }

    pub(crate) fn parse(s: &str) -> Result<SummaryState> {
        match s {
            "none" => Ok(SummaryState::None),
            "pending" => Ok(SummaryState::Pending),
            "recorded" => Ok(SummaryState::Recorded),
            "log_only" => Ok(SummaryState::LogOnly),
            "unreadable" => Ok(SummaryState::Unreadable),
            other => Err(StoreError::Other(format!("journal.db: bad summary state {other}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnomalyClass {
    Tracking,
    ColdStart,
    Summary,
    Store,
    /// A run's player line and its summaries name different players. Not a tracking problem.
    Account,
}

impl AnomalyClass {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            AnomalyClass::Tracking => "tracking",
            AnomalyClass::ColdStart => "cold_start",
            AnomalyClass::Summary => "summary",
            AnomalyClass::Store => "store",
            AnomalyClass::Account => "account",
        }
    }
}

/// What `apply_summary` needs to know about a game's row.
pub(crate) struct GameRow {
    pub series: SeriesId,
    pub started_at: LogTime,
    pub state: SummaryState,
}

pub struct Journal {
    conn: Connection,
    /// Turns the guids of a lab game into the keys the kept tables use.
    roster: Roster,
}

fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(Duration::from_millis(2000))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "cache_size", -crate::PAGE_CACHE_KIB)?;
    Ok(())
}

/// `path` with `suffix` appended to its file name (`journal.db` -> `journal.db-wal`).
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// How often and how long `remove_if_present` waits for a reader that still holds the file.
const REMOVE_TRIES: u32 = 10;
const REMOVE_PAUSE: Duration = Duration::from_millis(100);

/// A file another handle holds open without delete sharing (a window reading the journal): on
/// Windows that is a sharing violation, shown as "access denied" or error 32/33.
fn held_by_another(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::PermissionDenied || (cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}

/// A reader lives for milliseconds, so a file that is held is tried again for about a second.
fn remove_if_present(path: &Path) -> Result<()> {
    for attempt in 1..=REMOVE_TRIES {
        match std::fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) if held_by_another(&e) && attempt < REMOVE_TRIES => std::thread::sleep(REMOVE_PAUSE),
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!("the last attempt returns")
}

fn result_text(result: &GameResult) -> String {
    match result {
        GameResult::Complete => "complete".to_string(),
        GameResult::Disconnect => "disconnect".to_string(),
        GameResult::EndRequested => "end_requested".to_string(),
        GameResult::SpectateCleanup => "spectate_cleanup".to_string(),
        GameResult::UnhandledTickManagerShutdown => "unhandled_tick_manager_shutdown".to_string(),
        GameResult::GvsFailure => "gvs_failure".to_string(),
        GameResult::Other(text) => format!("other:{text}"),
    }
}

fn end_text(end: SetEnd) -> &'static str {
    match end {
        SetEnd::AfterGame => "after_game",
        SetEnd::MidGame => "mid_game",
        SetEnd::Interrupted => "interrupted",
    }
}

fn job_text(state: &FetchState) -> (&'static str, u8) {
    match state {
        FetchState::Scheduled { requests, .. } => ("scheduled", *requests),
        FetchState::WaitingForClient { requests } => ("waiting", *requests),
        FetchState::InFlight { requests } => ("in_flight", *requests),
        FetchState::Done => ("done", 0),
        FetchState::GaveUp(_) => ("gave_up", 0),
    }
}

/// `YYYY-MM-DD HH:MM:SS`, UTC.
fn format_time(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

impl Journal {
    /// `None` when the caller should rebuild: no file, another schema version, a failed
    /// `quick_check`, or a file SQLite does not take for a database.
    pub fn open(path: &Path) -> Result<Option<Journal>> {
        if !path.exists() {
            return Ok(None);
        }
        let conn = match Connection::open(path) {
            Ok(conn) => conn,
            Err(_) => return Ok(None),
        };
        let healthy = (|| -> rusqlite::Result<bool> {
            conn.busy_timeout(Duration::from_millis(2000))?;
            // Bounded before the check: `quick_check` reads every page, and with SQLite's default cache those
            // pages stayed committed in the app's heap after the cache was cut down (measured: 2.5 MB on a
            // 1,500-set journal).
            conn.pragma_update(None, "cache_size", -crate::PAGE_CACHE_KIB)?;
            let check: String = conn.pragma_query_value(None, "quick_check", |r| r.get(0))?;
            if check != "ok" {
                return Ok(false);
            }
            let version: Option<String> = conn
                .query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |r| r.get(0))
                .optional()?;
            Ok(version.as_deref() == Some(SCHEMA_VERSION.to_string().as_str()))
        })();
        // A damaged or foreign file fails one of the reads above; the caller rebuilds it.
        if !healthy.unwrap_or(false) {
            return Ok(None);
        }
        configure(&conn)?;
        Ok(Some(Journal { conn, roster: Roster::bundled() }))
    }

    /// Deletes `journal.db`, `-wal` and `-shm`, then creates the schema and marks it complete.
    pub fn create(path: &Path) -> Result<Journal> {
        let mut journal = Journal::create_unmarked(path)?;
        journal.mark_complete()?;
        Ok(journal)
    }

    /// Like `create`, but without the `schema_version` row: until `mark_complete` runs, `open`
    /// refuses the file, so a rebuild that fails or is killed midway reads back as "needs rebuild".
    pub(crate) fn create_unmarked(path: &Path) -> Result<Journal> {
        remove_if_present(path)?;
        remove_if_present(&sibling(path, "-wal"))?;
        remove_if_present(&sibling(path, "-shm"))?;
        let conn = Connection::open(path)?;
        configure(&conn)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Journal { conn, roster: Roster::bundled() })
    }

    pub(crate) fn mark_complete(&mut self) -> Result<()> {
        self.conn
            .execute("INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', ?1)", [SCHEMA_VERSION.to_string()])?;
        Ok(())
    }

    /// Runs `f` in one transaction (a savepoint, so batches nest): all of it or none of it.
    pub fn batch<T>(&mut self, f: impl FnOnce(&mut Journal) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("SAVEPOINT batch")?;
        match f(self) {
            Ok(value) => {
                self.conn.execute_batch("RELEASE batch")?;
                Ok(value)
            }
            Err(e) => {
                // The original error is the one worth reporting.
                let _ = self.conn.execute_batch("ROLLBACK TO batch; RELEASE batch");
                Err(e)
            }
        }
    }

    pub fn apply(&mut self, run: &str, pos: i64, ord: u32, story: &Story, class: AnomalyClass) -> Result<()> {
        let at = story.at.0;
        match &story.kind {
            StoryKind::GameStarted { series, game, index, picks } => {
                let picks = serde_json::to_string(picks).map_err(|e| StoreError::Other(e.to_string()))?;
                // A set belongs to the run that showed its first game, and takes that run's account. A game
                // takes its set's account (the set may have been moved since it began).
                let account = self.run_account(run)?;
                self.conn.execute(
                    "INSERT OR IGNORE INTO sets(series_id, started_at, run, account) VALUES (?1, ?2, ?3, ?4)",
                    params![series.0, at, run, account],
                )?;
                self.conn.execute(
                    "INSERT OR IGNORE INTO games(game_id, series_id, idx, started_at, picks, account) \
                     VALUES (?1, ?2, ?3, ?4, ?5, (SELECT account FROM sets WHERE series_id = ?2))",
                    params![game.0, series.0, index, at, picks],
                )?;
            }
            StoryKind::GameEnded { game, result, .. } => {
                self.conn.execute(
                    "UPDATE games SET result = ?1, ended_at = ?2 WHERE game_id = ?3",
                    params![result_text(result), at, game.0],
                )?;
            }
            StoryKind::FetchWanted { game } => {
                self.conn.execute(
                    "UPDATE games SET summary = 'pending' WHERE game_id = ?1 AND summary = 'none'",
                    [&game.0],
                )?;
            }
            StoryKind::SetClosed(closed) => {
                self.conn.execute(
                    "UPDATE sets SET end = ?1, closed_at = ?2 WHERE series_id = ?3",
                    params![end_text(closed.end), at, closed.series.0],
                )?;
                crate::totals::close_set(&self.conn, &closed.series)?;
            }
            StoryKind::SetAbandoned { .. } => {}
            StoryKind::SetDropped { series, .. } => {
                // Every row is keyed by the series, so a replay of the drop finds nothing to remove.
                crate::totals::drop_set(&self.conn, series)?;
                self.conn.execute("DELETE FROM games WHERE series_id = ?1", [&series.0])?;
                self.conn.execute("DELETE FROM set_tags WHERE series_id = ?1", [&series.0])?;
                self.conn.execute("DELETE FROM sets WHERE series_id = ?1", [&series.0])?;
                // Its recorded games may have been what named the run's account.
                self.settle_accounts()?;
            }
            StoryKind::LabGame(game) => self.add_lab_game(game, run)?,
            StoryKind::Anomaly { machine, state, input } => {
                self.add_anomaly(run, pos, ord, story.at, class, machine, state, input)?;
            }
        }
        Ok(())
    }

    /// One finished training game, stored once by game id; the kept lab tables count it only when its
    /// row is new, so a replayed run changes nothing.
    fn add_lab_game(&mut self, game: &LabGame, run: &str) -> Result<()> {
        let account = self.run_account(run)?;
        let point = game.point.as_ref().map(|g| champ_key(&self.roster.champion(g)));
        let assist = game.assist.as_ref().map(|g| champ_key(&self.roster.champion(g)));
        let fuse = game.fuse.as_ref().map(|g| champ_key(&self.roster.fuse(g)));
        // A missing pick is the key `?`: its team is its own row, never merged into another.
        let team = team_key(point.as_deref().unwrap_or("?"), assist.as_deref().unwrap_or("?"));
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO lab_games(game_id, series_id, started_at, ended_at, wall_ms, active_ms, point, \
               assist, fuse, team, run, account) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                game.game.0,
                game.series.0,
                game.started_at.0,
                game.ended_at.0,
                game.wall_ms,
                game.active_ms,
                point,
                assist,
                fuse,
                team,
                run,
                account
            ],
        )?;
        if inserted == 0 {
            return Ok(());
        }
        // A session is one series with one team (online training starts a new game on every reset): only
        // its first stored game counts a session, whatever order its games arrive in.
        let first_of_session = self.conn.query_row(
            "SELECT count(*) = 1 FROM lab_games WHERE series_id = ?1 AND team = ?2",
            params![game.series.0, team],
            |r| r.get::<_, bool>(0),
        )?;
        self.conn.execute(
            "INSERT INTO lab_team_totals(account, team, active_ms, sessions, last_at) VALUES (?5, ?1, ?2, ?3, ?4) \
             ON CONFLICT(account, team) DO UPDATE SET active_ms = active_ms + excluded.active_ms, \
               sessions = sessions + excluded.sessions, last_at = max(last_at, excluded.last_at)",
            params![team, game.active_ms, i64::from(first_of_session), game.started_at.0, account],
        )?;
        if let Some(fuse) = fuse {
            let first_with_fuse = self.conn.query_row(
                "SELECT count(*) = 1 FROM lab_games WHERE series_id = ?1 AND team = ?2 AND fuse = ?3",
                params![game.series.0, team, fuse],
                |r| r.get::<_, bool>(0),
            )?;
            self.conn.execute(
                "INSERT INTO lab_team_fuses(account, team, fuse, sessions) VALUES (?4, ?1, ?2, ?3) \
                 ON CONFLICT(account, team, fuse) DO UPDATE SET sessions = sessions + excluded.sessions",
                params![team, fuse, i64::from(first_with_fuse), account],
            )?;
        }
        Ok(())
    }

    /// For the kept totals and the views, which share this connection.
    pub(crate) fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Moves a game to `state`. A `recorded` game never changes.
    pub fn set_summary_state(&mut self, game: &GameId, state: SummaryState) -> Result<()> {
        self.conn.execute(
            "UPDATE games SET summary = ?1 WHERE game_id = ?2 AND summary <> 'recorded'",
            params![state.as_str(), game.0],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_anomaly(
        &mut self,
        run: &str,
        pos: i64,
        ord: u32,
        at: LogTime,
        class: AnomalyClass,
        machine: &str,
        state: &str,
        input: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO anomalies(run, pos, ord, at, class, machine, state, input) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![run, pos, ord, at.0, class.as_str(), machine, state, input],
        )?;
        Ok(())
    }

    pub fn tracking_anomalies(&self, run: &str) -> Result<u32> {
        let n: i64 = self.conn.query_row(
            "SELECT count(*) FROM anomalies WHERE run = ?1 AND class = 'tracking'",
            [run],
            |r| r.get(0),
        )?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    pub(crate) fn game_row(&self, game: &GameId) -> Result<Option<GameRow>> {
        let row: Option<(String, i64, String)> = self
            .conn
            .query_row(
                "SELECT series_id, started_at, summary FROM games WHERE game_id = ?1",
                [&game.0],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        match row {
            Some((series, started_at, state)) => Ok(Some(GameRow {
                series: SeriesId(series),
                started_at: LogTime(started_at),
                state: SummaryState::parse(&state)?,
            })),
            None => Ok(None),
        }
    }

    /// Stores the game's normalized record (as JSON), the two columns the report reads, and
    /// `self_id`: the own player id the summary was read as.
    pub(crate) fn mark_recorded(&mut self, game: &GameId, record: &GameRecord, self_id: &str) -> Result<()> {
        let json = serde_json::to_string(record).map_err(|e| StoreError::Other(e.to_string()))?;
        self.conn.execute(
            "UPDATE games SET won = ?1, length_s = ?2, record = ?3, summary = 'recorded', self_id = ?5 WHERE game_id = ?4",
            params![record.won, record.length_s, json, game.0, self_id.to_ascii_lowercase()],
        )?;
        Ok(())
    }

    /// Records that a run exists. The first call for a run wins; later ones change nothing.
    ///
    /// A new run has no clue of its own yet, so it starts on its neighbour's account: the nearest
    /// earlier run's, and with none earlier the nearest later one's. That is what `settle_accounts`
    /// gives a run with no clue, so nothing has to be settled here.
    pub fn put_run(&mut self, run: &str, opened_at: LogTime, late: bool) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO runs(run, opened_at, late, account) VALUES (?1, ?2, ?3, coalesce( \
               (SELECT account FROM runs WHERE run < ?1 ORDER BY run DESC LIMIT 1), \
               (SELECT account FROM runs WHERE run > ?1 ORDER BY run LIMIT 1), ''))",
            params![run, opened_at.0, late],
        )?;
        Ok(())
    }

    /// What the run's own lines have said so far: its region key and the player id of its first
    /// player line.
    pub fn set_run_facts(&mut self, run: &str, region: Option<&str>, line_id: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE runs SET region = ?2, line_id = ?3 WHERE run = ?1", params![run, region, line_id])?;
        Ok(())
    }

    /// The account of the run that showed this game's set; `''` when that run has no row.
    pub(crate) fn game_run_account(&self, game: &GameId) -> Result<String> {
        let account: Option<String> = self
            .conn
            .query_row(
                "SELECT r.account FROM games g JOIN sets s ON s.series_id = g.series_id JOIN runs r ON r.run = s.run \
                 WHERE g.game_id = ?1",
                [&game.0],
                |r| r.get(0),
            )
            .optional()?;
        Ok(account.unwrap_or_default())
    }

    /// The account of a run; `''` for a run with no row.
    pub fn run_account(&self, run: &str) -> Result<String> {
        let account: Option<String> =
            self.conn.query_row("SELECT account FROM runs WHERE run = ?1", [run], |r| r.get(0)).optional()?;
        Ok(account.unwrap_or_default())
    }

    /// Tags the set with what a recorded game shows: `champ` for every known champion on either
    /// side (its roster slug), `mine` for every champion the player played (its key, `champ_key`),
    /// `opp` for every player on the other side (the player id, lower case).
    /// Tags only accumulate; the same game twice adds nothing.
    pub(crate) fn put_tags(&mut self, series: &SeriesId, record: &GameRecord) -> Result<()> {
        let mut stmt = self.conn.prepare_cached("INSERT OR IGNORE INTO set_tags(series_id, kind, value) VALUES (?1, ?2, ?3)")?;
        for c in record.me.champs.iter().chain(&record.them.champs) {
            if let journal_core::roster::Named::Known { slug, .. } = &c.champ {
                stmt.execute(params![series.0, "champ", slug])?;
            }
        }
        for c in record.my_champs() {
            stmt.execute(params![series.0, "mine", journal_core::summary::champ_key(&c.champ)])?;
        }
        for p in &record.them.players {
            stmt.execute(params![series.0, "opp", p.puuid.to_lowercase()])?;
        }
        Ok(())
    }

    /// Keeps the newest name seen for a player. Of two names seen at the same time the one that
    /// sorts last wins, so the order the games are applied in never changes the result.
    pub(crate) fn put_name(&mut self, puuid: &str, name: &str, at: LogTime) -> Result<()> {
        self.conn.execute(
            "INSERT INTO names(puuid, name, at) VALUES(?1, ?2, ?3) \
             ON CONFLICT(puuid) DO UPDATE SET name = excluded.name, at = excluded.at \
             WHERE excluded.at > names.at OR (excluded.at = names.at AND excluded.name > names.name)",
            params![puuid, name, at.0],
        )?;
        Ok(())
    }

    /// The last name seen for a player, if any.
    pub fn latest_name(&self, puuid: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT name FROM names WHERE puuid = ?1", [puuid], |r| r.get(0)).optional()?)
    }

    /// The recorded games of a set, in `idx` order.
    pub(crate) fn recorded_games(&self, series: &SeriesId) -> Result<Vec<GameId>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT game_id FROM games WHERE series_id = ?1 AND summary = 'recorded' ORDER BY idx, started_at",
        )?;
        let rows = stmt.query_map([&series.0], |r| r.get::<_, String>(0))?;
        let mut games = Vec::new();
        for row in rows {
            games.push(GameId(row?));
        }
        Ok(games)
    }

    /// Every ended game waiting for its summary, with when it ended. A rebuild marks a game `pending`
    /// from its log alone, so some of these may have no fetch job yet.
    pub fn pending_games(&self) -> Result<Vec<(GameId, LogTime)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT game_id, ended_at FROM games WHERE summary = 'pending' AND ended_at IS NOT NULL ORDER BY ended_at",
        )?;
        let rows = stmt.query_map([], |r| Ok((GameId(r.get(0)?), LogTime(r.get(1)?))))?;
        let mut games = Vec::new();
        for row in rows {
            games.push(row?);
        }
        Ok(games)
    }

    pub(crate) fn set_started_at(&self, series: &SeriesId) -> Result<Option<LogTime>> {
        let at: Option<i64> =
            self.conn.query_row("SELECT started_at FROM sets WHERE series_id = ?1", [&series.0], |r| r.get(0)).optional()?;
        Ok(at.map(LogTime))
    }

    pub(crate) fn set_swap(&mut self, game: &GameId, swap: bool) -> Result<()> {
        self.conn.execute("UPDATE games SET swap = ?1 WHERE game_id = ?2", params![swap, game.0])?;
        Ok(())
    }

    pub(crate) fn set_score(&mut self, series: &SeriesId, wins: u32, losses: u32, lobby: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE sets SET wins = ?1, losses = ?2, lobby = ?3 WHERE series_id = ?4",
            params![wins, losses, lobby, series.0],
        )?;
        Ok(())
    }

    fn count(&self, sql: &str) -> Result<i64> {
        Ok(self.conn.query_row(sql, [], |r| r.get(0))?)
    }

    /// Every `champ stat` pair the journal holds that the views have no name for, sorted, or "none".
    fn unnamed_stats(&self) -> Result<String> {
        let mut stmt = self.conn.prepare("SELECT DISTINCT champ, name FROM char_special ORDER BY champ, name")?;
        let pairs = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut unnamed = Vec::new();
        for pair in pairs {
            let (champ, name) = pair?;
            if crate::views::special_label(&name, crate::views::words::Lang::En).is_none() {
                unnamed.push(format!("{champ} {name}"));
            }
        }
        Ok(if unnamed.is_empty() { "none".into() } else { unnamed.join(", ") })
    }

    /// The plain-text report. Pinned by the golden snapshot.
    pub fn report(&self, jobs: &[Job]) -> Result<String> {
        let games_in = |state: &str| self.count(&format!("SELECT count(*) FROM games WHERE summary = '{state}'"));
        let anomalies_in = |class: &str| self.count(&format!("SELECT count(*) FROM anomalies WHERE class = '{class}'"));
        let mut out = String::new();
        let _ = writeln!(out, "journal report");
        let _ = writeln!(
            out,
            "sets: {}  games: {}  recorded: {}  pending: {}  log-only: {}  unreadable: {}",
            self.count("SELECT count(*) FROM sets")?,
            self.count("SELECT count(*) FROM games")?,
            games_in("recorded")?,
            games_in("pending")?,
            games_in("log_only")?,
            games_in("unreadable")?,
        );
        let lab_ms = self.count("SELECT coalesce(sum(active_ms), 0) FROM lab_games")?;
        let _ = writeln!(
            out,
            "lab: {} sessions, {} active",
            self.count("SELECT count(*) FROM (SELECT 1 FROM lab_games GROUP BY series_id, team)")?,
            crate::views::text::duration(u64::try_from(lab_ms / 1000).unwrap_or(0)),
        );
        let _ = writeln!(
            out,
            "anomalies: {} tracking, {} cold start, {} summary, {} store, {} account",
            anomalies_in("tracking")?,
            anomalies_in("cold_start")?,
            anomalies_in("summary")?,
            anomalies_in("store")?,
            anomalies_in("account")?,
        );
        let _ = writeln!(out, "unnamed stats: {}\n", self.unnamed_stats()?);

        let mut sets = self.conn.prepare(
            "SELECT s.series_id, s.started_at, s.wins, s.losses, s.end, s.lobby, \
                    (SELECT count(*) FROM games g WHERE g.series_id = s.series_id) \
             FROM sets s ORDER BY s.started_at DESC, s.series_id",
        )?;
        let mut games = self.conn.prepare(
            "SELECT idx, won, result, summary, swap FROM games WHERE series_id = ?1 ORDER BY idx, started_at",
        )?;
        let mut set_rows = sets.query([])?;
        while let Some(row) = set_rows.next()? {
            let series: String = row.get(0)?;
            let started: i64 = row.get(1)?;
            let (wins, losses): (i64, i64) = (row.get(2)?, row.get(3)?);
            let end: Option<String> = row.get(4)?;
            let lobby: Option<String> = row.get(5)?;
            let count: i64 = row.get(6)?;
            let short: String = series.chars().take(8).collect();
            let _ = write!(out, "{}  {wins}-{losses}  {count} games  ", format_time(started));
            let _ = writeln!(out, "{}  {}  {short}", end.as_deref().unwrap_or("open"), lobby.as_deref().unwrap_or("-"));
            let mut game_rows = games.query([&series])?;
            while let Some(g) = game_rows.next()? {
                let idx: i64 = g.get(0)?;
                let won: Option<bool> = g.get(1)?;
                let result: Option<String> = g.get(2)?;
                let summary: String = g.get(3)?;
                let swap: bool = g.get(4)?;
                let mark = match won {
                    Some(true) => "W",
                    Some(false) => "L",
                    None => "-",
                };
                let _ = writeln!(
                    out,
                    "  G{idx} {mark} {} {summary}{}",
                    result.as_deref().unwrap_or("running"),
                    if swap { " swap" } else { "" }
                );
            }
        }

        let _ = writeln!(out, "open fetch jobs: {}", jobs.len());
        for job in jobs {
            let (state, requests) = job_text(&job.state);
            let _ = writeln!(out, "  {} {state} requests={requests}", job.game.0);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn starts_and_lab_sessions_are_indexed() {
        let tmp = TempDir::new().unwrap();
        let j = Journal::create(&tmp.path().join("journal.db")).unwrap();
        for (name, table) in [("sets_by_start", "sets"), ("games_by_start", "games"), ("lab_games_by_session", "lab_games")] {
            let found: Option<String> = j
                .conn
                .query_row("SELECT tbl_name FROM sqlite_master WHERE type = 'index' AND name = ?1", [name], |r| r.get(0))
                .optional()
                .unwrap();
            assert_eq!(found.as_deref(), Some(table), "{name}");
        }
    }

    #[test]
    fn the_schema_is_version_10() {
        assert_eq!(SCHEMA_VERSION, 10);
    }

    fn new_journal() -> (TempDir, Journal) {
        let tmp = TempDir::new().unwrap();
        let j = Journal::create(&tmp.path().join("journal.db")).unwrap();
        (tmp, j)
    }

    #[test]
    fn a_run_is_recorded_once() {
        let (_tmp, mut j) = new_journal();
        j.put_run("run-1", LogTime(5), true).unwrap();
        j.put_run("run-1", LogTime(99), false).unwrap();
        let row: (i64, i64, i64) = j
            .conn
            .query_row("SELECT count(*), max(opened_at), max(late) FROM runs", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap();
        assert_eq!(row, (1, 5, 1));
        assert_eq!(j.run_account("run-1").unwrap(), "");
        assert_eq!(j.run_account("no such run").unwrap(), "");
    }

    #[test]
    fn run_facts_are_stored() {
        let (_tmp, mut j) = new_journal();
        j.put_run("run-1", LogTime(5), false).unwrap();
        j.set_run_facts("run-1", Some("eu"), None).unwrap();
        j.set_run_facts("run-1", Some("eu"), Some("00000000-0000-5000-8000-000000000001")).unwrap();
        let row: (Option<String>, Option<String>) =
            j.conn.query_row("SELECT region, line_id FROM runs WHERE run = 'run-1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(row, (Some("eu".to_string()), Some("00000000-0000-5000-8000-000000000001".to_string())));
    }

    #[test]
    fn lbl_report_lists_the_unnamed_stats() {
        use crate::testdata::{fresh, play_set, rec};
        let (_tmp, mut j) = fresh();
        play_set(&mut j, "s0", 1_000, &[rec("g0", "s0", ["lux", "jinx"], ["ekko", "vi"], true, 100)], true);
        assert!(j.report(&[]).unwrap().contains("\nunnamed stats: none\n"));
        let mut g = rec("g1", "s1", ["akali", "lux"], ["ekko", "vi"], true, 100);
        g.me.champs[0].special = vec![("kunaihits".into(), 4), ("madeupkey".into(), 9)];
        g.me.champs[1].special = vec![("other".into(), 1)];
        play_set(&mut j, "s1", 2_000, &[g], true);
        let report = j.report(&[]).unwrap();
        assert!(report.contains("\nunnamed stats: akali madeupkey, lux other\n\n"), "{report}");
    }

    #[test]
    fn a_set_and_a_lab_game_carry_their_run() {
        let (_tmp, mut j) = new_journal();
        crate::testdata::log_set(&mut j, "s1", &["g1"], 1_000, true);
        crate::testdata::lab(&mut j, "lab1", Some("lux"), Some("thresh"), None, 5_000, 2_000);
        let set: (String, String) = j.conn.query_row("SELECT run, account FROM sets", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let lab: (String, String) = j.conn.query_row("SELECT run, account FROM lab_games", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let game: String = j.conn.query_row("SELECT account FROM games", [], |r| r.get(0)).unwrap();
        assert_eq!((set, lab, game), (("r".into(), "".into()), ("r".into(), "".into()), "".to_string()));
    }

    #[test]
    fn rows_of_a_run_are_indexed_by_it() {
        let (_tmp, j) = new_journal();
        for (name, table) in [("sets_by_run", "sets"), ("lab_games_by_run", "lab_games")] {
            let found: Option<String> = j
                .conn
                .query_row("SELECT tbl_name FROM sqlite_master WHERE type = 'index' AND name = ?1", [name], |r| r.get(0))
                .optional()
                .unwrap();
            assert_eq!(found.as_deref(), Some(table), "{name}");
        }
    }

    #[test]
    fn every_journal_connection_has_a_bounded_page_cache() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("journal.db");
        let cache = |j: &Journal| -> i64 { j.conn.pragma_query_value(None, "cache_size", |r| r.get(0)).unwrap() };
        let created = Journal::create(&path).unwrap();
        assert_eq!(cache(&created), -crate::PAGE_CACHE_KIB);
        drop(created);
        assert_eq!(cache(&Journal::open(&path).unwrap().unwrap()), -crate::PAGE_CACHE_KIB);
    }

    #[test]
    fn a_roster_change_needs_a_schema_bump() {
        // 64-bit FNV-1a over the roster with its line endings normalized.
        let mut hash: u64 = 0xcbf29ce484222325;
        for byte in include_str!("../../core/roster.json").bytes().filter(|b| *b != b'\r') {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        assert_eq!(hash, ROSTER_HASH, "roster.json changed: bump SCHEMA_VERSION and update ROSTER_HASH (new hash {hash:#018x})");
    }

    #[test]
    fn open_returns_none_for_a_missing_wrong_version_or_corrupt_file() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("journal.db");
        assert!(Journal::open(&path).unwrap().is_none(), "missing");

        drop(Journal::create(&path).unwrap());
        assert!(Journal::open(&path).unwrap().is_some(), "a fresh journal opens");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute("UPDATE meta SET value = '999' WHERE key = 'schema_version'", []).unwrap();
        }
        assert!(Journal::open(&path).unwrap().is_none(), "wrong version");

        // 4096 bytes that are not a database, from a fixed xorshift sequence.
        let mut x: u64 = 0x2545_f491_4f6c_dd1d;
        let junk: Vec<u8> = (0..4096)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect();
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(sibling(&path, suffix));
        }
        std::fs::write(&path, junk).unwrap();
        assert!(Journal::open(&path).unwrap().is_none(), "corrupt");
        // And create replaces it.
        assert!(Journal::create(&path).is_ok());
    }

    #[test]
    fn a_schema_1_journal_asks_for_a_rebuild() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("journal.db");
        drop(Journal::create(&path).unwrap());
        Connection::open(&path)
            .unwrap()
            .execute("UPDATE meta SET value = '1' WHERE key = 'schema_version'", [])
            .unwrap();
        assert!(Journal::open(&path).unwrap().is_none());
    }

    #[test]
    fn a_dropped_set_leaves_no_row() {
        use journal_core::machine::series::Picks;
        let tmp = TempDir::new().unwrap();
        let mut j = Journal::create(&tmp.path().join("journal.db")).unwrap();
        let series = SeriesId("s1".into());
        let story = |at: i64, kind: StoryKind| Story { at: LogTime(at), kind };
        let started = |g: &str, index: u32| StoryKind::GameStarted {
            series: series.clone(), game: GameId(g.into()), index, picks: Picks::default(),
        };
        j.apply("r", 1, 0, &story(1, started("g1", 1)), AnomalyClass::Tracking).unwrap();
        j.apply("r", 2, 0, &story(2, StoryKind::FetchWanted { game: GameId("g1".into()) }), AnomalyClass::Tracking).unwrap();
        // another set that must stay
        j.apply("r", 3, 0, &story(3, StoryKind::GameStarted {
            series: SeriesId("s2".into()), game: GameId("h1".into()), index: 1, picks: Picks::default(),
        }), AnomalyClass::Tracking).unwrap();
        j.conn.execute("INSERT INTO set_tags VALUES ('s1', 'champ', 'lux'), ('s2', 'champ', 'lux')", []).unwrap();
        let dropped = StoryKind::SetDropped { series: series.clone(), games: vec![GameId("g1".into())] };
        j.apply("r", 4, 0, &story(4, dropped.clone()), AnomalyClass::Tracking).unwrap();
        let count = |sql: &str| j.count(sql).unwrap();
        assert_eq!(count("SELECT count(*) FROM sets WHERE series_id = 's1'"), 0);
        assert_eq!(count("SELECT count(*) FROM games WHERE series_id = 's1'"), 0);
        assert_eq!(count("SELECT count(*) FROM set_tags WHERE series_id = 's1'"), 0);
        assert_eq!(count("SELECT count(*) FROM sets"), 1);
        assert_eq!(count("SELECT count(*) FROM games"), 1);
        assert_eq!(count("SELECT count(*) FROM set_tags"), 1);
        // a replay of the drop changes nothing
        j.apply("r", 4, 0, &story(4, dropped), AnomalyClass::Tracking).unwrap();
        assert_eq!(j.count("SELECT count(*) FROM sets").unwrap(), 1);
    }

    fn lab_story(game: &str, started: i64, active: i64, point: Option<&str>, assist: Option<&str>, fuse: Option<&str>) -> Story {
        lab_story_in(&format!("t-{game}"), game, started, active, point, assist, fuse)
    }
    fn lab_story_in(
        series: &str,
        game: &str,
        started: i64,
        active: i64,
        point: Option<&str>,
        assist: Option<&str>,
        fuse: Option<&str>,
    ) -> Story {
        use journal_core::ids::Guid;
        use journal_core::machine::lab::LabGame;
        let g = |s: Option<&str>| s.map(|s| Guid::parse(s).unwrap());
        Story {
            at: LogTime(started + active + 1000),
            kind: StoryKind::LabGame(LabGame {
                series: SeriesId(series.into()),
                game: GameId(game.into()),
                started_at: LogTime(started),
                ended_at: LogTime(started + active + 1000),
                wall_ms: active + 1000,
                active_ms: active,
                point: g(point),
                assist: g(assist),
                fuse: g(fuse),
            }),
        }
    }
    const LUX: &str = "311b672550b8468bb40e9a33f25323af";
    const THRESH: &str = "9ef777e6493d836f69d9bd85cd82188c";
    const SETT: &str = "e2b4108f7ff94af19eeb337bac08b922";
    const TWO_X: &str = "c85914c14777b88c7fb7dab2b46bb149";
    const DOUBLE_DOWN: &str = "1d04483f432f0b99f01cc6b5abbfd4fd";

    #[test]
    fn a_lab_game_is_stored_once() {
        let tmp = TempDir::new().unwrap();
        let mut j = Journal::create(&tmp.path().join("journal.db")).unwrap();
        let story = lab_story("g1", 10_000, 60_000, Some(THRESH), Some(LUX), Some(TWO_X));
        j.apply("r", 1, 0, &story, AnomalyClass::Tracking).unwrap();
        j.apply("r", 1, 0, &story, AnomalyClass::Tracking).unwrap();
        assert_eq!(j.count("SELECT count(*) FROM lab_games").unwrap(), 1);
        let row: (String, String, String, String, i64, i64, i64, i64) = j
            .conn
            .query_row(
                "SELECT team, point, assist, fuse, started_at, ended_at, wall_ms, active_ms FROM lab_games",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
            )
            .unwrap();
        assert_eq!(row, ("lux+thresh".into(), "thresh".into(), "lux".into(), "2x-assist".into(), 10_000, 71_000, 61_000, 60_000));
        let totals: (i64, i64, i64) = j
            .conn
            .query_row("SELECT active_ms, sessions, last_at FROM lab_team_totals WHERE team = 'lux+thresh'", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!(totals, (60_000, 1, 10_000));
        assert_eq!(j.count("SELECT sessions FROM lab_team_fuses WHERE team = 'lux+thresh' AND fuse = '2x-assist'").unwrap(), 1);
    }

    #[test]
    fn a_missing_pick_is_its_own_team() {
        let tmp = TempDir::new().unwrap();
        let mut j = Journal::create(&tmp.path().join("journal.db")).unwrap();
        j.apply("r", 1, 0, &lab_story("g1", 0, 1000, Some(SETT), None, None), AnomalyClass::Tracking).unwrap();
        let row: (String, String, Option<String>, Option<String>) = j
            .conn
            .query_row("SELECT team, point, assist, fuse FROM lab_games", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap();
        assert_eq!(row, ("?+sett".into(), "sett".into(), None, None));
        assert_eq!(j.count("SELECT count(*) FROM lab_team_fuses").unwrap(), 0, "no fuse picked, no fuse row");
    }

    #[test]
    fn lab_totals_match_the_rows() {
        let tmp = TempDir::new().unwrap();
        let mut j = Journal::create(&tmp.path().join("journal.db")).unwrap();
        for (i, (g, start, active, p, a, f)) in [
            ("g1", 0, 5_000, Some(LUX), Some(THRESH), Some(TWO_X)),
            ("g2", 100_000, 7_000, Some(THRESH), Some(LUX), Some(DOUBLE_DOWN)),
            ("g3", 50_000, 9_000, Some(LUX), Some(THRESH), Some(TWO_X)),
            ("g4", 70_000, 1_000, Some(SETT), None, None),
            ("g1", 0, 5_000, Some(LUX), Some(THRESH), Some(TWO_X)),
        ]
        .into_iter()
        .enumerate()
        {
            j.apply("r", i as i64, 0, &lab_story(g, start, active, p, a, f), AnomalyClass::Tracking).unwrap();
        }
        let kept = crate::totals::read_kept(&j.conn).unwrap();
        assert_eq!(kept, crate::totals::recompute_from_rows(&j.conn).unwrap());
        let kept = crate::totals::single(&kept);
        let lux_thresh = kept.lab_teams.iter().find(|t| t.team == "lux+thresh").unwrap();
        assert_eq!((lux_thresh.active_ms, lux_thresh.sessions, lux_thresh.last_at), (21_000, 3, 100_000));
        assert_eq!(kept.lab_fuses.len(), 2);
        assert_eq!(kept.lab_teams.len(), 2);
    }

    /// Online training: every savestate reset ends the game and starts a new one in the same series. The
    /// series is one session; its games' active times add up.
    #[test]
    fn the_games_of_one_series_are_one_session() {
        let tmp = TempDir::new().unwrap();
        let mut j = Journal::create(&tmp.path().join("journal.db")).unwrap();
        for (i, (g, start, active)) in [("r1", 0, 50_000), ("r2", 52_000, 2_000), ("r3", 56_000, 135_000), ("r2", 52_000, 2_000)]
            .into_iter()
            .enumerate()
        {
            let story = lab_story_in("online", g, start, active, Some(LUX), Some(THRESH), Some(TWO_X));
            j.apply("r", i as i64, 0, &story, AnomalyClass::Tracking).unwrap();
        }
        let other = lab_story("other", 900_000, 1_000, Some(LUX), Some(THRESH), Some(TWO_X));
        j.apply("r", 9, 0, &other, AnomalyClass::Tracking).unwrap();
        let kept = crate::totals::read_kept(&j.conn).unwrap();
        assert_eq!(kept, crate::totals::recompute_from_rows(&j.conn).unwrap());
        let kept = crate::totals::single(&kept);
        let team = kept.lab_teams.iter().find(|t| t.team == "lux+thresh").unwrap();
        assert_eq!((team.active_ms, team.sessions), (188_000, 2));
        assert_eq!(kept.lab_fuses.iter().map(|f| f.sessions).collect::<Vec<_>>(), [2]);
        let report = j.report(&[]).unwrap();
        assert!(report.contains("lab: 2 sessions"), "{report}");
    }

    #[test]
    fn times_are_formatted_as_utc_dates() {
        assert_eq!(format_time(0), "1970-01-01 00:00:00");
        assert_eq!(format_time(1_794_117_778_231), "2026-11-08 06:02:58");
    }

    /// Holds `path` open without delete sharing, as a reader does on Windows.
    #[cfg(windows)]
    fn hold(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_WRITE: no FILE_SHARE_DELETE.
        std::fs::OpenOptions::new().read(true).share_mode(1 | 2).open(path).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_does_not_fail_the_delete() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("journal.db");
        drop(Journal::create(&path).unwrap());
        let held = hold(&path);
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        Journal::create(&path).expect("the delete waited for the reader");
        release.join().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_file_held_for_good_still_fails_the_delete() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("journal.db");
        drop(Journal::create(&path).unwrap());
        let _held = hold(&path);
        let started = std::time::Instant::now();
        assert!(Journal::create(&path).is_err());
        assert!(started.elapsed() >= Duration::from_millis(900), "{:?}", started.elapsed());
    }
}
