//! What a player shows to others: the only part of a journal another player is ever sent.
//!
//! Every type here is its own, with no field for a player's id, a match's id or a set's own id, and is filled field
//! by field from the private view it comes from: a field added there does not reach anyone until it is added here.
//! Only closed sets count, in the totals too; the kept totals (`team_totals`, `char_totals`) also count the open one.
//!
//! Everyone in a shared set is named, but a number is there only when every player it counts shares a profile: a side's
//! total with one player's numbers missing would give those away.

use std::collections::{HashMap, HashSet};

use journal_core::summary::{GameRecord, PlayerRecord, TeamRecord};

use serde::{Deserialize, Serialize};

use super::characters::unsigned;
use super::text::{duration, pct, record, thousands, win_share};
use super::build::scored;
use super::{history_row, set_detail};
use super::{
    untagged, Board, Card, Cell, Face, GameFacts, HeaderPlayer, HistoryRow, Lead, LobbyKind, MatchUp, Names, Outcome, Reader,
    SetDetail, SetFacts, StatRow, Tile,
};
use crate::db::{params, OptionalExtension};
use crate::Result;

/// Sets on one page when all are shown.
const PAGE: usize = 100;

/// What a player shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choices {
    pub main_team: bool,
    /// The main team's numbers; nothing without `main_team`.
    pub team_stats: bool,
    pub overall: bool,
    pub characters: bool,
    pub sets: Shown,
}

/// How many of the newest sets are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shown {
    Off,
    Five,
    Twenty,
    All,
}

impl Default for Choices {
    fn default() -> Choices {
        Choices { main_team: true, team_stats: true, overall: true, characters: true, sets: Shown::Twenty }
    }
}

impl Choices {
    pub fn show_nothing(&self) -> bool {
        !self.main_team && !self.overall && !self.characters && self.sets == Shown::Off
    }
}

impl Shown {
    /// `None`: no limit.
    fn limit(self) -> Option<usize> {
        match self {
            Shown::Off => Some(0),
            Shown::Five => Some(5),
            Shown::Twenty => Some(20),
            Shown::All => None,
        }
    }
}

/// How the players of a shared page are named, and whose numbers show. Player ids are in lower case.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicNames {
    /// The player whose page it is.
    pub own: String,
    /// Who shares a profile too → `Name#TAG`. Anyone else goes by the name this journal knows, without numbers.
    pub sharing: HashMap<String, String>,
    /// Who asked to be forgotten: never named.
    pub left: HashSet<String>,
}

/// A part that is not shown, or has nothing in it yet, is left out.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicPage {
    pub riot_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_team: Option<PublicTeam>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overall: Option<PublicTotals>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub characters: Option<Vec<PublicCharacter>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sets: Option<PublicSets>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicTeam {
    pub faces: Vec<Face>,
    pub fuse: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub totals: Option<PublicTotals>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicTotals {
    pub sets: String,
    pub sets_pct: Option<String>,
    pub sets_win: Option<u8>,
    pub games_record: String,
    pub games_pct: Option<String>,
    pub games_win: Option<u8>,
    pub played: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicCharacter {
    pub face: Face,
    pub games: String,
    /// Its games against the most played one's, 1 to 100.
    pub share: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSets {
    pub rows: Vec<PublicRow>,
    pub next_before: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicRow {
    /// When it started, in ms: one player's sets start at different seconds.
    pub id: String,
    pub started_at_ms: i64,
    pub score: Option<(u32, u32)>,
    pub outcome: Outcome,
    pub games: u32,
    pub unscored: u32,
    pub lobby: Option<String>,
    pub lobby_kind: Option<LobbyKind>,
    pub their_faces: Vec<Face>,
    pub their_names: Vec<String>,
    pub my_faces: Vec<Face>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duo_partner: Option<String>,
    pub swap: bool,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSet {
    pub riot_id: String,
    pub id: String,
    pub tiles: Vec<Tile>,
    pub boards: Vec<Option<PublicBoard>>,
    pub notes: Vec<Option<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub match_ups: Vec<PublicMatchUp>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicMatchUp {
    pub from: u32,
    pub to: u32,
    pub board: Option<PublicBoard>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicBoard {
    pub score: (u32, u32),
    pub meta: String,
    pub lobby_kind: Option<LobbyKind>,
    pub me: Vec<PublicPlayer>,
    pub them: Vec<PublicPlayer>,
    pub my_total_label: String,
    pub their_total_label: String,
    pub left: Vec<PublicCard>,
    pub right: Vec<PublicCard>,
    pub rows: Vec<PublicStatRow>,
}

/// A side without its number has a player who doesn't share, and then neither side leads.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicStatRow {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theirs: Option<String>,
    pub lead: Lead,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicPlayer {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub fuse: Option<String>,
    pub faces: Vec<Face>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicCard {
    pub face: Face,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    pub games: Option<String>,
    /// Both empty for a player who doesn't share.
    pub cells: Vec<Cell>,
    pub special: Vec<(String, String)>,
}

fn said(name: String) -> Option<String> {
    (!name.is_empty()).then_some(name)
}

impl PublicRow {
    fn of(row: HistoryRow) -> PublicRow {
        let HistoryRow {
            series_id: _, started_at_ms, score, outcome, live: _, games, unscored, lobby, lobby_kind, their_faces, their_names,
            their_ids: _, my_faces, duo_partner, swap, line, tourneys: _,
        } = row;
        PublicRow {
            id: started_at_ms.to_string(),
            started_at_ms,
            score,
            outcome,
            games,
            unscored,
            lobby,
            lobby_kind,
            their_faces,
            their_names: their_names.into_iter().filter_map(said).collect(),
            my_faces,
            duo_partner: duo_partner.and_then(said),
            swap,
            line,
        }
    }
}

impl PublicBoard {
    /// `games`: those the board counts.
    fn of(board: Board, games: &[&GameRecord], who: &PublicNames) -> PublicBoard {
        let Board { score, meta, lobby_kind, me, them, my_total_label, their_total_label, left, right, rows } = board;
        let players = |side: Vec<HeaderPlayer>| -> Vec<PublicPlayer> {
            side.into_iter().map(|HeaderPlayer { name, id: _, fuse, faces }| PublicPlayer { name: said(name), fuse, faces }).collect()
        };
        type Side = fn(&GameRecord) -> &TeamRecord;
        let all_share = |side: Side| games.iter().all(|r| side(r).players.iter().all(|p| who.shares(p)));
        let cards = |cards: Vec<Card>, side: Side| -> Vec<PublicCard> {
            let whole_side = all_share(side);
            cards
                .into_iter()
                .map(|Card { face, player, games: in_games, cells, special, seat }| {
                    let shares = games.iter().all(|r| side(r).players.get(seat).is_some_and(|p| who.shares(p)));
                    // A best cell is one above those of everyone on the side.
                    let cells = cells.into_iter().map(|Cell { text, best }| Cell { text, best: best && whole_side });
                    PublicCard {
                        face,
                        player: player.and_then(said),
                        games: in_games,
                        cells: if shares { cells.collect() } else { Vec::new() },
                        special: if shares { special } else { Vec::new() },
                    }
                })
                .collect()
        };
        let (mine, theirs): (Side, Side) = (|r| &r.me, |r| &r.them);
        let (my_total, their_total) = (all_share(mine), all_share(theirs));
        let row = |StatRow { label, mine, theirs, lead }| PublicStatRow {
            label,
            mine: my_total.then_some(mine),
            theirs: their_total.then_some(theirs),
            lead: if my_total && their_total { lead } else { Lead::None },
        };
        PublicBoard {
            score,
            meta,
            lobby_kind,
            me: players(me),
            them: players(them),
            my_total_label,
            their_total_label,
            left: cards(left, mine),
            right: cards(right, theirs),
            rows: rows.into_iter().map(row).collect(),
        }
    }
}

impl PublicNames {
    /// A name for every player of `set`, empty for one who has none here. `known`: the names the journal knows.
    fn over(&self, set: &SetFacts, known: &Names) -> Names {
        let mut names = Names::from([(String::new(), String::new())]);
        for p in players(set) {
            let id = p.puuid.to_lowercase();
            let name = match self.sharing.get(&id).or_else(|| known.get(&p.puuid)) {
                _ if p.is_self => untagged(&self.own),
                Some(name) if !self.left.contains(&id) => untagged(name),
                _ => "",
            };
            names.insert(p.puuid.clone(), name.to_string());
        }
        names
    }

    fn shares(&self, player: &PlayerRecord) -> bool {
        let id = player.puuid.to_lowercase();
        player.is_self || (self.sharing.contains_key(&id) && !self.left.contains(&id))
    }
}

fn players(set: &SetFacts) -> impl Iterator<Item = &PlayerRecord> {
    set.games.iter().filter_map(|g| g.record.as_ref()).flat_map(|r| r.me.players.iter().chain(&r.them.players))
}

impl PublicTotals {
    fn of(sets: (u64, u64), games: (u64, u64), length_s: u64) -> PublicTotals {
        PublicTotals {
            sets: record(sets.0, sets.1),
            sets_pct: pct(sets.0, sets.1),
            sets_win: win_share(sets.0, sets.1),
            games_record: record(games.0, games.1),
            games_pct: pct(games.0, games.1),
            games_win: win_share(games.0, games.1),
            played: duration(length_s),
        }
    }
}

impl Reader {
    /// What others see of this journal. `main_team`: the stored choice. `before`: with all sets shown, only those
    /// that started before it.
    pub fn public_page(&self, choices: &Choices, who: &PublicNames, main_team: Option<&str>, before: Option<i64>) -> Result<PublicPage> {
        Ok(PublicPage {
            riot_id: who.own.clone(),
            main_team: if choices.main_team { self.public_team(main_team, choices.team_stats)? } else { None },
            overall: if choices.overall { Some(self.public_overall()?) } else { None },
            characters: if choices.characters { Some(self.public_characters()?) } else { None },
            sets: if choices.sets == Shown::Off { None } else { Some(self.public_sets(choices.sets, who, before)?) },
        })
    }

    /// One set; `None` when it is not over or not among those shown.
    pub fn public_set(&self, choices: &Choices, who: &PublicNames, id: &str) -> Result<Option<PublicSet>> {
        let Some(set) = self.shared_set(choices, id)? else { return Ok(None) };
        let known = self.names_of(std::slice::from_ref(&set))?;
        let SetDetail { series_id: _, account: _, started_at_ms, live: _, tiles, boards, notes, match_ups, tourneys: _, merge_before: _, merge_after: _, played_as: _ } =
            set_detail(&set, &who.over(&set, &known), &self.roster, self.lang);
        // `games`: the board's own, no more and no fewer. Who shares is asked of the players in them.
        let public = |board: Option<Board>, games: &[GameFacts]| {
            let records: Vec<&GameRecord> = scored(games).into_iter().map(|(_, record)| record).collect();
            board.map(|board| PublicBoard::of(board, &records, who))
        };
        // The whole set's board, then one a game.
        let scopes = std::iter::once(&set.games[..]).chain(set.games.chunks(1));
        Ok(Some(PublicSet {
            riot_id: who.own.clone(),
            id: started_at_ms.to_string(),
            tiles,
            boards: boards.into_iter().zip(scopes).map(|(board, games)| public(board, games)).collect(),
            notes,
            match_ups: match_ups
                .into_iter()
                .map(|MatchUp { from, to, board }| PublicMatchUp { from, to, board: public(board, &set.games[from as usize - 1..to as usize]) })
                .collect(),
        }))
    }

    /// The ids of everyone in the sets `public_page` shows, or in the one `public_set` does.
    pub fn public_players(&self, choices: &Choices, before: Option<i64>, set: Option<&str>) -> Result<HashSet<String>> {
        let sets = match set {
            Some(id) => self.shared_set(choices, id)?.into_iter().collect(),
            None => self.shared_sets(choices.sets, before)?.0,
        };
        Ok(sets.iter().flat_map(players).map(|p| p.puuid.to_lowercase()).collect())
    }

    /// The set that started at `id`. No set does: the one that holds a game which did, as sets can be regrouped after
    /// one was shared.
    fn shared_set(&self, choices: &Choices, id: &str) -> Result<Option<SetFacts>> {
        let Ok(at) = id.parse::<i64>() else { return Ok(None) };
        let sql = "SELECT s.series_id, s.started_at, \
                     (SELECT count(*) FROM sets newer WHERE newer.closed_at IS NOT NULL AND newer.started_at > s.started_at) \
                   FROM sets s WHERE s.closed_at IS NOT NULL \
                     AND (s.started_at = ?1 OR s.series_id IN (SELECT series_id FROM games WHERE started_at = ?1)) \
                   ORDER BY s.started_at = ?1 DESC LIMIT 1";
        let found: Option<(String, i64, u32)> = self.conn.query_row(sql, [at], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        let shown = |newer: u32| choices.sets.limit().is_none_or(|limit| (newer as usize) < limit);
        let Some((series, started_at, _)) = found.filter(|(_, _, newer)| shown(*newer)) else {
            return Ok(None);
        };
        Ok(self.unmarked_facts(&[(series, started_at, true)])?.pop())
    }

    /// The main team's faces, for a search's results.
    pub fn public_faces(&self, main_team: Option<&str>) -> Result<Vec<Face>> {
        Ok(self.public_team(main_team, false)?.map(|team| team.faces).unwrap_or_default())
    }

    fn public_sets(&self, shown: Shown, who: &PublicNames, before: Option<i64>) -> Result<PublicSets> {
        let (sets, more) = self.shared_sets(shown, before)?;
        let known = self.names_of(&sets)?;
        let rows: Vec<PublicRow> =
            sets.iter().map(|set| PublicRow::of(history_row(set, &who.over(set, &known), &self.roster, self.lang))).collect();
        let next_before = if more { rows.last().map(|row| row.started_at_ms) } else { None };
        Ok(PublicSets { rows, next_before })
    }

    /// One page of the sets shown, and whether there are more.
    fn shared_sets(&self, shown: Shown, before: Option<i64>) -> Result<(Vec<SetFacts>, bool)> {
        let (before, limit) = match shown.limit() {
            Some(limit) => (None, limit),
            None => (before, PAGE + 1),
        };
        let mut stmt = self.conn.prepare(
            "SELECT series_id, started_at FROM sets WHERE closed_at IS NOT NULL AND (?1 IS NULL OR started_at < ?1) \
             ORDER BY started_at DESC LIMIT ?2",
        )?;
        let mut found = stmt
            .query_map(params![before, limit as i64], |r| Ok((r.get(0)?, r.get(1)?, true)))?
            .collect::<Result<Vec<_>>>()?;
        let more = found.len() > PAGE;
        found.truncate(PAGE);
        Ok((self.unmarked_facts(&found)?, more))
    }

    fn public_overall(&self) -> Result<PublicTotals> {
        let sets = self.conn.query_row(
            "SELECT coalesce(sum(wins > losses), 0), coalesce(sum(wins < losses), 0) FROM sets WHERE closed_at IS NOT NULL",
            [],
            |r| Ok((unsigned(r.get(0)?), unsigned(r.get(1)?))),
        )?;
        let (games, length_s) = self.conn.query_row(
            "SELECT coalesce(sum(g.won), 0), coalesce(sum(1 - g.won), 0), coalesce(sum(g.length_s), 0) \
             FROM games g JOIN sets s ON s.series_id = g.series_id WHERE s.closed_at IS NOT NULL AND g.won IS NOT NULL",
            [],
            |r| Ok(((unsigned(r.get(0)?), unsigned(r.get(1)?)), unsigned(r.get(2)?))),
        )?;
        Ok(PublicTotals::of(sets, games, length_s))
    }

    /// The stored team when it has a game that counts, else the one with the most.
    fn public_team(&self, stored: Option<&str>, totals: bool) -> Result<Option<PublicTeam>> {
        struct Games {
            team: String,
            fuse: Option<String>,
            won: u64,
            lost: u64,
            length_s: u64,
        }
        let mut stmt = self.conn.prepare(
            "SELECT c.team, c.fuse, sum(c.won), sum(1 - c.won), sum(c.length_s) \
             FROM (SELECT DISTINCT game_id, series_id, team, fuse, won, length_s FROM game_champs WHERE team IS NOT NULL) c \
             JOIN sets s ON s.series_id = c.series_id WHERE s.closed_at IS NOT NULL GROUP BY c.team, c.fuse",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Games { team: r.get(0)?, fuse: r.get(1)?, won: unsigned(r.get(2)?), lost: unsigned(r.get(3)?), length_s: unsigned(r.get(4)?) })
        })?;
        let mut teams: HashMap<String, Vec<Games>> = HashMap::new();
        for row in rows {
            let row = row?;
            teams.entry(row.team.clone()).or_default().push(row);
        }
        let games_of = |games: &[Games]| games.iter().map(|g| g.won + g.lost).sum::<u64>();
        let most = teams.iter().max_by(|a, b| games_of(a.1).cmp(&games_of(b.1)).then(b.0.cmp(a.0))).map(|(team, _)| team.as_str());
        let Some(team) = stored.filter(|team| teams.contains_key(*team)).or(most) else { return Ok(None) };
        let games = &teams[team];
        let fuses = games.iter().filter_map(|g| Some((g.won + g.lost, self.fuse_name(g.fuse.as_ref()?))));
        let fuse = fuses.max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1))).map(|(_, name)| name);
        let totals = if totals {
            let sets = self.conn.query_row(
                "SELECT coalesce(sum(result = 'w'), 0), coalesce(sum(result = 'l'), 0) FROM set_summary WHERE team = ?1",
                [team],
                |r| Ok((unsigned(r.get(0)?), unsigned(r.get(1)?))),
            )?;
            let sum = |of: fn(&Games) -> u64| games.iter().map(of).sum::<u64>();
            Some(PublicTotals::of(sets, (sum(|g| g.won), sum(|g| g.lost)), sum(|g| g.length_s)))
        } else {
            None
        };
        Ok(Some(PublicTeam { faces: self.team_faces(team), fuse, totals }))
    }

    /// The most played first.
    fn public_characters(&self) -> Result<Vec<PublicCharacter>> {
        let mut stmt = self.conn.prepare(
            "SELECT c.champ, count(*) FROM game_champs c JOIN sets s ON s.series_id = c.series_id \
             WHERE s.closed_at IS NOT NULL GROUP BY c.champ ORDER BY count(*) DESC, c.champ",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, unsigned(r.get(1)?))))?;
        let played: Vec<(String, u64)> = rows.collect::<Result<_>>()?;
        let most = played.first().map_or(1, |(_, games)| *games);
        let share = |games: u64| win_share(games, most - games).unwrap_or(100).max(1);
        Ok(played.iter().map(|(key, games)| PublicCharacter { face: self.face_of_key(key), games: thousands(*games), share: share(*games) }).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;
    use crate::views::{dispatch, ViewCtx};
    use crate::testdata::{duo, fresh, juggernaut, play_set, rec};
    use journal_core::ids::{LogTime, SeriesId};
    use journal_core::summary::GameRecord;
    use serde_json::{json, Value};

    const T: i64 = 1_797_000_000_000;
    const HOUR: i64 = 3_600_000;
    const OFF: Choices = Choices { main_team: false, team_stats: false, overall: false, characters: false, sets: Shown::Off };

    fn all() -> Choices {
        Choices { sets: Shown::All, ..Choices::default() }
    }

    fn reader(tmp: &tempfile::TempDir) -> Reader {
        Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap()
    }

    /// The same game, between `mine` and `theirs`.
    fn between(mut r: GameRecord, mine: &[&str], theirs: &[&str]) -> GameRecord {
        for (p, id) in r.me.players.iter_mut().zip(mine) {
            p.puuid = (*id).into();
        }
        for (p, id) in r.them.players.iter_mut().zip(theirs) {
            p.puuid = (*id).into();
        }
        r
    }

    /// A set against `opp`, as long as `won` says, one letter a game.
    fn versus(j: &mut Journal, series: &str, start: i64, opp: &str, won: &str, closed: bool) {
        let game = |(i, w): (usize, char)| rec(&format!("{series}-{i}"), series, ["lux", "thresh"], ["akali", "vi"], w == 'w', 100);
        let records: Vec<GameRecord> = won.chars().enumerate().map(game).map(|r| between(r, &["own-id"], &[opp])).collect();
        play_set(j, series, start, &records, closed);
    }

    /// 3-2 against someone unnamed, 2-1 against someone named, and 1-0 in a set that is not over.
    fn three_sets() -> (tempfile::TempDir, Journal) {
        let (tmp, mut j) = fresh();
        versus(&mut j, "series-one", T, "foe-unnamed", "wlwlw", true);
        versus(&mut j, "series-two", T + 2 * HOUR, "foe-NAMED", "wlw", true);
        versus(&mut j, "series-open", T + 4 * HOUR, "foe-open", "w", false);
        (tmp, j)
    }

    fn who() -> PublicNames {
        let sharing = HashMap::from([("foe-named".to_string(), "Vexa#LAN".to_string())]);
        PublicNames { own: "Mine#LAN".into(), sharing, left: HashSet::from(["foe-left".to_string()]) }
    }

    fn page(r: &Reader, choices: &Choices) -> Value {
        serde_json::to_value(r.public_page(choices, &who(), None, None).unwrap()).unwrap()
    }

    fn set(r: &Reader, choices: &Choices, id: i64) -> Value {
        serde_json::to_value(r.public_set(choices, &who(), &id.to_string()).unwrap()).unwrap()
    }

    fn keys(page: &Value) -> Vec<&str> {
        let mut keys: Vec<&str> = page.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn pub_defaults_everything_and_the_last_twenty_sets() {
        let written = serde_json::to_value(Choices::default()).unwrap();
        assert_eq!(written, json!({ "mainTeam": true, "teamStats": true, "overall": true, "characters": true, "sets": "twenty" }));
        assert!(serde_json::from_value::<Choices>(json!({ "sets": "all" })).is_err(), "a choice not given is not on by itself");
    }

    #[test]
    fn pub_allow_each_choice_gives_its_own_part_and_no_other() {
        let (tmp, _j) = three_sets();
        let r = reader(&tmp);
        assert_eq!(keys(&page(&r, &OFF)), ["riotId"]);
        for (choices, part) in [
            (Choices { main_team: true, ..OFF }, "mainTeam"),
            (Choices { overall: true, ..OFF }, "overall"),
            (Choices { characters: true, ..OFF }, "characters"),
            (Choices { sets: Shown::Five, ..OFF }, "sets"),
        ] {
            assert!(!choices.show_nothing());
            let shown = page(&r, &choices);
            let mut want = ["riotId", part];
            want.sort_unstable();
            assert_eq!(keys(&shown), want);
            assert!(shown.pointer("/mainTeam/totals").is_none());
        }
        let stats_alone = Choices { team_stats: true, ..OFF };
        assert_eq!(keys(&page(&r, &stats_alone)), ["riotId"]);
        assert!(stats_alone.show_nothing() && OFF.show_nothing());
        assert!(page(&r, &all()).pointer("/mainTeam/totals").is_some());
    }

    #[test]
    fn pub_allow_an_open_set_is_in_nothing() {
        let (tmp, _j) = three_sets();
        let r = reader(&tmp);
        let shown = page(&r, &Choices { sets: Shown::Five, ..Choices::default() });
        let totals = json!({ "sets": "2-0", "setsPct": "100%", "setsWin": 100, "gamesRecord": "5-3", "gamesPct": "63%", "gamesWin": 63, "played": "13m" });
        assert_eq!(shown["overall"], totals);
        assert_eq!(shown["mainTeam"]["totals"], totals);
        assert_eq!(shown["mainTeam"]["fuse"], "2X Assist");
        let games: Vec<&Value> = shown["characters"].as_array().unwrap().iter().map(|c| &c["games"]).collect();
        assert_eq!(games, [&json!("8"), &json!("8")]);
        assert_eq!(shown["sets"]["rows"].as_array().unwrap().len(), 2);
        assert_eq!(set(&r, &all(), T + 4 * HOUR), Value::Null);
    }

    #[test]
    fn pub_allow_a_main_team_played_only_in_an_open_set_is_not_shown() {
        let (tmp, mut j) = fresh();
        versus(&mut j, "s-open", T, "foe", "w", false);
        let r = reader(&tmp);
        assert_eq!(r.public_page(&all(), &who(), Some("lux+thresh"), None).unwrap().main_team, None);
        assert_eq!(page(&r, &all())["overall"]["sets"], "0-0");
    }

    #[test]
    fn pub_allow_the_stored_main_team_comes_before_the_most_played() {
        let (tmp, mut j) = three_sets();
        play_set(&mut j, "s-other", T - HOUR, &[rec("g-other", "s-other", ["ahri", "ekko"], ["vi", "jinx"], true, 60)], true);
        let faces = |stored| {
            let team = reader(&tmp).public_page(&all(), &who(), stored, None).unwrap().main_team.unwrap();
            team.faces.into_iter().map(|f| f.slug).collect::<Vec<_>>()
        };
        assert_eq!(faces(Some("ahri+ekko")), ["ahri", "ekko"]);
        assert_eq!(faces(None), ["lux", "thresh"]);
        assert_eq!(faces(Some("vi+jinx")), ["lux", "thresh"]);
    }

    /// LAB-private: a page and its sets are the same bytes with training and without any.
    #[test]
    fn lab_private_nothing_shared_says_anything_of_training() {
        let (tmp, mut j) = three_sets();
        let shared = || {
            let r = reader(&tmp);
            let mut said: Vec<String> = [None, Some("ahri+sett"), Some("lux+thresh")]
                .map(|main| serde_json::to_string(&r.public_page(&all(), &who(), main, None).unwrap()).unwrap()).into();
            said.push(serde_json::to_string(&r.public_faces(Some("ahri+sett")).unwrap()).unwrap());
            said.extend([T, T + 2 * HOUR].map(|id| set(&r, &all(), id).to_string()));
            said
        };
        let before = shared();
        for (i, (point, assist)) in [("ahri", "sett"), ("lux", "thresh")].into_iter().enumerate() {
            crate::testdata::lab(&mut j, &format!("g{i}"), Some(point), Some(assist), Some("2x-assist"), T - HOUR, 10 * HOUR);
        }
        assert_eq!(reader(&tmp).resolve_main(Some("ahri+sett")).unwrap().as_deref(), Some("ahri+sett"), "the player's own pages show it");
        assert_eq!(shared(), before);
    }

    #[test]
    fn tour_public_trn_private_a_shared_profile_and_set_are_the_same_with_and_without_marks() {
        let (tmp, mut j) = three_sets();
        let shared = || -> Vec<String> {
            let mut r = reader(&tmp);
            let mut said = Vec::new();
            for lang in [crate::views::words::Lang::En, crate::views::words::Lang::Es] {
                r.use_lang(lang);
                said.push(page(&r, &all()).to_string());
                said.extend([T, T + 2 * HOUR].map(|id| set(&r, &all(), id).to_string()));
            }
            said
        };
        let before = shared();
        let marks = ["one", "two"].map(|of| {
            let games: Vec<String> = (0..if of == "one" { 5 } else { 3 }).map(|i| format!("series-{of}-{i}")).collect();
            crate::journal::TourneyRow {
                event: Some("Redemption Bracket".into()),
                event_id: Some(3),
                tourney_id: Some(9),
                placement: Some(1),
                entrants: Some(58),
                place_final: Some(true),
                icon: Some("https://images.start.gg/a.png".into()),
                ..crate::testdata::mark(7, "cup", "Secret Cup", &games.iter().map(String::as_str).collect::<Vec<_>>(), T)
            }
        });
        assert!(crate::feed::put_tourneys(&mut j, &marks).unwrap().is_empty());
        let own = serde_json::to_string(&reader(&tmp).set_detail("series-one").unwrap()).unwrap();
        assert!(own.contains("Secret Cup"), "the player's own page says it");
        assert_eq!(shared(), before, "TOUR-public: the shared profile says something of a bracket set");
    }

    #[test]
    fn pub_allow_only_the_sets_shown_open() {
        let (tmp, mut j) = fresh();
        for i in 0..23 {
            versus(&mut j, &format!("s{i}"), T + i * HOUR, "foe", "w", true);
        }
        versus(&mut j, "s-open", T + 30 * HOUR, "foe", "w", false);
        let r = reader(&tmp);
        for (shown, count) in [(Shown::Off, 0), (Shown::Five, 5), (Shown::Twenty, 20), (Shown::All, 23)] {
            let choices = Choices { sets: shown, ..Choices::default() };
            let page = r.public_page(&choices, &who(), None, Some(T + 2 * HOUR)).unwrap();
            let rows = page.sets.map_or(0, |sets| sets.rows.len());
            assert_eq!(rows, if shown == Shown::All { 2 } else { count }, "{shown:?}: only all the sets come in pages");
            let opened = (0..23).filter(|i| !set(&r, &choices, T + i * HOUR).is_null()).collect::<Vec<_>>();
            assert_eq!(opened, (23 - count as i64..23).collect::<Vec<_>>(), "{shown:?}");
        }
    }

    #[test]
    fn pub_allow_all_the_sets_come_a_hundred_at_a_time() {
        let (tmp, mut j) = fresh();
        for i in 0..101 {
            versus(&mut j, &format!("s{i}"), T + i * 2 * HOUR, "foe", "w", true);
        }
        let r = reader(&tmp);
        let sets = |before| r.public_page(&all(), &who(), None, before).unwrap().sets.unwrap();
        let first = sets(None);
        assert_eq!((first.rows.len(), first.next_before), (100, Some(T + 2 * HOUR)));
        let rest = sets(first.next_before);
        assert_eq!((rest.rows.len(), rest.next_before), (1, None));
    }

    #[test]
    fn pub_set_opens_by_when_it_started_and_by_nothing_else() {
        let (tmp, _j) = three_sets();
        let r = reader(&tmp);
        let found = set(&r, &all(), T);
        assert_eq!((found["id"].as_str(), found["boards"].as_array().map(Vec::len)), (Some(T.to_string().as_str()), Some(6)));
        assert_eq!(page(&r, &all())["sets"]["rows"][1]["id"], T.to_string());
        for other in ["series-one", "series-one-0", "", "1"] {
            assert_eq!(r.public_set(&all(), &who(), other).unwrap(), None, "{other}");
        }
    }

    /// SETS-link: a link to the second half of a set that was cut in two opens the whole set.
    #[test]
    fn sets_link_an_old_link_opens_the_set_that_holds_its_game_now() {
        let (tmp, _j) = three_sets();
        let r = reader(&tmp);
        let third_game = T + 2 * 60_000;
        assert_eq!(set(&r, &all(), third_game), set(&r, &all(), T));
        assert_eq!(set(&r, &all(), T)["id"], T.to_string());
        assert_eq!(set(&r, &all(), T + 4 * HOUR), Value::Null, "not over");
        assert_eq!(set(&r, &OFF, third_game), Value::Null);
    }

    #[test]
    fn top_chars_each_share_is_of_the_most_played_ones_games_and_never_nothing() {
        let (tmp, mut j) = fresh();
        let mut played = 0;
        for (mine, games) in [(["lux", "thresh"], 241), (["lux", "ekko"], 8), (["lux", "vi"], 1)] {
            let series = format!("s-{}", mine[1]);
            let records: Vec<GameRecord> = (0..games).map(|i| rec(&format!("{series}-{i}"), &series, mine, ["akali", "vi"], true, 100)).collect();
            play_set(&mut j, &series, T + played * HOUR, &records, true);
            played += games;
        }
        let shown = page(&reader(&tmp), &all());
        let shares: Vec<(&str, u64)> =
            shown["characters"].as_array().unwrap().iter().map(|c| (c["face"]["slug"].as_str().unwrap(), c["share"].as_u64().unwrap())).collect();
        assert_eq!(shares, [("lux", 100), ("thresh", 96), ("ekko", 3), ("vi", 1)]);
    }

    #[test]
    fn jug_main_the_shared_profile_has_one_face() {
        let (tmp, mut j) = fresh();
        let game = between(juggernaut("g", "s", ["warwick", "sett"], ["lux", "thresh"], true), &["own-id"], &["foe"]);
        play_set(&mut j, "s", T, &[game], true);
        let shown = page(&reader(&tmp), &all());
        assert_eq!(shown["mainTeam"]["faces"], json!([{ "slug": "warwick", "name": "Warwick" }]));
        assert_eq!(shown["mainTeam"]["fuse"], "Juggernaut");
        assert_eq!(shown["characters"].as_array().map(Vec::len), Some(1));
    }

    /// Every kind of set, and everything in them that must reach no one.
    fn every_kind() -> (tempfile::TempDir, Vec<String>) {
        let (tmp, mut j) = three_sets();
        let mut duo_games: Vec<GameRecord> =
            (0..3).map(|i| between(duo(&format!("match-duo-{i}"), "series-duo", "lux", i == 0), &["own-id", "pal-id"], &["deleted-0123456789ab", "foe-left"])).collect();
        for r in &mut duo_games {
            r.me.champs[1].stats.damage = 22_200;
            r.me.champs[0].stats.saves = 9;
            r.me.champs[1].special = vec![("hooksuccess".into(), 3)];
        }
        play_set(&mut j, "series-duo", T + 6 * HOUR, &duo_games, true);
        let mut unknown = between(rec("match-odd", "series-odd", ["lux", "thresh"], ["akali", "vi"], true, 100), &["own-id"], &["foe-nameless"]);
        unknown.me.players[0].is_self = false;
        play_set(&mut j, "series-odd", T + 8 * HOUR, &[unknown], true);
        let ids = ["own-id", "pal-id", "deleted-0123456789ab", "foe-left", "foe-nameless", "foe-unnamed", "foe-NAMED", "foe-open"];
        let mut secret: Vec<String> = ids.map(String::from).to_vec();
        for (id, name, shown) in [
            ("pal-id", "Pal#LAN", true),
            ("foe-unnamed", "Rook#LAN", true),
            ("foe-NAMED", "Vexa Before#LAN", false),
            ("foe-left", "Gone Away#LAN", false),
            ("foe-open", "Still Playing#LAN", false),
        ] {
            j.put_name(id, name, LogTime(T)).unwrap();
            if !shown {
                secret.push(untagged(name).into());
            }
        }
        secret.extend(["series-", "match-", "Deleted player", "Unknown"].map(String::from));
        (tmp, secret)
    }

    #[test]
    fn pub_redact_no_id_and_no_name_of_anyone_who_must_not_be_named() {
        let (tmp, secret) = every_kind();
        let r = reader(&tmp);
        let shown = page(&r, &all());
        let mut everything = vec![shown.to_string()];
        everything.extend(shown["sets"]["rows"].as_array().unwrap().iter().map(|row| {
            let set = r.public_set(&all(), &who(), row["id"].as_str().unwrap()).unwrap();
            serde_json::to_string(&set).unwrap()
        }));
        assert_eq!(everything.len(), 5);
        for said in &everything {
            for secret in &secret {
                assert!(!said.to_lowercase().contains(&secret.to_lowercase()), "{secret} in {said}");
            }
        }
        for name in ["Vexa", "Pal", "Rook"] {
            assert_eq!(everything.iter().filter(|said| said.contains(&format!("\"{name}\""))).count(), 2, "{name}: the list and that set");
        }
    }

    /// NAME-tag: every view and shared set made from a journal whose names all have a tag.
    #[test]
    fn name_tag_no_view_and_no_shared_set_has_one_and_the_profiles_title_does() {
        let (tmp, _) = every_kind();
        let mut r = reader(&tmp);
        r.wait_for_names(vec!["foe-nameless".into()]);
        let ctx = ViewCtx { now: LogTime(T + 9 * HOUR), page_size: 50, main_team: &|_| None, games_from: LogTime(0) };
        let ask = |name: &str, args: Value| dispatch(&ctx, Some(&r), name, &args).unwrap();
        let history = ask("history_page", json!({}));
        let mut said = vec![history.clone(), ask("characters_view", json!({ "sort": "games" }))];
        said.extend(history["rows"].as_array().unwrap().iter().map(|row| ask("set_detail", json!({ "seriesId": row["seriesId"] }))));
        let day = |i: i64| T.div_euclid(24 * HOUR) * 24 * HOUR + i * 24 * HOUR;
        said.push(ask("home_view", json!({ "window": { "today": [day(0), day(1)], "week": (0..8).map(day).collect::<Vec<_>>() } })));
        said.push(ask("character_detail", json!({ "slug": "lux", "range": "all" })));
        let rivals = ask("rivals_view", json!({ "sort": "games", "all": true, "search": null }));
        said.push(rivals.clone());
        said.extend(rivals["rivals"].as_array().unwrap().iter().map(|rival| ask("rival_detail", json!({ "id": rival["id"], "range": "all" }))));
        let shown = page(&r, &all());
        said.push(shown["sets"].clone());
        for row in shown["sets"]["rows"].as_array().unwrap() {
            let shared = set(&r, &all(), row["id"].as_str().unwrap().parse().unwrap());
            assert_eq!(shared["riotId"], "Mine#LAN");
            said.push(shared["boards"].clone());
        }
        assert_eq!(shown["riotId"], "Mine#LAN");
        let said: Vec<String> = said.iter().map(Value::to_string).collect();
        assert!(said.iter().all(|said| !said.contains('#')), "a tag: {said:?}");
        assert!(said[0].contains("\"…\""), "{}", said[0]);
        // History, the set, Home, the character, Rivals and the rival; the shared list and the shared set.
        assert_eq!(said.iter().filter(|said| said.contains("\"Rook\"")).count(), 8, "{said:?}");
    }

    #[test]
    fn pub_redact_a_player_without_a_name_is_left_out_and_their_fuse_is_not() {
        let (tmp, _) = every_kind();
        let r = reader(&tmp);
        let board = set(&r, &all(), T + 6 * HOUR)["boards"][0].clone();
        assert_eq!((&board["me"][0]["name"], &board["me"][1]["name"]), (&json!("Mine"), &json!("Pal")));
        assert!(board["them"][0].get("name").is_none() && board["them"][0]["fuse"].is_string());
        assert!(board["left"].as_array().unwrap().iter().any(|card| card["player"] == "Mine"));
        let duo = &page(&r, &all())["sets"]["rows"][1];
        assert_eq!((&duo["theirNames"], &duo["duoPartner"]), (&json!([]), &json!("Pal")));
    }

    /// The boards of `who`'s set that started at `id`: the whole set's, then each game's.
    fn boards(r: &Reader, who: &PublicNames, id: i64) -> Vec<Value> {
        let set = r.public_set(&all(), who, &id.to_string()).unwrap().unwrap();
        set.boards.iter().map(|board| serde_json::to_value(board).unwrap()).collect()
    }

    /// Who plays which character with how many numbers, left to right.
    fn cards(side: &Value) -> Vec<(&str, usize, usize)> {
        let card = |c: &'_ Value| (c["cells"].as_array().unwrap().len(), c["special"].as_array().unwrap().len());
        side.as_array().unwrap().iter().map(|c| (c["face"]["slug"].as_str().unwrap(), card(c).0, card(c).1)).collect()
    }

    #[test]
    fn name_all_an_opponent_who_does_not_share_is_named_without_a_number_of_theirs() {
        let (tmp, _) = every_kind();
        let r = reader(&tmp);
        let all_boards = boards(&r, &who(), T);
        assert_eq!(all_boards.len(), 6);
        for board in &all_boards {
            assert_eq!((&board["them"][0]["name"], &board["them"][0]["fuse"]), (&json!("Rook"), &json!("freestyle")));
            assert_eq!(cards(&board["right"]), [("akali", 0, 0), ("vi", 0, 0)]);
            assert_eq!(cards(&board["left"]), [("thresh", 8, 1), ("lux", 8, 0)]);
            for row in board["rows"].as_array().unwrap() {
                assert!(row["mine"].is_string() && row.get("theirs").is_none(), "{row}");
                assert_eq!(row["lead"], "none", "who leads says whose number is higher");
            }
        }
        assert_eq!(all_boards[0]["score"], json!([3, 2]));
        assert_eq!(page(&r, &all())["sets"]["rows"][3]["theirNames"], json!(["Rook"]));
        let shares = &boards(&r, &who(), T + 2 * HOUR)[0];
        assert_eq!(cards(&shares["right"]), [("akali", 8, 0), ("vi", 8, 0)]);
        assert!(shares["rows"].as_array().unwrap().iter().all(|row| row["theirs"].is_string()));
        assert_eq!(shares["rows"][1]["lead"], "none");
        assert_eq!(shares["rows"][3]["lead"], "me");
    }

    /// Twelve games against `foe-named`, who shares, with a second player who changes at the seventh: `first`, then `second`.
    fn long_set(first: &str, second: &str) -> (tempfile::TempDir, Value) {
        let (tmp, mut j) = fresh();
        let game = |i: usize| {
            let mut r = duo(&format!("match-{i}"), "series-long", "lux", true);
            if i >= 6 {
                r.them.champs[1].champ = crate::testdata::named("jinx");
            }
            between(r, &["own-id", "pal-id"], &["foe-NAMED", if i < 6 { first } else { second }])
        };
        let records: Vec<GameRecord> = (0..12).map(game).collect();
        play_set(&mut j, "series-long", T, &records, true);
        crate::record::refresh_stored(&mut j, &SeriesId("series-long".into())).unwrap();
        let mut who = who();
        who.sharing.extend([("pal-id".into(), "Pal#LAN".into()), ("foe-shares".into(), "Juno#LAN".into())]);
        let shown = serde_json::to_value(reader(&tmp).public_set(&all(), &who, &T.to_string()).unwrap()).unwrap();
        (tmp, shown)
    }

    #[test]
    fn long_public_a_match_up_hides_whoever_does_not_share_in_it_and_no_one_else() {
        for (first, second, hidden) in [("foe-hides", "foe-shares", 0), ("foe-shares", "foe-hides", 1)] {
            let (_tmp, shown) = long_set(first, second);
            let match_ups = shown["matchUps"].as_array().unwrap();
            assert_eq!(match_ups.iter().map(|m| (m["from"].as_u64().unwrap(), m["to"].as_u64().unwrap())).collect::<Vec<_>>(), [(1, 6), (7, 12)]);
            for (i, (m, champ)) in match_ups.iter().zip(["vi", "jinx"]).enumerate() {
                let board = &m["board"];
                let theirs = board["rows"].as_array().unwrap().iter().filter(|row| row["theirs"].is_string()).count();
                let numbers = if i == hidden { 0 } else { 8 };
                assert_eq!(cards(&board["right"]), [("akali", 8, 0), (champ, numbers, 0)], "LONG-public: match-up {i}, {second} second");
                assert_eq!(theirs, numbers, "LONG-public: their total of match-up {i}");
                assert_eq!(cards(&board["left"]), [("ekko", 8, 0), ("lux", 8, 0)]);
            }
            let said = shown.to_string().to_lowercase();
            for id in ["own-id", "pal-id", "foe-named", "foe-hides", "foe-shares", "series-long", "match-"] {
                assert!(!said.contains(id), "LONG-public: {id}");
            }
        }
    }

    #[test]
    fn long_public_a_set_too_short_for_match_ups_says_nothing_of_them() {
        let (tmp, _j) = three_sets();
        assert!(set(&reader(&tmp), &all(), T).get("matchUps").is_none());
    }

    #[test]
    fn name_all_a_duo_shows_its_total_only_when_both_share() {
        let (tmp, _) = every_kind();
        let r = reader(&tmp);
        for board in boards(&r, &who(), T + 6 * HOUR) {
            assert_eq!(board["me"][1]["name"], "Pal");
            assert_eq!(cards(&board["left"]), [("ekko", 0, 0), ("lux", 8, 0)]);
            assert!(board["rows"].as_array().unwrap().iter().all(|row| row.get("mine").is_none() && row.get("theirs").is_none()), "{board}");
            assert!(!board["left"].to_string().contains("\"best\":true"), "a best cell is above the partner's");
        }
        let mut both = who();
        both.sharing.insert("pal-id".into(), "Pal Now#LAN".into());
        both.sharing.insert("foe-left".into(), "Gone Away#LAN".into());
        let board = &boards(&r, &both, T + 6 * HOUR)[0];
        assert_eq!((&board["me"][1]["name"], &board["rows"][0]["mine"]), (&json!("Pal Now"), &json!("69.6k")));
        assert_eq!(cards(&board["left"]), [("ekko", 8, 1), ("lux", 8, 0)]);
        assert!(board["left"][0]["cells"][0]["best"].as_bool().unwrap());
        assert_eq!(cards(&board["right"]), [("akali", 0, 0), ("vi", 0, 0)], "who asked to be forgotten shares nothing");
    }

    #[test]
    fn name_left_everyone_in_the_sets_shown_can_be_looked_at_first() {
        let (tmp, _) = every_kind();
        let r = reader(&tmp);
        let ids = |shown, before, set: Option<&str>| {
            let mut ids: Vec<String> = r.public_players(&Choices { sets: shown, ..OFF }, before, set).unwrap().into_iter().collect();
            ids.sort();
            ids
        };
        assert_eq!(ids(Shown::All, Some(T + 6 * HOUR), None), ["foe-named", "foe-unnamed", "own-id"]);
        assert_eq!(ids(Shown::Twenty, None, None).len(), 7);
        assert_eq!(ids(Shown::All, None, Some(&T.to_string())), ["foe-unnamed", "own-id"]);
        assert_eq!(ids(Shown::Off, None, Some(&T.to_string())), Vec::<String>::new());
    }
}
