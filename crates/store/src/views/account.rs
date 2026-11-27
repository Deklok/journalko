//! One account at a time.
//!
//! A journal can hold more than one account (an account is one own player id). Every row that
//! belongs to an account carries it, and a reader shows one account. That is not left to each query:
//! when a reader opens, its connection gets a temporary view over every such table, with the same
//! name as the table, that holds only the rows of the account the reader is on. A query that says
//! `FROM sets` reads that view. So no view can show another account's rows by forgetting a filter,
//! and switching account is the same queries with another account.
//!
//! The tables themselves are still reachable as `main.<table>`; only this file reads them that way.

use journal_core::accounts::{account_label, region_tag};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use super::Reader;
use crate::Result;

/// Every table whose rows belong to one account.
const SPLIT: [&str; 16] = [
    "sets",
    "games",
    "set_summary",
    "game_champs",
    "game_versus",
    "game_special",
    "game_opps",
    "lab_games",
    "team_totals",
    "team_fuses",
    "char_totals",
    "char_special",
    "partner_totals",
    "versus_totals",
    "lab_team_totals",
    "lab_team_fuses",
];

/// One account as the picker shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRow {
    /// The own player id, lower case; empty for a journal that has no clue yet whose it is.
    pub id: String,
    /// What to call it: its name; with no name, its region tag and "account"; with neither, "Account".
    pub label: String,
    /// The latest name seen for it, if any.
    pub name: Option<String>,
    /// `NA`, `EU`, `APAC`: the region of its newest run that showed one.
    pub tag: Option<String>,
    /// The start of its newest set or training game.
    pub last_played_ms: i64,
}

impl Reader {
    /// Puts the temporary views in place and puts the reader on the account that played last.
    pub(super) fn scope(&self) -> Result<()> {
        let mut sql = String::from("CREATE TEMP TABLE current_account(account TEXT NOT NULL); INSERT INTO current_account VALUES ('');");
        for table in SPLIT {
            sql.push_str(&format!(
                "CREATE TEMP VIEW {table} AS SELECT * FROM main.{table} WHERE account = (SELECT account FROM temp.current_account);"
            ));
        }
        self.conn.execute_batch(&sql)?;
        let account = self.resolve_account(None)?;
        self.use_account(&account)
    }

    /// Every view from here on shows this account.
    pub fn use_account(&self, account: &str) -> Result<()> {
        self.conn.execute("UPDATE temp.current_account SET account = ?1", [account])?;
        Ok(())
    }

    /// The account the reader is on.
    pub fn account(&self) -> Result<String> {
        Ok(self.conn.query_row("SELECT account FROM temp.current_account", [], |r| r.get(0))?)
    }

    /// The accounts that have at least one set or training game, the one that played last first.
    pub fn accounts(&self) -> Result<Vec<AccountRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT account, max(last) FROM ( \
               SELECT account, max(started_at) AS last FROM main.sets GROUP BY account \
               UNION ALL SELECT account, max(started_at) FROM main.lab_games GROUP BY account) \
             GROUP BY account ORDER BY 2 DESC, 1",
        )?;
        let played: Vec<(String, i64)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut rows = Vec::with_capacity(played.len());
        for (id, last_played_ms) in played {
            let name = self.account_name(&id)?;
            let region: Option<String> = self
                .conn
                .query_row(
                    "SELECT region FROM runs WHERE account = ?1 AND region IS NOT NULL ORDER BY run DESC LIMIT 1",
                    [&id],
                    |r| r.get(0),
                )
                .optional()?;
            let tag = region.as_deref().map(region_tag);
            rows.push(AccountRow { label: account_label(name.as_deref(), tag.as_deref()), id, name, tag, last_played_ms });
        }
        Ok(rows)
    }

    /// `asked` when it is one of the accounts, else the one that played last, else `""`.
    pub fn resolve_account(&self, asked: Option<&str>) -> Result<String> {
        let accounts = self.accounts()?;
        let asked = asked.filter(|a| accounts.iter().any(|row| row.id == *a));
        Ok(asked.map(str::to_string).or_else(|| accounts.first().map(|row| row.id.clone())).unwrap_or_default())
    }

    /// The latest name of an account. Names are stored as the game wrote the id, so both letter
    /// cases are looked up.
    pub(super) fn account_name(&self, account: &str) -> Result<Option<String>> {
        if account.is_empty() {
            return Ok(None);
        }
        Ok(self
            .conn
            .query_row(
                "SELECT name FROM names WHERE puuid = ?1 OR puuid = ?2 ORDER BY at DESC LIMIT 1",
                params![account, account.to_ascii_uppercase()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The account a set belongs to, whatever account the reader is on.
    pub(super) fn account_of_set(&self, series_id: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT account FROM main.sets WHERE series_id = ?1", [series_id], |r| r.get(0)).optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;

    fn plan(reader: &Reader, sql: &str) -> Vec<String> {
        let mut stmt = reader.conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, String>(3)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    /// The queries the screens run most go through an index that starts with the account, so one
    /// account costs what a whole journal of its size did.
    #[test]
    fn the_hot_queries_walk_an_index_of_the_account() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("journal.db");
        drop(Journal::create(&path).unwrap());
        let reader = Reader::open(&path).unwrap().unwrap();
        for (sql, index) in [
            ("SELECT series_id FROM sets WHERE started_at < 5 ORDER BY started_at DESC LIMIT 20", "sets_by_start"),
            ("SELECT game_id FROM lab_games WHERE started_at >= 5", "lab_games_by_start"),
            ("SELECT game_id FROM game_opps WHERE puuid = 'x' ORDER BY started_at", "game_opps_by_opp"),
            ("SELECT game_id FROM game_champs WHERE champ = 'lux' AND started_at >= 5", "game_champs_by_champ"),
            ("SELECT series_id FROM set_summary WHERE started_at >= 5", "set_summary_by_start"),
        ] {
            let plan = plan(&reader, sql);
            assert!(plan.iter().any(|d| d.contains(index)), "{sql}: {plan:?}");
            assert!(!plan.iter().any(|d| d.starts_with("SCAN") && !d.contains("current_account")), "{sql}: {plan:?}");
        }
    }

    /// The Rivals list counts the games of every set of the account on every call. It must read them
    /// in set order from an index, never sort them.
    #[test]
    fn games_per_set_are_counted_without_a_sort() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("journal.db");
        drop(Journal::create(&path).unwrap());
        let reader = Reader::open(&path).unwrap().unwrap();
        let plan = plan(&reader, "SELECT series_id, count(*) FROM games GROUP BY series_id");
        assert!(plan.iter().any(|d| d.contains("COVERING INDEX games_by_account_set")), "{plan:?}");
        assert!(!plan.iter().any(|d| d.contains("TEMP B-TREE")), "{plan:?}");
    }

    #[test]
    fn every_split_table_is_read_through_its_view() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("journal.db");
        let journal = Journal::create(&path).unwrap();
        // Every table with an `account` column, but `runs` (which names it), is in the list.
        let mut stmt = journal
            .connection()
            .prepare("SELECT m.name FROM sqlite_master m JOIN pragma_table_info(m.name) c ON c.name = 'account' WHERE m.type = 'table' AND m.name <> 'runs' ORDER BY 1")
            .unwrap();
        let mut with_account: Vec<String> = stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        with_account.sort();
        let mut split: Vec<String> = SPLIT.iter().map(|s| s.to_string()).collect();
        split.sort();
        assert_eq!(with_account, split);
    }
}
