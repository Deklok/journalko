//! Reads the views out of `journal.db`: sets and their games in, history rows and set details out.
//! The connection is read-only, so the reader can never stop the app from writing.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use journal_core::ids::LogTime;
use journal_core::machine::series::Picks;
use journal_core::roster::Roster;
use journal_core::summary::GameRecord;
use rusqlite::{named_params, Connection, OpenFlags, OptionalExtension};

use super::{
    history_row, set_detail, Banner, Face, GameFacts, HistoryFilter, HistoryPage, Names, ResultFilter, SetDetail, SetFacts,
    ShellFacts,
};
use super::words::{tracking_banner, view_word, Lang, ViewWord};
use crate::journal::{SummaryState, SCHEMA_VERSION};
use crate::{Result, StoreError};

const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Any id: `face` shows every unknown champion the same way.
fn unknown_guid() -> journal_core::ids::Guid {
    journal_core::ids::Guid::parse("00000000000000000000000000000000").expect("a fixed valid id")
}

/// The filter, as `WHERE` clauses on `sets`. Every clause is off while its parameter is NULL, so
/// the three page queries carry the same text and bind the same four names.
const FILTER: &str = "\
    (:opp IS NULL OR EXISTS(SELECT 1 FROM set_tags t WHERE t.series_id = sets.series_id AND t.kind = 'opp' \
        AND t.value IN (SELECT value FROM json_each(:opp)))) \
    AND (:result IS NULL OR (closed_at IS NOT NULL AND ((:result = 'win' AND wins > losses) \
        OR (:result = 'loss' AND losses > wins)))) \
    AND (:lobby IS NULL OR lobby = :lobby) \
    AND (:champ IS NULL OR EXISTS(SELECT 1 FROM set_tags t WHERE t.series_id = sets.series_id \
        AND t.kind = (CASE WHEN :mine THEN 'mine' ELSE 'champ' END) AND t.value = :champ))";

/// A filter's values, ready to bind. `opp` is a JSON list of the player ids whose name matches.
struct Bound {
    opp: Option<String>,
    result: Option<&'static str>,
    lobby: Option<String>,
    champ: Option<String>,
    mine: bool,
}

/// A text field that is blank counts as not set.
fn given(text: &Option<String>) -> Option<String> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

pub struct Reader {
    pub(super) conn: Connection,
    pub(super) roster: Roster,
    /// Stored values that could not be read and were shown as unreadable or empty instead.
    bad_rows: Cell<u32>,
    /// What the views are worded in; English until told otherwise.
    pub(super) lang: Lang,
}

impl HistoryPage {
    /// What the screen shows while the journal is being rebuilt.
    pub fn rebuilding() -> HistoryPage {
        HistoryPage { rows: Vec::new(), next_before: None, banner: None, rebuilding: true }
    }
}

impl Reader {
    /// `None` when the file is missing, is not the current schema, or is not marked complete.
    pub fn open(path: &Path) -> Result<Option<Reader>> {
        if !path.exists() {
            return Ok(None);
        }
        let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
            return Ok(None);
        };
        let version = conn
            .busy_timeout(Duration::from_millis(2000))
            .and_then(|()| {
                conn.query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |r| r.get::<_, String>(0))
                    .optional()
            })
            // A file that is not a database fails here; the caller rebuilds it.
            .unwrap_or(None);
        if version.as_deref() != Some(SCHEMA_VERSION.to_string().as_str()) {
            return Ok(None);
        }
        conn.pragma_update(None, "cache_size", -crate::PAGE_CACHE_KIB)?;
        let reader = Reader { conn, roster: Roster::bundled(), bad_rows: Cell::new(0), lang: Lang::En };
        // From here on the reader shows one account: the one that played last, until told otherwise.
        reader.scope()?;
        Ok(Some(reader))
    }

    /// Words every view from here on in `lang`.
    pub fn use_lang(&mut self, lang: Lang) {
        self.lang = lang;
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
        let f = self.bind(filter)?;
        let row = |r: &rusqlite::Row| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, bool>(2)?));
        let mut stmt = self.conn.prepare(&format!(
            "SELECT series_id, started_at, closed_at IS NOT NULL FROM sets \
             WHERE (:before IS NULL OR started_at < :before) AND {FILTER} ORDER BY started_at DESC, series_id LIMIT :limit"
        ))?;
        let mut found = stmt
            .query_map(
                named_params! {":before": before, ":limit": i64::from(limit), ":opp": f.opp, ":result": f.result, ":lobby": f.lobby, ":champ": f.champ, ":mine": f.mine},
                row,
            )?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut more = false;
        if let Some((last_id, last_at, _)) = found.last().cloned() {
            let mut ties = self.conn.prepare(&format!(
                "SELECT series_id, started_at, closed_at IS NOT NULL FROM sets \
                 WHERE started_at = :at AND series_id > :id AND {FILTER} ORDER BY series_id"
            ))?;
            let rest = ties
                .query_map(
                    named_params! {":at": last_at, ":id": last_id, ":opp": f.opp, ":result": f.result, ":lobby": f.lobby, ":champ": f.champ, ":mine": f.mine},
                    row,
                )?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            found.extend(rest);
            more = self.conn.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM sets WHERE started_at < :at AND {FILTER})"),
                named_params! {":at": last_at, ":opp": f.opp, ":result": f.result, ":lobby": f.lobby, ":champ": f.champ, ":mine": f.mine},
                |r| r.get(0),
            )?;
        }
        let found = &found[..];

        let sets = self.facts(found)?;
        let names = self.names_of(&sets)?;
        let rows: Vec<_> = sets.iter().map(|s| history_row(s, &names, &self.roster, self.lang)).collect();
        let next_before = if more { rows.last().map(|r| r.started_at_ms) } else { None };
        Ok(HistoryPage { rows, next_before, banner: self.banner(now)?, rebuilding: false })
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
                let needle = text.to_lowercase();
                let mut stmt = self.conn.prepare_cached("SELECT puuid, name FROM names")?;
                let mut ids = Vec::new();
                let mut rows = stmt.query([])?;
                while let Some(row) = rows.next()? {
                    let name: String = row.get(1)?;
                    if name.to_lowercase().contains(&needle) {
                        ids.push(row.get::<_, String>(0)?.to_lowercase());
                    }
                }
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
        Ok(ShellFacts { player, since_ms, sets: u32::try_from(sets).unwrap_or(u32::MAX), roster })
    }

    /// A set of the account the reader is on.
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
        Ok(sets.first().map(|s| set_detail(s, &names, &self.roster, self.lang)))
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

    /// The games of all `found` sets in one query.
    pub(super) fn facts(&self, found: &[(String, i64, bool)]) -> Result<Vec<SetFacts>> {
        let ids = serde_json::to_string(&found.iter().map(|f| &f.0).collect::<Vec<_>>())
            .map_err(|e| StoreError::Other(e.to_string()))?;
        let mut stmt = self.conn.prepare(
            "SELECT series_id, idx, summary, ended_at IS NOT NULL, swap, picks, record FROM games \
             WHERE series_id IN (SELECT value FROM json_each(?1)) ORDER BY series_id, idx, started_at",
        )?;
        let mut games: HashMap<String, Vec<GameFacts>> = HashMap::new();
        let mut rows = stmt.query([ids])?;
        while let Some(row) = rows.next()? {
            let series: String = row.get(0)?;
            let state: String = row.get(2)?;
            let picks: String = row.get(5)?;
            let record: Option<String> = row.get(6)?;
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
            games.entry(series).or_default().push(GameFacts {
                idx: row.get(1)?,
                state,
                ended: row.get(3)?,
                swap: row.get(4)?,
                picks,
                record,
            });
        }
        Ok(found
            .iter()
            .map(|(series_id, started_at_ms, closed)| SetFacts {
                series_id: series_id.clone(),
                started_at_ms: *started_at_ms,
                closed: *closed,
                games: games.remove(series_id).unwrap_or_default(),
            })
            .collect())
    }

    /// The last known name of every player in these sets' records.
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
        Ok(names)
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

    /// The two faces of a team key (`lux+thresh`), in key order.
    pub(super) fn team_faces(&self, team: &str) -> Vec<Face> {
        team.split('+').map(|k| self.face_of_key(k)).collect()
    }

    /// The display name of a kept fuse key.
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

    #[test]
    fn a_reader_has_a_bounded_page_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("journal.db");
        drop(Journal::create(&path).unwrap());
        let reader = Reader::open(&path).unwrap().unwrap();
        let cache: i64 = reader.conn.pragma_query_value(None, "cache_size", |r| r.get(0)).unwrap();
        assert_eq!(cache, -crate::PAGE_CACHE_KIB);
    }
}
