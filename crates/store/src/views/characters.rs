//! Characters: the roster with a sort, and one character over 7 days, 30 days or all time.
//! All time reads the kept totals; the two short ranges count the per-game rows by start time.
//! The range changes the picked character's numbers, never the roster. A mode (`HistoryFilter::lobby`'s words)
//! keeps only its sets in both, always from the per-game rows.

use journal_core::ids::LogTime;
use journal_core::roster::Roster;
use crate::db::{params, OptionalExtension, Params, Row};
use serde::{Deserialize, Serialize};

use super::words::{played_in, played_in_mode, special_label, stat_labels, view_word, Lang, ViewWord};
use super::read::{in_mode, Reader};
use super::text::{average, duration, pct, record, thousands, win_share};
use super::{Face, HistoryRow};
use crate::Result;

const DAY_MS: i64 = 86_400_000;
/// Characters with fewer games go after the others in the win % sort.
const WINRATE_MIN_GAMES: i64 = 5;
const SETS_SHOWN: i64 = 6;
/// Before a table's name: past the reader's account and its index. The sets of a mode are this account's already, and
/// on a large journal one scan is faster than that index.
const EVERY_ROW: &str = "main.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CharSort {
    Games,
    Sets,
    Winrate,
    Time,
    Recent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Range {
    #[serde(rename = "7d")]
    Days7,
    #[serde(rename = "30d")]
    Days30,
    #[serde(rename = "all")]
    All,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterEntry {
    /// The kept key (a roster slug, or `id:<hex>` for a champion the roster does not know): what
    /// the UI keys its list by and sends back. Two unknown champions share a face, never a key.
    pub key: String,
    pub face: Face,
    pub played: bool,
    /// The value being sorted by; `None` for the recent sort and for characters never played.
    pub badge: Option<String>,
}

impl RosterEntry {
    fn unplayed(slug: String, name: String) -> RosterEntry {
        RosterEntry { key: slug.clone(), face: Face { slug, name }, played: false, badge: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharactersView {
    pub roster: Vec<RosterEntry>,
}

impl CharactersView {
    /// Without a journal: every character, none of them played.
    pub fn empty() -> CharactersView {
        let champions = Roster::bundled().champions();
        CharactersView { roster: champions.into_iter().map(|(slug, name)| RosterEntry::unplayed(slug, name)).collect() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stat {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerRow {
    pub key: String,
    pub face: Face,
    pub fuse: Option<String>,
    pub games: String,
    pub record: String,
    pub pct: Option<String>,
    /// The win share (0 to 100) the ring fills; `pct` is its hover text.
    pub win: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersusRow {
    pub key: String,
    pub face: Face,
    pub games: String,
    pub record: String,
    pub pct: Option<String>,
    /// The win share (0 to 100) the ring fills; `pct` is its hover text.
    pub win: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterDetail {
    pub key: String,
    pub face: Face,
    /// `Played in 1,084 of your 1,204 games`, over the range.
    pub share: String,
    /// Sets record, `179-146`.
    pub sets: String,
    pub sets_pct: Option<String>,
    /// Games record, `589-495`.
    pub games: String,
    pub games_pct: Option<String>,
    /// The win shares (0 to 100) the rings fill.
    pub sets_win: Option<u8>,
    pub games_win: Option<u8>,
    pub on_point: String,
    pub best_combo: String,
    pub lab: Option<String>,
    pub per_game: Vec<Stat>,
    /// Every partner, most games first; the UI shows three and "All N".
    pub played_with: Vec<PartnerRow>,
    /// Every opposing character, most faced first; the UI shows three and "All N".
    pub against: Vec<VersusRow>,
    /// The newest sets with this character on the player's side, six at most.
    pub sets_rows: Vec<HistoryRow>,
    /// How many sets, all time, have this character on the player's side: what its "All N" opens in
    /// History, which has no range.
    pub sets_total: u32,
    pub empty: bool,
}

pub(crate) fn share(games: u64, of: u64, lang: Lang) -> String {
    match (games, of) {
        (_, 0) => view_word(ViewWord::NoGamesRecorded, lang).to_string(),
        (0, _) => played_in(None, &thousands(of), lang),
        _ => played_in(Some(&thousands(games)), &thousands(of), lang),
    }
}

/// Riot only counts combos of at least 1/2/3/5/8/13/21/34 hits, so a bucket reads "13+".
fn combo(v: i64) -> String {
    if v <= 0 { "0".to_string() } else { format!("{v}+") }
}

pub(super) fn unsigned(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

#[derive(Default)]
struct Numbers {
    sets_won: i64,
    sets_lost: i64,
    games_won: i64,
    games_lost: i64,
    seconds: i64,
    damage: i64,
    clean_hits: i64,
    punish_hits: i64,
    throws: i64,
    blocked: i64,
    saves: i64,
    best_combo: i64,
}

impl Numbers {
    fn games(&self) -> i64 {
        self.games_won + self.games_lost
    }
}

/// What a character's numbers are counted over: the sets of `mode` that started at `from` or later.
struct Span<'a> {
    from: i64,
    mode: Option<&'a str>,
    /// With a mode, the JSON list of its sets' ids: found once, because a detail asks for them in every query.
    sets: Option<String>,
}

impl Span<'_> {
    /// Whether the set `series` counts, as a condition; `sets` is bound as `?3`.
    fn has(series: &str) -> String {
        format!("(?3 IS NULL OR {series} IN (SELECT value FROM json_each(?3)))")
    }

    fn rows(&self) -> &'static str {
        if self.sets.is_some() { EVERY_ROW } else { "" }
    }
}

/// (key, won, games) for partners and opponents, most games first, then by name.
type Pairs = Vec<(String, i64, i64)>;

impl Reader {
    /// Every character of the roster (and any unknown one played), the played ones first in the
    /// sort's order, the rest after by name.
    pub fn characters(&self, sort: CharSort, mode: Option<&str>) -> Result<CharactersView> {
        struct Played {
            key: String,
            face: Face,
            games: i64,
            won: i64,
            sets: i64,
            seconds: i64,
            last_at: i64,
        }
        let sql = match mode {
            None => "SELECT champ, games_won, games_lost, sets_won + sets_lost, seconds, last_at FROM char_totals WHERE ?1 IS NULL".to_string(),
            Some(_) => format!(
                "SELECT champ, sum(won), sum(1 - won), count(DISTINCT CASE WHEN series_id IN \
                   (SELECT series_id FROM {EVERY_ROW}set_summary WHERE result IN ('w', 'l')) THEN series_id END), \
                   sum(seconds), max(started_at) FROM {EVERY_ROW}game_champs WHERE {} GROUP BY champ",
                in_mode("series_id", "?1"),
            ),
        };
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![mode], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?))
        })?;
        let mut played = Vec::new();
        for row in rows {
            let (key, won, lost, sets, seconds, last_at) = row?;
            played.push(Played { face: self.face_of_key(&key), key, games: won + lost, won, sets, seconds, last_at });
        }
        let rate = |p: &Played| if p.games > 0 { p.won as f64 / p.games as f64 } else { 0.0 };
        played.sort_by(|a, b| {
            let by_name = a.face.name.cmp(&b.face.name).then_with(|| a.key.cmp(&b.key));
            let order = match sort {
                CharSort::Games => b.games.cmp(&a.games),
                CharSort::Sets => b.sets.cmp(&a.sets),
                CharSort::Time => b.seconds.cmp(&a.seconds),
                CharSort::Recent => b.last_at.cmp(&a.last_at),
                CharSort::Winrate => {
                    let small = |p: &Played| p.games < WINRATE_MIN_GAMES;
                    small(a).cmp(&small(b)).then_with(|| rate(b).total_cmp(&rate(a)))
                }
            };
            order.then(by_name)
        });
        let mut roster: Vec<RosterEntry> = played
            .iter()
            .map(|p| RosterEntry {
                key: p.key.clone(),
                face: p.face.clone(),
                played: true,
                badge: match sort {
                    CharSort::Games => Some(thousands(unsigned(p.games))),
                    CharSort::Sets => Some(thousands(unsigned(p.sets))),
                    CharSort::Time => Some(duration(unsigned(p.seconds))),
                    CharSort::Winrate => pct(unsigned(p.won), unsigned(p.games - p.won)),
                    CharSort::Recent => None,
                },
            })
            .collect();
        for (slug, name) in self.roster.champions() {
            if !played.iter().any(|p| p.key == slug) {
                roster.push(RosterEntry::unplayed(slug, name));
            }
        }
        Ok(CharactersView { roster })
    }

    /// The picked character over `range`. `None` when the key is neither in the roster nor played.
    pub fn character_detail(&self, slug: &str, range: Range, now: LogTime, mode: Option<&str>) -> Result<Option<CharacterDetail>> {
        let known = self.roster.champions().iter().any(|(s, _)| s == slug)
            || self.conn.query_row("SELECT EXISTS(SELECT 1 FROM char_totals WHERE champ = ?1)", [slug], |r| r.get(0))?;
        if !known {
            return Ok(None);
        }
        let detail = match range {
            Range::All if mode.is_none() => self.detail_from_kept(slug)?,
            Range::All => self.detail_from_rows(slug, &self.span(i64::MIN, mode)?)?,
            Range::Days7 => self.detail_from_rows(slug, &self.span(now.0 - 7 * DAY_MS, mode)?)?,
            Range::Days30 => self.detail_from_rows(slug, &self.span(now.0 - 30 * DAY_MS, mode)?)?,
        };
        Ok(Some(detail))
    }

    fn detail_from_kept(&self, slug: &str) -> Result<CharacterDetail> {
        let n = self
            .conn
            .query_row(
                "SELECT sets_won, sets_lost, games_won, games_lost, seconds, damage, clean_hits, punish_hits, throws, \
                   blocked, saves, best_combo FROM char_totals WHERE champ = ?1",
                [slug],
                |r| {
                    Ok(Numbers {
                        sets_won: r.get(0)?,
                        sets_lost: r.get(1)?,
                        games_won: r.get(2)?,
                        games_lost: r.get(3)?,
                        seconds: r.get(4)?,
                        damage: r.get(5)?,
                        clean_hits: r.get(6)?,
                        punish_hits: r.get(7)?,
                        throws: r.get(8)?,
                        blocked: r.get(9)?,
                        saves: r.get(10)?,
                        best_combo: r.get(11)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default();
        let of: i64 = self.conn.query_row("SELECT count(*) FROM games WHERE summary = 'recorded'", [], |r| r.get(0))?;
        let specials = self.pairs_of(
            "SELECT name, total, games FROM char_special WHERE champ = ?1 ORDER BY name",
            [slug],
            false,
        )?;
        let partners = self.pairs_of(
            "SELECT partner, games_won, games_won + games_lost FROM partner_totals WHERE champ = ?1",
            [slug],
            true,
        )?;
        let against = self.pairs_of(
            "SELECT their_champ, games_won, games_won + games_lost FROM versus_totals WHERE champ = ?1",
            [slug],
            true,
        )?;
        self.detail(slug, &n, of, &specials, &partners, &against, &Span { from: i64::MIN, mode: None, sets: None })
    }

    fn span<'a>(&self, from: i64, mode: Option<&'a str>) -> Result<Span<'a>> {
        let ids = format!("SELECT json_group_array(series_id) FROM sets WHERE {}", in_mode("series_id", "?1"));
        let sets = mode.map(|mode| self.conn.query_row(&ids, [mode], |r| r.get(0))).transpose()?;
        Ok(Span { from, mode, sets })
    }

    /// The same detail counted from the per-game rows of `span`.
    fn detail_from_rows(&self, slug: &str, span: &Span) -> Result<CharacterDetail> {
        let (rows, of_mode) = (span.rows(), Span::has("series_id"));
        let played = format!(
            "(?3 IS NULL OR game_id IN (SELECT game_id FROM {rows}game_champs WHERE champ = ?1 AND started_at >= ?2 AND {of_mode}))"
        );
        let numbers = format!(
            "SELECT coalesce(sum(won), 0), coalesce(sum(1 - won), 0), coalesce(sum(seconds), 0), coalesce(sum(damage), 0), \
               coalesce(sum(clean_hits), 0), coalesce(sum(punish_hits), 0), coalesce(sum(throws), 0), \
               coalesce(sum(blocked), 0), coalesce(sum(saves), 0), coalesce(max(max_combo), 0) \
             FROM {rows}game_champs WHERE champ = ?1 AND started_at >= ?2 AND {of_mode}"
        );
        let mut n = self.conn.query_row(
            &numbers,
            params![slug, span.from, &span.sets],
            |r| {
                Ok(Numbers {
                    games_won: r.get(0)?,
                    games_lost: r.get(1)?,
                    seconds: r.get(2)?,
                    damage: r.get(3)?,
                    clean_hits: r.get(4)?,
                    punish_hits: r.get(5)?,
                    throws: r.get(6)?,
                    blocked: r.get(7)?,
                    saves: r.get(8)?,
                    best_combo: r.get(9)?,
                    ..Numbers::default()
                })
            },
        )?;
        let sets = format!(
            "SELECT coalesce(sum(s.result = 'w'), 0), coalesce(sum(s.result = 'l'), 0) FROM set_summary s \
             WHERE s.started_at >= ?2 AND EXISTS(SELECT 1 FROM set_tags t WHERE t.series_id = s.series_id \
               AND t.kind = 'mine' AND t.value = ?1) AND {}",
            Span::has("s.series_id")
        );
        (n.sets_won, n.sets_lost) = self.conn.query_row(&sets, params![slug, span.from, &span.sets], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let recorded = format!("SELECT count(DISTINCT game_id) FROM {rows}game_champs WHERE started_at >= ?2 AND {of_mode}");
        let of: i64 = self.conn.query_row(&recorded, params![slug, span.from, &span.sets], |r| r.get(0))?;
        let specials = self.pairs_of(
            &format!(
                "SELECT name, sum(value), count(*) FROM {rows}game_special WHERE champ = ?1 AND started_at >= ?2 AND {played} \
                 GROUP BY name ORDER BY name"
            ),
            params![slug, span.from, &span.sets],
            false,
        )?;
        let partners = self.pairs_of(
            &format!(
                "SELECT partner, sum(won), count(*) FROM {rows}game_champs WHERE champ = ?1 AND started_at >= ?2 \
                 AND partner IS NOT NULL AND {of_mode} GROUP BY partner"
            ),
            params![slug, span.from, &span.sets],
            true,
        )?;
        let against = self.pairs_of(
            &format!(
                "SELECT their_champ, sum(won), count(*) FROM {rows}game_versus WHERE champ = ?1 AND started_at >= ?2 AND {played} \
                 GROUP BY their_champ"
            ),
            params![slug, span.from, &span.sets],
            true,
        )?;
        self.detail(slug, &n, of, &specials, &partners, &against, span)
    }

    /// Runs a (key, number, number) query. With `by_games` the rows come back most games first, then by display name.
    fn pairs_of(&self, sql: &str, params: impl Params, by_games: bool) -> Result<Pairs> {
        let mut out: Pairs = self.conn.rows(sql, params, |r: &Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        if by_games {
            let name = |k: &str| self.face_of_key(k).name;
            out.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| name(&a.0).cmp(&name(&b.0))).then_with(|| a.0.cmp(&b.0)));
        }
        Ok(out)
    }

    /// The fuse used most with each partner of `slug` over `span` (ties: the name that sorts first).
    fn partner_fuses(&self, slug: &str, span: &Span) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT partner, fuse, count(*) FROM {}game_champs WHERE champ = ?1 AND started_at >= ?2 \
             AND partner IS NOT NULL AND fuse IS NOT NULL AND {} GROUP BY partner, fuse",
            span.rows(),
            Span::has("series_id")
        ))?;
        let rows = stmt.query_map(params![slug, span.from, &span.sets], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?;
        let mut best: Vec<(String, String, i64)> = Vec::new();
        for row in rows {
            let (partner, fuse, n) = row?;
            let name = self.fuse_name(&fuse);
            match best.iter_mut().find(|b| b.0 == partner) {
                Some(b) if n > b.2 || (n == b.2 && name < b.1) => *b = (partner, name, n),
                Some(_) => {}
                None => best.push((partner, name, n)),
            }
        }
        Ok(best.into_iter().map(|(p, f, _)| (p, f)).collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn detail(&self, slug: &str, n: &Numbers, of: i64, specials: &Pairs, partners: &Pairs, against: &Pairs, span: &Span) -> Result<CharacterDetail> {
        let games = n.games();
        let g = unsigned(games);
        let [damage, hits, punishes, _, throws, blocked, saves, _] = stat_labels(self.lang);
        let mut per_game = vec![
            Stat { label: damage.into(), value: average(unsigned(n.damage), g) },
            Stat { label: hits.into(), value: average(unsigned(n.clean_hits), g) },
            Stat { label: punishes.into(), value: average(unsigned(n.punish_hits), g) },
            Stat { label: throws.into(), value: average(unsigned(n.throws), g) },
            Stat { label: blocked.into(), value: average(unsigned(n.blocked), g) },
            Stat { label: saves.into(), value: average(unsigned(n.saves), g) },
        ];
        for (name, total, games) in specials {
            let Some(label) = special_label(name, self.lang) else {
                continue; // no name yet: hidden here, listed by the report
            };
            per_game.push(Stat { label: label.into(), value: average(unsigned(*total), unsigned(*games)) });
        }
        let fuses = self.partner_fuses(slug, span)?;
        let played_with = partners
            .iter()
            .map(|(key, won, games)| PartnerRow {
                key: key.clone(),
                face: self.face_of_key(key),
                fuse: fuses.iter().find(|(p, _)| p == key).map(|(_, f)| f.clone()),
                games: thousands(unsigned(*games)),
                record: record(unsigned(*won), unsigned(games - won)),
                pct: pct(unsigned(*won), unsigned(games - won)),
                win: win_share(unsigned(*won), unsigned(games - won)),
            })
            .collect();
        let against = against
            .iter()
            .map(|(key, won, games)| VersusRow {
                key: key.clone(),
                face: self.face_of_key(key),
                games: thousands(unsigned(*games)),
                record: record(unsigned(*won), unsigned(games - won)),
                pct: pct(unsigned(*won), unsigned(games - won)),
                win: win_share(unsigned(*won), unsigned(games - won)),
            })
            .collect();
        let (sets_rows, sets_total) = self.sets_with(slug, span)?;
        Ok(CharacterDetail {
            key: slug.to_string(),
            face: self.face_of_key(slug),
            share: match span.mode {
                Some(mode) if of > 0 => {
                    let series = self.series_name(mode)?.unwrap_or_default();
                    played_in_mode((g > 0).then(|| thousands(g)).as_deref(), &thousands(unsigned(of)), mode, &series, self.lang)
                }
                _ => share(g, unsigned(of), self.lang),
            },
            sets: record(unsigned(n.sets_won), unsigned(n.sets_lost)),
            sets_pct: pct(unsigned(n.sets_won), unsigned(n.sets_lost)),
            games: record(unsigned(n.games_won), unsigned(n.games_lost)),
            games_pct: pct(unsigned(n.games_won), unsigned(n.games_lost)),
            sets_win: win_share(unsigned(n.sets_won), unsigned(n.sets_lost)),
            games_win: win_share(unsigned(n.games_won), unsigned(n.games_lost)),
            on_point: duration(unsigned(n.seconds)),
            best_combo: combo(n.best_combo),
            lab: if span.mode.is_none() { self.character_lab(slug, span.from)? } else { None },
            per_game,
            played_with,
            against,
            sets_rows,
            sets_total,
            empty: games == 0,
        })
    }

    /// Active lab time of every session since `from` with `slug` on the team; `None` with none.
    /// Read from `lab_games` (one row per training game; online training stores one per reset), not from a kept table.
    fn character_lab(&self, slug: &str, from: i64) -> Result<Option<String>> {
        let ms: i64 = self.conn.query_row(
            "SELECT coalesce(sum(active_ms), 0) FROM lab_games WHERE instr('+' || team || '+', '+' || ?1 || '+') > 0 AND started_at >= ?2",
            params![slug, from],
            |r| r.get(0),
        )?;
        Ok((ms > 0).then(|| super::training::lab_text(ms)))
    }

    /// The newest sets of `span` with `slug` on the player's side, and how many there are all time.
    fn sets_with(&self, slug: &str, span: &Span) -> Result<(Vec<HistoryRow>, u32)> {
        let with_slug = format!(
            "FROM set_tags t JOIN sets s ON s.series_id = t.series_id WHERE t.kind = 'mine' AND t.value = ?1 AND {}",
            Span::has("s.series_id")
        );
        let mut stmt = self.conn.prepare(&format!(
            "SELECT s.series_id, s.started_at, s.closed_at IS NOT NULL {with_slug} AND s.started_at >= ?2 \
             ORDER BY s.started_at DESC, s.series_id LIMIT ?4"
        ))?;
        let found = stmt
            .query_map(params![slug, span.from, &span.sets, SETS_SHOWN], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, bool>(2)?)))?
            .collect::<Result<Vec<_>>>()?;
        let total: i64 = self.conn.query_row(&format!("SELECT count(*) {with_slug}"), params![slug, span.from, &span.sets], |r| r.get(0))?;
        let facts = self.facts(&found)?;
        let names = self.names_of(&facts)?;
        let rows = facts.iter().map(|s| super::history_row(s, &names, &self.roster, self.lang)).collect();
        Ok((rows, u32::try_from(total).unwrap_or(u32::MAX)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;
    use crate::testdata::*;
    use journal_core::ids::LogTime;

    const NOW: i64 = 100 * DAY;
    const LT: [&str; 2] = ["lux", "thresh"];
    const LS: [&str; 2] = ["lux", "sett"];
    const OPP: [&str; 2] = ["akali", "yasuo"];

    fn reader(tmp: &tempfile::TempDir) -> Reader {
        Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap()
    }
    fn games(series: &str, n: usize, team: [&str; 2], theirs: [&str; 2], wins: usize) -> Vec<journal_core::summary::GameRecord> {
        (0..n).map(|i| rec(&format!("{series}-{i}"), series, team, theirs, i < wins, 100)).collect()
    }
    /// Lux 3 sets (40, 10 and 2 days ago), Thresh in two of them, Sett in one, Jinx once 50 days ago.
    fn three_ranges(j: &mut Journal) {
        play_set(j, "old", NOW - 40 * DAY, &games("old", 3, LT, OPP, 2), true);
        play_set(j, "mid", NOW - 10 * DAY, &games("mid", 2, LS, ["ekko", "vi"], 0), true);
        play_set(j, "new", NOW - 2 * DAY, &games("new", 1, LT, ["ekko", "akali"], 1), true);
        play_set(j, "jinx", NOW - 50 * DAY, &games("jinx", 1, ["jinx", "blitzcrank"], OPP, 1), true);
    }

    #[test]
    fn jug_lab_the_second_character_of_a_juggernaut_team_has_no_lab_time() {
        let (tmp, mut j) = fresh();
        lab(&mut j, "l1", Some("warwick"), Some("sett"), Some("juggernaut"), NOW - DAY, 30 * 60_000);
        lab(&mut j, "l2", Some("warwick"), Some("sett"), Some("2x-assist"), NOW - 2 * DAY, 20 * 60_000);
        let r = reader(&tmp);
        assert_eq!([r.character_lab("warwick", 0).unwrap(), r.character_lab("sett", 0).unwrap()], [Some("50m".into()), Some("20m".into())]);
    }

    #[test]
    fn a_character_has_lab_time_in_range() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        let min = 60_000;
        lab(&mut j, "l1", Some("lux"), Some("thresh"), None, NOW - DAY, 30 * min);
        lab(&mut j, "l2", Some("yasuo"), Some("lux"), None, NOW - 20 * DAY, 20 * min);
        lab(&mut j, "l3", Some("sett"), None, None, NOW - 3 * DAY, 5 * min);
        let r = reader(&tmp);
        let lab_of = |slug: &str, range: Range| r.character_detail(slug, range, LogTime(NOW), None).unwrap().unwrap().lab;
        assert_eq!(lab_of("lux", Range::Days7).as_deref(), Some("30m"));
        assert_eq!(lab_of("lux", Range::Days30).as_deref(), Some("50m"));
        assert_eq!(lab_of("lux", Range::All).as_deref(), Some("50m"));
        assert_eq!(lab_of("yasuo", Range::Days7), None, "not labbed in the last 7 days");
        assert_eq!(lab_of("yasuo", Range::All).as_deref(), Some("20m"));
        assert_eq!(lab_of("sett", Range::All).as_deref(), Some("5m"));
        assert_eq!(lab_of("jinx", Range::All), None, "never labbed");
    }

    #[test]
    fn the_roster_lists_every_character_played_first() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        let view = reader(&tmp).characters(CharSort::Games, None).unwrap();
        assert_eq!(view.roster.len(), 18);
        let slugs: Vec<&str> = view.roster.iter().map(|e| e.face.slug.as_str()).collect();
        assert_eq!(&slugs[..5], ["lux", "thresh", "sett", "blitzcrank", "jinx"]);
        assert!(view.roster[..5].iter().all(|e| e.played));
        let rest: Vec<&str> = view.roster[5..].iter().map(|e| e.face.name.as_str()).collect();
        let mut sorted = rest.clone();
        sorted.sort_unstable();
        assert_eq!(rest, sorted, "the unplayed ones by name");
        assert!(view.roster[5..].iter().all(|e| !e.played && e.badge.is_none()));
    }

    #[test]
    fn each_sort_badges_its_value() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        let r = reader(&tmp);
        let first = |sort| {
            let v = r.characters(sort, None).unwrap();
            (v.roster[0].face.slug.clone(), v.roster[0].badge.clone())
        };
        assert_eq!(first(CharSort::Games), ("lux".into(), Some("6".into())));
        assert_eq!(first(CharSort::Sets), ("lux".into(), Some("3".into())));
        assert_eq!(first(CharSort::Time), ("lux".into(), Some("6m".into())));
        let recent = r.characters(CharSort::Recent, None).unwrap();
        let order: Vec<&str> = recent.roster.iter().take(5).map(|e| e.face.slug.as_str()).collect();
        assert_eq!(order, ["lux", "thresh", "sett", "blitzcrank", "jinx"], "newest first; ties by name");
        assert!(recent.roster.iter().all(|e| e.badge.is_none()));
    }

    #[test]
    fn the_winrate_sort_puts_small_samples_last() {
        let (tmp, mut j) = fresh();
        // Thresh: 20 games at 40%; Jinx: 4 games at 100%.
        play_set(&mut j, "a", NOW - DAY, &games("a", 20, ["thresh", "braum"], OPP, 8), true);
        play_set(&mut j, "b", NOW - DAY + 3_600_000, &games("b", 4, ["jinx", "ahri"], OPP, 4), true);
        let v = reader(&tmp).characters(CharSort::Winrate, None).unwrap();
        let order: Vec<(&str, Option<&str>)> =
            v.roster.iter().take(4).map(|e| (e.face.slug.as_str(), e.badge.as_deref())).collect();
        assert_eq!(order, [("braum", Some("40%")), ("thresh", Some("40%")), ("ahri", Some("100%")), ("jinx", Some("100%"))]);
    }

    #[test]
    fn the_detail_counts_the_range() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        let r = reader(&tmp);
        let d = |range| r.character_detail("lux", range, LogTime(NOW), None).unwrap().unwrap();
        let (d7, d30, all) = (d(Range::Days7), d(Range::Days30), d(Range::All));
        assert_eq!((d7.sets.as_str(), d7.games.as_str()), ("1-0", "1-0"));
        assert_eq!((d30.sets.as_str(), d30.games.as_str()), ("1-1", "1-2"));
        assert_eq!((all.sets.as_str(), all.games.as_str()), ("2-1", "3-3"));
        assert_eq!((d7.sets_total, d30.sets_total, all.sets_total), (3, 3, 3), "the button counts what History opens");
        assert_eq!((d7.sets_rows.len(), d30.sets_rows.len(), all.sets_rows.len()), (1, 2, 3));
        assert_eq!(all.sets_rows[0].series_id, "new");
        let partners = |d: &CharacterDetail| d.played_with.iter().map(|p| p.face.slug.clone()).collect::<Vec<_>>();
        assert_eq!(partners(&d7), ["thresh"]);
        assert_eq!(partners(&d30), ["sett", "thresh"]);
        assert_eq!(partners(&all), ["thresh", "sett"]);
        let against = |d: &CharacterDetail| d.against.iter().map(|v| v.face.slug.clone()).collect::<Vec<_>>();
        assert_eq!(against(&d7), ["akali", "ekko"]);
        assert_eq!(against(&all), ["akali", "ekko", "yasuo", "vi"]);
        assert_eq!(d7.share, "Played in 1 of your 1 games");
        assert_eq!(all.share, "Played in 6 of your 7 games");
        assert!(!d7.empty && d7.sets_pct.as_deref() == Some("100%"));
    }

    #[test]
    fn all_time_agrees_with_the_rows() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        play_set(&mut j, "duo", NOW - 3 * DAY, &[duo("duo-0", "duo", "lux", false)], true);
        let r = reader(&tmp);
        for entry in r.characters(CharSort::Games, None).unwrap().roster.iter().filter(|e| e.played) {
            let slug = &entry.face.slug;
            let kept = r.character_detail(slug, Range::All, LogTime(NOW), None).unwrap().unwrap();
            let rows = r.detail_from_rows(slug, &r.span(i64::MIN, None).unwrap()).unwrap();
            assert_eq!(kept, rows, "{slug}");
        }
    }

    #[test]
    fn lbl_hidden_an_unnamed_key_is_absent_from_characters() {
        let (tmp, mut j) = fresh();
        let mut g = rec("a-0", "a", ["akali", "lux"], ["ekko", "vi"], true, 100);
        g.me.champs[0].special = vec![("kunaihits".into(), 4), ("madeupkey".into(), 9)];
        play_set(&mut j, "a", NOW - DAY, &[g], true);
        let r = reader(&tmp);
        for range in [Range::All, Range::Days7] {
            let d = r.character_detail("akali", range, LogTime(NOW), None).unwrap().unwrap();
            let rows: Vec<(&str, &str)> = d.per_game.iter().map(|s| (s.label.as_str(), s.value.as_str())).collect();
            assert_eq!(rows[1].0, "Hits", "{range:?}");
            assert_eq!(rows[6..], [("Kunai hits", "4.0")], "{range:?}");
        }
    }

    /// BLK-avg: Blocks is a per-game average after Throws, from the kept totals (All time) and from the game rows (7 days).
    #[test]
    fn blk_avg_blocks_average_follows_throws_in_every_range() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        j.connection().execute("UPDATE game_champs SET blocked = 9 WHERE series_id = 'new' AND champ = 'thresh'", []).unwrap();
        let r = reader(&tmp);
        let blocks = |range: Range| {
            let d = r.character_detail("thresh", range, LogTime(NOW), None).unwrap().unwrap();
            let at = d.per_game.iter().position(|s| s.label == "Blocks").expect("a Blocks stat");
            assert_eq!(d.per_game[at - 1].label, "Throws");
            d.per_game[at].value.clone()
        };
        assert_eq!(blocks(Range::All), "3.0", "kept totals: 3 a game");
        assert_eq!(blocks(Range::Days7), "9.0", "game rows of the last 7 days");
    }

    #[test]
    fn per_game_lists_the_fixed_stats_then_specials() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        let d = reader(&tmp).character_detail("thresh", Range::All, LogTime(NOW), None).unwrap().unwrap();
        let labels: Vec<&str> = d.per_game.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["Damage", "Hits", "Punishes", "Throws", "Blocks", "Dyn. saves", "Hooks landed"]);
        let values: Vec<&str> = d.per_game.iter().map(|s| s.value.as_str()).collect();
        assert_eq!(values, ["1.0k", "10", "2.0", "1.0", "3.0", "1.0", "3.0"]);
        assert_eq!(d.on_point, "4m");
        assert_eq!(d.best_combo, "8+");
    }

    #[test]
    fn against_is_most_faced_first_and_partners_carry_their_fuse() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        let d = reader(&tmp).character_detail("lux", Range::All, LogTime(NOW), None).unwrap().unwrap();
        let against: Vec<(&str, &str, &str, Option<&str>)> = d
            .against
            .iter()
            .map(|v| (v.face.slug.as_str(), v.games.as_str(), v.record.as_str(), v.pct.as_deref()))
            .collect();
        assert_eq!(against[0], ("akali", "4", "3-1", Some("75%")));
        assert_eq!((d.against[0].win, d.played_with[0].win), (Some(75), Some(75)));
        assert!(d.sets_win.is_some() && d.games_win.is_some());
        assert_eq!(d.sets_pct, d.sets_win.map(|s| format!("{s}%")));
        assert_eq!(d.games_pct, d.games_win.map(|s| format!("{s}%")));
        let thresh = &d.played_with[0];
        assert_eq!((thresh.face.slug.as_str(), thresh.fuse.as_deref(), thresh.games.as_str()), ("thresh", Some("2X Assist"), "4"));
        assert_eq!((thresh.record.as_str(), thresh.pct.as_deref()), ("3-1", Some("75%")));
    }

    #[test]
    fn a_character_with_no_games_in_range() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        let r = reader(&tmp);
        let jinx = r.character_detail("jinx", Range::Days30, LogTime(NOW), None).unwrap().unwrap();
        assert!(jinx.empty);
        assert_eq!((jinx.sets.as_str(), jinx.games.as_str()), ("0-0", "0-0"));
        assert_eq!((jinx.sets_pct.clone(), jinx.games_pct.clone()), (None, None));
        assert_eq!((jinx.sets_win, jinx.games_win), (None, None));
        assert!(jinx.played_with.is_empty() && jinx.against.is_empty() && jinx.sets_rows.is_empty());
        assert_eq!((jinx.on_point.as_str(), jinx.best_combo.as_str()), ("0m", "0"));
        assert_eq!(jinx.sets_total, 1, "the button still opens Jinx's one set, from 50 days ago");
        assert!(jinx.per_game.iter().all(|s| s.value == "0"), "{:?}", jinx.per_game);
        let teemo = r.character_detail("teemo", Range::All, LogTime(NOW), None).unwrap().unwrap();
        assert!(teemo.empty);
        assert_eq!(teemo.share, "Played in none of your 7 games");
        assert!(r.character_detail("nobody", Range::All, LogTime(NOW), None).unwrap().is_none());
        let (tmp2, _j2) = fresh();
        let empty = reader(&tmp2);
        assert!(empty.characters(CharSort::Games, None).unwrap().roster.iter().all(|e| !e.played));
        assert_eq!(empty.character_detail("lux", Range::All, LogTime(NOW), None).unwrap().unwrap().share, "No games recorded yet");
    }

    #[test]
    fn two_unknown_characters_keep_their_own_keys() {
        use journal_core::ids::Guid;
        use journal_core::roster::Named;
        let (tmp, mut j) = fresh();
        let unknown = |n: &str| Named::Unknown(Guid::parse(&n.repeat(16)).unwrap());
        let mut a = rec("a-0", "a", LT, OPP, true, 100);
        a.me.champs[1].champ = unknown("ab");
        let mut b = rec("b-0", "b", LT, OPP, false, 100);
        b.me.champs[1].champ = unknown("cd");
        play_set(&mut j, "a", NOW - DAY, &[a], true);
        play_set(&mut j, "b", NOW - DAY + 3_600_000, &[b], true);
        let r = reader(&tmp);
        let roster = r.characters(CharSort::Games, None).unwrap().roster;
        let mut keys: Vec<&str> = roster.iter().map(|e| e.key.as_str()).collect();
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), n, "every roster entry has its own key");
        let unknowns: Vec<&RosterEntry> = roster.iter().filter(|e| e.key.starts_with("id:")).collect();
        assert_eq!(unknowns.len(), 2);
        for e in &unknowns {
            assert_eq!(e.face.slug, "unknown");
            let d = r.character_detail(&e.key, Range::All, LogTime(NOW), None).unwrap();
            assert!(d.is_some_and(|d| d.key == e.key && !d.empty), "{} opens", e.key);
        }
        let lux = r.character_detail("lux", Range::All, LogTime(NOW), None).unwrap().unwrap();
        let partners: Vec<&str> = lux.played_with.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(partners.len(), 2);
        assert_ne!(partners[0], partners[1]);
        let rows = r
            .history_page(None, 50, LogTime(NOW), &crate::views::HistoryFilter { character: Some(unknowns[0].key.clone()), mine: true, ..Default::default() })
            .unwrap()
            .rows;
        assert_eq!(rows.len(), 1, "History finds the sets of an unknown character by its key");
    }

    #[test]
    fn the_sets_button_counts_what_history_opens() {
        let (tmp, mut j) = fresh();
        three_ranges(&mut j);
        let r = reader(&tmp);
        let filter = crate::views::HistoryFilter { character: Some("lux".into()), mine: true, ..Default::default() };
        let opened = r.history_page(None, 50, LogTime(NOW), &filter).unwrap().rows.len() as u32;
        for range in [Range::Days7, Range::Days30, Range::All] {
            assert_eq!(r.character_detail("lux", range, LogTime(NOW), None).unwrap().unwrap().sets_total, opened);
        }
    }

    #[test]
    fn trn_chars_a_mode_counts_as_a_journal_of_its_sets_alone() {
        let (tmp, _j) = every_mode(None);
        let r = reader(&tmp);
        for mode in EVERY_MODE {
            let (lone_tmp, _lone) = every_mode(Some(mode));
            let lone = reader(&lone_tmp);
            for sort in [CharSort::Games, CharSort::Sets, CharSort::Winrate, CharSort::Time, CharSort::Recent] {
                assert_eq!(r.characters(sort, Some(mode)).unwrap(), lone.characters(sort, None).unwrap(), "{mode} {sort:?}");
            }
            for slug in ["lux", "thresh", "sett", "ahri", "vi", "teemo"] {
                for range in [Range::Days7, Range::Days30, Range::All] {
                    let of_mode = r.character_detail(slug, range, LogTime(NOW), Some(mode)).unwrap().unwrap();
                    let mut alone = lone.character_detail(slug, range, LogTime(NOW), None).unwrap().unwrap();
                    alone.share.clone_from(&of_mode.share);
                    assert_eq!(of_mode, alone, "{mode} {slug} {range:?}");
                }
            }
        }
    }

    #[test]
    fn trn_chars_the_small_line_names_the_mode() {
        let (tmp, _j) = every_mode(None);
        let mut r = reader(&tmp);
        let mut share = |lang, slug: &str, range, mode: &str| {
            r.use_lang(lang);
            r.character_detail(slug, range, LogTime(NOW), Some(mode)).unwrap().unwrap().share
        };
        assert_eq!(share(Lang::En, "thresh", Range::All, "tournament"), "Played in 3 of your 7 tournament games");
        assert_eq!(share(Lang::Es, "thresh", Range::All, "tournament"), "Jugado en 3 de tus 7 partidas de torneo");
        assert_eq!(share(Lang::En, "lux", Range::All, "series:open"), "Played in 4 of your 4 games at OPEN");
        assert_eq!(share(Lang::Es, "lux", Range::All, "series:open"), "Jugado en 4 de tus 4 partidas en OPEN");
        assert_eq!(share(Lang::En, "ahri", Range::All, "casual"), "Played in 5 of your 10 casual games");
        assert_eq!(share(Lang::Es, "ahri", Range::All, "casual"), "Jugado en 5 de tus 10 partidas casuales");
        assert_eq!(share(Lang::En, "ahri", Range::All, "private"), "Played in none of your 9 private games");
        assert_eq!(share(Lang::Es, "ahri", Range::All, "private"), "Jugado en ninguna de tus 9 partidas privadas");
        assert_eq!(share(Lang::En, "lux", Range::Days7, "private"), "No games recorded yet");
    }

    #[test]
    fn share_reads_like_the_mockup() {
        assert_eq!(share(1_084, 1_204, Lang::En), "Played in 1,084 of your 1,204 games");
    }

    #[test]
    fn sorts_and_ranges_read_the_ui_words() {
        for (word, sort) in [("games", CharSort::Games), ("sets", CharSort::Sets), ("winrate", CharSort::Winrate), ("time", CharSort::Time), ("recent", CharSort::Recent)] {
            assert_eq!(serde_json::from_str::<CharSort>(&format!("\"{word}\"")).unwrap(), sort);
        }
        for (word, range) in [("7d", Range::Days7), ("30d", Range::Days30), ("all", Range::All)] {
            assert_eq!(serde_json::from_str::<Range>(&format!("\"{word}\"")).unwrap(), range);
        }
    }
}
