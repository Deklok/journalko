//! Reads the views out of `journal.db`: sets and their games in, history rows and set details out.
//! The connection is read-only, so the reader can never stop the app from writing.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use journal_core::ids::LogTime;
use journal_core::machine::series::Picks;
use journal_core::roster::Roster;
use journal_core::summary::GameRecord;

use super::{
    history_row, set_detail, untagged, Banner, Face, GameFacts, HistoryFilter, HistoryPage, Names, ResultFilter, SeriesName, SetDetail,
    MergeOffer, SetFacts, SetTotal, SetTourney, ShellFacts,
};
use super::words::{tracking_banner, view_word, Lang, ViewWord};
use crate::db::{params, Db, OptionalExtension, Row};
use crate::journal::{is_current, LabRow, SummaryState, TourneyRow};
use crate::{Result, StoreError};

/// The runs that say themselves whose they are.
const SURE_RUNS: &str = "sure(run) AS (SELECT run FROM main.runs WHERE line_id IS NOT NULL \
    UNION SELECT s.run FROM main.sets s JOIN main.games g ON g.series_id = s.series_id WHERE g.self_id IS NOT NULL)";

const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Any id: `face` shows every unknown champion the same way.
fn unknown_guid() -> journal_core::ids::Guid {
    journal_core::ids::Guid::parse("00000000000000000000000000000000").expect("a fixed valid id")
}

fn hash_of(rows: &[String]) -> u32 {
    let mut hasher = DefaultHasher::new();
    rows.hash(&mut hasher);
    hasher.finish() as u32
}

/// Whether the set `series` is of the mode the parameter `mode` holds: `casual`, `private` (and no bracket set),
/// `tournament`, or `series:` and a tournament series' key. NULL is every set.
pub(super) fn in_mode(series: &str, mode: &str) -> String {
    format!(
        "({mode} IS NULL OR {series} IN (\
           SELECT s.series_id FROM sets s LEFT JOIN set_tourney m ON m.series_id = s.series_id \
           WHERE CASE WHEN m.series_id IS NULL THEN s.lobby = {mode} ELSE {mode} IN ('tournament', 'series:' || m.series_key) END))"
    )
}

/// The filter, as `WHERE` clauses on `sets`. Every clause is off while its parameter is NULL, so
/// the three page queries carry the same text and bind the same first five parameters.
fn filter_sql() -> String {
    let in_mode = in_mode("sets.series_id", "?3");
    format!(
        "(?1 IS NULL OR EXISTS(SELECT 1 FROM set_tags t WHERE t.series_id = sets.series_id AND t.kind = 'opp' \
        AND t.value IN (SELECT value FROM json_each(?1)))) \
    AND (?2 IS NULL OR (closed_at IS NOT NULL AND ((?2 = 'win' AND wins > losses) \
        OR (?2 = 'loss' AND losses > wins)))) \
    AND {in_mode} \
    AND (?4 IS NULL OR EXISTS(SELECT 1 FROM set_tags t WHERE t.series_id = sets.series_id \
        AND t.kind = (CASE WHEN ?5 THEN 'mine' ELSE 'champ' END) AND t.value = ?4))"
    )
}

/// What a `SetTotal` is read from, over rows of `sets`: won and lost as `filter_sql` tells them.
pub(super) const TOTAL: &str = "count(*), coalesce(sum(closed_at IS NOT NULL AND wins > losses), 0), \
    coalesce(sum(closed_at IS NOT NULL AND losses > wins), 0), coalesce(sum(wins), 0), coalesce(sum(losses), 0)";

pub(super) fn total_of(r: &Row) -> Result<SetTotal> {
    Ok(SetTotal { sets: r.get(0)?, won: r.get(1)?, lost: r.get(2)?, games_won: r.get(3)?, games_lost: r.get(4)? })
}

/// A filter's values, ready to bind. `opp` is a JSON list of the player ids whose name matches.
struct Bound {
    opp: Option<String>,
    result: Option<&'static str>,
    lobby: Option<String>,
    champ: Option<String>,
    mine: bool,
}

fn given(text: &Option<String>) -> Option<String> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

pub struct Reader {
    pub(super) conn: Rc<dyn Db>,
    /// Whether the account views are in place (`scope`). Without them the journal is one account's.
    pub(super) scoped: bool,
    pub(super) roster: Roster,
    /// Stored values that could not be read and were shown as unreadable or empty instead.
    bad_rows: Cell<u32>,
    /// What the views are worded in; English until told otherwise.
    pub(super) lang: Lang,
    /// Players whose name is still to be asked for, in lower case: not yet "Unknown".
    waiting: Vec<String>,
}

/// A set of any account, as the game grouped it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupedSet {
    pub id: String,
    pub account: String,
    /// The run says itself whose it is; without that, the account is only a guess from the runs around it.
    pub sure: bool,
    /// Another account of this journal played in it too, on another PC.
    pub with_another: bool,
    pub closed_at: Option<i64>,
    /// How it was closed: `after_game`, `mid_game` or `interrupted`.
    pub end: Option<String>,
    /// In the order they were played.
    pub games: Vec<GroupedGame>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupedGame {
    pub id: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

impl HistoryPage {
    pub fn rebuilding() -> HistoryPage {
        HistoryPage { rows: Vec::new(), next_before: None, banner: None, rebuilding: true, total: None }
    }
}

impl Reader {
    /// `None` when the file is missing, is not the current schema, or is not marked complete.
    #[cfg(feature = "files")]
    pub fn open(path: &std::path::Path) -> Result<Option<Reader>> {
        let Some(db) = Reader::open_whole(path)? else { return Ok(None) };
        let mut reader = Reader::on(db);
        // From here on the reader shows one account: the one that played last, until told otherwise.
        reader.scope()?;
        Ok(Some(reader))
    }

    /// The journal itself, every account's, to read; `None` as for `open`.
    #[cfg(feature = "files")]
    pub fn open_whole(path: &std::path::Path) -> Result<Option<Rc<dyn Db>>> {
        use rusqlite::{Connection, OpenFlags};
        if !path.exists() {
            return Ok(None);
        }
        let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
            return Ok(None);
        };
        // A file that is not a database fails here; the caller rebuilds it.
        if conn.busy_timeout(std::time::Duration::from_millis(2000)).is_err() || !is_current(&conn) {
            return Ok(None);
        }
        conn.pragma_update(None, "cache_size", -crate::PAGE_CACHE_KIB)?;
        Ok(Some(Rc::new(conn)))
    }

    /// Reads the journal in a database that is already open, which holds one account; `None` when it holds no journal of
    /// this version.
    pub fn over(db: Rc<dyn Db>) -> Option<Reader> {
        is_current(&*db).then(|| Reader::on(db))
    }

    fn on(conn: Rc<dyn Db>) -> Reader {
        Reader { conn, scoped: false, roster: Roster::bundled(), bad_rows: Cell::new(0), lang: Lang::En, waiting: Vec::new() }
    }

    pub fn use_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    /// Shows "…" for these players while the journal has no name of theirs.
    pub fn wait_for_names(&mut self, players: Vec<String>) {
        self.waiting = players;
    }

    /// Stored names as a page shows them.
    pub(super) fn as_shown(&self, mut names: Names) -> Names {
        for name in names.values_mut() {
            name.truncate(untagged(name).len());
        }
        for player in &self.waiting {
            names.entry(player.clone()).or_insert_with(|| "…".into());
        }
        names
    }

    /// Every set with a game the log showed, and those games, whichever account the reader is on, the newest first. A merged
    /// set is the sets the game logged (`merges::as_logged`): this is what a PC reports.
    pub fn grouped_sets(&self) -> Result<Vec<GroupedSet>> {
        let mut stmt = self.conn.prepare(&format!(
            "WITH {SURE_RUNS}, \
               here(id) AS MATERIALIZED (SELECT DISTINCT account FROM main.sets WHERE account <> '') \
             SELECT s.series_id, s.account, s.run IN (SELECT run FROM sure), s.closed_at, s.end, g.game_id, g.started_at, g.ended_at, \
               EXISTS(SELECT 1 FROM here WHERE id <> s.account AND g.self_id IS NOT NULL AND instr(g.record, id)) \
             FROM main.sets s JOIN main.games g ON g.series_id = s.series_id WHERE g.past = 0 \
             ORDER BY s.started_at DESC, s.series_id, g.idx"
        ))?;
        let rows = stmt.query_map([], |r| {
            let game = GroupedGame { id: r.get(5)?, started_at: r.get(6)?, ended_at: r.get(7)? };
            let (closed_at, end, with_another) = (r.get(3)?, r.get(4)?, r.get(8)?);
            let set = GroupedSet { id: r.get(0)?, account: r.get(1)?, sure: r.get(2)?, with_another, closed_at, end, games: vec![] };
            Ok((set, game))
        })?;
        let mut sets: Vec<GroupedSet> = Vec::new();
        for row in rows {
            let (set, game) = row?;
            let with_another = set.with_another;
            if sets.last().is_none_or(|last| last.id != set.id) {
                sets.push(set);
            }
            let set = sets.last_mut().expect("just pushed");
            set.with_another |= with_another;
            set.games.push(game);
        }
        crate::merges::as_logged(&*self.conn, sets)
    }

    /// Every training game that is surely `account`'s, whichever account the reader is on, the oldest first. A run that does
    /// not say whose it is counts only in a journal of one account.
    pub fn training_of(&self, account: &str) -> Result<Vec<LabRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "WITH {SURE_RUNS} SELECT {} FROM main.lab_games \
             WHERE account = ?1 AND (run IN (SELECT run FROM sure) \
               OR (SELECT count(DISTINCT account) FROM main.runs WHERE account <> '') = 1) ORDER BY started_at, game_id",
            LabRow::COLUMNS
        ))?;
        let rows = stmt.query_map([account], LabRow::read)?;
        rows.collect()
    }

    /// How many stored values were unreadable so far (a game record, picks or summary state that
    /// did not parse). Each one costs a tile, never the page; the caller can log the count.
    pub fn bad_rows(&self) -> u32 {
        self.bad_rows.get()
    }

    /// Sets that started before `before` (None: from the newest) and pass `filter`, newest first,
    /// at most `limit`. A page runs past `limit` while the next matching set starts at the same
    /// time as the last one, so sets that tie are never split across two pages.
    pub fn history_page(&self, before: Option<i64>, limit: u32, now: LogTime, filter: &HistoryFilter) -> Result<HistoryPage> {
        let (f, filter) = (self.bind(filter)?, filter_sql());
        let row = |r: &Row| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, bool>(2)?));
        let mut stmt = self.conn.prepare(&format!(
            "SELECT series_id, started_at, closed_at IS NOT NULL FROM sets \
             WHERE (?6 IS NULL OR started_at < ?6) AND {filter} ORDER BY started_at DESC, series_id LIMIT ?7"
        ))?;
        let mut found = stmt
            .query_map(
                params![f.opp, f.result, f.lobby, f.champ, f.mine, before, limit],
                row,
            )?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut more = false;
        if let Some((last_id, last_at, _)) = found.last().cloned() {
            let mut ties = self.conn.prepare(&format!(
                "SELECT series_id, started_at, closed_at IS NOT NULL FROM sets \
                 WHERE started_at = ?6 AND series_id > ?7 AND {filter} ORDER BY series_id"
            ))?;
            let rest = ties
                .query_map(
                    params![f.opp, f.result, f.lobby, f.champ, f.mine, last_at, last_id],
                    row,
                )?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            found.extend(rest);
            more = self.conn.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM sets WHERE started_at < ?6 AND {filter})"),
                params![f.opp, f.result, f.lobby, f.champ, f.mine, last_at],
                |r| r.get(0),
            )?;
        }
        let found = &found[..];

        let sets = self.facts(found)?;
        let names = self.names_of(&sets)?;
        let rows: Vec<_> = sets.iter().map(|s| history_row(s, &names, &self.roster, self.lang)).collect();
        let next_before = if more { rows.last().map(|r| r.started_at_ms) } else { None };
        let total = if before.is_none() { Some(self.total(&f)?) } else { None };
        Ok(HistoryPage { rows, next_before, banner: self.banner(now)?, rebuilding: false, total })
    }

    /// Of every set `f` leaves without its result, so that Wins and Losses never change it.
    fn total(&self, f: &Bound) -> Result<SetTotal> {
        let any: Option<&str> = None;
        self.conn.query_row(&format!("SELECT {TOTAL} FROM sets WHERE {}", filter_sql()), params![f.opp, any, f.lobby, f.champ, f.mine], total_of)
    }

    /// The filter's values. The opponent's text is matched here, not in SQL: as plain text (no
    /// pattern characters), and case-insensitive for every letter, which SQLite's `LIKE` is only
    /// for ASCII. The names table holds one row per player ever met, so it is read whole.
    fn bind(&self, filter: &HistoryFilter) -> Result<Bound> {
        let opp = match (given(&filter.opponent_id), given(&filter.opponent)) {
            (Some(id), _) => {
                Some(serde_json::to_string(&[id.to_lowercase()]).map_err(|e| StoreError::Other(e.to_string()))?)
            }
            (None, None) => None,
            (None, Some(text)) => {
                let needle = untagged(&text).to_lowercase();
                let mut stmt = self.conn.prepare("SELECT puuid, name FROM names")?;
                let mut ids = Vec::new();
                stmt.for_each([], |row| {
                    let name: String = row.get(1)?;
                    if untagged(&name).to_lowercase().contains(&needle) {
                        ids.push(row.get::<_, String>(0)?.to_lowercase());
                    }
                    Ok(())
                })?;
                Some(serde_json::to_string(&ids).map_err(|e| StoreError::Other(e.to_string()))?)
            }
        };
        let result = filter.result.map(|r| match r {
            ResultFilter::Win => "win",
            ResultFilter::Loss => "loss",
        });
        Ok(Bound { opp, result, lobby: given(&filter.lobby), champ: given(&filter.character), mine: filter.mine })
    }

    /// For the account the reader is on: its name, since when the app tracks it (its first set),
    /// how many sets it has; and the roster.
    pub fn shell_facts(&self) -> Result<ShellFacts> {
        let (sets, since_ms): (i64, Option<i64>) =
            self.conn.query_row("SELECT count(*), min(started_at) FROM sets", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let player = self.account_name(&self.account()?)?;
        let roster = self.roster.champions().into_iter().map(|(slug, name)| Face { slug, name }).collect();
        let series = self.series()?;
        let all = format!(
            "SELECT json_array(series_id, bracket_set, {}) FROM set_tourney JOIN sets USING (series_id) ORDER BY bracket_set",
            TourneyRow::COLUMNS
        );
        let all: Vec<String> = self.conn.rows(&all, params![], |r| r.get(0))?;
        let marks = if all.is_empty() { 0 } else { hash_of(&all) };
        Ok(ShellFacts { player, since_ms, sets: u32::try_from(sets).unwrap_or(u32::MAX), roster, series, marks })
    }

    /// How many games of this account only its web account had.
    pub fn past_games(&self) -> Result<u32> {
        self.conn.query_row("SELECT count(*) FROM games JOIN sets USING (series_id) WHERE past = 1", [], |r| r.get(0))
    }

    /// The series played, the newest first, each by the name most of its tournaments carry; the newest one's in a tie.
    pub(super) fn series(&self) -> Result<Vec<SeriesName>> {
        // Of a group, SQLite takes the other columns from the row that has the max.
        let named = "WITH votes AS (SELECT series_key, series_name, max(at) AS at FROM set_tourney JOIN sets USING (series_id) \
                 GROUP BY series_key, coalesce(tourney_id, tourney)), \
               names AS (SELECT series_key, series_name, count(*) AS n, max(at) AS at FROM votes GROUP BY series_key, series_name) \
             SELECT series_key, series_name FROM (SELECT series_key, series_name, max(at) OVER (PARTITION BY series_key) AS last, \
               row_number() OVER (PARTITION BY series_key ORDER BY n DESC, at DESC, series_name) AS place FROM names) \
             WHERE place = 1 ORDER BY last DESC, series_key";
        self.conn.rows(named, params![], |r| Ok(SeriesName { key: r.get(0)?, name: r.get(1)? }))
    }

    /// What a `series:` mode is called.
    pub(super) fn series_name(&self, mode: &str) -> Result<Option<String>> {
        Ok(self.series()?.into_iter().find(|s| mode.strip_prefix("series:") == Some(&s.key)).map(|s| s.name))
    }

    fn set_detail_here(&self, series_id: &str) -> Result<Option<SetDetail>> {
        let found: Option<(String, i64, bool)> = self
            .conn
            .query_row(
                "SELECT series_id, started_at, closed_at IS NOT NULL FROM sets WHERE series_id = ?1",
                [series_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some(found) = found else { return Ok(None) };
        let sets = self.facts(&[found])?;
        let names = self.names_of(&sets)?;
        let Some(detail) = sets.first().map(|s| set_detail(s, &names, &self.roster, self.lang)) else { return Ok(None) };
        let offer = |after: bool| -> Result<Option<MergeOffer>> {
            let near = crate::merges::neighbour(&*self.conn, series_id, after)?;
            Ok(near.map(|(series_id, wins, losses)| MergeOffer { series_id, score: (wins, losses) }))
        };
        let played_as = crate::merges::played_as(&*self.conn, series_id)?;
        Ok(Some(SetDetail { merge_before: offer(false)?, merge_after: offer(true)?, played_as, ..detail }))
    }

    /// One set, whatever account the reader is on: a set is opened under its own account, and the
    /// detail says which that is. The reader stays on the account it was on.
    pub fn set_detail(&self, series_id: &str) -> Result<Option<SetDetail>> {
        let Some(account) = self.account_of_set(series_id)? else { return Ok(None) };
        let on = self.account()?;
        self.use_account(&account)?;
        let detail = self.set_detail_here(series_id);
        self.use_account(&on)?;
        Ok(detail?.map(|d| SetDetail { account, ..d }))
    }

    pub(super) fn facts(&self, found: &[(String, i64, bool)]) -> Result<Vec<SetFacts>> {
        let mut sets = self.unmarked_facts(found)?;
        let mut marks: HashMap<String, Vec<SetTourney>> = HashMap::new();
        let ids = serde_json::to_string(&found.iter().map(|f| &f.0).collect::<Vec<_>>())?;
        let mut stmt = self.conn.prepare(
            "SELECT m.series_id, m.bracket_set, m.tourney, m.series_name, m.series_key, m.round, m.url, \
               CASE WHEN (SELECT count(DISTINCT o.event_id) FROM set_tourney o JOIN sets os USING (series_id) \
                          WHERE coalesce(o.tourney_id, o.tourney) = coalesce(m.tourney_id, m.tourney) AND os.account = s.account) >= 2 THEN m.event END \
             FROM set_tourney m JOIN sets s USING (series_id) \
             WHERE m.series_id IN (SELECT value FROM json_each(?1)) ORDER BY m.at, m.bracket_set",
        )?;
        stmt.for_each([ids], |r| {
            let mark = SetTourney {
                bracket_set: r.get(1)?,
                name: r.get(2)?,
                series: r.get(3)?,
                series_key: r.get(4)?,
                round: r.get(5)?,
                url: r.get(6)?,
                event: r.get(7)?,
            };
            marks.entry(r.get(0)?).or_default().push(mark);
            Ok(())
        })?;
        for set in &mut sets {
            set.tourneys = marks.remove(&set.series_id).unwrap_or_default();
        }
        Ok(sets)
    }

    /// What anyone may see of a set: nothing here says it was a bracket set.
    pub(super) fn unmarked_facts(&self, found: &[(String, i64, bool)]) -> Result<Vec<SetFacts>> {
        let ids = serde_json::to_string(&found.iter().map(|f| &f.0).collect::<Vec<_>>())?;
        let mut stmt = self.conn.prepare(
            "SELECT series_id, summary, ended_at IS NOT NULL, swap, picks, record FROM games \
             WHERE series_id IN (SELECT value FROM json_each(?1)) ORDER BY series_id, idx, started_at",
        )?;
        let mut games: HashMap<String, Vec<GameFacts>> = HashMap::new();
        stmt.for_each([ids], |row| {
            let series: String = row.get(0)?;
            let state: String = row.get(1)?;
            let picks: String = row.get(4)?;
            let record: Option<String> = row.get(5)?;
            // One bad stored value costs that game its stats, never the whole page.
            let mut bad = 0;
            let mut state = SummaryState::parse(&state).unwrap_or_else(|_| {
                bad += 1;
                SummaryState::Unreadable
            });
            let picks = serde_json::from_str::<Picks>(&picks).unwrap_or_else(|_| {
                bad += 1;
                Picks::default()
            });
            let record = record.and_then(|json| match serde_json::from_str::<GameRecord>(&json) {
                Ok(record) => Some(record),
                Err(_) => {
                    bad += 1;
                    state = SummaryState::Unreadable;
                    None
                }
            });
            self.bad_rows.set(self.bad_rows.get().saturating_add(bad));
            let games = games.entry(series).or_default();
            games.push(GameFacts {
                // Its place among the games there are: one that never started leaves a gap in the stored numbers.
                idx: games.len() as u32 + 1,
                state,
                ended: row.get(2)?,
                swap: row.get(3)?,
                picks,
                record,
            });
            Ok(())
        })?;
        Ok(found
            .iter()
            .map(|(series_id, started_at_ms, closed)| SetFacts {
                series_id: series_id.clone(),
                started_at_ms: *started_at_ms,
                closed: *closed,
                games: games.remove(series_id).unwrap_or_default(),
                tourneys: Vec::new(),
            })
            .collect())
    }

    pub(super) fn names_of(&self, sets: &[SetFacts]) -> Result<Names> {
        let mut ids: Vec<&str> = sets
            .iter()
            .flat_map(|s| &s.games)
            .filter_map(|g| g.record.as_ref())
            .flat_map(|r| r.me.players.iter().chain(&r.them.players))
            .map(|p| p.puuid.as_str())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let ids = serde_json::to_string(&ids).map_err(|e| StoreError::Other(e.to_string()))?;
        let mut stmt = self
            .conn
            .prepare("SELECT puuid, name FROM names WHERE puuid IN (SELECT value FROM json_each(?1))")?;
        let names = stmt
            .query_map([ids], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<std::result::Result<Names, _>>()?;
        Ok(self.as_shown(names))
    }

    /// The face of a kept champion key: a roster slug, or `id:<hex>` for a champion the roster does
    /// not know (a plain face, never merged with a known one).
    pub(super) fn face_of_key(&self, key: &str) -> Face {
        self.roster
            .champions()
            .into_iter()
            .find(|(slug, _)| slug == key)
            .map_or_else(|| super::build::face(&journal_core::roster::Named::Unknown(unknown_guid()), self.lang), |(slug, name)| Face { slug, name })
    }

    pub(super) fn team_faces(&self, team: &str) -> Vec<Face> {
        team.split('+').map(|k| self.face_of_key(k)).collect()
    }

    pub(super) fn fuse_name(&self, key: &str) -> String {
        self.roster.fuses().into_iter().find(|(slug, _)| slug == key).map_or_else(|| view_word(ViewWord::UnknownFuse, self.lang).to_string(), |(_, name)| name)
    }

    fn banner(&self, now: LogTime) -> Result<Option<Banner>> {
        let n: i64 = self.conn.query_row(
            "SELECT count(*) FROM anomalies WHERE class = 'tracking' AND at >= ?1",
            [now.0 - WEEK_MS],
            |r| r.get(0),
        )?;
        Ok((n > 0).then(|| Banner { text: tracking_banner(n, self.lang) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;
    use crate::feed::put_tourneys;
    use crate::testdata::{fresh, log_set, mark, play_set, private, rec, DAY};
    use crate::views::LobbyKind;

    #[test]
    fn send_whose_the_sets_of_every_account_come_with_whether_their_run_says_whose_they_are() {
        let (tmp, mut j) = fresh();
        j.put_run("r", LogTime(1), false).unwrap();
        log_set(&mut j, "s1", &["g1", "g2"], 1_000_000, true);
        let read = || Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap().grouped_sets().unwrap();
        let all = read();
        let ids = |set: &GroupedSet| set.games.iter().map(|game| game.id.clone()).collect::<Vec<_>>();
        assert_eq!((all.len(), all[0].id.as_str(), all[0].sure, all[0].end.as_deref()), (1, "s1", false, Some("after_game")));
        assert_eq!((ids(&all[0]), all[0].games[0].started_at, all[0].games[0].ended_at), (vec!["g1".into(), "g2".into()], 1_000_000, None));
        play_set(&mut j, "s2", 90_000_000, &[rec("g3", "s2", ["lux", "vi"], ["akali", "ekko"], true, 100)], false);
        let all = read();
        assert_eq!(all.iter().map(|set| (set.id.as_str(), set.sure, set.closed_at.is_some())).collect::<Vec<_>>(), [("s2", true, false), ("s1", true, true)]);
        assert!(!all.iter().any(|set| set.with_another));
        // s1 was played on another account: someone in g3.
        let someone = "UPDATE sets SET account = (SELECT puuid FROM game_opps WHERE game_id = 'g3') WHERE series_id = 's1'";
        rusqlite::Connection::open(tmp.path().join("journal.db")).unwrap().execute(someone, []).unwrap();
        assert_eq!(read().iter().map(|set| (set.id.as_str(), set.with_another)).collect::<Vec<_>>(), [("s2", true), ("s1", false)]);
    }

    /// LAB-whose: a run that does not say whose it is could be the other account's.
    #[test]
    fn lab_whose_training_whose_account_is_a_guess_counts_only_in_a_journal_of_one() {
        let (tmp, mut j) = fresh();
        j.put_run("r", LogTime(1), false).unwrap();
        j.set_run_facts("r", None, Some("ana")).unwrap();
        crate::testdata::lab(&mut j, "named", Some("lux"), None, None, 5_000, 1_000);
        j.settle_accounts().unwrap();
        let sql = |sql: &str| rusqlite::Connection::open(tmp.path().join("journal.db")).unwrap().execute_batch(sql).unwrap();
        // After it, a run that does not say: the game is Ana's only by the run before it.
        sql("INSERT INTO runs(run, opened_at, late, account) VALUES ('q', 2, 0, 'ana');
             INSERT INTO lab_games SELECT 'guess', series_id, 6000, 7000, 1000, 1000, point, assist, fuse, team, 'q', 'ana' FROM lab_games");
        let of = |account: &str| -> Vec<String> {
            let reader = Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap();
            reader.training_of(account).unwrap().into_iter().map(|row| row.id).collect()
        };
        assert_eq!(of("ana"), ["named", "guess"]);
        sql("INSERT INTO runs(run, opened_at, late, line_id, account) VALUES ('b', 3, 0, 'bo', 'bo');
             INSERT INTO lab_games SELECT 'bos', series_id, 8000, 9000, 1000, 1000, point, assist, fuse, team, 'b', 'bo' FROM lab_games WHERE game_id = 'named'");
        assert_eq!((of("ana"), of("bo")), (vec!["named".to_string()], vec!["bos".to_string()]));
    }

    /// Casual c, then private p1 (2-1), p2 (0-2) and p3 (2-0), a day apart. p1 and p2 are of two editions of `cup`, p2 and p3
    /// of `open`.
    fn four_sets() -> (tempfile::TempDir, Journal) {
        let (tmp, mut j) = fresh();
        let set = |id: &str, results: &[bool]| -> Vec<GameRecord> {
            let game = |(i, won): (usize, &bool)| rec(&format!("{id}-{i}"), id, ["lux", "vi"], ["akali", "ekko"], *won, 100);
            results.iter().enumerate().map(game).collect()
        };
        play_set(&mut j, "c", DAY, &set("c", &[true, true]), true);
        play_set(&mut j, "p1", 2 * DAY, &private(set("p1", &[true, false, true])), true);
        play_set(&mut j, "p2", 3 * DAY, &private(set("p2", &[false, false])), true);
        play_set(&mut j, "p3", 4 * DAY, &private(set("p3", &[true, true])), true);
        (tmp, j)
    }

    const P1: [&str; 3] = ["p1-0", "p1-1", "p1-2"];
    const P2: [&str; 2] = ["p2-0", "p2-1"];

    fn marks() -> Vec<crate::journal::TourneyRow> {
        vec![
            mark(11, "cup", "Cup #1", &P1, 20),
            mark(22, "cup", "Cup #2", &P2, 30),
            mark(21, "open", "Open #7", &P2, 31),
            mark(31, "open", "Open #8", &["p3-1", "p3-0"], 40),
        ]
    }

    fn over(tmp: &tempfile::TempDir) -> Reader {
        Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap()
    }

    fn page(r: &Reader, filter: serde_json::Value) -> HistoryPage {
        r.history_page(None, 10, LogTime(9 * DAY), &serde_json::from_value(filter).unwrap()).unwrap()
    }

    fn ids(r: &Reader, filter: serde_json::Value) -> Vec<String> {
        page(r, filter).rows.into_iter().map(|row| row.series_id).collect()
    }

    /// MRG-offer: Set detail of two halves offers the other half, and the merged set says how it was played.
    #[test]
    fn mrg_offer_set_detail_offers_the_other_half_and_a_merged_set_says_played_as_2_sets() {
        let (tmp, mut j) = fresh();
        let set = |id: &str, results: &[bool]| -> Vec<GameRecord> {
            let game = |(i, won): (usize, &bool)| rec(&format!("{id}-{i}"), id, ["lux", "vi"], ["akali", "ekko"], *won, 100);
            private(results.iter().enumerate().map(game).collect())
        };
        play_set(&mut j, "h1", DAY, &set("h1", &[true, false, true]), true);
        play_set(&mut j, "h2", DAY + 180_000, &set("h2", &[true, false]), true);
        let shown = |id: &str| serde_json::to_value(over(&tmp).set_detail(id).unwrap().unwrap()).unwrap();
        let offer = |id, key: &str| shown(id).get(key).cloned();
        assert_eq!(offer("h1", "mergeAfter"), Some(serde_json::json!({ "seriesId": "h2", "score": [1, 1] })), "MRG-offer: no Merge after on the 2-1");
        assert_eq!(offer("h2", "mergeBefore"), Some(serde_json::json!({ "seriesId": "h1", "score": [2, 1] })), "MRG-offer: no Merge before on the 1-1");
        assert_eq!([offer("h1", "mergeBefore"), offer("h2", "mergeAfter"), offer("h1", "playedAs")], [None, None, None]);
        let groups = vec![vec!["h1-0".into(), "h1-1".into(), "h1-2".into()], vec!["h2-0".into(), "h2-1".into()]];
        let merge = crate::merges::Choice { at: 1, kind: crate::merges::Kind::Merge, by: crate::merges::By::Hand, groups };
        crate::merges::bring(&mut j, &[merge]).unwrap();
        assert_eq!(offer("h1", "playedAs"), Some(serde_json::json!(2)), "MRG-offer: the merged set does not say Played as 2 sets");
    }

    /// ROW-event: TNS #59 played in two events, the Tuco night in one.
    #[test]
    fn row_event_the_event_shows_on_every_row_of_a_tournament_of_two_events_only() {
        let (tmp, mut j) = four_sets();
        fn in_event(row: crate::journal::TourneyRow, id: i64, name: &str) -> crate::journal::TourneyRow {
            crate::journal::TourneyRow { event: Some(name.into()), event_id: Some(id), ..row }
        }
        let marks = [
            in_event(mark(11, "tns", "TNS 2XKO #59", &P1, 20), 1, "2XKO"),
            in_event(mark(22, "tns", "TNS 2XKO #59", &P2, 30), 3, "Redemption Bracket"),
            in_event(mark(31, "tuco", "Tuco Tuesday #51", &["p3-1", "p3-0"], 40), 5, "2XKO"),
        ];
        assert!(put_tourneys(&mut j, &marks).unwrap().is_empty());
        let rows = page(&over(&tmp), serde_json::json!({})).rows;
        let events: Vec<_> = rows.iter().map(|row| (row.series_id.as_str(), row.tourneys.first().and_then(|t| t.event.as_deref()))).collect();
        assert_eq!(
            events,
            [("p3", None), ("p2", Some("Redemption Bracket")), ("p1", Some("2XKO")), ("c", None)],
            "ROW-event: the event shows where it tells nothing, or not where it does"
        );
        // Two tournaments of one name, each with one event of theirs.
        let marks = marks.map(|m| crate::journal::TourneyRow { tourney_id: Some(m.bracket_set), ..m });
        put_tourneys(&mut j, &marks).unwrap();
        let rows = page(&over(&tmp), serde_json::json!({})).rows;
        assert!(rows.iter().all(|row| row.tourneys.iter().all(|t| t.event.is_none())), "TOUR-rule: tournaments are told apart by name");
    }

    #[test]
    fn trn_kind_a_bracket_set_says_tournament_and_which() {
        let (tmp, mut j) = four_sets();
        let before = serde_json::to_string(&page(&over(&tmp), serde_json::json!({}))).unwrap();
        assert!(!before.contains("tourneys"), "nothing new without a mark");
        assert!(put_tourneys(&mut j, &marks()).unwrap().is_empty());
        let mut r = over(&tmp);
        let rows = page(&r, serde_json::json!({})).rows;
        let kinds: Vec<_> = rows.iter().map(|row| (row.lobby_kind.unwrap(), row.lobby.clone().unwrap(), row.tourneys.len())).collect();
        let one = |kind, word: &str, marks| (kind, word.to_string(), marks);
        use LobbyKind::{Casual, Tournament};
        let tournament = |marks| one(Tournament, "Tournament", marks);
        assert_eq!(kinds, [tournament(1), tournament(2), tournament(1), one(Casual, "Casual", 0)]);
        let said: Vec<_> = rows[1].tourneys.iter().map(|t| (t.bracket_set, t.name.as_str(), t.series.as_str(), t.series_key.as_str(), t.round.as_str())).collect();
        assert_eq!(said, [(22, "Cup #2", "CUP", "cup", "Losers Round 3"), (21, "Open #7", "OPEN", "open", "Losers Round 3")]);
        let set = r.set_detail("p2").unwrap().unwrap();
        assert_eq!(set.tourneys, rows[1].tourneys);
        let board = set.boards[0].as_ref().unwrap();
        assert_eq!((board.lobby_kind, board.meta.as_str()), (Some(Tournament), "Tournament · 2 games"));
        r.use_lang(Lang::Es);
        assert_eq!(page(&r, serde_json::json!({})).rows[0].lobby.as_deref(), Some("Torneo"));
        assert!(put_tourneys(&mut j, &[]).unwrap().is_empty());
        assert_eq!(serde_json::to_string(&page(&over(&tmp), serde_json::json!({}))).unwrap(), before, "the mark gone, private again");
    }

    #[test]
    fn trn_filter_each_mode_and_with_the_other_filters() {
        let (tmp, mut j) = four_sets();
        let mode = |mode: &str| serde_json::json!({ "lobby": mode });
        let all = || serde_json::json!({});
        let r = over(&tmp);
        assert_eq!(ids(&r, mode("private")), ["p3", "p2", "p1"]);
        assert_eq!(ids(&r, mode("tournament")), Vec::<String>::new());
        put_tourneys(&mut j, &marks()[..3]).unwrap();
        assert_eq!(ids(&r, all()), ["p3", "p2", "p1", "c"]);
        assert_eq!(ids(&r, mode("casual")), ["c"]);
        assert_eq!(ids(&r, mode("private")), ["p3"], "without bracket sets");
        assert_eq!(ids(&r, mode("tournament")), ["p2", "p1"], "a set with two marks once");
        assert_eq!(ids(&r, mode("series:cup")), ["p2", "p1"]);
        assert_eq!(ids(&r, mode("series:open")), ["p2"]);
        for none in ["series:", "series:cup' OR '1'='1", "cup", "series:CUP"] {
            assert_eq!(ids(&r, mode(none)), Vec::<String>::new(), "{none}");
        }
        let with = |more: serde_json::Value| {
            let mut filter = mode("series:cup");
            filter.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            ids(&r, filter)
        };
        assert_eq!(with(serde_json::json!({ "result": "loss" })), ["p2"]);
        assert_eq!(with(serde_json::json!({ "opponentId": "opp1", "result": "win" })), ["p1"]);
        assert_eq!(with(serde_json::json!({ "opponentId": "opp2" })), Vec::<String>::new());
        assert_eq!(with(serde_json::json!({ "character": "lux", "mine": true })).len(), 2);
        let small = r.history_page(None, 1, LogTime(9 * DAY), &HistoryFilter { lobby: Some("tournament".into()), ..Default::default() }).unwrap();
        assert_eq!((small.rows.len(), small.next_before.is_some()), (1, true));
        assert!(page(&r, mode("series:open")).next_before.is_none());
    }

    /// TOUR-list: the name most of a series' tournaments carry, one vote each, and the newest one's in a tie.
    #[test]
    fn tour_list_the_shell_names_each_series_as_most_of_its_editions() {
        let (tmp, mut j) = four_sets();
        let r = over(&tmp);
        assert!(serde_json::to_value(r.shell_facts().unwrap()).unwrap().get("series").is_none());
        let mut named = |cup: [(&str, &str); 3]| -> Vec<(String, String)> {
            let row = |id, (tourney, name): (&str, &str), games: &[&str], at| crate::journal::TourneyRow { series_name: name.into(), ..mark(id, "cup", tourney, games, at) };
            let marks = [row(11, cup[0], &P1, 20), row(22, cup[1], &P2, 30), row(32, cup[2], &["p3-0", "p3-1"], 40), mark(33, "open", "Open #7", &P1, 50)];
            put_tourneys(&mut j, &marks).unwrap();
            assert_eq!(r.series_name("series:cup").unwrap(), r.shell_facts().unwrap().series.into_iter().find(|s| s.key == "cup").map(|s| s.name));
            r.shell_facts().unwrap().series.into_iter().map(|s| (s.key, s.name)).collect()
        };
        let cup_is = |name: &str| [("open".to_string(), "OPEN".to_string()), ("cup".to_string(), name.to_string())];
        assert_eq!(named([("Cup #1", "CUP"), ("Cup #2", "CUP"), ("Cup #3", "The Last Cup")]), cup_is("CUP"), "TOUR-list: most editions are not heard");
        assert_eq!(named([("Cup #1", "CUP"), ("Cup #1", "CUP"), ("Cup #3", "The Last Cup")]), cup_is("The Last Cup"), "TOUR-list: a tie does not go to the newest, or a tournament votes twice");
    }

    fn total(sets: u32, sets_won_lost: (u32, u32), games_won_lost: (u32, u32)) -> SetTotal {
        SetTotal { sets, won: sets_won_lost.0, lost: sets_won_lost.1, games_won: games_won_lost.0, games_lost: games_won_lost.1 }
    }

    /// TOUR-line: the box's record. A tied set and an open one are sets, and neither won nor lost.
    #[test]
    fn tour_line_the_total_counts_the_sets_of_the_mode_the_opponent_and_the_character_and_never_the_result() {
        let (tmp, mut j) = fresh();
        let mut put = |id: &str, day: i64, mine: [&str; 2], opp: &str, results: &[bool], closed: bool| {
            let mut records: Vec<GameRecord> =
                results.iter().enumerate().map(|(i, won)| rec(&format!("{id}-{i}"), id, mine, ["akali", "ekko"], *won, 100)).collect();
            records.iter_mut().for_each(|r| r.them.players[0].puuid = opp.into());
            play_set(&mut j, id, day * DAY, &private(records), closed);
        };
        put("won", 1, ["lux", "vi"], "ana", &[true, false, true], true);
        put("lost", 2, ["lux", "vi"], "bo", &[false, false], true);
        put("tied", 3, ["sett", "vi"], "bo", &[true, false], true);
        put("open", 4, ["lux", "vi"], "bo", &[true], false);
        put("other", 5, ["lux", "vi"], "bo", &[true, true], true);
        let marks = [
            mark(1, "cup", "Cup #1", &["won-0", "won-1", "won-2"], 1),
            mark(2, "cup", "Cup #1", &["lost-0", "lost-1"], 2),
            mark(3, "cup", "Cup #2", &["tied-0", "tied-1"], 3),
            mark(4, "cup", "Cup #2", &["open-0"], 4),
            mark(5, "open", "Open #1", &["other-0", "other-1"], 5),
        ];
        assert!(put_tourneys(&mut j, &marks).unwrap().is_empty());
        let r = over(&tmp);
        let of = |filter: serde_json::Value| page(&r, filter).total.unwrap();
        let cup = |more: serde_json::Value| {
            let mut filter = serde_json::json!({ "lobby": "series:cup" });
            filter.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            filter
        };
        assert_eq!(of(cup(serde_json::json!({}))), total(4, (1, 1), (4, 4)), "TOUR-line: the series");
        assert_eq!(of(serde_json::json!({ "lobby": "tournament" })), total(5, (2, 1), (6, 4)), "TOUR-line: all tournaments");
        assert_eq!(of(cup(serde_json::json!({ "opponentId": "bo" }))), total(3, (0, 1), (2, 3)), "TOUR-line: an opponent");
        assert_eq!(of(cup(serde_json::json!({ "character": "lux", "mine": true }))), total(3, (1, 1), (3, 3)), "TOUR-line: a character");
        assert_eq!(of(cup(serde_json::json!({ "character": "lux", "mine": true, "opponentId": "bo" }))), total(2, (0, 1), (1, 2)), "TOUR-line: both");
        for result in ["win", "loss"] {
            let filtered = page(&r, cup(serde_json::json!({ "result": result })));
            assert_eq!((filtered.rows.len(), filtered.total), (1, Some(total(4, (1, 1), (4, 4)))), "TOUR-line: {result} changed the total");
        }
        assert_eq!(of(serde_json::json!({ "lobby": "series:none" })), SetTotal::default(), "TOUR-line: nothing left");
        let sent = serde_json::to_value(of(cup(serde_json::json!({})))).unwrap();
        assert_eq!(sent, serde_json::json!({ "sets": 4, "won": 1, "lost": 1, "gamesWon": 4, "gamesLost": 4 }));
    }

    /// TOUR-all: the number beside All, on the first page only.
    #[test]
    fn tour_all_every_filter_but_the_result_changes_the_count_which_comes_with_the_first_page_only() {
        let (tmp, mut j) = four_sets();
        put_tourneys(&mut j, &marks()[..3]).unwrap();
        let r = over(&tmp);
        let sets = |filter: serde_json::Value| page(&r, filter).total.unwrap().sets;
        assert_eq!(sets(serde_json::json!({})), 4, "TOUR-all: no filter");
        assert_eq!(sets(serde_json::json!({ "result": "loss" })), 4, "TOUR-all: the result counted");
        assert_eq!(["casual", "private", "tournament", "series:open"].map(|mode| sets(serde_json::json!({ "lobby": mode }))), [1, 1, 2, 1], "TOUR-all: a mode");
        assert_eq!(sets(serde_json::json!({ "opponentId": "nobody" })), 0, "TOUR-all: an opponent");
        let next = |before| r.history_page(before, 1, LogTime(9 * DAY), &HistoryFilter::default()).unwrap();
        let first = next(None);
        assert_eq!((first.total.map(|t| t.sets), next(first.next_before).total), (Some(4), None), "TOUR-all: not the whole list, or on a later page too");
        assert_eq!(HistoryPage::rebuilding().total, None);
    }

    #[test]
    fn wsg_live_the_number_moves_with_the_marks_and_with_nothing_else() {
        let (tmp, mut j) = four_sets();
        let r = over(&tmp);
        let number = || r.shell_facts().unwrap().marks;
        assert_eq!(number(), 0);
        put_tourneys(&mut j, &marks()).unwrap();
        let first = number();
        play_set(&mut j, "c2", 5 * DAY, &[rec("c2-0", "c2", ["lux", "vi"], ["akali", "ekko"], true, 100)], false);
        assert_eq!(number(), first, "a game was played");
        let mut other = marks();
        other[0].round = "Grand Final".into();
        put_tourneys(&mut j, &other).unwrap();
        assert!(![0, first].contains(&number()));
        put_tourneys(&mut j, &[]).unwrap();
        assert_eq!(number(), 0);
    }

    #[test]
    fn tour_stamp_each_new_value_alone_changes_the_journal_and_the_number() {
        use crate::journal::TourneyRow;
        let (tmp, mut j) = four_sets();
        let r = over(&tmp);
        let was = mark(11, "cup", "Cup #1", &P1, 20);
        put_tourneys(&mut j, std::slice::from_ref(&was)).unwrap();
        let first = r.shell_facts().unwrap().marks;
        let now = [
            ("event_id", TourneyRow { event_id: Some(1), ..was.clone() }),
            ("tourney_id", TourneyRow { tourney_id: Some(1), ..was.clone() }),
            ("placement", TourneyRow { placement: Some(1), ..was.clone() }),
            ("entrants", TourneyRow { entrants: Some(1), ..was.clone() }),
            ("place_final", TourneyRow { place_final: Some(false), ..was.clone() }),
            ("icon", TourneyRow { icon: Some("https://images.start.gg/a.png".into()), ..was.clone() }),
        ];
        for (what, mark) in now {
            let mark = [mark];
            put_tourneys(&mut j, std::slice::from_ref(&was)).unwrap();
            assert!(!crate::feed::has_tourneys(&j, &mark).unwrap(), "TOUR-stamp: a new {what} alone would not be written");
            put_tourneys(&mut j, &mark).unwrap();
            assert!(crate::feed::has_tourneys(&j, &mark).unwrap(), "TOUR-stamp: the {what} was not written");
            assert_ne!(r.shell_facts().unwrap().marks, first, "TOUR-stamp: an open screen is not told of a new {what}");
        }
    }

    #[test]
    fn wsg_live_the_series_are_of_the_account_read() {
        let (tmp, mut j) = four_sets();
        put_tourneys(&mut j, &marks()).unwrap();
        let sql = |sql: &str| rusqlite::Connection::open(tmp.path().join("journal.db")).unwrap().execute_batch(sql).unwrap();
        sql("UPDATE sets SET account = 'bo'; UPDATE games SET account = 'bo';
             UPDATE sets SET account = 'ana' WHERE series_id = 'p1'; UPDATE games SET account = 'ana' WHERE series_id = 'p1'");
        let of = |account: &str, mode: &str| {
            let r = over(&tmp);
            r.use_account(account).unwrap();
            let shell = r.shell_facts().unwrap();
            (shell.series.into_iter().map(|s| s.key).collect::<Vec<_>>(), shell.marks, r.series_name(mode).unwrap())
        };
        let (ana, bo) = (of("ana", "series:open"), of("bo", "series:open"));
        assert_eq!((ana.0, ana.2), (vec!["cup".to_string()], None));
        assert_eq!((bo.0, bo.2), (vec!["open".to_string(), "cup".to_string()], Some("OPEN".to_string())));
        assert!(ana.1 != bo.1);
    }

    #[test]
    fn sgg_again_a_mark_goes_only_to_the_set_with_exactly_its_games() {
        let (tmp, mut j) = four_sets();
        let homes = |j: &mut Journal, games: &[&str]| -> (Vec<i64>, Vec<String>) {
            let homeless = put_tourneys(j, &[mark(11, "cup", "Cup #1", games, 20)]).unwrap();
            (homeless, ids(&over(&tmp), serde_json::json!({ "lobby": "tournament" })))
        };
        assert_eq!(homes(&mut j, &["p1-2", "p1-0", "p1-1"]), (vec![], vec!["p1".into()]));
        let nowhere = (vec![11], vec![]);
        assert_eq!(homes(&mut j, &["p1-0", "p1-1"]), nowhere, "the set has one more");
        assert_eq!(homes(&mut j, &["p1-0", "p1-1", "p1-2", "gone"]), nowhere, "the set has one less");
        assert_eq!(homes(&mut j, &["p1-0", "p1-1", "p1-2", "p2-0", "p2-1"]), nowhere, "two sets have them");
        assert_eq!(homes(&mut j, &[]), nowhere);
    }

    #[test]
    fn a_reader_has_a_bounded_page_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("journal.db");
        drop(Journal::create(&path).unwrap());
        let reader = Reader::open(&path).unwrap().unwrap();
        let cache: i64 = reader.conn.query_row("PRAGMA cache_size", [], |r| r.get(0)).unwrap();
        assert_eq!(cache, -crate::PAGE_CACHE_KIB);
    }
}
