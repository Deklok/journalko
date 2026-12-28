//! Rivals: every opponent you have played enough games against, with their record, from the
//! per-game rows (`game_opps`) and the sets tagged with them. The list is always all time.

use std::collections::HashMap;

use journal_core::ids::LogTime;
use serde::{Deserialize, Serialize};

use super::build::{history_row, name_of};
use super::words;
use super::characters::Range;
use super::read::{in_mode, Reader};
use super::text::{pct, record, thousands, win_share};
use super::{untagged, Face, HistoryRow, Names};
use crate::db::params;
use crate::Result;

const DAY_MS: i64 = 86_400_000;
pub const RIVAL_SETS_SHOWN: i64 = 6;
/// The rivalry line keeps this many of the newest closed sets.
pub const RIVAL_LINE_MAX: usize = 40;

/// Opponents with fewer games played against you are left out of the default list.
pub const RIVAL_MIN_GAMES: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RivalSort {
    Games,
    Sets,
    Winrate,
    Recent,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RivalEntry {
    pub id: String,
    /// The latest name; "Unknown" when none.
    pub name: String,
    /// The team they played most games in against you; empty when none.
    pub faces: Vec<Face>,
    /// "14 sets" / "1 set": closed sets.
    pub sets: String,
    /// "50 games": games played, whatever their state.
    pub games: String,
    pub record: String,
    pub pct: Option<String>,
    /// The ring fill; `None` when no set is decided.
    pub win: Option<u8>,
    /// The start of the newest set against them, an open one included.
    pub last_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RivalsView {
    pub rivals: Vec<RivalEntry>,
    /// Opponents below the cut left out; 0 when `all` or searching.
    pub under: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RivalStep {
    pub series_id: String,
    pub started_at_ms: i64,
    pub result: char,
    /// The set's games score as History shows it, "3-1"; "–" when no game is scored.
    pub score: String,
}

/// One team of theirs (or of yours) against this rival: the closed sets where it was the majority team.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamVsRow {
    pub key: String,
    pub faces: Vec<Face>,
    /// The display name of the fuse played most often with the team in the range (first seen on a tie).
    pub fuse: Option<String>,
    /// Closed sets with this team as the majority, "3".
    pub sets: String,
    /// The sets record of those, "2-1"; evens are in neither side.
    pub record: String,
    pub pct: Option<String>,
    pub win: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RivalDetail {
    pub id: String,
    pub name: String,
    /// Their most-played team in the range; all time when the range has no game.
    pub faces: Vec<Face>,
    /// First and last set against them, all time.
    pub first_at_ms: i64,
    pub last_at_ms: i64,
    pub sets: String,
    pub sets_pct: Option<String>,
    pub sets_win: Option<u8>,
    pub games: String,
    pub games_pct: Option<String>,
    pub games_win: Option<u8>,
    pub sets_played: String,
    pub games_played: String,
    /// Closed sets in the range, oldest first, the newest `RIVAL_LINE_MAX`.
    pub steps: Vec<RivalStep>,
    pub steps_total: u32,
    pub their_teams: Vec<TeamVsRow>,
    pub my_teams: Vec<TeamVsRow>,
    /// The newest `RIVAL_SETS_SHOWN` sets in the range, open ones included.
    pub sets_rows: Vec<HistoryRow>,
    /// Sets against them all time: what "All N" opens in History.
    pub sets_total: u32,
    pub empty: bool,
}

struct RivalSet {
    series_id: String,
    started_at: i64,
    closed: bool,
    /// `w`, `l`, `e`, or `o` (open, or no summary yet).
    result: char,
    my_team: Option<String>,
}

impl RivalSet {
    fn decided(&self) -> bool {
        matches!(self.result, 'w' | 'l' | 'e')
    }
}

struct OppGame {
    their_team: Option<String>,
    their_fuse: Option<String>,
    my_team: Option<String>,
    my_fuse: Option<String>,
    won: bool,
}

#[derive(Default)]
struct TeamTally {
    won: u64,
    lost: u64,
    sets: u64,
    games: u64,
    fuses: Vec<(String, u64)>,
}

/// The key with the most votes; a tie goes to the key that sorts first (the list's rule for faces).
fn first_max_sorted(votes: &[(String, u64)]) -> Option<String> {
    votes.iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))).map(|v| v.0.clone())
}

/// Whether `team` with `n` games replaces `best`: more games, or the same and a key that sorts first.
/// Self-contained, so it does not depend on the order SQLite returns rows in.
fn beats(n: u64, team: &str, best: &(u64, String)) -> bool {
    n > best.0 || (n == best.0 && team < best.1.as_str())
}

/// The key with the most votes; the first one seen wins a tie.
fn first_max(votes: &[(String, u64)]) -> Option<&str> {
    let mut best: Option<&(String, u64)> = None;
    for v in votes {
        if best.is_none_or(|b| v.1 > b.1) {
            best = Some(v);
        }
    }
    best.map(|b| b.0.as_str())
}

fn vote(votes: &mut Vec<(String, u64)>, key: &str) {
    match votes.iter_mut().find(|v| v.0 == key) {
        Some(v) => v.1 += 1,
        None => votes.push((key.to_string(), 1)),
    }
}

struct Tally {
    id: String,
    name: String,
    won: u64,
    lost: u64,
    closed: u64,
    games: u64,
    last_at: i64,
}

impl Tally {
    fn rate(&self) -> f64 {
        if self.won + self.lost == 0 { -1.0 } else { self.won as f64 / (self.won + self.lost) as f64 }
    }
    fn small(&self) -> bool {
        self.games < u64::from(RIVAL_MIN_GAMES)
    }
}

fn unsigned(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

impl Reader {
    /// The rivals in `sort`'s order. Without `all` the opponents under `RIVAL_MIN_GAMES` games are
    /// left out and counted in `under`; a name `search` looks at every opponent and ignores the cut.
    /// With a `mode` only its sets count, and a tournament's rivals have no cut.
    /// Search is History's: the text is trimmed, lower-cased and matched as part of a name.
    pub fn rivals(&self, sort: RivalSort, all: bool, search: Option<&str>, mode: Option<&str>) -> Result<RivalsView> {
        let names = self.latest_names()?;
        // Games per set, read once from the covering index (every row of `games`, whatever its state).
        let mut game_counts: HashMap<String, u64> = HashMap::new();
        {
            let mut stmt = self.conn.prepare("SELECT series_id, count(*) FROM games GROUP BY series_id")?;
            stmt.for_each([], |row| {
                game_counts.insert(row.get(0)?, unsigned(row.get(1)?));
                Ok(())
            })?;
        }
        // One row per tagged set; the numbers are summed per opponent here, so no subquery is
        // materialised per call.
        let mut by_id: HashMap<String, Tally> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT t.value, t.series_id, ss.result, s.started_at \
                 FROM set_tags t \
                 JOIN sets s ON s.series_id = t.series_id \
                 LEFT JOIN set_summary ss ON ss.series_id = t.series_id \
                 WHERE t.kind = 'opp' AND {}",
                in_mode("t.series_id", "?1")
            ))?;
            stmt.for_each(params![mode], |row| {
                let id: String = row.get(0)?;
                let series: String = row.get(1)?;
                let result: Option<String> = row.get(2)?;
                let started: i64 = row.get(3)?;
                let t = by_id.entry(id.clone()).or_insert_with(|| Tally {
                    name: name_of(&names, &id, self.lang),
                    id,
                    won: 0,
                    lost: 0,
                    closed: 0,
                    games: 0,
                    last_at: i64::MIN,
                });
                match result.as_deref() {
                    Some("w") => {
                        t.won += 1;
                        t.closed += 1;
                    }
                    Some("l") => {
                        t.lost += 1;
                        t.closed += 1;
                    }
                    Some("e") => t.closed += 1,
                    _ => {}
                }
                t.games += game_counts.get(&series).copied().unwrap_or(0);
                t.last_at = t.last_at.max(started);
                Ok(())
            })?;
        }
        let mut tallies: Vec<Tally> = by_id.into_values().collect();

        let needle = search.map(str::trim).filter(|t| !t.is_empty()).map(|t| untagged(t).to_lowercase());
        let all = all || mode.is_some_and(|m| m != "casual" && m != "private");
        let mut under = 0;
        tallies.retain(|t| match &needle {
            Some(n) => t.name.to_lowercase().contains(n.as_str()),
            None if all || !t.small() => true,
            None => {
                under += 1;
                false
            }
        });

        tallies.sort_by(|a, b| {
            let order = match sort {
                RivalSort::Games => std::cmp::Ordering::Equal,
                RivalSort::Sets => b.closed.cmp(&a.closed),
                RivalSort::Recent => b.last_at.cmp(&a.last_at),
                RivalSort::Winrate => a.small().cmp(&b.small()).then_with(|| b.rate().total_cmp(&a.rate())),
            };
            order
                .then(b.games.cmp(&a.games))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });

        let faces = self.most_played_teams(mode)?;
        let mut face_cache: HashMap<&str, Vec<Face>> = HashMap::new();
        let rivals = tallies
            .into_iter()
            .map(|t| RivalEntry {
                faces: faces
                    .get(&t.id)
                    .map(|team| face_cache.entry(team.as_str()).or_insert_with(|| self.team_faces(team)).clone())
                    .unwrap_or_default(),
                sets: words::sets(t.closed, &thousands(t.closed)),
                games: words::games(t.games, &thousands(t.games), self.lang),
                record: record(t.won, t.lost),
                pct: pct(t.won, t.lost),
                win: win_share(t.won, t.lost),
                last_at_ms: t.last_at,
                name: t.name,
                id: t.id,
            })
            .collect();
        Ok(RivalsView { rivals, under })
    }

    pub(super) fn latest_names(&self) -> Result<Names> {
        let mut names = Names::new();
        // Oldest first, so the latest name of an id wins, whatever case the id was stored in.
        let mut stmt = self.conn.prepare("SELECT puuid, name FROM names ORDER BY at, name")?;
        stmt.for_each([], |row| {
            names.insert(row.get::<_, String>(0)?.to_lowercase(), row.get(1)?);
            Ok(())
        })?;
        Ok(self.as_shown(names))
    }

    /// One rival's page over `range`, rolling back from `now`. `None` when nobody with this id
    /// was ever met, in the sets of `mode` when there is one. The range picks sets by their start; the games counted are those sets' games.
    pub fn rival_detail(&self, id: &str, range: Range, now: LogTime, mode: Option<&str>) -> Result<Option<RivalDetail>> {
        let id = id.to_lowercase();
        let from = match range {
            Range::Days7 => now.0 - 7 * DAY_MS,
            Range::Days30 => now.0 - 30 * DAY_MS,
            Range::All => i64::MIN,
        };

        let mut all_sets = Vec::new();
        {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT s.series_id, s.started_at, s.closed_at IS NOT NULL, coalesce(ss.result, 'o'), ss.team \
                 FROM set_tags t JOIN sets s ON s.series_id = t.series_id \
                 LEFT JOIN set_summary ss ON ss.series_id = t.series_id \
                 WHERE t.kind = 'opp' AND t.value = ?1 AND {} ORDER BY s.started_at, s.series_id",
                in_mode("s.series_id", "?2")
            ))?;
            stmt.for_each(params![&id, mode], |row| {
                all_sets.push(RivalSet {
                    series_id: row.get(0)?,
                    started_at: row.get(1)?,
                    closed: row.get(2)?,
                    result: row.get::<_, String>(3)?.chars().next().unwrap_or('o'),
                    my_team: row.get(4)?,
                });
                Ok(())
            })?;
        }
        let (Some(first), Some(last)) = (all_sets.first(), all_sets.last()) else { return Ok(None) };
        let (first_at_ms, last_at_ms) = (first.started_at, last.started_at);
        let sets_total = u32::try_from(all_sets.len()).unwrap_or(u32::MAX);

        // One pass over their per-game rows, in game order inside each set.
        let mut by_set: HashMap<String, Vec<OppGame>> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT series_id, their_team, their_fuse, my_team, my_fuse, won FROM game_opps \
                 WHERE puuid = ?1 AND {} ORDER BY series_id, started_at, game_id",
                in_mode("series_id", "?2")
            ))?;
            stmt.for_each(params![&id, mode], |row| {
                by_set.entry(row.get(0)?).or_default().push(OppGame {
                    their_team: row.get(1)?,
                    their_fuse: row.get(2)?,
                    my_team: row.get(3)?,
                    my_fuse: row.get(4)?,
                    won: row.get::<_, i64>(5)? != 0,
                });
                Ok(())
            })?;
        }
        // Games played: every game row of the rival's sets, whatever its state.
        let mut played: HashMap<String, u64> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT g.series_id, count(*) FROM games g JOIN set_tags t ON t.series_id = g.series_id \
                 WHERE t.kind = 'opp' AND t.value = ?1 GROUP BY g.series_id",
            )?;
            stmt.for_each([&id], |row| {
                played.insert(row.get(0)?, unsigned(row.get(1)?));
                Ok(())
            })?;
        }

        let picked: Vec<&RivalSet> = all_sets.iter().filter(|s| s.started_at >= from).collect();
        let (mut sets_won, mut sets_lost, mut closed) = (0u64, 0u64, 0u64);
        let (mut games_won, mut games_lost, mut games_played) = (0u64, 0u64, 0u64);
        let mut their: HashMap<String, TeamTally> = HashMap::new();
        let mut mine: HashMap<String, TeamTally> = HashMap::new();
        let mut team_votes: Vec<(String, u64)> = Vec::new();
        for s in &picked {
            games_played += played.get(&s.series_id).copied().unwrap_or(0);
            let games = by_set.get(&s.series_id).map(Vec::as_slice).unwrap_or_default();
            // The majority team of theirs: the one in most games, the first played on a tie.
            let mut set_votes: Vec<(String, u64)> = Vec::new();
            for g in games {
                if g.won { games_won += 1 } else { games_lost += 1 }
                if let Some(team) = &g.their_team {
                    vote(&mut set_votes, team);
                    vote(&mut team_votes, team);
                    let t = their.entry(team.clone()).or_default();
                    t.games += 1;
                    if let Some(f) = &g.their_fuse {
                        vote(&mut t.fuses, f);
                    }
                }
                if let Some(team) = &g.my_team {
                    let t = mine.entry(team.clone()).or_default();
                    t.games += 1;
                    if let Some(f) = &g.my_fuse {
                        vote(&mut t.fuses, f);
                    }
                }
            }
            if !s.decided() {
                continue;
            }
            closed += 1;
            match s.result {
                'w' => sets_won += 1,
                'l' => sets_lost += 1,
                _ => {}
            }
            let majorities = [first_max(&set_votes).map(|k| (&mut their, k.to_string())), s.my_team.clone().map(|k| (&mut mine, k))];
            for (map, key) in majorities.into_iter().flatten() {
                let t = map.entry(key).or_default();
                t.sets += 1;
                match s.result {
                    'w' => t.won += 1,
                    'l' => t.lost += 1,
                    _ => {}
                }
            }
        }

        let faces_key = match first_max_sorted(&team_votes) {
            Some(k) => Some(k),
            None => {
                let mut all: Vec<(String, u64)> = Vec::new();
                for g in by_set.values().flatten() {
                    if let Some(team) = &g.their_team {
                        vote(&mut all, team);
                    }
                }
                first_max_sorted(&all)
            }
        };
        let faces = faces_key.map(|k| self.team_faces(&k)).unwrap_or_default();

        let team_rows = |map: HashMap<String, TeamTally>| -> Vec<TeamVsRow> {
            let mut rows: Vec<(String, TeamTally)> = map.into_iter().filter(|(_, t)| t.sets > 0).collect();
            rows.sort_by(|a, b| b.1.sets.cmp(&a.1.sets).then(b.1.games.cmp(&a.1.games)).then_with(|| a.0.cmp(&b.0)));
            rows.into_iter()
                .map(|(key, t)| TeamVsRow {
                    faces: self.team_faces(&key),
                    fuse: first_max(&t.fuses).map(|f| self.fuse_name(f)),
                    sets: thousands(t.sets),
                    record: record(t.won, t.lost),
                    pct: pct(t.won, t.lost),
                    win: win_share(t.won, t.lost),
                    key,
                })
                .collect()
        };
        let their_teams = team_rows(their);
        let my_teams = team_rows(mine);

        let line: Vec<&&RivalSet> = picked.iter().filter(|s| s.decided()).collect();
        let steps_total = u32::try_from(line.len()).unwrap_or(u32::MAX);
        let line = &line[line.len().saturating_sub(RIVAL_LINE_MAX)..];
        let shown: Vec<&&RivalSet> = picked.iter().rev().take(usize::try_from(RIVAL_SETS_SHOWN).unwrap_or_default()).collect();
        let mut wanted: Vec<(String, i64, bool)> = Vec::new();
        for s in line.iter().chain(shown.iter()) {
            if !wanted.iter().any(|w| w.0 == s.series_id) {
                wanted.push((s.series_id.clone(), s.started_at, s.closed));
            }
        }
        let facts = self.facts(&wanted)?;
        let names = self.names_of(&facts)?;
        let rows: HashMap<&str, HistoryRow> = facts.iter().map(|f| (f.series_id.as_str(), history_row(f, &names, &self.roster, self.lang))).collect();
        let steps = line
            .iter()
            .map(|s| RivalStep {
                series_id: s.series_id.clone(),
                started_at_ms: s.started_at,
                result: s.result,
                score: rows.get(s.series_id.as_str()).and_then(|r| r.score).map_or_else(|| "–".to_string(), |(w, l)| format!("{w}-{l}")),
            })
            .collect();
        let sets_rows = shown.iter().filter_map(|s| rows.get(s.series_id.as_str()).cloned()).collect();

        let latest = self.latest_names()?;
        Ok(Some(RivalDetail {
            name: name_of(&latest, &id, self.lang),
            id,
            faces,
            first_at_ms,
            last_at_ms,
            sets: record(sets_won, sets_lost),
            sets_pct: pct(sets_won, sets_lost),
            sets_win: win_share(sets_won, sets_lost),
            games: record(games_won, games_lost),
            games_pct: pct(games_won, games_lost),
            games_win: win_share(games_won, games_lost),
            sets_played: thousands(closed),
            games_played: thousands(games_played),
            steps,
            steps_total,
            their_teams,
            my_teams,
            sets_rows,
            sets_total,
            empty: picked.is_empty(),
        }))
    }

    /// For every opponent the team they played most games in against you, in the sets of `mode`. Games with no team are
    /// ignored; on a tie the team key that sorts first wins.
    fn most_played_teams(&self, mode: Option<&str>) -> Result<HashMap<String, String>> {
        // Rows come in (puuid, their_team) order from a covering index with no sort; keep a team only
        // when it beats the best so far, so on a tie the key that sorts first stays.
        let mut stmt = self.conn.prepare(&format!(
            "SELECT puuid, their_team, count(*) FROM game_opps WHERE their_team IS NOT NULL AND {} GROUP BY puuid, their_team",
            in_mode("series_id", "?1")
        ))?;
        let mut best: HashMap<String, (u64, String)> = HashMap::new();
        stmt.for_each(params![mode], |row| {
            let (puuid, team, n): (String, String, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
            let n = unsigned(n);
            match best.get_mut(&puuid) {
                Some(b) => {
                    if beats(n, &team, b) {
                        *b = (n, team);
                    }
                }
                None => {
                    best.insert(puuid, (n, team));
                }
            }
            Ok(())
        })?;
        let best = best.into_iter().map(|(k, (_, team))| (k, team)).collect();
        Ok(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;
    use crate::testdata::*;
    use crate::views::HistoryFilter;
    use journal_core::ids::LogTime;
    use journal_core::summary::GameRecord;

    #[test]
    fn a_three_way_tie_fed_in_reverse_picks_the_smallest_key() {
        let mut best = (2, "c".to_string());
        for team in ["b", "a"] {
            if beats(2, team, &best) {
                best = (2, team.to_string());
            }
        }
        assert_eq!(best.1, "a");
        assert!(!beats(2, "z", &best));
        assert!(beats(3, "z", &best));
    }

    const LT: [&str; 2] = ["lux", "thresh"];
    const OPP: [&str; 2] = ["akali", "yasuo"];

    fn reader(tmp: &tempfile::TempDir) -> Reader {
        Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap()
    }
    fn records(series: &str, opp: &str, theirs: [&str; 2], n: usize, wins: usize) -> Vec<GameRecord> {
        (0..n)
            .map(|i| {
                let mut r = rec(&format!("{series}-{i}"), series, LT, theirs, i < wins, 100);
                r.them.players[0].puuid = opp.into();
                r
            })
            .collect()
    }
    /// A set of `n` recorded games against `opp`, `wins` of them won, starting on day `day`.
    fn vs(j: &mut Journal, series: &str, opp: &str, day: i64, n: usize, wins: usize, closed: bool) {
        play_set(j, series, day * DAY, &records(series, opp, OPP, n, wins), closed);
    }
    fn name(j: &mut Journal, id: &str, name: &str) {
        j.put_name(id, name, LogTime(1)).unwrap();
    }
    fn ids(v: &RivalsView) -> Vec<&str> {
        v.rivals.iter().map(|r| r.id.as_str()).collect()
    }
    fn list(r: &Reader, sort: RivalSort, all: bool) -> Vec<String> {
        r.rivals(sort, all, None, None).unwrap().rivals.iter().map(|e| e.id.clone()).collect()
    }

    #[test]
    fn only_opponents_with_five_games_are_listed() {
        let (tmp, mut j) = fresh();
        vs(&mut j, "a", "a", 1, 9, 5, true);
        vs(&mut j, "b1", "b", 2, 2, 2, true);
        vs(&mut j, "b2", "b", 3, 2, 0, true);
        vs(&mut j, "c", "c", 4, 3, 3, true);
        let r = reader(&tmp);
        let v = r.rivals(RivalSort::Games, false, None, None).unwrap();
        assert_eq!((ids(&v), v.under), (vec!["a"], 2));
        let v = r.rivals(RivalSort::Games, true, None, None).unwrap();
        assert_eq!((ids(&v), v.under), (vec!["a", "b", "c"], 0));
        assert_eq!(v.rivals[0].games, "9 games");
    }

    #[test]
    fn games_played_counts_games_with_no_stats() {
        let (tmp, mut j) = fresh();
        let recs = records("s", "x", OPP, 2, 2);
        log_set(&mut j, "s", &["s-0", "s-1", "s-2", "s-3", "s-4"], DAY, true);
        let sid = journal_core::ids::SeriesId("s".into());
        for r in &recs {
            j.mark_recorded(&r.game, r, "me").unwrap();
            j.put_tags(&sid, r).unwrap();
        }
        put(&mut j, "s", DAY, &recs);
        let v = reader(&tmp).rivals(RivalSort::Games, false, None, None).unwrap();
        assert_eq!(ids(&v), ["x"]);
        let e = &v.rivals[0];
        assert_eq!((e.games.as_str(), e.record.as_str(), e.sets.as_str()), ("5 games", "1-0", "1 set"));
    }

    #[test]
    fn the_sorts() {
        let (tmp, mut j) = fresh();
        for (id, n) in [("a", "Ann"), ("b", "Bea"), ("c", "Cy"), ("d", "Dee"), ("e", "Eve")] {
            name(&mut j, id, n);
        }
        vs(&mut j, "a", "a", 10, 9, 3, true); // 0-1, 9 games
        vs(&mut j, "b1", "b", 20, 2, 2, true);
        vs(&mut j, "b2", "b", 21, 2, 2, true);
        vs(&mut j, "b3", "b", 22, 2, 0, true); // 2-1, 6 games
        vs(&mut j, "c1", "c", 4, 3, 2, true);
        vs(&mut j, "c2", "c", 5, 3, 1, true); // 1-1, 6 games
        vs(&mut j, "d", "d", 30, 5, 4, true); // 1-0, 5 games
        vs(&mut j, "e", "e", 31, 2, 2, true); // 1-0, 2 games: under the cut
        let r = reader(&tmp);
        assert_eq!(list(&r, RivalSort::Games, false), ["a", "b", "c", "d"]);
        assert_eq!(list(&r, RivalSort::Sets, false), ["b", "c", "a", "d"]);
        assert_eq!(list(&r, RivalSort::Winrate, false), ["d", "b", "c", "a"]);
        assert_eq!(list(&r, RivalSort::Winrate, true), ["d", "b", "c", "a", "e"]);
        assert_eq!(list(&r, RivalSort::Recent, false), ["d", "b", "a", "c"]);
        assert_eq!(list(&r, RivalSort::Games, true), ["a", "b", "c", "d", "e"]);
        let b = &r.rivals(RivalSort::Games, false, None, None).unwrap().rivals[1];
        assert_eq!((b.sets.as_str(), b.record.as_str(), b.pct.as_deref(), b.win, b.last_at_ms), ("3 sets", "2-1", Some("67%"), Some(67), 22 * DAY));
    }

    #[test]
    fn a_renamed_player_is_one_rival() {
        let (tmp, mut j) = fresh();
        j.put_name("x", "Old", LogTime(1)).unwrap();
        vs(&mut j, "s1", "x", 1, 3, 3, true);
        j.put_name("x", "New", LogTime(2)).unwrap();
        vs(&mut j, "s2", "x", 2, 3, 0, true);
        j.put_name("y", "ángel", LogTime(1)).unwrap();
        vs(&mut j, "s3", "y", 3, 5, 5, true);
        let r = reader(&tmp);
        let v = r.rivals(RivalSort::Games, false, Some("new"), None).unwrap();
        assert_eq!((ids(&v), v.rivals[0].name.as_str(), v.rivals[0].sets.as_str()), (vec!["x"], "New", "2 sets"));
        assert!(r.rivals(RivalSort::Games, false, Some("old"), None).unwrap().rivals.is_empty());
        assert_eq!(ids(&r.rivals(RivalSort::Games, false, Some("ÁNGEL"), None).unwrap()), ["y"]);
    }

    /// NAME-tag: names are shown without their tag, and players are told apart by id.
    #[test]
    fn name_tag_a_rival_with_the_same_name_as_another_stays_apart() {
        let (tmp, mut j) = fresh();
        name(&mut j, "a", "Ren#LAN");
        name(&mut j, "b", "Ren#NA1");
        vs(&mut j, "a", "a", 1, 6, 6, true);
        vs(&mut j, "b", "b", 2, 5, 0, true);
        let r = reader(&tmp);
        let found = |search| {
            let v = r.rivals(RivalSort::Games, false, search, None).unwrap();
            v.rivals.into_iter().map(|e| (e.id, e.name, e.record)).collect::<Vec<_>>()
        };
        let both = [("a", "Ren", "1-0"), ("b", "Ren", "0-1")].map(|(id, name, record)| (id.to_string(), name.to_string(), record.to_string()));
        assert_eq!(found(None), both);
        for riot_id in ["ren#na1", "Ren #NA1"] {
            assert_eq!(found(Some(riot_id)), both, "a whole Riot ID finds whoever the list calls that");
        }
        for tag in ["na1", "#na1"] {
            assert_eq!(found(Some(tag)), [], "what no page shows finds nobody");
        }
        let of = |opponent: &str| {
            let filter = HistoryFilter { opponent: Some(opponent.into()), ..HistoryFilter::default() };
            r.history_page(None, 20, LogTime(9 * DAY), &filter).unwrap().rows.len()
        };
        assert_eq!([of("ren"), of("Ren#LAN"), of("Ren #LAN"), of("lan")], [2, 2, 2, 0]);
    }

    #[test]
    fn search_ignores_the_cut() {
        let (tmp, mut j) = fresh();
        name(&mut j, "b", "Bea");
        vs(&mut j, "b", "b", 1, 4, 4, true);
        let r = reader(&tmp);
        assert!(r.rivals(RivalSort::Games, false, None, None).unwrap().rivals.is_empty());
        let v = r.rivals(RivalSort::Games, false, Some("bea"), None).unwrap();
        assert_eq!((ids(&v), v.under), (vec!["b"], 0));
    }

    #[test]
    fn an_enemy_duo_set_counts_for_both() {
        let (tmp, mut j) = fresh();
        let recs: Vec<GameRecord> = (0..5).map(|i| duo(&format!("d-{i}"), "d", "lux", i < 4)).collect();
        play_set(&mut j, "d", DAY, &recs, true);
        let v = reader(&tmp).rivals(RivalSort::Games, false, None, None).unwrap();
        assert_eq!(ids(&v), ["opp1", "opp2"]);
        let (a, b) = (&v.rivals[0], &v.rivals[1]);
        assert_eq!((a.record.as_str(), a.sets.as_str(), a.games.as_str()), ("1-0", "1 set", "5 games"));
        assert_eq!((&a.record, &a.faces, &a.last_at_ms), (&b.record, &b.faces, &b.last_at_ms));
        assert_eq!(a.faces.iter().map(|f| f.slug.as_str()).collect::<Vec<_>>(), ["akali", "vi"]);
    }

    #[test]
    fn a_rival_with_nothing_decided() {
        let (tmp, mut j) = fresh();
        vs(&mut j, "even", "x", 1, 2, 1, true);
        vs(&mut j, "open", "x", 2, 3, 2, false);
        let v = reader(&tmp).rivals(RivalSort::Games, false, None, None).unwrap();
        let e = &v.rivals[0];
        assert_eq!((e.record.as_str(), e.pct.clone(), e.win), ("0-0", None, None));
        assert_eq!((e.sets.as_str(), e.games.as_str(), e.last_at_ms), ("1 set", "5 games", 2 * DAY));
    }

    #[test]
    fn faces_are_the_most_played_team_and_ties_go_to_the_first_key() {
        let (tmp, mut j) = fresh();
        let mut recs = records("s", "x", ["vi", "ekko"], 2, 2);
        recs.extend(records("t", "x", ["akali", "yasuo"], 2, 2).into_iter().map(|mut r| {
            r.game.0 = format!("t-{}", r.game.0);
            r
        }));
        play_set(&mut j, "s", DAY, &recs[..2], true);
        play_set(&mut j, "t", 2 * DAY, &recs[2..], true);
        let v = reader(&tmp).rivals(RivalSort::Games, true, None, None).unwrap();
        assert_eq!(v.rivals[0].faces.iter().map(|f| f.slug.as_str()).collect::<Vec<_>>(), ["akali", "yasuo"]);
    }

    const NOW: LogTime = LogTime(100 * DAY);
    const TEAM_A: [&str; 2] = ["akali", "yasuo"];
    const TEAM_B: [&str; 2] = ["vi", "ekko"];
    const LS: [&str; 2] = ["lux", "sett"];

    /// A closed set against `x` on `day`: one game per letter of `pattern` (`w` won, `l` lost).
    fn set(j: &mut Journal, series: &str, day: i64, mine: [&str; 2], theirs: [&str; 2], pattern: &str) {
        set_with(j, series, day, mine, &vec![theirs; pattern.len()], pattern, true);
    }
    fn set_with(j: &mut Journal, series: &str, day: i64, mine: [&str; 2], theirs: &[[&str; 2]], pattern: &str, closed: bool) {
        let recs: Vec<GameRecord> = pattern
            .chars()
            .zip(theirs)
            .enumerate()
            .map(|(i, (c, t))| {
                let mut r = rec(&format!("{series}-{i}"), series, mine, *t, c == 'w', 100);
                r.them.players[0].puuid = "x".into();
                r
            })
            .collect();
        play_set(j, series, day * DAY, &recs, closed);
    }
    fn detail(r: &Reader, range: Range) -> RivalDetail {
        r.rival_detail("x", range, NOW, None).unwrap().unwrap()
    }
    fn slugs(faces: &[Face]) -> Vec<&str> {
        faces.iter().map(|f| f.slug.as_str()).collect()
    }

    #[test]
    fn the_page_of_a_rival() {
        let (tmp, mut j) = fresh();
        name(&mut j, "x", "Rival0001");
        set(&mut j, "s1", 1, LT, TEAM_A, "ww"); // won 2-0
        set(&mut j, "s2", 2, LT, TEAM_A, "wlw"); // won 2-1
        set(&mut j, "s3", 3, LS, TEAM_B, "lwl"); // lost 1-2
        set(&mut j, "s4", 4, LS, TEAM_B, "wl"); // even
        set(&mut j, "s5", 5, LS, TEAM_A, "ww"); // won 2-0
        let r = reader(&tmp);
        let d = detail(&r, Range::All);
        assert_eq!((d.id.as_str(), d.name.as_str()), ("x", "Rival0001"));
        assert_eq!(slugs(&d.faces), ["akali", "yasuo"]);
        assert_eq!((d.first_at_ms, d.last_at_ms, d.sets_total, d.empty), (DAY, 5 * DAY, 5, false));
        assert_eq!((d.sets.as_str(), d.sets_pct.as_deref(), d.sets_win), ("3-1", Some("75%"), Some(75)));
        assert_eq!((d.games.as_str(), d.games_pct.as_deref(), d.games_win), ("8-4", Some("67%"), Some(67)));
        assert_eq!((d.sets_played.as_str(), d.games_played.as_str()), ("5", "12"));
        let steps: Vec<(char, &str)> = d.steps.iter().map(|s| (s.result, s.score.as_str())).collect();
        assert_eq!(steps, [('w', "2-0"), ('w', "2-1"), ('l', "1-2"), ('e', "1-1"), ('w', "2-0")]);
        assert_eq!((d.steps_total, d.steps[0].series_id.as_str(), d.steps[0].started_at_ms), (5, "s1", DAY));
        // Their teams: A was the majority in 3 sets (all won), B in 2 (lost one, one even).
        let t: Vec<(&str, &str, &str, Option<u8>)> = d.their_teams.iter().map(|t| (t.key.as_str(), t.sets.as_str(), t.record.as_str(), t.win)).collect();
        assert_eq!(t, [("akali+yasuo", "3", "3-0", Some(100)), ("ekko+vi", "2", "0-1", Some(0))]);
        assert_eq!(slugs(&d.their_teams[0].faces), ["akali", "yasuo"]);
        assert_eq!(d.their_teams[0].fuse, Some(r.fuse_name("freestyle")));
        // Your teams: lux+thresh in 2 sets (both won), lux+sett in 3 (won, lost, even).
        let m: Vec<(&str, &str, &str)> = d.my_teams.iter().map(|t| (t.key.as_str(), t.sets.as_str(), t.record.as_str())).collect();
        assert_eq!(m, [("lux+sett", "3", "1-1"), ("lux+thresh", "2", "2-0")]);
        assert_eq!(d.my_teams[0].fuse, Some(r.fuse_name("2x-assist")));
        let rows: Vec<&str> = d.sets_rows.iter().map(|s| s.series_id.as_str()).collect();
        assert_eq!(rows, ["s5", "s4", "s3", "s2", "s1"]);
        assert_eq!(d.sets_rows[0].score, Some((2, 0)));
    }

    #[test]
    fn a_swap_set_counts_once_for_the_majority_team() {
        let (tmp, mut j) = fresh();
        let ahri: [&str; 2] = ["ahri", "akali"];
        let yasuo: [&str; 2] = ["yasuo", "ekko"];
        set_with(&mut j, "s", 1, LT, &[ahri, yasuo, yasuo], "wwl", true);
        // A tie (one game each) goes to the team played first.
        set_with(&mut j, "t", 2, LT, &[ahri, yasuo], "wl", true);
        let d = detail(&reader(&tmp), Range::All);
        let t: Vec<(&str, &str, &str)> = d.their_teams.iter().map(|t| (t.key.as_str(), t.sets.as_str(), t.record.as_str())).collect();
        assert_eq!(t, [("ekko+yasuo", "1", "1-0"), ("ahri+akali", "1", "0-0")]);
        assert_eq!(slugs(&d.faces), ["ekko", "yasuo"]);
        assert_eq!(d.my_teams.len(), 1);
        assert_eq!((d.my_teams[0].sets.as_str(), d.sets_played.as_str()), ("2", "2"));
    }

    #[test]
    fn the_line_keeps_the_newest_forty() {
        let (tmp, mut j) = fresh();
        for i in 0..52 {
            set(&mut j, &format!("c{i:02}"), i + 1, LT, TEAM_A, "w");
        }
        set_with(&mut j, "open", 60, LT, &[TEAM_A], "w", false);
        let d = detail(&reader(&tmp), Range::All);
        assert_eq!((d.steps.len(), d.steps_total, d.sets_total), (40, 52, 53));
        assert_eq!(d.sets_rows.len(), usize::try_from(RIVAL_SETS_SHOWN).unwrap());
        assert_eq!((d.steps[0].series_id.as_str(), d.steps[39].series_id.as_str()), ("c12", "c51"));
        assert!(d.steps.iter().all(|s| s.series_id != "open"));
        // The open set is a row, and its game counts as played but not as a set.
        assert_eq!(d.sets_rows[0].series_id, "open");
        assert_eq!((d.sets_played.as_str(), d.games_played.as_str(), d.sets.as_str()), ("52", "53", "52-0"));
    }

    #[test]
    fn the_range_narrows_the_page_not_the_meetings() {
        let (tmp, mut j) = fresh();
        set(&mut j, "old", 60, LT, TEAM_A, "ww");
        set(&mut j, "mid", 80, LT, TEAM_B, "lw");
        set(&mut j, "new", 98, LT, TEAM_A, "wl");
        let r = reader(&tmp);
        let d = detail(&r, Range::Days7);
        assert_eq!((d.sets_total, d.first_at_ms, d.last_at_ms), (3, 60 * DAY, 98 * DAY));
        assert_eq!((d.sets_played.as_str(), d.games_played.as_str(), d.games.as_str()), ("1", "2", "1-1"));
        assert_eq!((d.steps.len(), d.sets_rows.len(), d.their_teams.len(), d.my_teams.len()), (1, 1, 1, 1));
        assert_eq!(d.sets_rows[0].series_id, "new");
        let d = detail(&r, Range::Days30);
        assert_eq!((d.sets_played.as_str(), d.sets_rows.len()), ("2", 2));
        assert_eq!(detail(&r, Range::All).sets_rows.len(), 3);
    }

    #[test]
    fn an_empty_range_says_so() {
        let (tmp, mut j) = fresh();
        name(&mut j, "x", "Rival0001");
        set(&mut j, "a", 70, LT, TEAM_B, "ww");
        set(&mut j, "b", 80, LT, TEAM_A, "wl");
        set(&mut j, "c", 80, LT, TEAM_A, "w");
        let d = detail(&reader(&tmp), Range::Days7);
        assert!(d.empty);
        assert_eq!((d.sets.as_str(), d.games.as_str(), d.sets_played.as_str(), d.games_played.as_str()), ("0-0", "0-0", "0", "0"));
        assert_eq!((d.sets_pct, d.sets_win, d.games_pct, d.games_win), (None, None, None, None));
        assert!(d.steps.is_empty() && d.sets_rows.is_empty() && d.their_teams.is_empty() && d.my_teams.is_empty());
        assert_eq!((d.steps_total, d.name.as_str(), d.first_at_ms, d.last_at_ms, d.sets_total), (0, "Rival0001", 70 * DAY, 80 * DAY, 3));
        assert_eq!(slugs(&d.faces), ["akali", "yasuo"]);
    }

    #[test]
    fn a_stranger_has_no_page() {
        let (tmp, mut j) = fresh();
        set(&mut j, "a", 1, LT, TEAM_A, "ww");
        assert!(reader(&tmp).rival_detail("nobody", Range::All, NOW, None).unwrap().is_none());
    }

    #[test]
    fn a_rebuild_gives_the_same_rival() {
        #[path = "../../../../tests/common/mod.rs"]
        mod common;
        use journal_core::ids::GameId;
        use journal_core::roster::Roster;
        use crate::pipeline::{apply_summary, Pipeline};
        use crate::runlog::RunHeader;

        let (_tmp, data) = common::fixture_data_dir();
        let mut state = crate::state::StateDb::open(&data.state_db()).unwrap();
        state.add_identity(common::FIXTURE_SELF, LogTime(0)).unwrap();
        let snapshot = || {
            let r = Reader::open(&data.journal_db()).unwrap().unwrap();
            let by_games = r.rivals(RivalSort::Games, true, None, None).unwrap();
            let by_recent = r.rivals(RivalSort::Recent, true, None, None).unwrap();
            // Just after the newest set, so the 30 day pages hold data.
            let now = LogTime(by_games.rivals.iter().map(|e| e.last_at_ms).max().unwrap() + 1000);
            let pages: Vec<_> = by_games
                .rivals
                .iter()
                .map(|e| (r.rival_detail(&e.id, Range::All, now, None).unwrap().unwrap(), r.rival_detail(&e.id, Range::Days30, now, None).unwrap().unwrap()))
                .collect();
            assert!(pages.iter().any(|p| !p.1.empty), "some 30 day page has data");
            let conn = rusqlite::Connection::open(data.journal_db()).unwrap();
            type Row = (String, String, i64, Option<String>, Option<String>, i64);
            let rows: Vec<Row> = conn
                .prepare("SELECT game_id, puuid, started_at, their_team, my_team, won FROM game_opps ORDER BY game_id, puuid")
                .unwrap()
                .query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?)))
                .unwrap()
                .map(|x| x.unwrap())
                .collect();
            (
                serde_json::to_string(&by_games).unwrap(),
                serde_json::to_string(&by_recent).unwrap(),
                serde_json::to_string(&pages).unwrap(),
                rows,
            )
        };

        // The live way: every log line through the pipeline, then every summary, then each summary once more.
        let mut journal = crate::journal::Journal::create(&data.journal_db()).unwrap();
        for (index, path) in common::log_files().iter().enumerate() {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()), &mut text).unwrap();
            let lines: Vec<&str> = text.split('\n').filter(|l| !l.is_empty()).collect();
            let first = journal_core::log::line_time(lines[0]).unwrap();
            let last = journal_core::log::line_time(lines[lines.len() - 1]).unwrap();
            let mut pipeline = Pipeline::new(&format!("run-{index}"), &RunHeader { file_id: index as u64 + 1, start: 0, opened_at: first });
            for (i, line) in lines.iter().enumerate() {
                pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap();
            }
            pipeline.closed(&mut journal, LogTime(last.0 + 1)).unwrap();
        }
        let roster = Roster::bundled();
        let identities = vec![common::FIXTURE_SELF.to_string()];
        let mut games: Vec<GameId> = std::fs::read_dir(data.summaries_dir())
            .unwrap()
            .map(|e| GameId(e.unwrap().file_name().to_string_lossy().trim_end_matches(".summary").to_string()))
            .collect();
        games.sort();
        for _ in 0..2 {
            for game in &games {
                apply_summary(&mut journal, &data, game, &identities, &roster).unwrap();
            }
        }
        drop(journal);
        let live = snapshot();
        assert!(!live.0.contains("\"rivals\":[]"), "the fixtures have opponents");
        assert!(!live.3.is_empty(), "the fixtures have game_opps rows");

        drop(crate::rebuild::rebuild(&data, &state).unwrap());
        assert_eq!(snapshot(), live);
    }

    #[test]
    fn an_empty_journal() {
        let (tmp, _j) = fresh();
        let v = reader(&tmp).rivals(RivalSort::Games, false, None, None).unwrap();
        assert_eq!((v.rivals.len(), v.under), (0, 0));
    }

    #[test]
    fn trn_rivals_a_mode_counts_as_a_journal_of_its_sets_alone() {
        let now = LogTime(100 * DAY);
        let (tmp, _j) = every_mode(None);
        let r = reader(&tmp);
        for mode in EVERY_MODE {
            let (lone_tmp, _lone) = every_mode(Some(mode));
            let lone = reader(&lone_tmp);
            let cut = matches!(mode, "casual" | "private");
            for sort in [RivalSort::Games, RivalSort::Sets, RivalSort::Winrate, RivalSort::Recent] {
                let alone = lone.rivals(sort, !cut, None, None).unwrap();
                assert_eq!(r.rivals(sort, false, None, Some(mode)).unwrap(), alone, "{mode} {sort:?}");
                assert_eq!(r.rivals(sort, false, Some("O"), Some(mode)).unwrap(), lone.rivals(sort, false, Some("O"), None).unwrap());
            }
            for id in ["foe", "other", "once", "nobody"] {
                for range in [Range::Days7, Range::Days30, Range::All] {
                    let alone = lone.rival_detail(id, range, now, None).unwrap();
                    assert_eq!(r.rival_detail(id, range, now, Some(mode)).unwrap(), alone, "{mode} {id} {range:?}");
                }
            }
        }
    }

    #[test]
    fn trn_rivals_only_tournaments_list_everyone_met() {
        let (tmp, _j) = every_mode(None);
        let r = reader(&tmp);
        let listed = |mode| {
            let view = r.rivals(RivalSort::Games, false, None, Some(mode)).unwrap();
            (view.rivals.iter().map(|e| (e.id.clone(), e.games.clone())).collect::<Vec<_>>(), view.under)
        };
        let of = |rows: &[(&str, &str)]| rows.iter().map(|(id, games)| ((*id).to_string(), (*games).to_string())).collect::<Vec<_>>();
        assert_eq!(listed("tournament"), (of(&[("foe", "5 games"), ("other", "2 games")]), 0));
        assert_eq!(listed("series:open"), (of(&[("foe", "2 games"), ("other", "2 games")]), 0), "a set of two brackets is in both");
        assert_eq!(listed("private"), (of(&[("other", "6 games")]), 1));
        assert_eq!(r.rival_detail("once", Range::All, LogTime(100 * DAY), Some("tournament")).unwrap(), None);
    }
}
