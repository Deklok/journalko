//! Which of the player's sets are one by their choice: Merge and Split on Set detail, and a start.gg report of one bracket
//! set over two of theirs. Kept beside the journal (`state.db` on Windows, the player's database on the web) because the
//! journal is made again from what the game logged, where each lobby is its own set. `bring` makes a journal follow them.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use journal_core::ids::{GameId, SeriesId};

use crate::db::{params, Db, OptionalExtension};
use crate::journal::Journal;
use crate::views::GroupedSet;
use crate::{Result, StoreError};

/// One name on both versions, like `marks::TABLE`: the web keeps a `web_` table through a rebuild (`keep.rs`).
/// `groups`: a JSON array of game-id arrays, one per set as the game logged it, in time order. `sent`: the site has it.
pub const TABLE: &str = "CREATE TABLE IF NOT EXISTS web_merges(at INTEGER NOT NULL, kind TEXT NOT NULL, by TEXT NOT NULL, \
  groups TEXT NOT NULL, sent INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(at, groups)) WITHOUT ROWID;";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Merge,
    Split,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Hand,
    Startgg,
}

/// As `/pc/v1/choices` carries it. `at` in ms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub at: i64,
    pub kind: Kind,
    pub by: By,
    pub groups: Vec<Vec<String>>,
}

fn word<T: Serialize>(value: T) -> Result<String> {
    match serde_json::to_value(value)? {
        serde_json::Value::String(word) => Ok(word),
        other => Err(StoreError::Other(format!("not a word: {other}"))),
    }
}

/// Every choice, in the order they replay.
pub fn all(db: &dyn Db) -> Result<Vec<Choice>> {
    db.rows("SELECT at, kind, by, groups FROM web_merges ORDER BY at, groups", [], |r| {
        let kind = serde_json::Value::String(r.get::<_, String>(1)?);
        let by = serde_json::Value::String(r.get::<_, String>(2)?);
        Ok(Choice { at: r.get(0)?, kind: serde_json::from_value(kind)?, by: serde_json::from_value(by)?, groups: serde_json::from_str(&r.get::<_, String>(3)?)? })
    })
}

/// Keeps a choice; the same one twice is one. True when it is new.
pub fn add(db: &dyn Db, choice: &Choice, sent: bool) -> Result<bool> {
    let sql = "INSERT OR IGNORE INTO web_merges(at, kind, by, groups, sent) VALUES (?1, ?2, ?3, ?4, ?5)";
    let groups = serde_json::to_string(&choice.groups)?;
    Ok(db.execute(sql, params![choice.at, word(choice.kind)?, word(choice.by)?, groups, sent])? > 0)
}

/// The choices made by hand to tell the site: every one (`all`, at the first contact of a link) or those it does not have.
/// Those made by start.gg's reports never go: each side makes its own from the same reports.
pub fn to_send(db: &dyn Db, all: bool) -> Result<Vec<Choice>> {
    let sent: std::collections::HashSet<(i64, String)> =
        if all { Default::default() } else { db.rows("SELECT at, groups FROM web_merges WHERE sent = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))?.into_iter().collect() };
    let mut told = Vec::new();
    for choice in self::all(db)?.into_iter().filter(|choice| choice.by == By::Hand) {
        if !sent.contains(&(choice.at, serde_json::to_string(&choice.groups)?)) {
            told.push(choice);
        }
    }
    Ok(told)
}

/// The site has these.
pub fn mark_sent(db: &dyn Db, told: &[Choice]) -> Result<()> {
    for choice in told {
        db.execute("UPDATE web_merges SET sent = 1 WHERE at = ?1 AND groups = ?2", params![choice.at, serde_json::to_string(&choice.groups)?])?;
    }
    Ok(())
}

/// Whether a Split names any of these games: a merge of them from start.gg's reports then counts for nothing (`counted`).
pub fn split_holds(choices: &[Choice], groups: &[Vec<String>]) -> bool {
    let names = |choice: &Choice| choice.groups.iter().flatten().any(|game| groups.iter().flatten().any(|g| g == game));
    choices.iter().any(|choice| choice.kind == Kind::Split && names(choice))
}

/// When a press at `now_ms` happened, as kept: after every choice kept so far, so a Split pressed in the same millisecond as
/// its Merge is neither the same choice nor replayed before it.
pub fn press_at(db: &dyn Db, now_ms: i64) -> Result<i64> {
    let last: Option<i64> = db.query_row("SELECT max(at) FROM web_merges", [], |r| r.get(0))?;
    Ok(last.map_or(now_ms, |last| now_ms.max(last + 1)))
}

/// The merges the choices leave, each as its logged groups. Replayed in order, a later choice wins for every game it names:
/// a split, or a merge that takes some of the same games, undoes the merge before it.
pub fn merged(choices: &[Choice]) -> Vec<Vec<Vec<String>>> {
    let mut merges: Vec<Vec<Vec<String>>> = Vec::new();
    for choice in counted(choices) {
        let names = |merge: &Vec<Vec<String>>| merge.iter().flatten().any(|game| choice.groups.iter().flatten().any(|g| g == game));
        merges.retain(|merge| !names(merge));
        if choice.kind == Kind::Merge && choice.groups.len() > 1 {
            merges.push(choice.groups.clone());
        }
    }
    merges
}

/// The choices that count. A merge made from start.gg's reports never beats a Split of any of its games, whatever its `at`:
/// each version makes its own from the reports, and one may make it after the player split the set on the other.
fn counted(choices: &[Choice]) -> impl Iterator<Item = &Choice> {
    choices.iter().filter(|choice| !(choice.by == By::Startgg && choice.kind == Kind::Merge && split_holds(choices, &choice.groups)))
}

/// For the web's grouping, above what PCs report and the gap: of the first game of each group but the first, whether it
/// continues the game before it. The latest choice that names a game wins.
pub fn joins(choices: &[Choice]) -> HashMap<String, bool> {
    let mut said = HashMap::new();
    for choice in counted(choices) {
        for first in choice.groups.iter().skip(1).filter_map(|group| group.first()) {
            said.insert(first.clone(), choice.kind == Kind::Merge);
        }
    }
    said
}

// --- a journal following the choices --------------------------------------------------------------------------------

/// One set the game logged, inside a merged set (`set_parts`): enough to give it back its own row at a Split.
#[derive(Debug, Clone)]
struct Part {
    logged: String,
    games: Vec<String>,
    run: String,
    closed_at: Option<i64>,
    end: Option<String>,
}

/// Makes the journal follow the choices: a merged set no choice holds now is split, a merge not made yet is made, and a set
/// the game logged again under a merged-away id (a replayed run, a late game) goes into the merged set. Every version runs
/// it after its journal is made or changed and before marks are placed, so a mark always finds the set it was made for.
/// Answers whether anything changed.
pub fn bring(journal: &mut Journal, choices: &[Choice]) -> Result<bool> {
    let wanted = merged(choices);
    journal.batch(|j| {
        let mut changed = false;
        for (series, parts) in parts_of(j.connection())? {
            // A part logged again (a late game, a replayed run) comes back in first: a Split then gives it its games.
            changed |= fold(j, &series, &parts)?;
            let firsts: Vec<Option<&String>> = parts.iter().map(|part| part.games.first()).collect();
            if !wanted.iter().any(|merge| merge.iter().map(|group| group.first()).eq(firsts.iter().copied())) {
                split(j, &series, &parts)?;
                changed = true;
            }
        }
        for merge in &wanted {
            changed |= merge_in(j, merge)?;
        }
        Ok(changed)
    })
}

/// Every merged set's parts, in time order.
fn parts_of(conn: &dyn Db) -> Result<BTreeMap<String, Vec<Part>>> {
    let sql = "SELECT series_id, logged, games, run, closed_at, end FROM set_parts ORDER BY series_id, ord";
    let rows = conn.rows(sql, [], |r| {
        let part = Part { logged: r.get(1)?, games: serde_json::from_str(&r.get::<_, String>(2)?)?, run: r.get(3)?, closed_at: r.get(4)?, end: r.get(5)? };
        Ok((r.get::<_, String>(0)?, part))
    })?;
    let mut parts: BTreeMap<String, Vec<Part>> = BTreeMap::new();
    for (series, part) in rows {
        parts.entry(series).or_default().push(part);
    }
    Ok(parts)
}

/// A set's run, and when and how it ended.
fn run_and_end(conn: &dyn Db, series: &str) -> Result<(String, Option<i64>, Option<String>)> {
    conn.query_row("SELECT run, closed_at, end FROM sets WHERE series_id = ?1", [series], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
}

/// The games of a set, in the order they were played.
fn games_of(conn: &dyn Db, series: &str) -> Result<Vec<String>> {
    conn.rows("SELECT game_id FROM games WHERE series_id = ?1 ORDER BY started_at, game_id", [series], |r| r.get(0))
}

fn merge_in(j: &mut Journal, merge: &[Vec<String>]) -> Result<bool> {
    let conn = j.connection();
    let mut sets: Vec<(i64, String, String)> = Vec::new();
    for group in merge {
        let Some(first) = group.first() else { return Ok(false) };
        let sql = "SELECT s.started_at, s.series_id, s.account FROM games g JOIN sets s USING (series_id) WHERE g.game_id = ?1";
        // A game that is gone (an account forgotten): the choice is kept and waits.
        let Some(set) = conn.query_row(sql, [first], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()? else { return Ok(false) };
        if !sets.contains(&set) {
            sets.push(set);
        }
    }
    sets.sort();
    let target = sets[0].1.clone();
    if sets.iter().any(|(_, _, account)| *account != sets[0].2) {
        return Ok(false);
    }
    let merged_before: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM set_parts WHERE series_id = ?1)", [&target], |r| r.get(0))?;
    if sets.len() == 1 && merged_before {
        return Ok(false);
    }
    let mut parts = Vec::new();
    if sets.len() == 1 {
        // The web's grouping already made them one (`joins`): the parts are the groups, named as the web names a set.
        let (run, closed_at, end) = run_and_end(conn, &target)?;
        for (i, group) in merge.iter().enumerate() {
            let logged = if i == 0 { target.clone() } else { group[0].clone() };
            parts.push(Part { logged, games: group.clone(), run: run.clone(), closed_at, end: end.clone() });
        }
    } else {
        for (_, series, _) in &sets {
            let (run, closed_at, end) = run_and_end(conn, series)?;
            parts.push(Part { logged: series.clone(), games: games_of(conn, series)?, run, closed_at, end });
        }
    }
    for (ord, part) in (0_i64..).zip(&parts) {
        let sql = "INSERT OR REPLACE INTO set_parts(series_id, logged, ord, games, run, closed_at, end) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";
        conn.execute(sql, params![target, part.logged, ord, serde_json::to_string(&part.games)?, part.run, part.closed_at, part.end])?;
    }
    if sets.len() == 1 {
        return Ok(true);
    }
    for (_, other, _) in &sets[1..] {
        absorb(j.connection(), &target, other)?;
    }
    let last = parts.last().expect("two sets or more");
    finish(j, &target, last.closed_at, last.end.as_deref())?;
    Ok(true)
}

/// A set the game logged again under a part's id goes back into the merged set. One with games (a late game) is the newest
/// lobby: its end is the merged set's. One without (a replayed run's empty row) only goes.
fn fold(j: &mut Journal, target: &str, parts: &[Part]) -> Result<bool> {
    let (mut found, (_, mut closed_at, mut end)) = (false, run_and_end(j.connection(), target)?);
    for part in parts.iter().skip(1) {
        let Some((_, its_closed_at, its_end)) = run_and_end(j.connection(), &part.logged).optional()? else { continue };
        if !games_of(j.connection(), &part.logged)?.is_empty() {
            (closed_at, end) = (its_closed_at, its_end);
        }
        absorb(j.connection(), target, &part.logged)?;
        found = true;
    }
    if found {
        finish(j, target, closed_at, end.as_deref())?;
    }
    Ok(found)
}

/// `other`'s games go into `target`, and `other` goes. Its counts go with `drop_set`; `finish` counts them again in `target`.
fn absorb(conn: &dyn Db, target: &str, other: &str) -> Result<()> {
    let other_id = SeriesId(other.to_string());
    crate::totals::drop_set(conn, &other_id)?;
    conn.execute("UPDATE OR IGNORE set_tags SET series_id = ?1 WHERE series_id = ?2", [target, other])?;
    conn.execute("UPDATE games SET series_id = ?1 WHERE series_id = ?2", [target, other])?;
    for table in ["set_tags", "set_tourney", "sets"] {
        conn.execute(&format!("DELETE FROM {table} WHERE series_id = ?1"), [other])?;
    }
    Ok(())
}

/// After games moved: their places, the set's end, and its score and counts read again. A mark sits only on a set that
/// holds exactly its games, so the set's marks go and are looked for again.
fn finish(j: &mut Journal, series: &str, closed_at: Option<i64>, end: Option<&str>) -> Result<()> {
    let conn = j.connection();
    let places = "UPDATE games SET idx = 1 + (SELECT count(*) FROM games h WHERE h.series_id = games.series_id \
                  AND (h.started_at < games.started_at OR (h.started_at = games.started_at AND h.game_id < games.game_id))) \
                  WHERE series_id = ?1";
    conn.execute(places, [series])?;
    conn.execute("UPDATE sets SET closed_at = ?2, end = ?3 WHERE series_id = ?1", params![series, closed_at, end])?;
    // A merged or split set is not the set a mark was found for: the marks are put again after it.
    conn.execute("DELETE FROM set_tourney WHERE series_id = ?1", [series])?;
    crate::record::refresh_stored(j, &SeriesId(series.to_string()))
}

/// Every part its own set again.
fn split(j: &mut Journal, target: &str, parts: &[Part]) -> Result<()> {
    let conn = j.connection();
    let games_of_part = assigned(games_of(conn, target)?, parts);
    let (lobby, account): (Option<String>, String) =
        conn.query_row("SELECT lobby, account FROM sets WHERE series_id = ?1", [target], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut sets = vec![(target.to_string(), parts[0].closed_at, parts[0].end.clone())];
    for (part, games) in parts.iter().zip(&games_of_part).skip(1).filter(|(_, games)| !games.is_empty()) {
        let games = serde_json::to_string(games)?;
        let insert = "INSERT INTO sets(series_id, started_at, closed_at, end, lobby, run, account) \
                      SELECT ?1, min(started_at), ?2, ?3, ?4, ?5, ?6 FROM games WHERE game_id IN (SELECT value FROM json_each(?7))";
        conn.execute(insert, params![part.logged, part.closed_at, part.end, lobby, part.run, account, games])?;
        conn.execute("UPDATE games SET series_id = ?1 WHERE game_id IN (SELECT value FROM json_each(?2))", params![part.logged, games])?;
        sets.push((part.logged.clone(), part.closed_at, part.end.clone()));
    }
    for table in ["set_tags", "set_parts"] {
        conn.execute(&format!("DELETE FROM {table} WHERE series_id = ?1"), [target])?;
    }
    for (series, closed_at, end) in &sets {
        let id = SeriesId(series.clone());
        for game in games_of(j.connection(), series)? {
            if let Some(record) = j.stored_record(&GameId(game))? {
                j.put_tags(&id, &record)?;
            }
        }
        finish(j, series, *closed_at, end.as_deref())?;
    }
    Ok(())
}

/// `sets` (newest first) as the game logged them: a merged set is its parts again, each under its logged id and with its own
/// end. What a PC reports to the site, so other players' journals never follow this player's merges.
pub(crate) fn as_logged(conn: &dyn Db, sets: Vec<GroupedSet>) -> Result<Vec<GroupedSet>> {
    let mut parts = parts_of(conn)?;
    let mut logged = Vec::with_capacity(sets.len());
    for set in sets {
        let Some(parts) = parts.remove(&set.id) else {
            logged.push(set);
            continue;
        };
        let groups = assigned(set.games.iter().map(|game| game.id.clone()).collect(), &parts);
        let mut games = set.games.iter().cloned();
        let mut pieces: Vec<GroupedSet> = Vec::new();
        for (part, group) in parts.iter().zip(groups).filter(|(_, group)| !group.is_empty()) {
            let games = games.by_ref().take(group.len()).collect();
            pieces.push(GroupedSet { id: part.logged.clone(), closed_at: part.closed_at, end: part.end.clone(), games, ..set.clone() });
        }
        logged.extend(pieces.into_iter().rev());
    }
    Ok(logged)
}

// --- what Set detail offers -----------------------------------------------------------------------------------------

/// The second set started at most this long after the first one's last game: a forgotten FT3, not another night.
pub const MERGE_GAP_MS: i64 = 30 * 60_000;

/// The set of the same account right before or after `series`, when the two can be one: both closed, private, against the
/// same opponents, nothing between them, and close enough. Its id and score.
pub fn neighbour(conn: &dyn Db, series: &str, after: bool) -> Result<Option<(String, u32, u32)>> {
    let (order, side) = if after { ("ASC", ">") } else { ("DESC", "<") };
    let next = format!(
        "SELECT n.series_id, n.wins, n.losses FROM sets s JOIN sets n ON n.account = s.account \
           AND (n.started_at {side} s.started_at OR (n.started_at = s.started_at AND n.series_id {side} s.series_id)) \
         WHERE s.series_id = ?1 ORDER BY n.started_at {order}, n.series_id {order} LIMIT 1"
    );
    let Some((other, wins, losses)) = conn.query_row(&next, [series], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))).optional()? else {
        return Ok(None);
    };
    let (first, second) = if after { (series, other.as_str()) } else { (other.as_str(), series) };
    Ok(can_merge(conn, first, second)?.then_some((other, wins, losses)))
}

/// `first` and `second` follow each other in time.
fn can_merge(conn: &dyn Db, first: &str, second: &str) -> Result<bool> {
    let sql = "SELECT a.closed_at IS NOT NULL AND b.closed_at IS NOT NULL AND a.lobby = 'private' AND b.lobby = 'private' \
                 AND b.started_at - (SELECT max(coalesce(ended_at, started_at)) FROM games WHERE series_id = a.series_id) <= ?3 \
                 AND (SELECT group_concat(value) FROM (SELECT value FROM set_tags WHERE series_id = a.series_id AND kind = 'opp' ORDER BY value)) \
                   IS (SELECT group_concat(value) FROM (SELECT value FROM set_tags WHERE series_id = b.series_id AND kind = 'opp' ORDER BY value)) \
                 AND EXISTS (SELECT 1 FROM set_tags WHERE series_id = a.series_id AND kind = 'opp') \
               FROM sets a, sets b WHERE a.series_id = ?1 AND b.series_id = ?2";
    Ok(conn.query_row(sql, params![first, second, MERGE_GAP_MS], |r| r.get::<_, bool>(0)).optional()?.unwrap_or(false))
}

/// How many sets the game logged a merged set as; `None` for a set that is not merged.
pub fn played_as(conn: &dyn Db, series: &str) -> Result<Option<u32>> {
    let parts: u32 = conn.query_row("SELECT count(*) FROM set_parts WHERE series_id = ?1", [series], |r| r.get(0))?;
    Ok((parts > 1).then_some(parts))
}

/// The groups a set is, as the game logged it: its parts when it is merged, itself when not.
fn logged_groups(conn: &dyn Db, series: &str) -> Result<Vec<Vec<String>>> {
    let parts = parts_of(conn)?.remove(series).unwrap_or_default();
    let games = games_of(conn, series)?;
    if parts.is_empty() {
        return Ok(vec![games]);
    }
    Ok(assigned(games, &parts).into_iter().filter(|group| !group.is_empty()).collect())
}

/// A merged set's games by part. A game no part lists (it came after the merge) goes with the game before it.
fn assigned(games: Vec<String>, parts: &[Part]) -> Vec<Vec<String>> {
    let mut groups = vec![Vec::new(); parts.len()];
    let mut owner = 0;
    for game in games {
        if let Some(i) = parts.iter().position(|part| part.games.contains(&game)) {
            owner = i;
        }
        groups[owner].push(game);
    }
    groups
}

/// Merge pressed on `series` with `with`, at `at` ms: the choice to keep, or `None` when the two can't be one.
pub fn to_merge(conn: &dyn Db, series: &str, with: &str, at: i64) -> Result<Option<Choice>> {
    let before = neighbour(conn, series, false)?.is_some_and(|(id, _, _)| id == with);
    let after = neighbour(conn, series, true)?.is_some_and(|(id, _, _)| id == with);
    let (first, second) = match (before, after) {
        (true, _) => (with, series),
        (_, true) => (series, with),
        _ => return Ok(None),
    };
    let mut groups = logged_groups(conn, first)?;
    groups.extend(logged_groups(conn, second)?);
    Ok(Some(Choice { at, kind: Kind::Merge, by: By::Hand, groups }))
}

/// Split pressed on `series`, at `at` ms; `None` when it is not merged.
pub fn to_split(conn: &dyn Db, series: &str, at: i64) -> Result<Option<Choice>> {
    let groups = logged_groups(conn, series)?;
    Ok((groups.len() > 1).then_some(Choice { at, kind: Kind::Split, by: By::Hand, groups }))
}
