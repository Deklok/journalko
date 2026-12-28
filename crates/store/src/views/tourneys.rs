//! Tournaments: the player's record in each series, and a card for each bracket with where they finished and whom they
//! played. A tournament is told by its number, or by its name while its marks have none.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use journal_core::ids::LogTime;
use journal_core::tourney::is_side;
use serde::{Deserialize, Serialize};

use super::build::name_of;
use super::read::Reader;
use super::{Face, Outcome, SetTotal};
use crate::db::params;
use crate::journal::TourneyRow;
use crate::marks::OPEN_FOR;
use crate::Result;

/// A series with fewer sets won or lost comes last by win rate.
const RATED_SETS: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TourneySort {
    Recent,
    Sets,
    Winrate,
}

/// Which of a series' brackets a page is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bracket {
    Main,
    Side,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TournamentsView {
    pub rebuilding: bool,
    /// All of them together; `None` when there are none.
    pub all: Option<SeriesEntry>,
    pub series: Vec<SeriesEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesEntry {
    /// `None`, as the name: all of them.
    pub key: Option<String>,
    pub name: Option<String>,
    /// The newest edition's that has one.
    pub icon: Option<String>,
    pub tournaments: usize,
    pub last_at_ms: i64,
    pub total: SetTotal,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TournamentDetail {
    pub rebuilding: bool,
    /// `None`, as the name: all the series.
    pub key: Option<String>,
    pub name: Option<String>,
    pub icon: Option<String>,
    /// The player's team in the most sets here.
    pub faces: Vec<Face>,
    pub total: SetTotal,
    /// Only where main and side brackets were played.
    pub split: Option<Split>,
    /// The best finished place; a side bracket's only on its own page.
    pub best: Option<i64>,
    /// The newest first.
    pub cards: Vec<BracketCard>,
}

/// Of the whole series, whichever part the page is of.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Split {
    pub all: SetTotal,
    pub main: SetTotal,
    pub side: SetTotal,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BracketCard {
    pub id: String,
    pub series_key: String,
    pub series: String,
    pub tourney: String,
    pub side: bool,
    pub label: Option<CardLabel>,
    /// When its last set began.
    pub at_ms: i64,
    pub icon: Option<String>,
    pub placement: Option<i64>,
    pub entrants: Option<i64>,
    /// The placement is not only the one so far.
    pub finished: bool,
    pub total: SetTotal,
    /// The first played first.
    pub sets: Vec<BracketTile>,
}

/// What tells a card from the others of its tournament.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CardLabel {
    Side,
    Main,
    Event { name: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BracketTile {
    pub series_id: String,
    /// Two of a duo; none while no game of the set has its stats.
    pub names: Vec<String>,
    /// Theirs, in the set's last game.
    pub faces: Vec<Face>,
    /// `None` when no game is scored.
    pub score: Option<(u32, u32)>,
    pub outcome: Outcome,
    /// As start.gg calls them, in the order they were played: a grand final and its reset are one set.
    pub rounds: Vec<String>,
}

impl TournamentsView {
    pub fn rebuilding() -> TournamentsView {
        TournamentsView { rebuilding: true, all: None, series: Vec::new() }
    }
}

impl TournamentDetail {
    pub fn rebuilding() -> TournamentDetail {
        TournamentDetail { rebuilding: true, ..TournamentDetail::default() }
    }
}

/// A mark and the set it is on.
struct Mark {
    row: TourneyRow,
    set: String,
    started_at: i64,
    closed: bool,
    wins: u32,
    losses: u32,
    team: Option<String>,
}

impl Mark {
    fn is_side(&self) -> bool {
        is_side(self.row.event.as_deref())
    }

    fn outcome(&self) -> Outcome {
        Outcome::of(self.closed, self.wins, self.losses)
    }
}

/// Whom a set was against, as its last game says.
#[derive(Default)]
struct Rivals {
    game: String,
    ids: Vec<String>,
    team: Option<String>,
}

/// Each set once, also one that was in two brackets.
fn once<'a>(marks: &[&'a Mark]) -> Vec<&'a Mark> {
    let mut seen = HashSet::new();
    marks.iter().copied().filter(|mark| seen.insert(mark.set.as_str())).collect()
}

fn total(marks: &[&Mark]) -> SetTotal {
    let mut total = SetTotal::default();
    for mark in once(marks) {
        total.sets += 1;
        total.won += u32::from(mark.outcome() == Outcome::Win);
        total.lost += u32::from(mark.outcome() == Outcome::Loss);
        total.games_won += mark.wins;
        total.games_lost += mark.losses;
    }
    total
}

fn newest_icon(marks: &[&Mark]) -> Option<String> {
    marks.iter().rev().find_map(|mark| mark.row.icon.clone())
}

fn entry(key: Option<&str>, name: Option<String>, marks: &[&Mark]) -> Option<SeriesEntry> {
    Some(SeriesEntry {
        key: key.map(str::to_string),
        name,
        icon: newest_icon(marks),
        tournaments: marks.iter().map(|mark| mark.row.tournament()).collect::<HashSet<_>>().len(),
        last_at_ms: marks.last()?.started_at,
        total: total(marks),
    })
}

/// Those with too few sets last, then the best rate first.
fn by_rate(a: &SetTotal, b: &SetTotal) -> Ordering {
    let decided = |total: &SetTotal| total.won + total.lost;
    let rate = |total: &SetTotal| f64::from(total.won) / f64::from(decided(total).max(1));
    (decided(a) < RATED_SETS).cmp(&(decided(b) < RATED_SETS)).then(rate(b).total_cmp(&rate(a)))
}

/// The team in the most sets; the newest set's in a tie.
fn most_used(marks: &[&Mark]) -> Option<String> {
    let mut used: HashMap<&str, (u32, usize)> = HashMap::new();
    for (place, mark) in once(marks).into_iter().enumerate() {
        if let Some(team) = &mark.team {
            let team = used.entry(team).or_default();
            *team = (team.0 + 1, place);
        }
    }
    used.into_iter().max_by_key(|(_, used)| *used).map(|(team, _)| team.to_string())
}

/// `tournament`: every mark of the card's.
fn label(card: &Mark, tournament: &[&Mark]) -> Option<CardLabel> {
    if card.is_side() {
        return Some(CardLabel::Side);
    }
    let (side, main): (Vec<&Mark>, Vec<&Mark>) = tournament.iter().partition(|mark| mark.is_side());
    let events: BTreeSet<_> = main.iter().map(|mark| mark.row.bracket()).collect();
    match &card.row.event {
        Some(name) if events.len() > 1 => Some(CardLabel::Event { name: name.clone() }),
        _ => (!side.is_empty()).then_some(CardLabel::Main),
    }
}

impl Reader {
    /// The marks of the account's sets, the first played first.
    fn tourney_marks(&self) -> Result<Vec<Mark>> {
        let sql = format!(
            "SELECT m.bracket_set, '[]', {}, s.series_id, s.started_at, s.closed_at IS NOT NULL, s.wins, s.losses, ss.team \
             FROM set_tourney m JOIN sets s ON s.series_id = m.series_id LEFT JOIN set_summary ss ON ss.series_id = m.series_id \
             ORDER BY s.started_at, s.series_id, m.at, m.bracket_set",
            TourneyRow::COLUMNS
        );
        self.conn.rows(&sql, params![], |r| {
            Ok(Mark {
                row: TourneyRow::read(r)?,
                set: r.get(15)?,
                started_at: r.get(16)?,
                closed: r.get(17)?,
                wins: r.get(18)?,
                losses: r.get(19)?,
                team: r.get(20)?,
            })
        })
    }

    fn series_names(&self) -> Result<HashMap<String, String>> {
        Ok(self.series()?.into_iter().map(|series| (series.key, series.name)).collect())
    }

    pub fn tournaments(&self, sort: TourneySort) -> Result<TournamentsView> {
        let marks = self.tourney_marks()?;
        let mut names = self.series_names()?;
        let mut by_series: BTreeMap<&str, Vec<&Mark>> = BTreeMap::new();
        for mark in &marks {
            by_series.entry(&mark.row.series_key).or_default().push(mark);
        }
        let mut series: Vec<SeriesEntry> = by_series.iter().filter_map(|(key, marks)| entry(Some(key), names.remove(*key), marks)).collect();
        series.sort_by(|a, b| {
            let order = match sort {
                TourneySort::Recent => Ordering::Equal,
                TourneySort::Sets => (b.total.won + b.total.lost).cmp(&(a.total.won + a.total.lost)),
                TourneySort::Winrate => by_rate(&a.total, &b.total),
            };
            order.then(b.last_at_ms.cmp(&a.last_at_ms)).then_with(|| a.key.cmp(&b.key))
        });
        Ok(TournamentsView { rebuilding: false, all: entry(None, None, &marks.iter().collect::<Vec<_>>()), series })
    }

    /// A series' page, or that of all of them; `None` for a series this account has no set of. A `bracket` the series does not
    /// split by is none.
    pub fn tournament_detail(&self, series: Option<&str>, bracket: Option<Bracket>, now: LogTime) -> Result<Option<TournamentDetail>> {
        let all = self.tourney_marks()?;
        let names = self.series_names()?;
        let whole: Vec<&Mark> = all.iter().filter(|mark| series.is_none_or(|key| mark.row.series_key == key)).collect();
        if series.is_some() && whole.is_empty() {
            return Ok(None);
        }
        let (side, main): (Vec<&Mark>, Vec<&Mark>) = whole.iter().partition(|mark| mark.is_side());
        let is_split = !side.is_empty() && !main.is_empty();
        let split = is_split.then(|| Split { all: total(&whole), main: total(&main), side: total(&side) });
        let bracket = bracket.filter(|_| is_split);
        let shown = match bracket {
            None => &whole,
            Some(Bracket::Main) => &main,
            Some(Bracket::Side) => &side,
        };
        let mut tournaments: HashMap<_, Vec<&Mark>> = HashMap::new();
        for mark in &all {
            tournaments.entry(mark.row.tournament()).or_default().push(mark);
        }
        let mut by_bracket: BTreeMap<_, Vec<&Mark>> = BTreeMap::new();
        for mark in shown {
            by_bracket.entry(mark.row.bracket()).or_default().push(mark);
        }
        let mut tiles = self.tiles(shown)?;
        let mut cards: Vec<BracketCard> = Vec::new();
        for marks in by_bracket.values() {
            let Some(last) = marks.last() else { continue };
            // The newest report's: the place it gives is the last one asked for.
            let said = marks.iter().max_by_key(|mark| (mark.row.at, mark.row.bracket_set)).unwrap_or(last);
            let is_over = said.row.place_final == Some(true) || last.started_at < now.0 - OPEN_FOR;
            cards.push(BracketCard {
                id: match (said.row.event_id, said.row.tournament()) {
                    (Some(event), _) => format!("event {event}"),
                    (None, (Some(id), _)) => format!("tournament {id}"),
                    (None, (None, name)) => format!("tournament {name}"),
                },
                series_key: said.row.series_key.clone(),
                series: names.get(&said.row.series_key).cloned().unwrap_or_default(),
                tourney: said.row.tourney.clone(),
                side: said.is_side(),
                label: tournaments.get(&said.row.tournament()).and_then(|tournament| label(said, tournament)),
                at_ms: last.started_at,
                icon: newest_icon(marks),
                placement: said.row.placement,
                entrants: said.row.entrants,
                finished: said.row.placement.is_some() && is_over,
                total: total(marks),
                sets: tiles.of(marks),
            });
        }
        cards.sort_by(|a, b| b.at_ms.cmp(&a.at_ms).then_with(|| a.id.cmp(&b.id)));
        let counts = |card: &&BracketCard| card.finished && (bracket == Some(Bracket::Side) || !card.side);
        Ok(Some(TournamentDetail {
            rebuilding: false,
            key: series.map(str::to_string),
            name: series.and_then(|key| names.get(key).cloned()),
            icon: newest_icon(&whole),
            faces: most_used(shown).map(|team| self.team_faces(&team)).unwrap_or_default(),
            total: total(shown),
            split,
            best: cards.iter().filter(counts).filter_map(|card| card.placement).min(),
            cards,
        }))
    }

    /// What the tiles of these sets say of the rivals.
    fn tiles(&self, marks: &[&Mark]) -> Result<Tiles<'_>> {
        let sets = serde_json::to_string(&marks.iter().map(|mark| &mark.set).collect::<BTreeSet<_>>())?;
        let sql = "SELECT series_id, game_id, puuid, their_team FROM game_opps WHERE series_id IN (SELECT value FROM json_each(?1)) \
                   ORDER BY series_id, started_at, game_id, puuid";
        let mut rivals: HashMap<String, Rivals> = HashMap::new();
        self.conn.prepare(sql)?.for_each([sets], |r| {
            let (game, id): (String, String) = (r.get(1)?, r.get(2)?);
            let last = rivals.entry(r.get(0)?).or_default();
            if last.game != game {
                *last = Rivals { game, ids: Vec::new(), team: r.get(3)? };
            }
            last.ids.push(id);
            Ok(())
        })?;
        let names = self.latest_names()?;
        let rivals = rivals.into_iter().map(|(set, last)| {
            let names = last.ids.iter().map(|id| name_of(&names, id, self.lang)).collect();
            (set, (names, last.team))
        });
        Ok(Tiles { reader: self, rivals: rivals.collect(), faces: HashMap::new() })
    }
}

struct Tiles<'r> {
    reader: &'r Reader,
    /// By set: their names, and their team.
    rivals: HashMap<String, (Vec<String>, Option<String>)>,
    faces: HashMap<String, Vec<Face>>,
}

impl Tiles<'_> {
    fn of(&mut self, marks: &[&Mark]) -> Vec<BracketTile> {
        let mut tiles: Vec<BracketTile> = Vec::new();
        for mark in marks {
            if let Some(tile) = tiles.last_mut().filter(|tile| tile.series_id == mark.set) {
                tile.rounds.push(mark.row.round.clone());
                continue;
            }
            let (names, team) = self.rivals.get(&mark.set).cloned().unwrap_or_default();
            let faces = team.map(|team| self.faces.entry(team).or_insert_with_key(|team| self.reader.team_faces(team)).clone());
            tiles.push(BracketTile {
                series_id: mark.set.clone(),
                names,
                faces: faces.unwrap_or_default(),
                score: (mark.wins + mark.losses > 0).then_some((mark.wins, mark.losses)),
                outcome: mark.outcome(),
                rounds: vec![mark.row.round.clone()],
            });
        }
        tiles
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::put_tourneys;
    use crate::journal::Journal;
    use crate::testdata::{duo, fresh, log_set, mark, play_set, private, rec, DAY};
    use crate::views::HistoryFilter;
    use tempfile::TempDir;

    const LT: [&str; 2] = ["lux", "thresh"];
    const AV: [&str; 2] = ["ahri", "vi"];
    const NOW: LogTime = LogTime(400 * DAY);

    fn over(tmp: &TempDir) -> Reader {
        Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap()
    }

    /// A private set `id` on day `day`, `w` and `l` for each game.
    fn plays(j: &mut Journal, id: &str, day: i64, mine: [&str; 2], results: &str) {
        let records = results.chars().enumerate().map(|(i, c)| rec(&format!("{id}-{i}"), id, mine, ["akali", "ekko"], c == 'w', 100));
        play_set(j, id, day * DAY, &private(records.collect()), true);
    }

    /// Bracket set `number` over the set `id` of `games` games, in event `event` of the tournament.
    fn on(number: i64, (key, tourney_id, tourney): (&str, i64, &str), (event_id, event): (i64, &str), id: &str, games: usize) -> TourneyRow {
        let games: Vec<String> = (0..games).map(|i| format!("{id}-{i}")).collect();
        let games: Vec<&str> = games.iter().map(String::as_str).collect();
        TourneyRow { tourney_id: Some(tourney_id), event_id: Some(event_id), event: Some(event.into()), ..mark(number, key, tourney, &games, number) }
    }

    fn placed(row: TourneyRow, placement: i64, entrants: i64, place_final: bool) -> TourneyRow {
        TourneyRow { placement: Some(placement), entrants: Some(entrants), place_final: Some(place_final), ..row }
    }

    fn put(j: &mut Journal, marks: &[TourneyRow]) {
        assert_eq!(put_tourneys(j, marks).unwrap(), Vec::<i64>::new());
    }

    const MAIN: (i64, &str) = (1, "2XKO");
    const SIDE: (i64, &str) = (3, "REDEMPTION bracket");
    const CUP: (&str, i64, &str) = ("cup", 59, "Cup #59");

    /// One tournament, 0-2 in its main bracket (33rd of 58) and then 3-1 in its side one (2nd of 8).
    fn cup_night() -> (TempDir, Journal, Vec<TourneyRow>) {
        let (tmp, mut j) = fresh();
        for (id, day, mine, results) in
            [("m1", 380, LT, "ll"), ("m2", 381, LT, "wll"), ("s1", 382, AV, "ww"), ("s2", 383, AV, "wlw"), ("s3", 384, AV, "ww"), ("s4", 385, LT, "ll")]
        {
            plays(&mut j, id, day, mine, results);
        }
        let main = |n, id, games| placed(on(n, CUP, MAIN, id, games), 33, 58, true);
        let side = |n, id, games| placed(on(n, CUP, SIDE, id, games), 2, 8, true);
        let marks = vec![main(1, "m1", 2), main(2, "m2", 3), side(3, "s1", 2), side(4, "s2", 3), side(5, "s3", 2), side(6, "s4", 2)];
        put(&mut j, &marks);
        (tmp, j, marks)
    }

    fn detail(r: &Reader, series: Option<&str>, bracket: Option<Bracket>) -> TournamentDetail {
        r.tournament_detail(series, bracket, NOW).unwrap().unwrap()
    }

    fn record(total: SetTotal) -> (u32, u32, u32) {
        (total.sets, total.won, total.lost)
    }

    #[test]
    fn tour_split_a_series_with_both_kinds_is_split_and_a_part_changes_the_whole_page() {
        let (tmp, _j, _) = cup_night();
        let r = over(&tmp);
        let all = detail(&r, Some("cup"), None);
        let split = all.split.clone().expect("TOUR-split: not split");
        assert_eq!([split.all, split.main, split.side].map(record), [(6, 3, 3), (2, 0, 2), (4, 3, 1)], "TOUR-split: a part's record");
        assert_eq!((record(all.total), all.best, all.cards.len()), ((6, 3, 3), Some(33), 2), "TOUR-split: the whole");
        let labels: Vec<_> = all.cards.iter().map(|card| (card.label.clone(), card.side, card.placement, card.entrants, record(card.total))).collect();
        assert_eq!(labels, [(Some(CardLabel::Side), true, Some(2), Some(8), (4, 3, 1)), (Some(CardLabel::Main), false, Some(33), Some(58), (2, 0, 2))]);
        let list = r.tournaments(TourneySort::Recent).unwrap();
        assert_eq!(list.series[0].tournaments, 1, "TOUR-split: two brackets are not two tournaments");

        let side = detail(&r, Some("cup"), Some(Bracket::Side));
        assert_eq!((record(side.total), side.best, side.cards.len(), &side.split), ((4, 3, 1), Some(2), 1, &all.split), "TOUR-best: the side bracket's own");
        assert_eq!(side.cards[0].label, Some(CardLabel::Side), "TOUR-split: the label is looked up over the whole tournament");
        assert_eq!(side.faces.iter().map(|face| face.slug.as_str()).collect::<Vec<_>>(), AV, "TOUR-page: the team most used in this part");
        let main = detail(&r, Some("cup"), Some(Bracket::Main));
        assert_eq!((record(main.total), main.best, main.cards[0].label.clone()), ((2, 0, 2), Some(33), Some(CardLabel::Main)));
    }

    #[test]
    fn tour_best_counts_main_brackets_and_only_finished_ones() {
        let (tmp, mut j, marks) = cup_night();
        let best = |series, bracket| detail(&over(&tmp), series, bracket).best;
        assert_eq!([best(Some("cup"), None), best(None, None)], [Some(33), Some(33)], "TOUR-best: a side bracket's place counted");
        // The side bracket alone: nothing to split by, and no best result.
        put(&mut j, &marks[2..]);
        assert_eq!([best(Some("cup"), None), best(Some("cup"), Some(Bracket::Side))], [None, None], "TOUR-best: only side brackets");
        // Another main one, better and still played.
        plays(&mut j, "new", 399, LT, "ww");
        let other = on(7, ("cup", 60, "Cup #60"), (9, "2XKO"), "new", 2);
        let mut with = |mark: TourneyRow| {
            put(&mut j, &[&marks[..], &[mark]].concat());
            let page = detail(&over(&tmp), Some("cup"), None);
            (page.best, page.cards[0].finished, page.cards[0].placement)
        };
        assert_eq!(with(placed(other.clone(), 5, 16, false)), (Some(33), false, Some(5)), "TOUR-best: one that isn't final counted");
        assert_eq!(with(placed(other.clone(), 5, 16, true)), (Some(5), true, Some(5)));
        assert_eq!(with(TourneyRow { place_final: Some(true), ..other }), (Some(33), false, None), "TOUR-card: over with no placement");
    }

    #[test]
    fn tour_again_a_placement_counts_as_final_fourteen_days_after_the_last_set() {
        let (tmp, mut j) = fresh();
        plays(&mut j, "a", 380, LT, "ww");
        put(&mut j, &[placed(on(1, CUP, MAIN, "a", 2), 9, 58, false)]);
        let finished = |days: i64| over(&tmp).tournament_detail(Some("cup"), None, LogTime((380 + days) * DAY + 1)).unwrap().unwrap().cards[0].finished;
        assert_eq!([finished(13), finished(14)], [false, true], "TOUR-again: a placement so far that nobody asks for any more");
    }

    #[test]
    fn tour_card_what_tells_one_from_another() {
        let (tmp, mut j) = fresh();
        for (i, id) in (0..).zip(["a", "b", "c", "d", "e"]) {
            plays(&mut j, id, 380 + i, LT, "ww");
        }
        play_set(&mut j, "f", 390 * DAY, &private(vec![duo("f-0", "f", "lux", true)]), true);
        j.put_name("opp1", "Bo#LAN", LogTime(1)).unwrap();
        j.put_name("opp2", "Cy#LAN", LogTime(1)).unwrap();
        let (gods, one, two) = (("gods", 20, "Gods"), ("cup", 30, "Weekly"), ("cup", 31, "Weekly"));
        let round = |row: TourneyRow, round: &str| TourneyRow { round: round.into(), ..row };
        let marks = [
            on(1, gods, (11, "Oct 9"), "a", 2),
            on(2, gods, (12, "Oct 10"), "b", 2),
            // One name, two tournaments, and one of them lost its number.
            on(3, one, (13, "2XKO"), "c", 2),
            on(4, two, (14, "2XKO"), "d", 2),
            TourneyRow { event_id: None, event: None, tourney_id: None, ..on(5, ("old", 0, "Old #1"), (0, ""), "e", 2) },
            // A grand final and its reset are one set, reported twice.
            round(on(6, ("duo", 40, "Duo"), (15, "2XKO"), "f", 1), "Grand Final"),
            round(on(7, ("duo", 40, "Duo"), (15, "2XKO"), "f", 1), "Grand Final Reset"),
        ];
        put(&mut j, &marks);
        let r = over(&tmp);
        let page = detail(&r, None, None);
        let cards: Vec<_> = page.cards.iter().map(|card| (card.id.as_str(), card.tourney.as_str(), card.label.clone())).collect();
        let event = |name: &str| Some(CardLabel::Event { name: name.into() });
        let expected = [
            ("event 15", "Duo", None),
            ("tournament Old #1", "Old #1", None),
            ("event 14", "Weekly", None),
            ("event 13", "Weekly", None),
            ("event 12", "Gods", event("Oct 10")),
            ("event 11", "Gods", event("Oct 9")),
        ];
        assert_eq!(cards, expected, "TOUR-card: a card per event, the newest first");
        assert_eq!(r.tournaments(TourneySort::Recent).unwrap().all.unwrap().tournaments, 5, "TOUR-card: two tournaments of one name are two");
        let tiles = &page.cards[0].sets;
        assert_eq!(tiles.len(), 1, "TOUR-card: the final and its reset are one tile");
        assert_eq!((&tiles[0].names[..], &tiles[0].rounds[..]), (&["Bo".to_string(), "Cy".into()][..], &["Grand Final".to_string(), "Grand Final Reset".into()][..]));
        assert_eq!((tiles[0].score, tiles[0].outcome, tiles[0].faces.len()), (Some((1, 0)), Outcome::Win, 2));
    }

    #[test]
    fn tour_page_a_set_of_two_tournaments_counts_once_and_the_totals_are_historys() {
        let (tmp, mut j, mut marks) = cup_night();
        plays(&mut j, "open", 390, LT, "wl");
        let open = ("open", 7, "Open #7");
        marks.push(on(8, open, (20, "2XKO"), "m2", 3));
        marks.push(on(9, open, (20, "2XKO"), "open", 2));
        put(&mut j, &marks);
        let r = over(&tmp);
        let page = detail(&r, None, None);
        assert_eq!((page.total.sets, page.cards.iter().map(|card| card.sets.len()).sum::<usize>()), (7, 8), "TOUR-page: once in the total and on both cards");
        assert_eq!(page.split.as_ref().map(|split| split.main.sets), Some(3), "TOUR-page: twice in a part");
        assert_eq!(r.tournaments(TourneySort::Recent).unwrap().all.map(|all| all.total), Some(page.total));
        for (series, mode) in [(None, "tournament"), (Some("cup"), "series:cup"), (Some("open"), "series:open")] {
            let filter = HistoryFilter { lobby: Some(mode.into()), ..HistoryFilter::default() };
            let history = r.history_page(None, 50, NOW, &filter).unwrap().total;
            assert_eq!(Some(detail(&r, series, None).total), history, "TOUR-page: {mode} is not what the box in History says");
        }
        assert_eq!(record(detail(&r, Some("open"), None).total), (2, 0, 1), "TOUR-page: a tied set is neither won nor lost");
        assert_eq!(r.tournament_detail(Some("nobody's"), None, NOW).unwrap(), None);
    }

    #[test]
    fn tour_list_each_sort_and_the_newest_icon() {
        let (tmp, mut j) = fresh();
        // Won and lost: often 3-3, lucky 2-0, good 4-1.
        let mut marks = Vec::new();
        for (series, first_day, results) in [("often", 380, "wwwlll"), ("lucky", 300, "ww"), ("good", 350, "wwwwl")] {
            for (i, result) in (0..).zip(results.chars()) {
                let (id, number) = (format!("{series}{i}"), first_day + i);
                plays(&mut j, &id, number, LT, if result == 'w' { "ww" } else { "ll" });
                let edition = format!("{series} #{i}");
                let icon = (i < 2).then(|| format!("https://images.start.gg/{series}{i}.png"));
                marks.push(TourneyRow { icon, ..on(number, (series, number, &edition), (number, "2XKO"), &id, 2) });
            }
        }
        put(&mut j, &marks);
        let r = over(&tmp);
        let keys = |sort| r.tournaments(sort).unwrap().series.into_iter().map(|entry| entry.key.unwrap()).collect::<Vec<_>>();
        assert_eq!(keys(TourneySort::Recent), ["often", "good", "lucky"]);
        assert_eq!(keys(TourneySort::Sets), ["often", "good", "lucky"]);
        assert_eq!(keys(TourneySort::Winrate), ["good", "often", "lucky"], "TOUR-list: two lucky sets top the list");
        let list = r.tournaments(TourneySort::Recent).unwrap();
        let first = &list.series[0];
        assert_eq!((first.icon.as_deref(), first.tournaments, first.last_at_ms), (Some("https://images.start.gg/often1.png"), 6, 385 * DAY), "TOUR-list: the newest edition's icon that has one");
        assert_eq!(first.name.as_deref(), Some("OFTEN"));
        let all = list.all.unwrap();
        assert_eq!((all.key, all.name, all.tournaments, record(all.total)), (None, None, 13, (13, 9, 4)));
    }

    #[test]
    fn tour_tab_each_account_sees_its_own_and_one_with_none_an_empty_page() {
        let (tmp, _j, _) = cup_night();
        let sql = "UPDATE sets SET account = 'bo'; UPDATE games SET account = 'bo'; UPDATE set_summary SET account = 'bo';
                   UPDATE sets SET account = 'ana' WHERE series_id = 'm1'; UPDATE games SET account = 'ana' WHERE series_id = 'm1'";
        rusqlite::Connection::open(tmp.path().join("journal.db")).unwrap().execute_batch(sql).unwrap();
        let sets = |account: &str| {
            let r = over(&tmp);
            r.use_account(account).unwrap();
            (r.tournaments(TourneySort::Recent).unwrap().all.map_or(0, |all| all.total.sets), detail(&r, None, None).total.sets)
        };
        assert_eq!([sets("ana"), sets("bo")], [(1, 1), (5, 5)], "TOUR-tab: another account's sets");
        let (tmp, _j) = fresh();
        let r = over(&tmp);
        assert_eq!(r.tournaments(TourneySort::Recent).unwrap(), TournamentsView { rebuilding: false, ..TournamentsView::rebuilding() });
        assert_eq!(detail(&r, None, None), TournamentDetail::default());
    }

    #[test]
    fn tour_card_a_set_with_no_stats_yet_has_a_tile() {
        let (tmp, mut j) = fresh();
        log_set(&mut j, "a", &["a-0", "a-1"], 390 * DAY, true);
        put(&mut j, &[on(1, CUP, MAIN, "a", 2)]);
        let tile = detail(&over(&tmp), Some("cup"), None).cards[0].sets[0].clone();
        assert_eq!((tile.names.len(), tile.faces.len(), tile.score, tile.outcome), (0, 0, None, Outcome::None));
    }
}
