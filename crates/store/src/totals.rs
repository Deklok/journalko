//! Kept totals: per team, character, partner and opposing character, plus the narrow per-game rows
//! that answer the 7 and 30 day ranges.
//!
//! Every kept table is a sum over sets. Each set's share of it (its *contribution*) is stored in
//! `set_contrib`, and whenever the set changes (a summary arrives, the set closes, or it turns out
//! to be cabinet training) the old share is taken out and the new one put in. Applying the same
//! set twice therefore changes nothing. `best_combo` and `last_at` are maxima: while a set's games
//! only grow they just rise; when a game leaves (the set is dropped, or a summary stops reading)
//! they are read again from the per-game rows for the keys that game touched.
//!
//! Counting rules: games count for the team and characters played in them. A closed set
//! counts once for the team played in most of its games (the first such team on a tie) and once
//! for every character the player played in it; won when wins > losses, lost when losses > wins,
//! in neither column when even. An open set counts its games, not yet as a set (a live set shows
//! `0-0` sets). A game where the player controls one champion (a duo) counts for that character
//! and for no team.

use std::collections::BTreeMap;

use journal_core::derive::score;
use journal_core::ids::{LogTime, SeriesId};
use journal_core::summary::{champ_key, GameRecord};
use crate::db::{params, Db, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::journal::Journal;
use crate::{Result, StoreError};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamTotal {
    pub team: String,
    pub sets_won: i64,
    pub sets_lost: i64,
    pub games_won: i64,
    pub games_lost: i64,
    pub length_s: i64,
    pub last_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamFuse {
    pub team: String,
    pub fuse: String,
    pub games: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharTotal {
    pub champ: String,
    pub sets_won: i64,
    pub sets_lost: i64,
    pub games_won: i64,
    pub games_lost: i64,
    pub seconds: i64,
    pub damage: i64,
    pub clean_hits: i64,
    pub punish_hits: i64,
    pub throws: i64,
    pub blocked: i64,
    pub saves: i64,
    pub best_combo: i64,
    pub length_s: i64,
    pub last_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharSpecial {
    pub champ: String,
    pub name: String,
    pub total: i64,
    pub games: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerTotal {
    pub champ: String,
    pub partner: String,
    pub games_won: i64,
    pub games_lost: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersusTotal {
    pub champ: String,
    pub their_champ: String,
    pub games_won: i64,
    pub games_lost: i64,
}

/// Lab time per team (the pair, whatever the fuse), from `lab_games`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabTeamTotal {
    pub team: String,
    pub active_ms: i64,
    pub sessions: i64,
    pub last_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabTeamFuse {
    pub team: String,
    pub fuse: String,
    pub sessions: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptTotals {
    pub teams: Vec<TeamTotal>,
    pub team_fuses: Vec<TeamFuse>,
    pub chars: Vec<CharTotal>,
    pub specials: Vec<CharSpecial>,
    pub partners: Vec<PartnerTotal>,
    pub versus: Vec<VersusTotal>,
    /// Lab tables: kept per lab game, not per set, so a set's stored share never holds them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lab_teams: Vec<LabTeamTotal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lab_fuses: Vec<LabTeamFuse>,
}

/// One set's share of the kept tables, stored as JSON in `set_contrib`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Contrib {
    /// The recorded games it was built from, so their per-game rows can be replaced.
    games: Vec<String>,
    /// The set's majority team, `None` when every game was a duo game.
    team: Option<String>,
    chars: Vec<String>,
    wins: u32,
    losses: u32,
    closed: bool,
    /// The games' share (no sets counted here; `effect` adds the set).
    totals: KeptTotals,
}

struct GameRows {
    champs: Vec<ChampRow>,
    versus: Vec<(String, String)>,
    special: Vec<(String, String, i64)>,
    opps: Vec<OppRow>,
}

struct OppRow {
    puuid: String,
    their_team: Option<String>,
    their_fuse: String,
    my_team: Option<String>,
    my_fuse: String,
}

struct ChampRow {
    champ: String,
    team: Option<String>,
    partner: Option<String>,
    fuse: String,
    seconds: i64,
    damage: i64,
    clean_hits: i64,
    punish_hits: i64,
    throws: i64,
    blocked: i64,
    saves: i64,
    max_combo: i64,
}

fn won_lost(won: bool) -> (i64, i64) {
    if won { (1, 0) } else { (0, 1) }
}

/// The player's champions of one game, one per key (a repeated key keeps its first entry).
fn game_rows(record: &GameRecord) -> GameRows {
    let team = record.my_team();
    let fuse = champ_key(&record.me.fuse);
    let mut mine: Vec<(String, &journal_core::summary::ChampRecord)> = Vec::new();
    for c in record.my_champs() {
        let key = champ_key(&c.champ);
        if !mine.iter().any(|(k, _)| *k == key) {
            mine.push((key, c));
        }
    }
    let mut theirs: Vec<String> = Vec::new();
    for c in record.them.played() {
        let key = champ_key(&c.champ);
        if !theirs.contains(&key) {
            theirs.push(key);
        }
    }
    let partner_of = |key: &str| -> Option<String> {
        match mine.as_slice() {
            [(a, _), (b, _)] => Some(if a == key { b.clone() } else { a.clone() }),
            _ => None,
        }
    };
    let mut rows = GameRows { champs: Vec::new(), versus: Vec::new(), special: Vec::new(), opps: Vec::new() };
    let their_team = record.their_team();
    let their_fuse = champ_key(&record.them.fuse);
    for p in &record.them.players {
        let puuid = p.puuid.to_lowercase();
        if !rows.opps.iter().any(|o| o.puuid == puuid) {
            rows.opps.push(OppRow {
                puuid,
                their_team: their_team.clone(),
                their_fuse: their_fuse.clone(),
                my_team: team.clone(),
                my_fuse: fuse.clone(),
            });
        }
    }
    for (key, c) in &mine {
        rows.champs.push(ChampRow {
            champ: key.clone(),
            team: team.clone(),
            partner: partner_of(key),
            fuse: fuse.clone(),
            seconds: i64::from(c.seconds),
            damage: i64::from(c.stats.damage),
            clean_hits: i64::from(c.stats.clean_hits),
            punish_hits: i64::from(c.stats.punish_hits),
            throws: i64::from(c.stats.throws),
            blocked: i64::from(c.stats.blocked),
            saves: i64::from(c.stats.saves),
            max_combo: i64::from(c.stats.max_combo),
        });
        for t in &theirs {
            rows.versus.push((key.clone(), t.clone()));
        }
        let mut seen: Vec<&str> = Vec::new();
        for (name, value) in &c.special {
            if !seen.contains(&name.as_str()) {
                seen.push(name);
                rows.special.push((key.clone(), name.clone(), *value));
            }
        }
    }
    rows
}

/// Adds `add` into the row of `map` under `key`, created from `make` when missing.
fn bump<K: Ord + Clone, V>(map: &mut BTreeMap<K, V>, key: K, make: impl FnOnce() -> V, add: impl FnOnce(&mut V)) {
    add(map.entry(key).or_insert_with(make));
}

/// Builds the set's contribution and its per-game rows from its recorded games (in `idx` order).
fn contribution(records: &[GameRecord], starts: &[i64], closed: bool) -> (Contrib, Vec<GameRows>) {
    let mut teams: BTreeMap<String, TeamTotal> = BTreeMap::new();
    let mut fuses: BTreeMap<(String, String), TeamFuse> = BTreeMap::new();
    let mut chars: BTreeMap<String, CharTotal> = BTreeMap::new();
    let mut specials: BTreeMap<(String, String), CharSpecial> = BTreeMap::new();
    let mut partners: BTreeMap<(String, String), PartnerTotal> = BTreeMap::new();
    let mut versus: BTreeMap<(String, String), VersusTotal> = BTreeMap::new();
    let mut team_games: Vec<(String, u32)> = Vec::new();
    let mut all_rows = Vec::new();
    for (record, &at) in records.iter().zip(starts) {
        let rows = game_rows(record);
        let (w, l) = won_lost(record.won);
        let length = i64::from(record.length_s);
        if let Some(team) = rows.champs.first().and_then(|c| c.team.clone()) {
            match team_games.iter_mut().find(|(t, _)| *t == team) {
                Some((_, n)) => *n += 1,
                None => team_games.push((team.clone(), 1)),
            }
            let fuse = rows.champs[0].fuse.clone();
            bump(&mut teams, team.clone(), || TeamTotal { team: team.clone(), ..Default::default() }, |t| {
                t.games_won += w;
                t.games_lost += l;
                t.length_s += length;
                t.last_at = t.last_at.max(at);
            });
            bump(&mut fuses, (team.clone(), fuse.clone()), || TeamFuse { team, fuse, games: 0 }, |f| f.games += 1);
        }
        for c in &rows.champs {
            bump(&mut chars, c.champ.clone(), || CharTotal { champ: c.champ.clone(), ..Default::default() }, |t| {
                t.games_won += w;
                t.games_lost += l;
                t.seconds += c.seconds;
                t.damage += c.damage;
                t.clean_hits += c.clean_hits;
                t.punish_hits += c.punish_hits;
                t.throws += c.throws;
                t.blocked += c.blocked;
                t.saves += c.saves;
                t.best_combo = t.best_combo.max(c.max_combo);
                t.length_s += length;
                t.last_at = t.last_at.max(at);
            });
            if let Some(p) = &c.partner {
                let make = || PartnerTotal { champ: c.champ.clone(), partner: p.clone(), ..Default::default() };
                bump(&mut partners, (c.champ.clone(), p.clone()), make, |t| {
                    t.games_won += w;
                    t.games_lost += l;
                });
            }
        }
        for (mine, theirs) in &rows.versus {
            let make = || VersusTotal { champ: mine.clone(), their_champ: theirs.clone(), ..Default::default() };
            bump(&mut versus, (mine.clone(), theirs.clone()), make, |t| {
                t.games_won += w;
                t.games_lost += l;
            });
        }
        for (champ, name, value) in &rows.special {
            let make = || CharSpecial { champ: champ.clone(), name: name.clone(), ..Default::default() };
            bump(&mut specials, (champ.clone(), name.clone()), make, |t| {
                t.total += value;
                t.games += 1;
            });
        }
        all_rows.push(rows);
    }
    let mut majority: Option<(String, u32)> = None;
    for (team, n) in &team_games {
        if majority.as_ref().is_none_or(|(_, best)| n > best) {
            majority = Some((team.clone(), *n));
        }
    }
    let (wins, losses) = score(records);
    let contrib = Contrib {
        games: records.iter().map(|r| r.game.0.clone()).collect(),
        team: majority.map(|(t, _)| t),
        chars: chars.keys().cloned().collect(),
        wins,
        losses,
        closed,
        totals: KeptTotals {
            teams: teams.into_values().collect(),
            team_fuses: fuses.into_values().collect(),
            chars: chars.into_values().collect(),
            specials: specials.into_values().collect(),
            partners: partners.into_values().collect(),
            versus: versus.into_values().collect(),
            lab_teams: Vec::new(),
            lab_fuses: Vec::new(),
        },
    };
    (contrib, all_rows)
}

/// `w`, `l` or `e` for a closed set, `o` while it is open.
fn result_of(c: &Contrib) -> &'static str {
    if !c.closed {
        "o"
    } else if c.wins > c.losses {
        "w"
    } else if c.losses > c.wins {
        "l"
    } else {
        "e"
    }
}

/// Everything the contribution adds to the kept tables, the set itself included.
fn effect(c: &Contrib) -> KeptTotals {
    let mut out = c.totals.clone();
    let (sw, sl) = match result_of(c) {
        "w" => (1, 0),
        "l" => (0, 1),
        _ => return out,
    };
    if let Some(team) = &c.team {
        match out.teams.iter_mut().find(|t| t.team == *team) {
            Some(t) => {
                t.sets_won += sw;
                t.sets_lost += sl;
            }
            None => out.teams.push(TeamTotal { team: team.clone(), sets_won: sw, sets_lost: sl, ..Default::default() }),
        }
    }
    for champ in &c.chars {
        if let Some(t) = out.chars.iter_mut().find(|t| t.champ == *champ) {
            t.sets_won += sw;
            t.sets_lost += sl;
        }
    }
    out
}

fn to_json(c: &Contrib) -> Result<String> {
    serde_json::to_string(c).map_err(|e| StoreError::Other(e.to_string()))
}

fn load(conn: &dyn Db, series: &SeriesId) -> Result<Option<Contrib>> {
    let text: Option<String> =
        conn.query_row("SELECT contrib FROM set_contrib WHERE series_id = ?1", [&series.0], |r| r.get(0)).optional()?;
    match text {
        Some(t) => serde_json::from_str(&t).map(Some).map_err(|e| StoreError::Other(format!("set_contrib: {e}"))),
        None => Ok(None),
    }
}

/// Takes `old` out of the kept tables of `account` and puts `new` in. Rows left with no counts are deleted.
fn change(conn: &dyn Db, account: &str, old: Option<&Contrib>, new: Option<&Contrib>) -> Result<()> {
    let old = old.map(effect).unwrap_or_default();
    let new = new.map(effect).unwrap_or_default();

    let mut teams: BTreeMap<String, TeamTotal> = BTreeMap::new();
    for (t, sign) in old.teams.iter().map(|t| (t, -1)).chain(new.teams.iter().map(|t| (t, 1))) {
        let d = teams.entry(t.team.clone()).or_insert_with(|| TeamTotal { team: t.team.clone(), ..Default::default() });
        d.sets_won += sign * t.sets_won;
        d.sets_lost += sign * t.sets_lost;
        d.games_won += sign * t.games_won;
        d.games_lost += sign * t.games_lost;
        d.length_s += sign * t.length_s;
        if sign > 0 {
            d.last_at = d.last_at.max(t.last_at);
        }
    }
    let mut stmt = conn.prepare(
        "INSERT INTO team_totals(account, team, sets_won, sets_lost, games_won, games_lost, length_s, last_at) \
         VALUES (?8, ?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(account, team) DO UPDATE SET \
         sets_won = sets_won + excluded.sets_won, sets_lost = sets_lost + excluded.sets_lost, \
         games_won = games_won + excluded.games_won, games_lost = games_lost + excluded.games_lost, \
         length_s = length_s + excluded.length_s, last_at = max(last_at, excluded.last_at)",
    )?;
    for d in teams.values() {
        if (d.sets_won, d.sets_lost, d.games_won, d.games_lost, d.length_s) != (0, 0, 0, 0, 0) {
            stmt.execute(params![d.team, d.sets_won, d.sets_lost, d.games_won, d.games_lost, d.length_s, d.last_at, account])?;
        }
    }

    let mut fuses: BTreeMap<(String, String), i64> = BTreeMap::new();
    for (f, sign) in old.team_fuses.iter().map(|f| (f, -1)).chain(new.team_fuses.iter().map(|f| (f, 1))) {
        *fuses.entry((f.team.clone(), f.fuse.clone())).or_default() += sign * f.games;
    }
    let mut stmt = conn.prepare(
        "INSERT INTO team_fuses(account, team, fuse, games) VALUES (?4, ?1, ?2, ?3) \
         ON CONFLICT(account, team, fuse) DO UPDATE SET games = games + excluded.games",
    )?;
    for ((team, fuse), games) in &fuses {
        if *games != 0 {
            stmt.execute(params![team, fuse, games, account])?;
        }
    }

    let mut chars: BTreeMap<String, CharTotal> = BTreeMap::new();
    for (t, sign) in old.chars.iter().map(|t| (t, -1)).chain(new.chars.iter().map(|t| (t, 1))) {
        let d = chars.entry(t.champ.clone()).or_insert_with(|| CharTotal { champ: t.champ.clone(), ..Default::default() });
        d.sets_won += sign * t.sets_won;
        d.sets_lost += sign * t.sets_lost;
        d.games_won += sign * t.games_won;
        d.games_lost += sign * t.games_lost;
        d.seconds += sign * t.seconds;
        d.damage += sign * t.damage;
        d.clean_hits += sign * t.clean_hits;
        d.punish_hits += sign * t.punish_hits;
        d.throws += sign * t.throws;
        d.blocked += sign * t.blocked;
        d.saves += sign * t.saves;
        d.length_s += sign * t.length_s;
        if sign > 0 {
            d.best_combo = d.best_combo.max(t.best_combo);
            d.last_at = d.last_at.max(t.last_at);
        }
    }
    let mut stmt = conn.prepare(
        "INSERT INTO char_totals(account, champ, sets_won, sets_lost, games_won, games_lost, seconds, damage, clean_hits, \
           punish_hits, throws, blocked, saves, best_combo, length_s, last_at) \
         VALUES (?16, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15) ON CONFLICT(account, champ) DO UPDATE SET \
         sets_won = sets_won + excluded.sets_won, sets_lost = sets_lost + excluded.sets_lost, \
         games_won = games_won + excluded.games_won, games_lost = games_lost + excluded.games_lost, \
         seconds = seconds + excluded.seconds, damage = damage + excluded.damage, \
         clean_hits = clean_hits + excluded.clean_hits, punish_hits = punish_hits + excluded.punish_hits, \
         throws = throws + excluded.throws, blocked = blocked + excluded.blocked, saves = saves + excluded.saves, \
         best_combo = max(best_combo, excluded.best_combo), length_s = length_s + excluded.length_s, \
         last_at = max(last_at, excluded.last_at)",
    )?;
    for d in chars.values() {
        let counts = [d.sets_won, d.sets_lost, d.games_won, d.games_lost, d.seconds, d.damage, d.clean_hits];
        let more = [d.punish_hits, d.throws, d.blocked, d.saves, d.length_s];
        if counts.iter().chain(more.iter()).any(|v| *v != 0) {
            stmt.execute(params![
                d.champ, d.sets_won, d.sets_lost, d.games_won, d.games_lost, d.seconds, d.damage, d.clean_hits,
                d.punish_hits, d.throws, d.blocked, d.saves, d.best_combo, d.length_s, d.last_at, account
            ])?;
        }
    }

    let mut specials: BTreeMap<(String, String), (i64, i64)> = BTreeMap::new();
    for (t, sign) in old.specials.iter().map(|t| (t, -1)).chain(new.specials.iter().map(|t| (t, 1))) {
        let d = specials.entry((t.champ.clone(), t.name.clone())).or_default();
        d.0 += sign * t.total;
        d.1 += sign * t.games;
    }
    let mut stmt = conn.prepare(
        "INSERT INTO char_special(account, champ, name, total, games) VALUES (?5, ?1, ?2, ?3, ?4) \
         ON CONFLICT(account, champ, name) DO UPDATE SET total = total + excluded.total, games = games + excluded.games",
    )?;
    for ((champ, name), (total, games)) in &specials {
        if (*total, *games) != (0, 0) {
            stmt.execute(params![champ, name, total, games, account])?;
        }
    }

    let pair = |rows: &mut BTreeMap<(String, String), (i64, i64)>, a: &str, b: &str, w: i64, l: i64, sign: i64| {
        let d = rows.entry((a.to_string(), b.to_string())).or_default();
        d.0 += sign * w;
        d.1 += sign * l;
    };
    let mut partners = BTreeMap::new();
    for (t, sign) in old.partners.iter().map(|t| (t, -1)).chain(new.partners.iter().map(|t| (t, 1))) {
        pair(&mut partners, &t.champ, &t.partner, t.games_won, t.games_lost, sign);
    }
    let mut versus = BTreeMap::new();
    for (t, sign) in old.versus.iter().map(|t| (t, -1)).chain(new.versus.iter().map(|t| (t, 1))) {
        pair(&mut versus, &t.champ, &t.their_champ, t.games_won, t.games_lost, sign);
    }
    for (table, other, rows) in [("partner_totals", "partner", &partners), ("versus_totals", "their_champ", &versus)] {
        let mut stmt = conn.prepare(&format!(
            "INSERT INTO {table}(account, champ, {other}, games_won, games_lost) VALUES (?5, ?1, ?2, ?3, ?4) \
             ON CONFLICT(account, champ, {other}) DO UPDATE SET games_won = games_won + excluded.games_won, \
             games_lost = games_lost + excluded.games_lost"
        ))?;
        for ((a, b), (w, l)) in rows {
            if (*w, *l) != (0, 0) {
                stmt.execute(params![a, b, w, l, account])?;
            }
        }
    }

    conn.execute_batch(
        "DELETE FROM team_totals WHERE sets_won = 0 AND sets_lost = 0 AND games_won = 0 AND games_lost = 0;
         DELETE FROM team_fuses WHERE games = 0;
         DELETE FROM char_totals WHERE sets_won = 0 AND sets_lost = 0 AND games_won = 0 AND games_lost = 0;
         DELETE FROM char_special WHERE games = 0;
         DELETE FROM partner_totals WHERE games_won = 0 AND games_lost = 0;
         DELETE FROM versus_totals WHERE games_won = 0 AND games_lost = 0;",
    )?;
    Ok(())
}

/// The maxima of these characters and teams, read again from the per-game rows. Needed only when a
/// game left the kept tables: a maximum cannot be taken out like a count.
fn reread_maxima(conn: &dyn Db, account: &str, gone: &[&Contrib]) -> Result<()> {
    let mut chars: Vec<&str> = gone.iter().flat_map(|c| c.totals.chars.iter().map(|t| t.champ.as_str())).collect();
    let mut teams: Vec<&str> = gone.iter().flat_map(|c| c.totals.teams.iter().map(|t| t.team.as_str())).collect();
    chars.sort_unstable();
    chars.dedup();
    teams.sort_unstable();
    teams.dedup();
    let mut stmt = conn.prepare(
        "UPDATE char_totals SET \
           best_combo = coalesce((SELECT max(max_combo) FROM game_champs WHERE champ = ?1 AND account = ?2), 0), \
           last_at = coalesce((SELECT max(started_at) FROM game_champs WHERE champ = ?1 AND account = ?2), 0) \
         WHERE champ = ?1 AND account = ?2",
    )?;
    for c in chars {
        stmt.execute(params![c, account])?;
    }
    let mut stmt = conn.prepare(
        "UPDATE team_totals SET \
           last_at = coalesce((SELECT max(started_at) FROM game_champs WHERE team = ?1 AND account = ?2), 0) \
         WHERE team = ?1 AND account = ?2",
    )?;
    for t in teams {
        stmt.execute(params![t, account])?;
    }
    Ok(())
}

fn delete_game_rows(conn: &dyn Db, games: &[String]) -> Result<()> {
    for table in ["game_champs", "game_versus", "game_special", "game_opps"] {
        let mut stmt = conn.prepare(&format!("DELETE FROM {table} WHERE game_id = ?1"))?;
        for g in games {
            stmt.execute([g])?;
        }
    }
    Ok(())
}

fn delete_opp_rows(conn: &dyn Db, games: &[String]) -> Result<()> {
    let mut stmt = conn.prepare("DELETE FROM game_opps WHERE game_id = ?1")?;
    for g in games {
        stmt.execute([g])?;
    }
    Ok(())
}

fn insert_opp_rows(
    conn: &dyn Db,
    account: &str,
    series: &SeriesId,
    records: &[GameRecord],
    starts: &[i64],
    rows: &[GameRows],
) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT OR REPLACE INTO game_opps(game_id, series_id, started_at, puuid, their_team, their_fuse, my_team, my_fuse, won, account) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?;
    for ((record, at), game) in records.iter().zip(starts).zip(rows) {
        for o in &game.opps {
            stmt.execute(params![
                record.game.0, series.0, at, o.puuid, o.their_team, o.their_fuse, o.my_team, o.my_fuse, i64::from(record.won), account
            ])?;
        }
    }
    Ok(())
}

/// Replaces the set's contribution with the one its recorded games (in `idx` order) make now.
/// Runs inside the caller's batch.
pub(crate) fn put_set_totals(j: &mut Journal, series: &SeriesId, started_at: LogTime, records: &[GameRecord]) -> Result<()> {
    let conn = j.connection();
    let (closed, account): (bool, String) = conn
        .query_row("SELECT closed_at IS NOT NULL, account FROM sets WHERE series_id = ?1", [&series.0], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .unwrap_or_default();
    let account = account.as_str();
    let mut starts = Vec::with_capacity(records.len());
    {
        let mut stmt = conn.prepare("SELECT started_at FROM games WHERE game_id = ?1")?;
        for r in records {
            let at: Option<i64> = stmt.query_row([&r.game.0], |row| row.get(0)).optional()?;
            starts.push(at.unwrap_or(started_at.0));
        }
    }
    let (new, rows) = contribution(records, &starts, closed);
    let old = load(conn, series)?;
    if old.as_ref() == Some(&new) {
        // The contribution holds no opponent ids, so their rows are written again even when it is unchanged.
        delete_opp_rows(conn, &new.games)?;
        insert_opp_rows(conn, account, series, records, &starts, &rows)?;
        return Ok(());
    }
    change(conn, account, old.as_ref(), Some(&new))?;

    let old_kept = old.clone();
    let mut gone: Vec<String> = old.map(|o| o.games).unwrap_or_default();
    gone.extend(new.games.iter().cloned());
    delete_game_rows(conn, &gone)?;
    {
        let mut champs = conn.prepare(
            "INSERT INTO game_champs(game_id, series_id, started_at, champ, team, partner, fuse, won, seconds, damage, \
               clean_hits, punish_hits, throws, blocked, saves, max_combo, length_s, account) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        )?;
        let mut versus = conn.prepare(
            "INSERT INTO game_versus(game_id, started_at, champ, their_champ, won, account) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        let mut special = conn.prepare(
            "INSERT INTO game_special(game_id, started_at, champ, name, value, account) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        insert_opp_rows(conn, account, series, records, &starts, &rows)?;
        for ((record, at), game) in records.iter().zip(&starts).zip(&rows) {
            let won = i64::from(record.won);
            for c in &game.champs {
                champs.execute(params![
                    record.game.0, series.0, at, c.champ, c.team, c.partner, c.fuse, won, c.seconds, c.damage,
                    c.clean_hits, c.punish_hits, c.throws, c.blocked, c.saves, c.max_combo, record.length_s, account
                ])?;
            }
            for (mine, theirs) in &game.versus {
                versus.execute(params![record.game.0, at, mine, theirs, won, account])?;
            }
            for (champ, name, value) in &game.special {
                special.execute(params![record.game.0, at, champ, name, value, account])?;
            }
        }
    }
    conn.execute(
        "INSERT OR REPLACE INTO set_summary(series_id, started_at, team, result, account) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![series.0, started_at.0, new.team, result_of(&new), account],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO set_contrib(series_id, contrib) VALUES (?1, ?2)",
        params![series.0, to_json(&new)?],
    )?;
    if let Some(old) = old_kept {
        if old.games.iter().any(|g| !new.games.contains(g)) {
            reread_maxima(conn, account, &[&old])?;
        }
    }
    Ok(())
}

/// The account a set's totals are kept under: the one its summary row carries ('' before the first).
fn set_account(conn: &dyn Db, series: &SeriesId) -> Result<String> {
    let account: Option<String> =
        conn.query_row("SELECT account FROM set_summary WHERE series_id = ?1", [&series.0], |r| r.get(0)).optional()?;
    Ok(account.unwrap_or_default())
}

/// The set closed: from now on it counts as a set. Nothing to do before its first summary.
pub(crate) fn close_set(conn: &dyn Db, series: &SeriesId) -> Result<()> {
    let Some(old) = load(conn, series)? else { return Ok(()) };
    if old.closed {
        return Ok(());
    }
    let new = Contrib { closed: true, ..old.clone() };
    change(conn, &set_account(conn, series)?, Some(&old), Some(&new))?;
    conn.execute("UPDATE set_summary SET result = ?1 WHERE series_id = ?2", params![result_of(&new), series.0])?;
    conn.execute("UPDATE set_contrib SET contrib = ?1 WHERE series_id = ?2", params![to_json(&new)?, series.0])?;
    Ok(())
}

/// The set was cabinet training: its share goes, and so do its per-game rows.
pub(crate) fn drop_set(conn: &dyn Db, series: &SeriesId) -> Result<()> {
    let Some(old) = load(conn, series)? else { return Ok(()) };
    let account = set_account(conn, series)?;
    change(conn, &account, Some(&old), None)?;
    delete_game_rows(conn, &old.games)?;
    reread_maxima(conn, &account, &[&old])?;
    conn.execute("DELETE FROM set_summary WHERE series_id = ?1", [&series.0])?;
    conn.execute("DELETE FROM set_contrib WHERE series_id = ?1", [&series.0])?;
    Ok(())
}

pub(crate) fn move_set(conn: &dyn Db, series: &SeriesId, to: &str) -> Result<()> {
    let from: Option<String> =
        conn.query_row("SELECT account FROM sets WHERE series_id = ?1", [&series.0], |r| r.get(0)).optional()?;
    let Some(from) = from else { return Ok(()) };
    if from == to {
        return Ok(());
    }
    let contrib = load(conn, series)?;
    if let Some(c) = &contrib {
        change(conn, &from, Some(c), None)?;
        change(conn, to, None, Some(c))?;
    }
    for table in ["sets", "games", "set_summary", "game_champs", "game_opps"] {
        conn.execute(&format!("UPDATE {table} SET account = ?2 WHERE series_id = ?1"), params![series.0, to])?;
    }
    for table in ["game_versus", "game_special"] {
        conn.execute(
            &format!("UPDATE {table} SET account = ?2 WHERE game_id IN (SELECT game_id FROM games WHERE series_id = ?1)"),
            params![series.0, to],
        )?;
    }
    if let Some(c) = &contrib {
        // Its games left `from`: a maximum cannot be taken out like a count, so read them again.
        reread_maxima(conn, &from, &[c])?;
    }
    Ok(())
}

pub(crate) fn rebuild_lab_totals(conn: &dyn Db, account: &str) -> Result<()> {
    conn.execute("DELETE FROM lab_team_totals WHERE account = ?1", [account])?;
    conn.execute("DELETE FROM lab_team_fuses WHERE account = ?1", [account])?;
    conn.execute(
        "INSERT INTO lab_team_totals(account, team, active_ms, sessions, last_at) \
         SELECT ?1, team, sum(active_ms), count(DISTINCT series_id), max(started_at) FROM lab_games \
         WHERE account = ?1 GROUP BY team",
        [account],
    )?;
    conn.execute(
        "INSERT INTO lab_team_fuses(account, team, fuse, sessions) \
         SELECT ?1, team, fuse, count(DISTINCT series_id) FROM lab_games \
         WHERE account = ?1 AND fuse IS NOT NULL GROUP BY team, fuse",
        [account],
    )?;
    Ok(())
}

fn rows<T>(conn: &dyn Db, account: &str, sql: &str, f: impl Fn(&Row) -> Result<T>) -> Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let out = stmt.query_map([account], |r| f(r))?.collect::<Result<Vec<T>>>()?;
    Ok(out)
}

fn accounts_in(conn: &dyn Db, tables: &[&str]) -> Result<Vec<String>> {
    let sql = tables.iter().map(|t| format!("SELECT account FROM {t}")).collect::<Vec<_>>().join(" UNION ");
    let mut stmt = conn.prepare(&format!("{sql} ORDER BY 1"))?;
    let out = stmt.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>>>()?;
    Ok(out)
}

fn per_account(
    conn: &dyn Db,
    tables: &[&str],
    one: fn(&dyn Db, &str) -> Result<KeptTotals>,
) -> Result<BTreeMap<String, KeptTotals>> {
    let mut all = BTreeMap::new();
    for account in accounts_in(conn, tables)? {
        let kept = one(conn, &account)?;
        if kept != KeptTotals::default() {
            all.insert(account, kept);
        }
    }
    Ok(all)
}

const KEPT_TABLES: [&str; 8] = [
    "team_totals",
    "team_fuses",
    "char_totals",
    "char_special",
    "partner_totals",
    "versus_totals",
    "lab_team_totals",
    "lab_team_fuses",
];
const ROW_TABLES: [&str; 5] = ["game_champs", "game_versus", "game_special", "set_summary", "lab_games"];

pub fn read_kept(conn: &dyn Db) -> Result<BTreeMap<String, KeptTotals>> {
    per_account(conn, &KEPT_TABLES, read_kept_of)
}

/// Test and check helper: every kept table recomputed from the per-game rows and `set_summary`, by account.
pub fn recompute_from_rows(conn: &dyn Db) -> Result<BTreeMap<String, KeptTotals>> {
    per_account(conn, &ROW_TABLES, recompute_of)
}

/// Test helper: the totals of a journal that holds one account (or none: then they are empty).
pub fn single(all: &BTreeMap<String, KeptTotals>) -> KeptTotals {
    assert!(all.len() <= 1, "more than one account: {:?}", all.keys().collect::<Vec<_>>());
    all.values().next().cloned().unwrap_or_default()
}

fn read_kept_of(conn: &dyn Db, account: &str) -> Result<KeptTotals> {
    Ok(KeptTotals {
        teams: rows(
            conn,
            account,
            "SELECT team, sets_won, sets_lost, games_won, games_lost, length_s, last_at FROM team_totals WHERE account = ?1 ORDER BY team",
            |r| {
                Ok(TeamTotal {
                    team: r.get(0)?,
                    sets_won: r.get(1)?,
                    sets_lost: r.get(2)?,
                    games_won: r.get(3)?,
                    games_lost: r.get(4)?,
                    length_s: r.get(5)?,
                    last_at: r.get(6)?,
                })
            },
        )?,
        team_fuses: rows(conn, account, "SELECT team, fuse, games FROM team_fuses WHERE account = ?1 ORDER BY team, fuse", |r| {
            Ok(TeamFuse { team: r.get(0)?, fuse: r.get(1)?, games: r.get(2)? })
        })?,
        chars: rows(
            conn,
            account,
            "SELECT champ, sets_won, sets_lost, games_won, games_lost, seconds, damage, clean_hits, punish_hits, \
               throws, blocked, saves, best_combo, length_s, last_at FROM char_totals WHERE account = ?1 ORDER BY champ",
            char_total,
        )?,
        specials: rows(conn, account, "SELECT champ, name, total, games FROM char_special WHERE account = ?1 ORDER BY champ, name", |r| {
            Ok(CharSpecial { champ: r.get(0)?, name: r.get(1)?, total: r.get(2)?, games: r.get(3)? })
        })?,
        partners: rows(
            conn,
            account,
            "SELECT champ, partner, games_won, games_lost FROM partner_totals WHERE account = ?1 ORDER BY champ, partner",
            |r| Ok(PartnerTotal { champ: r.get(0)?, partner: r.get(1)?, games_won: r.get(2)?, games_lost: r.get(3)? }),
        )?,
        versus: rows(
            conn,
            account,
            "SELECT champ, their_champ, games_won, games_lost FROM versus_totals WHERE account = ?1 ORDER BY champ, their_champ",
            |r| Ok(VersusTotal { champ: r.get(0)?, their_champ: r.get(1)?, games_won: r.get(2)?, games_lost: r.get(3)? }),
        )?,
        lab_teams: rows(conn, account, "SELECT team, active_ms, sessions, last_at FROM lab_team_totals WHERE account = ?1 ORDER BY team", lab_team)?,
        lab_fuses: rows(conn, account, "SELECT team, fuse, sessions FROM lab_team_fuses WHERE account = ?1 ORDER BY team, fuse", |r| {
            Ok(LabTeamFuse { team: r.get(0)?, fuse: r.get(1)?, sessions: r.get(2)? })
        })?,
    })
}

fn lab_team(r: &Row) -> Result<LabTeamTotal> {
    Ok(LabTeamTotal { team: r.get(0)?, active_ms: r.get(1)?, sessions: r.get(2)?, last_at: r.get(3)? })
}

fn char_total(r: &Row) -> Result<CharTotal> {
    Ok(CharTotal {
        champ: r.get(0)?,
        sets_won: r.get(1)?,
        sets_lost: r.get(2)?,
        games_won: r.get(3)?,
        games_lost: r.get(4)?,
        seconds: r.get(5)?,
        damage: r.get(6)?,
        clean_hits: r.get(7)?,
        punish_hits: r.get(8)?,
        throws: r.get(9)?,
        blocked: r.get(10)?,
        saves: r.get(11)?,
        best_combo: r.get(12)?,
        length_s: r.get(13)?,
        last_at: r.get(14)?,
    })
}

/// One account's kept tables, recomputed from its per-game rows and `set_summary`.
fn recompute_of(conn: &dyn Db, account: &str) -> Result<KeptTotals> {
    let mut teams = rows(
        conn,
        account,
        "WITH g AS (SELECT DISTINCT game_id, team, won, length_s, started_at FROM game_champs WHERE team IS NOT NULL AND account = ?1) \
         SELECT g.team, \
           (SELECT count(*) FROM set_summary s WHERE s.team = g.team AND s.result = 'w' AND s.account = ?1), \
           (SELECT count(*) FROM set_summary s WHERE s.team = g.team AND s.result = 'l' AND s.account = ?1), \
           sum(won), sum(1 - won), sum(length_s), max(started_at) \
         FROM g GROUP BY g.team ORDER BY g.team",
        |r| {
            Ok(TeamTotal {
                team: r.get(0)?,
                sets_won: r.get(1)?,
                sets_lost: r.get(2)?,
                games_won: r.get(3)?,
                games_lost: r.get(4)?,
                length_s: r.get(5)?,
                last_at: r.get(6)?,
            })
        },
    )?;
    teams.retain(|t| (t.sets_won, t.sets_lost, t.games_won, t.games_lost) != (0, 0, 0, 0));
    Ok(KeptTotals {
        teams,
        team_fuses: rows(
            conn,
            account,
            "SELECT team, fuse, count(DISTINCT game_id) FROM game_champs WHERE team IS NOT NULL AND account = ?1 \
             GROUP BY team, fuse ORDER BY team, fuse",
            |r| Ok(TeamFuse { team: r.get(0)?, fuse: r.get(1)?, games: r.get(2)? }),
        )?,
        chars: rows(
            conn,
            account,
            "SELECT c.champ, \
               (SELECT count(*) FROM (SELECT DISTINCT series_id FROM game_champs x WHERE x.champ = c.champ AND x.account = ?1) d \
                  JOIN set_summary s ON s.series_id = d.series_id WHERE s.result = 'w'), \
               (SELECT count(*) FROM (SELECT DISTINCT series_id FROM game_champs x WHERE x.champ = c.champ AND x.account = ?1) d \
                  JOIN set_summary s ON s.series_id = d.series_id WHERE s.result = 'l'), \
               sum(won), sum(1 - won), sum(seconds), sum(damage), sum(clean_hits), sum(punish_hits), sum(throws), \
               sum(blocked), sum(saves), max(max_combo), sum(length_s), max(started_at) \
             FROM game_champs c WHERE c.account = ?1 GROUP BY c.champ ORDER BY c.champ",
            char_total,
        )?,
        specials: rows(
            conn,
            account,
            "SELECT champ, name, sum(value), count(*) FROM game_special WHERE account = ?1 GROUP BY champ, name ORDER BY champ, name",
            |r| Ok(CharSpecial { champ: r.get(0)?, name: r.get(1)?, total: r.get(2)?, games: r.get(3)? }),
        )?,
        partners: rows(
            conn,
            account,
            "SELECT champ, partner, sum(won), sum(1 - won) FROM game_champs WHERE partner IS NOT NULL AND account = ?1 \
             GROUP BY champ, partner ORDER BY champ, partner",
            |r| Ok(PartnerTotal { champ: r.get(0)?, partner: r.get(1)?, games_won: r.get(2)?, games_lost: r.get(3)? }),
        )?,
        versus: rows(
            conn,
            account,
            "SELECT champ, their_champ, sum(won), sum(1 - won) FROM game_versus WHERE account = ?1 \
             GROUP BY champ, their_champ ORDER BY champ, their_champ",
            |r| Ok(VersusTotal { champ: r.get(0)?, their_champ: r.get(1)?, games_won: r.get(2)?, games_lost: r.get(3)? }),
        )?,
        lab_teams: rows(
            conn,
            account,
            "SELECT team, sum(active_ms), count(DISTINCT series_id), max(started_at) FROM lab_games WHERE account = ?1 GROUP BY team \
             ORDER BY team",
            lab_team,
        )?,
        lab_fuses: rows(
            conn,
            account,
            "SELECT team, fuse, count(DISTINCT series_id) FROM lab_games WHERE fuse IS NOT NULL AND account = ?1 GROUP BY team, fuse \
             ORDER BY team, fuse",
            |r| Ok(LabTeamFuse { team: r.get(0)?, fuse: r.get(1)?, sessions: r.get(2)? }),
        )?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use journal_core::ids::{GameId, Guid, LogTime, SeriesId};
    use journal_core::machine::tracker::{Story, StoryKind};
    use journal_core::roster::Named;

    use crate::journal::{AnomalyClass, Journal};
    use crate::testdata::*;

    fn kept(j: &Journal) -> KeptTotals {
        single(&read_kept(j.connection()).unwrap())
    }
    fn recomputed(j: &Journal) -> KeptTotals {
        single(&recompute_from_rows(j.connection()).unwrap())
    }
    fn team_row<'a>(k: &'a KeptTotals, key: &str) -> Option<&'a TeamTotal> {
        k.teams.iter().find(|t| t.team == key)
    }
    fn char_row<'a>(k: &'a KeptTotals, key: &str) -> Option<&'a CharTotal> {
        k.chars.iter().find(|c| c.champ == key)
    }
    /// (sets won, sets lost, games won, games lost)
    fn team_record(k: &KeptTotals, key: &str) -> (i64, i64, i64, i64) {
        let t = team_row(k, key).unwrap_or_else(|| panic!("no team {key}: {k:#?}"));
        (t.sets_won, t.sets_lost, t.games_won, t.games_lost)
    }

    const LT: [&str; 2] = ["lux", "thresh"];
    const BJ: [&str; 2] = ["jinx", "blitzcrank"];
    const OPP: [&str; 2] = ["akali", "yasuo"];

    /// (game, puuid, their_team, their_fuse, my_team, my_fuse, won) of the `game_opps` rows, in key order.
    type OppTuple = (String, String, Option<String>, Option<String>, Option<String>, Option<String>, i64);
    fn opp_rows(j: &Journal, filter: &str) -> Vec<OppTuple> {
        j.connection()
            .prepare(&format!(
                "SELECT game_id, puuid, their_team, their_fuse, my_team, my_fuse, won FROM game_opps {filter} ORDER BY game_id, puuid"
            ))
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }
    fn s(x: &str) -> Option<String> {
        Some(x.to_string())
    }

    #[test]
    fn each_game_has_a_row_per_opponent() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2", "g3"], DAY, true);
        let mut games = [rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", LT, OPP, false, 120), rec("g3", "s1", LT, OPP, true, 90)];
        games[0].them.players[0].puuid = "OPP1".into();
        put(&mut j, "s1", DAY, &games);
        let rows = opp_rows(&j, "");
        let row = |g: &str, won| (g.to_string(), "opp1".to_string(), s("akali+yasuo"), s("freestyle"), s("lux+thresh"), s("2x-assist"), won);
        assert_eq!(rows, [row("g1", 1), row("g2", 0), row("g3", 1)]);
        let starts: Vec<i64> = j
            .connection()
            .prepare("SELECT started_at FROM game_opps g ORDER BY game_id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(starts, [DAY, DAY + 60_000, DAY + 120_000]);
    }

    #[test]
    fn an_enemy_duo_gives_both_players_the_game() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        put(&mut j, "s1", DAY, &[duo("g1", "s1", "lux", true)]);
        let rows = opp_rows(&j, "");
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].1.as_str(), rows[1].1.as_str()), ("opp1", "opp2"));
        assert_eq!(rows[0].2, s("akali+vi"));
        assert_eq!(rows[1].2, s("akali+vi"));
        assert_eq!((rows[0].4.clone(), rows[0].6), (None, 1));
    }

    #[test]
    fn our_duo_partner_is_never_an_opponent() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        put(&mut j, "s1", DAY, &[duo("g1", "s1", "lux", true)]);
        let ids: Vec<String> = opp_rows(&j, "").into_iter().map(|r| r.1).collect();
        assert!(!ids.contains(&"pal".to_string()) && !ids.contains(&"me".to_string()), "{ids:?}");
    }

    #[test]
    fn applying_a_set_twice_keeps_one_row_per_opponent() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2"], DAY, true);
        let games = [rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", LT, OPP, false, 100)];
        put(&mut j, "s1", DAY, &games);
        let once = opp_rows(&j, "");
        put(&mut j, "s1", DAY, &games);
        assert_eq!(opp_rows(&j, ""), once);
        assert_eq!(once.len(), 2);
        // The same totals but another opponent: the unchanged-contribution path still rewrites the rows.
        let mut other = games.clone();
        other[0].them.players[0].puuid = "opp9".into();
        other[1].them.players[0].puuid = "opp9".into();
        put(&mut j, "s1", DAY, &other);
        let ids: Vec<String> = opp_rows(&j, "").into_iter().map(|r| r.1).collect();
        assert_eq!(ids, ["opp9", "opp9"]);
        // A summary that stops reading takes its game's rows with it.
        put(&mut j, "s1", DAY, &games[..1]);
        let left = opp_rows(&j, "");
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].0, "g1");
    }

    #[test]
    fn a_set_counts_once_for_its_team() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2", "g3"], DAY, true);
        let games = [rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", LT, OPP, true, 120), rec("g3", "s1", LT, OPP, false, 90)];
        put(&mut j, "s1", DAY, &games);
        let k = kept(&j);
        assert_eq!(team_record(&k, "lux+thresh"), (1, 0, 2, 1));
        assert_eq!(team_row(&k, "lux+thresh").unwrap().length_s, 310);
        assert_eq!(k.teams.len(), 1);
    }

    #[test]
    fn a_set_moves_to_its_majority_team() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2", "g3"], DAY, true);
        let g1 = rec("g1", "s1", LT, OPP, true, 100);
        put(&mut j, "s1", DAY, std::slice::from_ref(&g1));
        assert_eq!(team_record(&kept(&j), "lux+thresh"), (1, 0, 1, 0));
        let all = [g1, rec("g2", "s1", BJ, OPP, false, 100), rec("g3", "s1", BJ, OPP, false, 100)];
        put(&mut j, "s1", DAY, &all);
        let k = kept(&j);
        assert_eq!(team_record(&k, "lux+thresh"), (0, 0, 1, 0));
        assert_eq!(team_record(&k, "blitzcrank+jinx"), (0, 1, 0, 2));
    }

    #[test]
    fn a_tie_goes_to_the_first_team() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2", "g3"], DAY, true);
        let g1 = rec("g1", "s1", LT, OPP, true, 100);
        let g2 = rec("g2", "s1", BJ, OPP, false, 100);
        put(&mut j, "s1", DAY, &[g1.clone(), g2.clone()]);
        let k = kept(&j);
        assert_eq!(team_record(&k, "lux+thresh"), (0, 0, 1, 0), "an even set counts in neither column");
        assert_eq!(team_record(&k, "blitzcrank+jinx"), (0, 0, 0, 1));
        let summary: (Option<String>, String) = j
            .connection()
            .query_row("SELECT team, result FROM set_summary WHERE series_id = 's1'", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(summary, (Some("lux+thresh".into()), "e".into()), "a tie goes to the first team");
        put(&mut j, "s1", DAY, &[g1, g2, rec("g3", "s1", BJ, OPP, true, 100)]);
        let k = kept(&j);
        assert_eq!(team_record(&k, "lux+thresh"), (0, 0, 1, 0));
        assert_eq!(team_record(&k, "blitzcrank+jinx"), (1, 0, 1, 1));
    }

    #[test]
    fn even_sets_are_in_no_record() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2"], DAY, true);
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", LT, OPP, false, 100)]);
        let k = kept(&j);
        assert!(k.teams.iter().all(|t| t.sets_won == 0 && t.sets_lost == 0));
        assert!(k.chars.iter().all(|c| c.sets_won == 0 && c.sets_lost == 0));
        let result: String =
            j.connection().query_row("SELECT result FROM set_summary WHERE series_id = 's1'", [], |r| r.get(0)).unwrap();
        assert_eq!(result, "e");
    }

    #[test]
    fn an_open_set_counts_its_games_but_not_as_a_set_until_it_closes() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2"], DAY, false);
        let games = [rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", LT, OPP, true, 100)];
        put(&mut j, "s1", DAY, &games);
        assert_eq!(team_record(&kept(&j), "lux+thresh"), (0, 0, 2, 0));
        assert_eq!(char_row(&kept(&j), "lux").map(|c| (c.sets_won, c.games_won)), Some((0, 2)));
        close(&mut j, "s1", DAY + 999_000);
        let k = kept(&j);
        assert_eq!(team_record(&k, "lux+thresh"), (1, 0, 2, 0));
        assert_eq!(char_row(&k, "lux").map(|c| (c.sets_won, c.games_won)), Some((1, 2)));
        // the close arriving again (a replayed run) and the summary again change nothing
        close(&mut j, "s1", DAY + 999_000);
        put(&mut j, "s1", DAY, &games);
        assert_eq!(kept(&j), k);
        assert_eq!(read_kept(j.connection()).unwrap(), recompute_from_rows(j.connection()).unwrap());
    }

    #[test]
    fn a_character_counts_every_set_it_appeared_in() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2", "g3"], DAY, true);
        put(
            &mut j,
            "s1",
            DAY,
            &[rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", BJ, OPP, false, 100), rec("g3", "s1", BJ, OPP, false, 100)],
        );
        let k = kept(&j);
        for c in ["lux", "thresh", "jinx", "blitzcrank"] {
            let row = char_row(&k, c).unwrap();
            assert_eq!((row.sets_won, row.sets_lost), (0, 1), "{c}");
        }
        assert_eq!(char_row(&k, "lux").map(|c| (c.games_won, c.games_lost)), Some((1, 0)));
        assert!(char_row(&k, "akali").is_none(), "their side is never in char_totals");
    }

    /// JUG-count, JUG-them: three games of Warwick and Sett against Lux and Thresh.
    #[test]
    fn jug_count_the_second_champion_has_no_row_anywhere() {
        let of = |fuse: &str| {
            let (_t, mut j) = fresh();
            let games: Vec<GameRecord> = (0..3)
                .map(|i| {
                    let mut r = juggernaut(&format!("g{i}"), "s1", ["warwick", "sett"], ["lux", "thresh"], i != 1);
                    (r.me.fuse, r.them.fuse) = (named(fuse), named(fuse));
                    r
                })
                .collect();
            play_set(&mut j, "s1", DAY, &games, true);
            assert_eq!(read_kept(j.connection()).unwrap(), recompute_from_rows(j.connection()).unwrap());
            let mut tags = j.connection().prepare("SELECT kind || ' ' || value FROM set_tags WHERE kind <> 'opp' ORDER BY 1").unwrap();
            let tags: Vec<String> = tags.query_map([], |r| r.get(0)).unwrap().map(|t| t.unwrap()).collect();
            let rival: Option<String> = j.connection().query_row("SELECT DISTINCT their_team FROM game_opps", [], |r| r.get(0)).unwrap();
            (kept(&j), tags, rival)
        };

        let (k, tags, rival) = of("juggernaut");
        assert_eq!(team_record(&k, "warwick"), (1, 0, 2, 1));
        let warwick = char_row(&k, "warwick").unwrap();
        assert_eq!((warwick.sets_won, warwick.games_won, warwick.games_lost, warwick.seconds), (1, 2, 1, 180));
        assert_eq!((k.teams.len(), k.chars.len(), k.partners.len()), (1, 1, 0), "nothing of sett's");
        assert_eq!(k.versus.iter().map(|v| (v.champ.as_str(), v.their_champ.as_str())).collect::<Vec<_>>(), [("warwick", "lux")]);
        assert!(k.specials.is_empty(), "thresh never played: {:?}", k.specials);
        assert_eq!(tags, ["champ lux", "champ warwick", "mine warwick"]);
        assert_eq!(rival.as_deref(), Some("lux"));

        let (k, tags, rival) = of("2x-assist");
        assert_eq!(team_record(&k, "sett+warwick"), (1, 0, 2, 1));
        assert_eq!(char_row(&k, "sett").map(|c| (c.games_won, c.seconds)), Some((2, 0)), "0 seconds and on the team");
        assert_eq!((k.teams.len(), k.chars.len(), k.versus.len(), tags.len()), (1, 2, 4, 6));
        assert_eq!(rival.as_deref(), Some("lux+thresh"));
    }

    #[test]
    fn a_duo_game_has_no_team() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        put(&mut j, "s1", DAY, &[duo("g1", "s1", "lux", true)]);
        let k = kept(&j);
        assert_eq!(char_row(&k, "lux").map(|c| (c.sets_won, c.games_won)), Some((1, 1)));
        assert!(char_row(&k, "ekko").is_none(), "the partner's champion is not the owner's");
        assert!(k.teams.is_empty());
        assert!(k.team_fuses.is_empty());
        assert!(k.partners.is_empty());
        assert_eq!(k.versus.len(), 2, "lux against both of theirs");
    }

    #[test]
    fn an_unknown_champion_gets_its_own_key() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        let mut g = rec("g1", "s1", LT, OPP, true, 100);
        g.me.champs[1].champ = Named::Unknown(Guid::parse(&"ab".repeat(16)).unwrap());
        put(&mut j, "s1", DAY, &[g]);
        let k = kept(&j);
        let unknown = format!("id:{}", "ab".repeat(16));
        assert!(char_row(&k, &unknown).is_some());
        assert!(team_row(&k, &format!("{unknown}+lux")).is_some());
        assert!(char_row(&k, "thresh").is_none());
    }

    #[test]
    fn applying_a_set_twice_changes_no_total() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2", "g3"], DAY, true);
        let games = [rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", BJ, OPP, false, 100), rec("g3", "s1", LT, OPP, true, 100)];
        put(&mut j, "s1", DAY, &games);
        let once = kept(&j);
        let rows_once: i64 = j.connection().query_row("SELECT count(*) FROM game_champs", [], |r| r.get(0)).unwrap();
        put(&mut j, "s1", DAY, &games);
        assert_eq!(kept(&j), once);
        let rows_twice: i64 = j.connection().query_row("SELECT count(*) FROM game_champs", [], |r| r.get(0)).unwrap();
        assert_eq!(rows_twice, rows_once);
    }

    #[test]
    fn totals_of_two_accounts_do_not_mix() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        log_set(&mut j, "s2", &["h1"], 2 * DAY, true);
        lab(&mut j, "lab1", Some("lux"), Some("thresh"), None, 3 * DAY, 2_000);
        j.connection().execute("UPDATE sets SET account = 'b' WHERE series_id = 's2'", []).unwrap();
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100)]);
        put(&mut j, "s2", 2 * DAY, &[rec("h1", "s2", LT, OPP, false, 90)]);

        let kept = read_kept(j.connection()).unwrap();
        assert_eq!(kept, recompute_from_rows(j.connection()).unwrap());
        assert_eq!(kept.keys().map(String::as_str).collect::<Vec<_>>(), vec!["", "b"]);
        let team = journal_core::summary::team_key("lux", "thresh");
        assert_eq!(team_record(&kept[""], &team), (1, 0, 1, 0));
        assert_eq!(team_record(&kept["b"], &team), (0, 1, 0, 1));
        assert_eq!(kept[""].lab_teams.len(), 1);
        assert!(kept["b"].lab_teams.is_empty());
        for table in ["game_champs", "game_versus", "game_opps", "set_summary"] {
            let key = if table == "set_summary" { "series_id = 's2'" } else { "game_id = 'h1'" };
            let accounts: Vec<String> = {
                let mut stmt = j.connection().prepare(&format!("SELECT DISTINCT account FROM {table} WHERE {key}")).unwrap();
                let rows = stmt.query_map([], |r| r.get(0)).unwrap();
                rows.map(|r| r.unwrap()).collect()
            };
            assert_eq!(accounts, vec!["b".to_string()], "{table}");
        }
        // Closing and dropping act on the set's own account.
        j.batch(|j| crate::totals::drop_set(j.connection(), &SeriesId("s2".into()))).unwrap();
        let kept = read_kept(j.connection()).unwrap();
        assert_eq!(kept, recompute_from_rows(j.connection()).unwrap());
        assert_eq!(kept.keys().map(String::as_str).collect::<Vec<_>>(), vec![""]);
    }

    #[test]
    fn kept_totals_match_the_rows() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2", "g3"], DAY, true);
        log_set(&mut j, "s2", &["h1", "h2"], 2 * DAY, true);
        log_set(&mut j, "s3", &["d1"], 3 * DAY, true);
        log_set(&mut j, "s4", &["o1", "o2"], 4 * DAY, false);
        let s1 = [rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", BJ, OPP, false, 110), rec("g3", "s1", BJ, OPP, false, 120)];
        put(&mut j, "s1", DAY, &s1[..1]);
        put(&mut j, "s1", DAY, &s1);
        put(&mut j, "s2", 2 * DAY, &[rec("h1", "s2", LT, BJ, true, 90), rec("h2", "s2", LT, OPP, false, 95)]);
        put(&mut j, "s3", 3 * DAY, &[duo("d1", "s3", "lux", false)]);
        put(&mut j, "s4", 4 * DAY, &[rec("o1", "s4", BJ, LT, true, 80)]);
        assert_eq!(read_kept(j.connection()).unwrap(), recompute_from_rows(j.connection()).unwrap());
        close(&mut j, "s4", 4 * DAY + 999);
        assert_eq!(read_kept(j.connection()).unwrap(), recompute_from_rows(j.connection()).unwrap());
    }

    #[test]
    fn best_combo_and_last_at_only_grow() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        log_set(&mut j, "s2", &["g2"], 5 * DAY, true);
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100)]);
        let mut small = rec("g2", "s2", LT, OPP, false, 100);
        small.me.champs[0].stats.max_combo = 1;
        put(&mut j, "s2", 5 * DAY, &[small]);
        let k = kept(&j);
        assert_eq!(char_row(&k, "lux").unwrap().best_combo, 5);
        assert_eq!(char_row(&k, "lux").unwrap().last_at, 5 * DAY);
        assert_eq!(team_row(&k, "lux+thresh").unwrap().last_at, 5 * DAY);
    }

    #[test]
    fn partners_fuses_versus_and_specials_are_kept() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2"], DAY, true);
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", LT, BJ, false, 100)]);
        let k = kept(&j);
        assert_eq!(k.team_fuses, vec![TeamFuse { team: "lux+thresh".into(), fuse: "2x-assist".into(), games: 2 }]);
        let lux_with: Vec<(&str, i64, i64)> =
            k.partners.iter().filter(|p| p.champ == "lux").map(|p| (p.partner.as_str(), p.games_won, p.games_lost)).collect();
        assert_eq!(lux_with, vec![("thresh", 1, 1)]);
        let lux_vs: Vec<(&str, i64, i64)> =
            k.versus.iter().filter(|v| v.champ == "lux").map(|v| (v.their_champ.as_str(), v.games_won, v.games_lost)).collect();
        assert_eq!(lux_vs, vec![("akali", 1, 0), ("blitzcrank", 0, 1), ("jinx", 0, 1), ("yasuo", 1, 0)]);
        assert_eq!(
            k.specials,
            vec![CharSpecial { champ: "thresh".into(), name: "hooksuccess".into(), total: 6, games: 2 }]
        );
    }

    #[test]
    fn a_dropped_set_takes_its_totals_with_it() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        log_set(&mut j, "s2", &["h1"], 2 * DAY, true);
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100)]);
        put(&mut j, "s2", 2 * DAY, &[rec("h1", "s2", BJ, OPP, true, 100)]);
        let story = Story {
            at: LogTime(3 * DAY),
            kind: StoryKind::SetDropped { series: SeriesId("s2".into()), games: vec![GameId("h1".into())] },
        };
        j.apply("r", 9, 0, &story, AnomalyClass::Tracking).unwrap();
        let k = kept(&j);
        assert!(team_row(&k, "blitzcrank+jinx").is_none());
        assert_eq!(team_record(&k, "lux+thresh"), (1, 0, 1, 0));
        assert_eq!(k, recomputed(&j));
        assert!(opp_rows(&j, "WHERE series_id = 's2'").is_empty());
        assert_eq!(opp_rows(&j, "WHERE series_id = 's1'").len(), 1);
    }

    #[test]
    fn a_dropped_set_leaves_no_stale_maximum() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        log_set(&mut j, "s2", &["h1"], 5 * DAY, true);
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100)]);
        let mut big = rec("h1", "s2", LT, OPP, true, 100);
        big.me.champs[0].stats.max_combo = 40;
        put(&mut j, "s2", 5 * DAY, &[big]);
        assert_eq!(char_row(&kept(&j), "lux").unwrap().best_combo, 40);
        let story = Story {
            at: LogTime(6 * DAY),
            kind: StoryKind::SetDropped { series: SeriesId("s2".into()), games: vec![GameId("h1".into())] },
        };
        j.apply("r", 9, 0, &story, AnomalyClass::Tracking).unwrap();
        let k = kept(&j);
        assert_eq!(char_row(&k, "lux").map(|c| (c.best_combo, c.last_at)), Some((5, DAY)));
        assert_eq!(team_row(&k, "lux+thresh").unwrap().last_at, DAY);
        assert_eq!(k, recomputed(&j));
    }

    #[test]
    fn a_game_that_drops_out_of_its_set_leaves_no_stale_maximum() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2"], DAY, true);
        let mut big = rec("g2", "s1", LT, OPP, true, 100);
        big.me.champs[0].stats.max_combo = 40;
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100), big]);
        // g2's summary no longer reads: refresh_set passes only g1
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100)]);
        let k = kept(&j);
        assert_eq!(char_row(&k, "lux").map(|c| (c.best_combo, c.last_at)), Some((5, DAY)));
        assert_eq!(k, recomputed(&j));
    }

    /// BLK-store: blocked hits reach game_champs and char_totals, and a replaced game takes its own back out.
    #[test]
    fn blk_store_a_replaced_game_takes_its_blocked_hits_back() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2"], DAY, true);
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100), rec("g2", "s1", LT, OPP, true, 100)]);
        assert_eq!(char_row(&kept(&j), "lux").map(|c| c.blocked), Some(6));
        let mut fewer = rec("g2", "s1", LT, OPP, true, 100);
        fewer.me.champs[0].stats.blocked = 1;
        put(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100), fewer]);
        let k = kept(&j);
        assert_eq!(char_row(&k, "lux").map(|c| c.blocked), Some(4), "g1's 3 + the new g2's 1");
        let rows: i64 = j
            .connection()
            .query_row("SELECT blocked FROM game_champs WHERE game_id = 'g2' AND champ = 'lux'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1, "game_champs keeps the game's own blocked hits");
        assert_eq!(k, recomputed(&j));
    }

    #[test]
    fn the_owner_s_champions_are_tagged_mine() {
        let (_t, mut j) = fresh();
        log_set(&mut j, "s1", &["g1"], DAY, true);
        let g = rec("g1", "s1", LT, OPP, true, 100);
        j.put_tags(&SeriesId("s1".into()), &g).unwrap();
        let mut mine: Vec<String> = j
            .connection()
            .prepare("SELECT value FROM set_tags WHERE series_id = 's1' AND kind = 'mine' ORDER BY value")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        mine.sort();
        assert_eq!(mine, ["lux", "thresh"]);
    }
}
