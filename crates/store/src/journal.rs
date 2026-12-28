//! `journal.db`: the derived database of sets, games and anomalies.
//! Nothing here is the source of truth. The file can be deleted and rebuilt from the run logs and
//! the raw summaries, so every write is keyed and applying the same input twice changes nothing.

use std::rc::Rc;

use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::log::GameResult;
use journal_core::machine::set::SetEnd;
use journal_core::machine::lab::LabGame;
use journal_core::machine::tracker::{Story, StoryKind};
use journal_core::roster::Roster;
use journal_core::summary::{champ_key, team_key, GameRecord, JUGGERNAUT};
use serde::{Deserialize, Serialize};

use crate::db::{params, Db, OptionalExtension, Row, Value};
use crate::{Result, StoreError};

#[cfg(feature = "files")]
mod file;

pub const SCHEMA_VERSION: i64 = 16;
// Bump when a table or its meaning changes: an older journal is then rebuilt once.
const _: () = assert!(SCHEMA_VERSION >= 16);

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
  self_id TEXT,  -- the own player id the game's summary was read as, lower case; NULL until recorded, and for a copy's stats
  past INTEGER NOT NULL DEFAULT 0);  -- 1: the log never showed it, it came from the linked web account (past.rs)
CREATE INDEX games_by_set ON games(series_id, idx);
CREATE INDEX games_by_account_set ON games(account, series_id);  -- an account's games in set order: counted per set without a sort
CREATE INDEX games_by_start ON games(account, started_at);
CREATE INDEX games_past ON games(series_id) WHERE past = 1;  -- `past` itself lies behind the record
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
  blocked INTEGER NOT NULL, saves INTEGER NOT NULL, max_combo INTEGER NOT NULL, length_s INTEGER NOT NULL, account TEXT NOT NULL DEFAULT '',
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
  clean_hits INTEGER NOT NULL, punish_hits INTEGER NOT NULL, throws INTEGER NOT NULL, blocked INTEGER NOT NULL,
  saves INTEGER NOT NULL, best_combo INTEGER NOT NULL, length_s INTEGER NOT NULL, last_at INTEGER NOT NULL,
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
-- The bracket sets a set was. `sets.lobby` stays what the game said. Filled only by `put_tourneys`.
CREATE TABLE set_tourney(series_id TEXT NOT NULL, bracket_set INTEGER NOT NULL, series_key TEXT NOT NULL,
  series_name TEXT NOT NULL, tourney TEXT NOT NULL, round TEXT NOT NULL, url TEXT NOT NULL, at INTEGER NOT NULL,
  event TEXT, event_id INTEGER, tourney_id INTEGER, placement INTEGER, entrants INTEGER, place_final INTEGER, icon TEXT,
  PRIMARY KEY(series_id, bracket_set)) WITHOUT ROWID;
-- The sets the game logged a merged set as (`merges.rs`), the first under the merged set's id; only merged sets have rows.
-- Filled only by `merges::bring`, from the choices kept beside the journal, so a rebuild makes it again.
CREATE TABLE set_parts(series_id TEXT NOT NULL, logged TEXT NOT NULL, ord INTEGER NOT NULL, games TEXT NOT NULL,
  run TEXT NOT NULL, closed_at INTEGER, end TEXT, PRIMARY KEY(series_id, logged)) WITHOUT ROWID;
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

/// One finished training game, as `lab_games` has it and as a linked PC sends it: the names of its fields are read by
/// installed apps and by the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabRow {
    pub id: String,
    pub series: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub active_ms: i64,
    /// Keys, as the kept tables use them. `None`: not picked.
    pub point: Option<String>,
    pub assist: Option<String>,
    pub fuse: Option<String>,
}

impl LabRow {
    /// What `read` reads, in its order.
    pub const COLUMNS: &str = "game_id, series_id, started_at, ended_at, active_ms, point, assist, fuse";

    pub fn read(r: &Row) -> Result<LabRow> {
        Ok(LabRow {
            id: r.get(0)?,
            series: r.get(1)?,
            start_ms: r.get(2)?,
            end_ms: r.get(3)?,
            active_ms: r.get(4)?,
            point: r.get(5)?,
            assist: r.get(6)?,
            fuse: r.get(7)?,
        })
    }

    /// The key its matches have (`GameRecord::my_team`). A missing pick is the key `?`: its team is its own row, never
    /// merged into another.
    fn team(&self) -> String {
        if let (Some(point), Some(JUGGERNAUT)) = (&self.point, self.fuse.as_deref()) {
            return point.clone();
        }
        team_key(self.point.as_deref().unwrap_or("?"), self.assist.as_deref().unwrap_or("?"))
    }
}

/// A bracket set and the games it was. `at`: when it was reported, in ms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TourneyRow {
    pub bracket_set: i64,
    pub games: Vec<String>,
    pub series_key: String,
    pub series_name: String,
    pub tourney: String,
    pub round: String,
    pub url: String,
    pub at: i64,
    /// start.gg's event in the tournament; `None` for a mark made before events were asked for.
    pub event: Option<String>,
    pub event_id: Option<i64>,
    /// start.gg's number of the tournament; `None`, as for the rest here, for a mark made before it was asked for.
    pub tourney_id: Option<i64>,
    /// Where the player finished in the event, or stands while it runs, and of how many.
    pub placement: Option<i64>,
    pub entrants: Option<i64>,
    pub place_final: Option<bool>,
    /// The address of the tournament's picture.
    pub icon: Option<String>,
}

impl TourneyRow {
    /// As `HOME` and what is built on it take them.
    fn params(&self) -> Result<Vec<Value>> {
        let mut params = params![serde_json::to_string(&self.games)?, self.bracket_set];
        params.extend(self.told());
        Ok(params)
    }

    /// What tells its tournament from the others: its number, or its name while it has none.
    pub(crate) fn tournament(&self) -> (Option<i64>, &str) {
        if self.tourney_id.is_some() { (self.tourney_id, "") } else { (None, &self.tourney) }
    }

    /// What tells its bracket: the event's number, or the tournament while it has none.
    pub(crate) fn bracket(&self) -> (Option<i64>, (Option<i64>, &str)) {
        if self.event_id.is_some() { (self.event_id, (None, "")) } else { (None, self.tournament()) }
    }

    /// What start.gg said of it, in the order of `told` and `read`.
    pub(crate) const COLUMNS: &'static str = "series_key, series_name, tourney, round, url, at, event, event_id, \
      tourney_id, placement, entrants, place_final, icon";

    /// From a row that begins with the bracket set, its games (a JSON list) and `COLUMNS`.
    pub(crate) fn read(r: &Row) -> Result<TourneyRow> {
        Ok(TourneyRow {
            bracket_set: r.get(0)?,
            games: serde_json::from_str(&r.get::<_, String>(1)?)?,
            series_key: r.get(2)?,
            series_name: r.get(3)?,
            tourney: r.get(4)?,
            round: r.get(5)?,
            url: r.get(6)?,
            at: r.get(7)?,
            event: r.get(8)?,
            event_id: r.get(9)?,
            tourney_id: r.get(10)?,
            placement: r.get(11)?,
            entrants: r.get(12)?,
            place_final: r.get(13)?,
            icon: r.get(14)?,
        })
    }

    pub(crate) fn told(&self) -> Vec<Value> {
        params![
            self.series_key, self.series_name, self.tourney, self.round, self.url, self.at, self.event, self.event_id, self.tourney_id,
            self.placement, self.entrants, self.place_final, self.icon
        ]
    }
}

/// The set that holds the games of `?1` and no other.
const HOME: &str = "SELECT g.series_id FROM games g WHERE g.game_id IN (SELECT value FROM json_each(?1)) GROUP BY g.series_id \
    HAVING count(*) = json_array_length(?1) AND count(*) = (SELECT count(*) FROM games h WHERE h.series_id = g.series_id)";

#[cfg_attr(not(feature = "files"), allow(dead_code))]
pub(crate) struct GameRow {
    pub series: SeriesId,
    pub started_at: LogTime,
    pub state: SummaryState,
}

pub struct Journal {
    conn: Rc<dyn Db>,
    /// Turns the guids of a lab game into the keys the kept tables use.
    roster: Roster,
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

/// Whether `db` holds a finished journal of this version. A database that is no journal at all fails the read, and
/// counts as not.
pub(crate) fn is_current(db: &dyn Db) -> bool {
    let version = db.query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |r| r.get::<_, String>(0));
    version.is_ok_and(|v| v == SCHEMA_VERSION.to_string())
}

impl Journal {
    fn on(conn: Rc<dyn Db>) -> Journal {
        Journal { conn, roster: Roster::bundled() }
    }

    /// The journal in a database that is already open; `None` when it holds none of this version.
    pub fn over(db: Rc<dyn Db>) -> Option<Journal> {
        is_current(&*db).then(|| Journal::on(db))
    }

    /// Makes the journal in an empty database that is already open.
    pub fn create_over(db: Rc<dyn Db>) -> Result<Journal> {
        let mut journal = Journal::on(db);
        journal.batch(|j| {
            j.conn.execute_batch(SCHEMA)?;
            j.mark_complete()
        })?;
        Ok(journal)
    }

    pub(crate) fn mark_complete(&mut self) -> Result<()> {
        self.conn
            .execute("INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', ?1)", [SCHEMA_VERSION.to_string()])?;
        Ok(())
    }

    /// Runs `f` in one transaction, all of it or none of it. Batches nest.
    pub fn batch<T>(&mut self, f: impl FnOnce(&mut Journal) -> Result<T>) -> Result<T> {
        let db = Rc::clone(&self.conn);
        let (mut work, mut value) = (Some(f), None);
        db.batch(&mut || {
            let f = work.take().expect("a batch runs its work once");
            value = Some(f(self)?);
            Ok(())
        })?;
        Ok(value.expect("a batch that succeeded ran its work"))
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
                crate::totals::close_set(&*self.conn, &closed.series)?;
            }
            StoryKind::SetAbandoned { .. } => {}
            StoryKind::SetDropped { series, .. } => {
                // Every row is keyed by the series, so a replay of the drop finds nothing to remove.
                self.remove_set(series)?;
            }
            StoryKind::LabGame(game) => self.add_lab_game(game, run)?,
            StoryKind::Anomaly { machine, state, input } => {
                self.add_anomaly(run, pos, ord, story.at, class, machine, state, input)?;
            }
        }
        Ok(())
    }

    fn remove_set(&mut self, series: &SeriesId) -> Result<()> {
        crate::totals::drop_set(&*self.conn, series)?;
        self.conn.execute("DELETE FROM games WHERE series_id = ?1", [&series.0])?;
        self.conn.execute("DELETE FROM set_tags WHERE series_id = ?1", [&series.0])?;
        self.conn.execute("DELETE FROM sets WHERE series_id = ?1", [&series.0])?;
        // Its recorded games may have been what named the run's account.
        self.settle_accounts()?;
        Ok(())
    }

    /// Takes out a game that was never recorded, so nothing is counted from it, and its set when it has no other.
    /// The next game of a set that is still open makes the set's row again.
    pub(crate) fn remove_game(&mut self, game: &GameId, series: &SeriesId) -> Result<()> {
        self.conn.execute("DELETE FROM games WHERE game_id = ?1", [&game.0])?;
        let first: Option<i64> =
            self.conn.query_row("SELECT min(started_at) FROM games WHERE series_id = ?1", [&series.0], |r| r.get(0))?;
        let Some(first) = first else { return self.remove_set(series) };
        for table in ["sets", "set_summary"] {
            self.conn.execute(&format!("UPDATE {table} SET started_at = ?1 WHERE series_id = ?2"), params![first, series.0])?;
        }
        Ok(())
    }

    /// One finished training game, stored once by game id; the kept lab tables count it only when its
    /// row is new, so a replayed run changes nothing.
    fn add_lab_game(&mut self, game: &LabGame, run: &str) -> Result<()> {
        let account = self.run_account(run)?;
        let champion = |g| champ_key(&self.roster.champion(g));
        let row = LabRow {
            id: game.game.0.clone(),
            series: game.series.0.clone(),
            start_ms: game.started_at.0,
            end_ms: game.ended_at.0,
            active_ms: game.active_ms,
            point: game.point.as_ref().map(champion),
            assist: game.assist.as_ref().map(champion),
            fuse: game.fuse.as_ref().map(|g| champ_key(&self.roster.fuse(g))),
        };
        if self.insert_lab_row("IGNORE", &row, run, &account)? == 0 {
            return Ok(());
        }
        let (team, fuse) = (row.team(), row.fuse);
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

    /// `or`: what happens to a game already there.
    fn insert_lab_row(&self, or: &str, row: &LabRow, run: &str, account: &str) -> Result<usize> {
        self.conn.execute(
            &format!(
                "INSERT OR {or} INTO lab_games(game_id, series_id, started_at, ended_at, wall_ms, active_ms, point, \
                   assist, fuse, team, run, account) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
            ),
            params![
                row.id,
                row.series,
                row.start_ms,
                row.end_ms,
                row.end_ms - row.start_ms,
                row.active_ms,
                row.point,
                row.assist,
                row.fuse,
                row.team(),
                run,
                account
            ],
        )
    }

    /// Puts in, corrects and takes out training games of one run. The totals are made again from the rows, so the same
    /// game twice counts once.
    pub(crate) fn put_lab_rows(&mut self, run: &str, put: &[LabRow], gone: &[String]) -> Result<()> {
        let account = self.run_account(run)?;
        self.batch(|j| {
            for id in gone {
                j.conn.execute("DELETE FROM lab_games WHERE game_id = ?1", [id])?;
            }
            for row in put {
                j.insert_lab_row("REPLACE", row, run, &account)?;
            }
            crate::totals::rebuild_lab_totals(&*j.conn, &account)
        })
    }

    /// Whether `rows` are the bracket sets here, each on its set.
    pub(crate) fn has_tourneys(&self, rows: &[TourneyRow]) -> Result<bool> {
        let here: i64 = self.conn.query_row("SELECT count(*) FROM set_tourney", [], |r| r.get(0))?;
        if usize::try_from(here) != Ok(rows.len()) {
            return Ok(false);
        }
        let same = format!(
            "SELECT EXISTS(SELECT 1 FROM set_tourney JOIN ({HOME}) USING (series_id) WHERE bracket_set = ?2 \
               AND ({}) IS (?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15))",
            TourneyRow::COLUMNS
        );
        for row in rows {
            if !self.conn.query_row(&same, row.params()?, |r| r.get(0))? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Replaces every bracket set here. Each goes to the set that holds its games and no other; answers those that found
    /// none.
    pub(crate) fn put_tourneys(&mut self, rows: &[TourneyRow]) -> Result<Vec<i64>> {
        self.batch(|j| {
            j.conn.execute("DELETE FROM set_tourney", params![])?;
            let mut homeless = Vec::new();
            for row in rows {
                let insert = format!(
                    "INSERT INTO set_tourney(series_id, bracket_set, {}) \
                     SELECT series_id, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15 FROM ({HOME})",
                    TourneyRow::COLUMNS
                );
                let placed = j.conn.execute(&insert, row.params()?)?;
                if placed == 0 {
                    homeless.push(row.bracket_set);
                }
            }
            Ok(homeless)
        })
    }

    /// For the kept totals and the views, which share this connection.
    pub(crate) fn connection(&self) -> &dyn Db {
        &*self.conn
    }

    /// The game's stats are in, from this PC or from the site's past games.
    pub fn is_recorded(&self, game: &GameId) -> Result<bool> {
        let found: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM games WHERE game_id = ?1 AND summary = 'recorded')",
            [&game.0],
            |r| r.get(0),
        )?;
        Ok(found)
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

    pub fn run_account(&self, run: &str) -> Result<String> {
        let account: Option<String> =
            self.conn.query_row("SELECT account FROM runs WHERE run = ?1", [run], |r| r.get(0)).optional()?;
        Ok(account.unwrap_or_default())
    }

    /// Tags the set with what a recorded game shows: `champ` for every known champion that played on
    /// either side (its roster slug), `mine` for every champion the player played (its key, `champ_key`),
    /// `opp` for every player on the other side (the player id, lower case).
    /// Tags only accumulate; the same game twice adds nothing.
    pub(crate) fn put_tags(&mut self, series: &SeriesId, record: &GameRecord) -> Result<()> {
        let mut stmt = self.conn.prepare("INSERT OR IGNORE INTO set_tags(series_id, kind, value) VALUES (?1, ?2, ?3)")?;
        for c in record.me.played().chain(record.them.played()) {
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
    pub fn put_name(&mut self, puuid: &str, name: &str, at: LogTime) -> Result<()> {
        self.conn.execute(
            "INSERT INTO names(puuid, name, at) VALUES(?1, ?2, ?3) \
             ON CONFLICT(puuid) DO UPDATE SET name = excluded.name, at = excluded.at \
             WHERE excluded.at > names.at OR (excluded.at = names.at AND excluded.name > names.name)",
            params![puuid, name, at.0],
        )?;
        Ok(())
    }

    pub fn latest_name(&self, puuid: &str) -> Result<Option<String>> {
        self.conn.query_row("SELECT name FROM names WHERE puuid = ?1", [puuid], |r| r.get(0)).optional()
    }

    pub(crate) fn recorded_games(&self, series: &SeriesId) -> Result<Vec<GameId>> {
        let mut stmt = self.conn.prepare(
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
        let mut stmt = self.conn.prepare(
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

    /// The record stored with a game.
    pub(crate) fn stored_record(&self, game: &GameId) -> Result<Option<GameRecord>> {
        let json: Option<Option<String>> =
            self.conn.query_row("SELECT record FROM games WHERE game_id = ?1", [&game.0], |r| r.get(0)).optional()?;
        json.flatten().map(|j| serde_json::from_str(&j).map_err(|e| StoreError::Other(e.to_string()))).transpose()
    }

    /// When the newest game started.
    pub fn newest_start(&self) -> Result<Option<LogTime>> {
        let at: Option<i64> = self.conn.query_row("SELECT max(started_at) FROM games", [], |r| r.get(0))?;
        Ok(at.map(LogTime))
    }

    pub(crate) fn games_in(&self, series: &SeriesId) -> Result<u32> {
        self.conn.query_row("SELECT count(*) FROM games WHERE series_id = ?1", [&series.0], |r| r.get(0))
    }

    /// Each set not closed, with when its last game ended.
    pub(crate) fn open_sets(&self) -> Result<Vec<(SeriesId, LogTime)>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.series_id, max(coalesce(g.ended_at, g.started_at)) FROM sets s JOIN games g ON g.series_id = s.series_id \
             WHERE s.closed_at IS NULL GROUP BY s.series_id ORDER BY 2",
        )?;
        let rows = stmt.query_map([], |r| Ok((SeriesId(r.get(0)?), LogTime(r.get(1)?))))?;
        rows.collect()
    }

    /// A closed set takes games again. Its totals follow when its next game is recorded.
    pub(crate) fn reopen_set(&mut self, series: &SeriesId) -> Result<()> {
        self.conn.execute("UPDATE sets SET closed_at = NULL, end = NULL WHERE series_id = ?1", [&series.0])?;
        Ok(())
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
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::file::{format_time, sibling};
    use super::*;
    use rusqlite::Connection;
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

    /// BLK-schema: the journal carries blocked hits from version 14. BRK-event: the marks' events from 15.
    #[test]
    fn tour_carry_the_schema_is_version_16_and_a_15_journal_asks_for_a_rebuild() {
        assert_eq!(SCHEMA_VERSION, 16);
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("journal.db");
        drop(Journal::create(&path).unwrap());
        Connection::open(&path)
            .unwrap()
            .execute("UPDATE meta SET value = '15' WHERE key = 'schema_version'", [])
            .unwrap();
        assert!(Journal::open(&path).unwrap().is_none(), "a version 15 journal must be rebuilt");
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
    fn jug_lab_a_training_game_has_the_team_key_of_its_matches() {
        use crate::testdata::{juggernaut, lab};
        let (_tmp, mut j) = new_journal();
        let fuse = Some("juggernaut");
        lab(&mut j, "l1", Some("warwick"), Some("sett"), fuse, 1_000, 2_000);
        lab(&mut j, "l2", Some("warwick"), None, fuse, 10_000, 2_000);
        lab(&mut j, "l3", None, Some("sett"), fuse, 20_000, 2_000);
        lab(&mut j, "l4", Some("warwick"), Some("sett"), Some("2x-assist"), 30_000, 2_000);
        let teams = |sql: &str| -> Vec<String> { j.conn.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(|t| t.unwrap()).collect() };
        let matches = juggernaut("g", "s", ["warwick", "sett"], ["lux", "thresh"], true).my_team().unwrap();
        assert_eq!(teams("SELECT team FROM lab_games ORDER BY game_id"), [matches.as_str(), "warwick", "?+sett", "sett+warwick"]);
        assert_eq!(teams("SELECT team FROM lab_team_totals ORDER BY team"), ["?+sett", "sett+warwick", "warwick"]);
        assert_eq!(teams("SELECT point || '+' || assist FROM lab_games WHERE game_id = 'l1'"), ["warwick+sett"], "the picks are kept");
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
        let cache = |j: &Journal| -> i64 { j.conn.query_row("PRAGMA cache_size", [], |r| r.get(0)).unwrap() };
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
        let kept = crate::totals::read_kept(j.connection()).unwrap();
        assert_eq!(kept, crate::totals::recompute_from_rows(j.connection()).unwrap());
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
        let kept = crate::totals::read_kept(j.connection()).unwrap();
        assert_eq!(kept, crate::totals::recompute_from_rows(j.connection()).unwrap());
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
