//! The journal as a file on this PC, and its plain-text report.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use journal_core::machine::fetch::FetchState;
use rusqlite::Connection;

use super::*;
use crate::state::Job;

fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(Duration::from_millis(2000))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "cache_size", -crate::PAGE_CACHE_KIB)?;
    Ok(())
}

/// `path` with `suffix` appended to its file name (`journal.db` -> `journal.db-wal`).
pub(super) fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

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
pub(super) fn format_time(ms: i64) -> String {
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
            // Bounded before the check: `quick_check` reads every page, and an unbounded cache would keep them committed in the app's heap.
            conn.pragma_update(None, "cache_size", -crate::PAGE_CACHE_KIB)?;
            let check: String = conn.pragma_query_value(None, "quick_check", |r| r.get(0))?;
            Ok(check == "ok")
        })();
        // A damaged or foreign file fails one of the reads above; the caller rebuilds it.
        if !healthy.unwrap_or(false) || !is_current(&conn) {
            return Ok(None);
        }
        configure(&conn)?;
        Ok(Some(Journal::on(Rc::new(conn))))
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
        Ok(Journal::on(Rc::new(conn)))
    }

    pub(super) fn count(&self, sql: &str) -> Result<i64> {
        self.conn.query_row(sql, [], |r| r.get(0))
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

    /// The plain-text report. Pinned by the golden snapshot. Of the games the log never showed it has only the number.
    pub fn report(&self, jobs: &[Job]) -> Result<String> {
        let games_in = |state: &str| self.count(&format!("SELECT count(*) FROM games WHERE past = 0 AND summary = '{state}'"));
        let anomalies_in = |class: &str| self.count(&format!("SELECT count(*) FROM anomalies WHERE class = '{class}'"));
        let mut out = String::new();
        let _ = writeln!(out, "journal report");
        let _ = writeln!(
            out,
            "sets: {}  games: {}  recorded: {}  pending: {}  log-only: {}  unreadable: {}",
            self.count("SELECT count(DISTINCT series_id) FROM games WHERE past = 0")?,
            self.count("SELECT count(*) FROM games WHERE past = 0")?,
            games_in("recorded")?,
            games_in("pending")?,
            games_in("log_only")?,
            games_in("unreadable")?,
        );
        let _ = writeln!(out, "past games: {}", self.count("SELECT count(*) FROM games WHERE past = 1")?);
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
                    (SELECT count(*) FROM games g WHERE g.series_id = s.series_id AND g.past = 0) AS seen \
             FROM sets s WHERE seen > 0 ORDER BY s.started_at DESC, s.series_id",
        )?;
        let mut games = self.conn.prepare(
            "SELECT idx, won, result, summary, swap FROM games WHERE series_id = ?1 AND past = 0 ORDER BY idx, started_at",
        )?;
        sets.for_each([], |row| {
            let series: String = row.get(0)?;
            let started: i64 = row.get(1)?;
            let (wins, losses): (i64, i64) = (row.get(2)?, row.get(3)?);
            let end: Option<String> = row.get(4)?;
            let lobby: Option<String> = row.get(5)?;
            let count: i64 = row.get(6)?;
            let short: String = series.chars().take(8).collect();
            let _ = write!(out, "{}  {wins}-{losses}  {count} games  ", format_time(started));
            let _ = writeln!(out, "{}  {}  {short}", end.as_deref().unwrap_or("open"), lobby.as_deref().unwrap_or("-"));
            games.for_each([&series], |g| {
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
                Ok(())
            })?;
            Ok(())
        })?;

        let _ = writeln!(out, "open fetch jobs: {}", jobs.len());
        for job in jobs {
            let (state, requests) = job_text(&job.state);
            let _ = writeln!(out, "  {} {state} requests={requests}", job.game.0);
        }
        Ok(out)
    }
}
