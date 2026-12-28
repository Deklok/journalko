//! Which of a player's sets is which bracket set of start.gg, and which tournaments are one series. Plain code: it calls
//! nothing and keeps nothing.
//!
//! The numbers and the order of the steps were measured on real brackets. Changing one needs measuring again.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// A set can have begun this long before start.gg called it; with no call, this long before it was reported.
const BEFORE_CALL_S: i64 = 10 * 60;
const BEFORE_REPORT_S: i64 = 60 * 60;
/// And can have ended this long after it was reported.
const AFTER_REPORT_S: i64 = 15 * 60;
/// What is only likely waits this long after the report, in case the right set has not arrived.
pub const A_DAY_S: i64 = 24 * 3600;
/// A bracket set reported this close to another of the same tournament was played the same night.
const ONE_NIGHT_S: i64 = 12 * 3600;
/// The last page of a player's bracket sets that the site answers.
pub const LAST_PAGE: i64 = 500;
/// What the site says of a link or a code that is no profile's.
pub const NOT_A_PROFILE: &str = "not a profile";
/// Games someone has to win for a set with another score to count as finished.
const FINISHED: i64 = 2;

/// A private set of the player's that is over. Times in seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Yours {
    pub start: i64,
    pub end: i64,
    pub won: i64,
    pub lost: i64,
    /// `folded`. Someone whose name is not known is not here.
    pub opponents: BTreeSet<String>,
}

/// `won` and `lost` of a set reported as a win or a loss: so far below 0 that no score plus it is a score, as an app that does not
/// know `winner` adds two bracket sets' scores to find the set they were played as.
pub const ONLY_A_WINNER: i64 = -1000;

/// A reported bracket set of the player's, with a score for both sides or only its winner, and an opponent start.gg names, by a
/// linked Riot ID or a gamer tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theirs {
    pub id: i64,
    pub called: Option<i64>,
    pub reported: i64,
    pub won: i64,
    pub lost: i64,
    pub opponents: BTreeSet<String>,
    pub tourney: i64,
    /// A Grand Final and its reset share both. `None` from an older site, and `None` is never equal to anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_no: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_group: Option<i64>,
    /// `Some` only for a set reported as a win or a loss (`true`: the player won); `won` and `lost` are then `ONLY_A_WINNER`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winner: Option<bool>,
}

/// A reported bracket set of the player's, as `matched` compares it, and what is shown of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BracketSet {
    pub set: Theirs,
    pub series: Series,
    pub tourney: String,
    pub round: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<i64>,
    /// The player's place in the event, so far or for good (`place_final`), and how many entered it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrants: Option<i64>,
    /// `None`: start.gg did not say, or the site is an older one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_final: Option<bool>,
    /// The address of the tournament's picture, on `PICTURES`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// Where start.gg keeps its pictures: the only place one is loaded from (`img-src` in crates/app/tauri.conf.json).
pub const PICTURES: &str = "https://images.start.gg/";

/// Whether an event is a tournament's side bracket. start.gg has no field for it: its name says it.
pub fn is_side(event: Option<&str>) -> bool {
    event.is_some_and(|name| name.to_lowercase().contains("redemption"))
}

/// Places in the two lists: the player's set, then the bracket set.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub pairs: Vec<(usize, usize)>,
    /// Time and score fit and the opponent's name does not: they may have changed it.
    pub other_name: Vec<(usize, usize)>,
    /// Two sets of the player's, one right after the other, that are one bracket set (paired to both in `pairs`): the game
    /// logged one set over two lobbies. Earlier first.
    pub merges: Vec<(usize, usize)>,
}

/// A Riot ID as it is compared: start.gg and Riot write some differently.
pub fn folded(riot_id: &str) -> String {
    let name = riot_id.split('#').next().unwrap_or_default();
    name.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

fn in_time(set: &Yours, bracket: &Theirs) -> bool {
    let from = bracket.called.map_or(bracket.reported - BEFORE_REPORT_S, |called| called - BEFORE_CALL_S);
    set.end >= from && set.start <= bracket.reported + AFTER_REPORT_S
}

/// `yours` in the order they were played. `marked`: bracket sets of the player's already marked, from earlier looks.
pub fn matched(yours: &[Yours], theirs: &[Theirs], marked: &[Theirs], now_s: i64) -> Found {
    let mut order: Vec<usize> = (0..theirs.len()).collect();
    order.sort_by_key(|x| (theirs[*x].reported, theirs[*x].id));
    // `None` for a set with only a winner: it fits by its winner alone and never adds up with anything.
    let score = |x: usize| theirs[x].winner.is_none().then_some((theirs[x].won, theirs[x].lost));
    let same_score = |k: usize, x: usize| {
        let (won, lost) = (yours[k].won, yours[k].lost);
        match theirs[x].winner {
            None => (won, lost) == (theirs[x].won, theirs[x].lost),
            Some(you_won) => won != lost && (won > lost) == you_won,
        }
    };
    let both_scores = |k: usize, x: usize, y: usize| {
        let (Some((won_x, lost_x)), Some((won_y, lost_y))) = (score(x), score(y)) else { return false };
        (yours[k].won, yours[k].lost) == (won_x + won_y, lost_x + lost_y)
    };
    let closest = |x: usize, sets: &mut dyn Iterator<Item = usize>| sets.min_by_key(|k| (yours[*k].end - theirs[x].reported).abs());
    let near = |x: usize| -> Vec<usize> {
        let fits = |set: &Yours| in_time(set, &theirs[x]) && !set.opponents.is_disjoint(&theirs[x].opponents);
        (0..yours.len()).filter(|k| fits(&yours[*k])).collect()
    };

    // For each set of the player's, the bracket set that has it; and for each bracket set, the player's set it was given.
    let (mut taken, mut given) = (vec![None; yours.len()], vec![None; theirs.len()]);
    let mut left = Vec::new();
    for x in order {
        let near = near(x);
        let mut fitting = near.iter().copied().filter(|k| taken[*k].is_none() && same_score(*k, x));
        match closest(x, &mut fitting) {
            Some(k) => (taken[k], given[x]) = (Some(x), Some(k)),
            None => left.push((x, near)),
        }
    }

    let a_day_old = |x: usize| now_s - theirs[x].reported >= A_DAY_S;
    // A Grand Final and its reset: one phase group, one round number. Played as one set, they need no day to tell.
    let one_round = |x: usize, y: usize| {
        let known_same = |a: Option<i64>, b: Option<i64>| a.is_some() && a == b;
        known_same(theirs[x].phase_group, theirs[y].phase_group) && known_same(theirs[x].round_no, theirs[y].round_no)
    };
    for (x, near) in &left {
        let &[k] = &near[..] else { continue };
        let x = *x;
        if given[x].is_some() {
            continue;
        }
        // It counted for two tournaments.
        if let Some(y) = taken[k] {
            if a_day_old(x) && theirs[y].tourney != theirs[x].tourney && same_score(k, x) {
                given[x] = Some(k);
            }
            continue;
        }
        let mut others = left.iter().filter(|(y, others)| *y != x && given[*y].is_none() && others.contains(&k));
        // Two bracket sets with nothing in between were joined into one set.
        let joined = |y: usize| one_round(x, y) || (a_day_old(x) && a_day_old(y));
        let other_half = others.clone().find(|(y, others)| others == near && joined(*y) && both_scores(k, x, *y));
        if let Some((y, _)) = other_half {
            (taken[k], given[x], given[*y]) = (Some(x), Some(k), Some(k));
        } else if a_day_old(x) && others.next().is_none() && yours[k].won.max(yours[k].lost) >= FINISHED {
            (taken[k], given[x]) = (Some(x), Some(k));
        }
    }

    // One bracket set over two sets of the player's, one right after the other: the game cut a long set in two lobbies.
    let mut halves: Vec<(usize, usize)> = Vec::new();
    let sums = |k: usize, x: usize| Some((yours[k].won + yours[k + 1].won, yours[k].lost + yours[k + 1].lost)) == score(x);
    // Another bracket set of the same tournament that day is the player's: with no name fitting, this one is then no stranger's.
    let in_context = |x: usize, given: &[Option<usize>]| {
        let that_day = |set: &Theirs| set.id != theirs[x].id && set.tourney == theirs[x].tourney && (set.reported - theirs[x].reported).abs() <= ONE_NIGHT_S;
        marked.iter().any(that_day) || (0..theirs.len()).any(|y| given[y].is_some() && that_day(&theirs[y]))
    };
    for (x, near) in &left {
        let x = *x;
        if given[x].is_some() {
            continue;
        }
        let free = |k: usize| taken[k].is_none();
        let candidate = if near.is_empty() {
            // No name fits, and the set with the right name can still arrive: before a day, only the one set in time that
            // ended once start.gg called the set (a warm-up ends before) and has its score.
            if !in_context(x, &given) {
                continue;
            }
            let timely: Vec<usize> = (0..yours.len()).filter(|k| free(*k) && in_time(&yours[*k], &theirs[x])).collect();
            let ended_once_called = |k: usize| score(x).is_some() && theirs[x].called.is_some_and(|called| yours[k].end >= called);
            match timely[..] {
                [k] if same_score(k, x) && (a_day_old(x) || ended_once_called(k)) => Some((k, false)),
                [k, j] if a_day_old(x) && j == k + 1 && sums(k, x) => Some((k, true)),
                _ => None,
            }
        } else {
            // The names fit two sets and nothing else in time: at once.
            match near[..] {
                [k, j] if j == k + 1 && free(k) && free(j) && sums(k, x) => Some((k, true)),
                _ => None,
            }
        };
        if let Some((k, pair)) = candidate {
            (taken[k], given[x]) = (Some(x), Some(k));
            if pair {
                taken[k + 1] = Some(x);
                halves.push((k, x));
            }
        }
    }

    let mut found = Found::default();
    for (x, _) in left.iter().filter(|(x, _)| given[*x].is_none()) {
        let mut alike = (0..yours.len()).filter(|k| taken[*k].is_none() && in_time(&yours[*k], &theirs[*x]) && same_score(*k, *x));
        found.other_name.extend(closest(*x, &mut alike).map(|k| (k, *x)));
    }
    for (x, k) in given.iter().enumerate() {
        let Some(k) = *k else { continue };
        found.pairs.push((k, x));
        if halves.contains(&(k, x)) {
            found.pairs.push((k + 1, x));
            found.merges.push((k, k + 1));
        }
    }
    found
}

/// The code of the profile `link` leads to: any page of it, or the code alone.
pub fn profile_code(link: &str) -> Option<String> {
    let link = link.trim().to_lowercase();
    let link = link.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    let code = match link.trim_start_matches("start.gg/").split_once('/') {
        Some(("user", rest)) => rest.split(['/', '?', '#']).next()?,
        Some(_) => return None,
        None => link,
    };
    (!code.is_empty() && code.len() <= 40 && code.chars().all(|c| c.is_ascii_alphanumeric())).then(|| code.to_string())
}

/// What the editions of a series have in common, and how the series is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Series {
    pub key: String,
    pub name: String,
}

/// A tournament's series, from its name alone. One whose name has nothing left is its own series.
pub fn series_of(tournament: &str) -> Series {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut = before_number(&without_parentheses(tournament));
    let name = words(&cut).trim_matches([' ', '-', ':', '|']).to_string();
    let mut key = String::new();
    for (run, is_word) in runs(&name) {
        match is_word {
            true if SAYS_NOTHING.contains(&run.to_lowercase().as_str()) => key.push(' '),
            true => key.extend(run.chars().map(|c| if c.is_ascii_digit() { ' ' } else { c })),
            false => key.extend(run.chars().filter(|c| *c == ' ')),
        }
    }
    let key: Vec<String> = key.to_lowercase().split_whitespace().map(|w| w.strip_suffix('s').unwrap_or(w).to_string()).collect();
    let key = key.join(" ");
    Series { key: if key.is_empty() { tournament.to_lowercase() } else { key }, name: if name.is_empty() { tournament.to_string() } else { name } }
}

const SAYS_NOTHING: [&str; 7] = ["2xko", "tournament", "tournaments", "torneo", "torneos", "the", "last"];
const NUMBER_FOLLOWS: [&str; 3] = ["vol", "week", "edition"];

/// `(anything)` becomes a space; one never closed stays.
fn without_parentheses(name: &str) -> String {
    let (mut out, mut rest) = (String::new(), name);
    while let Some((before, (_, after))) = rest.split_once('(').and_then(|(before, after)| Some((before, after.split_once(')')?))) {
        out.push_str(before);
        out.push(' ');
        rest = after;
    }
    out + rest
}

/// What comes before the edition's number.
fn before_number(name: &str) -> String {
    let says_number = |(run, is_word): &(&str, bool)| *is_word && NUMBER_FOLLOWS.contains(&run.to_lowercase().as_str());
    let name = name.split(['#', '|']).next().unwrap_or_default();
    runs(name).into_iter().take_while(|run| !says_number(run)).map(|(run, _)| run).collect()
}

/// The text in pieces, each all word characters or none.
fn runs(text: &str) -> Vec<(&str, bool)> {
    let in_word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut runs, mut from) = (Vec::new(), 0);
    let mut chars = text.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        let next = chars.peek();
        if next.is_none_or(|(_, next)| in_word(*next) != in_word(c)) {
            let end = next.map_or(text.len(), |(at, _)| *at);
            runs.push((&text[from..end], in_word(c)));
            from = end;
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60;
    /// Eight in the evening.
    const T: i64 = 1_800_000_000;
    const SOON: i64 = T + 6 * 3600;
    const NEXT_DAY: i64 = T + 2 * A_DAY_S;

    fn names(of: &str) -> BTreeSet<String> {
        of.split(' ').filter(|name| !name.is_empty()).map(folded).collect()
    }

    /// A set against `of` that ended `end` minutes after eight, `won` to `lost`.
    fn set(end: i64, (won, lost): (i64, i64), of: &str) -> Yours {
        Yours { start: T + end * MIN - (won + lost) * 200, end: T + end * MIN, won, lost, opponents: names(of) }
    }

    /// A bracket set of `tourney` called 12 minutes before it was reported.
    fn bracket(tourney: i64, reported: i64, (won, lost): (i64, i64), of: &str) -> Theirs {
        let reported = T + reported * MIN;
        Theirs { id: reported, called: Some(reported - 12 * MIN), reported, won, lost, opponents: names(of), tourney, round_no: None, phase_group: None, winner: None }
    }

    /// The same, reported only as a win or a loss.
    fn bracket_wl(tourney: i64, reported: i64, you_won: bool, of: &str) -> Theirs {
        Theirs { winner: Some(you_won), ..bracket(tourney, reported, (ONLY_A_WINNER, ONLY_A_WINNER), of) }
    }

    fn pairs(yours: &[Yours], theirs: &[Theirs], now: i64) -> Vec<(usize, usize)> {
        matched(yours, theirs, &[], now).pairs
    }

    /// TNS 2XKO #59's Redemption Bracket as it was played (the players' names changed): WQF, WSF, WF, the Losers Final as two lobbies (2-1, 1-1)
    /// against an opponent whose start.gg names fit none of theirs, and the Grand Final with its reset as one 3-5.
    /// Places: yours 3 and 4 are the halves, 5 the 3-5; theirs 3 is the Losers Final, 4 and 5 the Grand Final and reset.
    const GF_REPORTED: i64 = 1_797_567_633;
    const LF_REPORTED: i64 = 1_797_565_447;
    fn tns59() -> (Vec<Yours>, Vec<Theirs>) {
        let yours = |start, end, (won, lost), of: &str| Yours { start, end, won, lost, opponents: names(of) };
        let mine = vec![
            yours(1_797_559_000, 1_797_559_900, (2, 0), "cy"),
            yours(1_797_560_500, 1_797_561_500, (2, 1), "dee"),
            yours(1_797_562_000, 1_797_563_000, (1, 2), "finalist"),
            yours(1_797_563_965, 1_797_564_753, (2, 1), "lobbyrival"),
            yours(1_797_564_798, 1_797_565_289, (1, 1), "lobbyrival"),
            yours(1_797_565_399, 1_797_567_616, (3, 5), "finalist"),
        ];
        let theirs = |id, (called, reported), (won, lost), of: &str, round_no| Theirs {
            id, called: Some(called), reported, won, lost, opponents: names(of), tourney: 9, round_no: Some(round_no), phase_group: Some(7), winner: None,
        };
        let bracket = vec![
            theirs(1, (1_797_558_900, 1_797_560_000), (2, 0), "cy", 1),
            theirs(2, (1_797_560_400, 1_797_561_600), (2, 1), "dee", 2),
            theirs(3, (1_797_561_900, 1_797_563_100), (1, 2), "finalist", 3),
            theirs(900_000_925, (1_797_563_876, LF_REPORTED), (3, 2), "RivalPrime#ATL Ri.val'(x)", -4),
            theirs(900_000_910, (1_797_565_873, GF_REPORTED), (3, 2), "finalist", 4),
            theirs(900_000_911, (1_797_567_638, 1_797_567_657), (0, 3), "finalist", 4),
        ];
        (mine, bracket)
    }

    #[test]
    fn brk_reset_now_a_grand_final_and_its_reset_join_at_the_first_look() {
        let (yours, theirs) = tns59();
        let soon = GF_REPORTED + 60;
        assert_eq!(pairs(&yours, &theirs, soon), [(0, 0), (1, 1), (2, 2), (5, 4), (5, 5)], "BRK-reset-now: GF + reset not joined at once");
        type Change = fn(&mut Theirs, bool);
        let cases: [(&str, Change); 4] = [
            ("another phase group", |set, reset| set.phase_group = Some(if reset { 8 } else { 7 })),
            ("no phase group on either", |set, _| set.phase_group = None),
            ("another round", |set, reset| set.round_no = Some(if reset { 5 } else { 4 })),
            ("no round number on either", |set, _| set.round_no = None),
        ];
        for (what, change) in cases {
            let mut apart = theirs.clone();
            change(&mut apart[4], false);
            change(&mut apart[5], true);
            assert_eq!(pairs(&yours, &apart, soon), [(0, 0), (1, 1), (2, 2)], "BRK-reset-now: {what} joined at once");
            assert_eq!(pairs(&yours, &apart, theirs[5].reported + A_DAY_S)[5..], [(5, 4), (5, 5)], "BRK-reset-now: {what} after a day");
        }
    }

    /// Every pair of the night, the Losers Final over both halves.
    const NIGHT: [(usize, usize); 7] = [(0, 0), (1, 1), (2, 2), (3, 3), (4, 3), (5, 4), (5, 5)];

    #[test]
    fn brk_pairs_same_the_winners_sets_pair_one_to_one_at_every_look() {
        let (yours, theirs) = tns59();
        for now in [GF_REPORTED + 60, LF_REPORTED + A_DAY_S, GF_REPORTED + 7 * A_DAY_S] {
            let found = matched(&yours, &theirs, std::slice::from_ref(&theirs[0]), now);
            assert_eq!(found.pairs[..3], [(0, 0), (1, 1), (2, 2)], "BRK-pairs-same: the Winners sets pair otherwise at {now}");
        }
    }

    #[test]
    fn brk_split_one_bracket_set_over_two_lobbies_whose_names_fit_is_both_at_once() {
        let (yours, mut theirs) = tns59();
        theirs[3].opponents = names("lobbyrival");
        let soon = GF_REPORTED + 60;
        let found = matched(&yours, &theirs, &[], soon);
        assert_eq!((found.pairs, found.merges), (NIGHT.to_vec(), vec![(3, 4)]), "BRK-split: the Losers Final is not both halves at once");
        let mut off = theirs.clone();
        off[3].won = 2;
        assert_eq!(pairs(&yours, &off, soon), [(0, 0), (1, 1), (2, 2), (5, 4), (5, 5)], "BRK-split: halves taken whose scores do not add up");
        let mut third = yours.clone();
        third.insert(5, Yours { start: 1_797_565_300, end: 1_797_565_390, won: 0, lost: 1, opponents: names("lobbyrival") });
        assert_eq!(matched(&third, &theirs, &[], soon).merges, [], "BRK-split: halves taken with a third set against them in time");
    }

    #[test]
    fn brk_context_no_name_fits_and_the_night_has_marks_of_that_tournament_a_day_later() {
        let (yours, theirs) = tns59();
        let day_on = LF_REPORTED + A_DAY_S;
        let found = matched(&yours, &theirs, &[], day_on);
        assert_eq!((found.pairs, found.merges), (NIGHT.to_vec(), vec![(3, 4)]), "BRK-context: the Losers Final is not both halves a day later");
        assert_eq!(matched(&yours, &theirs, &[], GF_REPORTED + 60).merges, [], "BRK-context: marked before a day went by");
        let mut alone = theirs.clone();
        for (_, set) in alone.iter_mut().enumerate().filter(|(i, _)| *i != 3) {
            set.tourney = 8;
        }
        let found = matched(&yours, &alone, &[], day_on);
        assert!(found.pairs.iter().all(|(_, x)| *x != 3), "BRK-context: a set no name fits marked with no other mark of its tournament");
        assert_eq!(matched(&yours, &alone, std::slice::from_ref(&theirs[2]), day_on).merges, [(3, 4)], "BRK-context: an earlier look's mark does not count");
        // Once merged, the journal has one 3-2 there.
        let mut merged = yours.clone();
        let second = merged.remove(4);
        (merged[3].end, merged[3].won, merged[3].lost) = (second.end, 3, 2);
        assert_eq!(pairs(&merged, &theirs, day_on)[3], (3, 3), "BRK-context: the merged set loses its mark");
    }

    /// A 1-2 that ended 41 minutes after eight against someone start.gg names otherwise, called at 29:52, reported at 41:37,
    /// and an earlier set of that tournament marked the same night. Played so.
    fn other_name() -> (Yours, Theirs, Theirs) {
        let yours = Yours { start: T + 31 * MIN, end: T + 41 * MIN, won: 1, lost: 2, opponents: names("Nublado4410") };
        let theirs = Theirs { called: Some(T + 29 * MIN + 52), reported: T + 41 * MIN + 37, ..bracket(1, 0, (1, 2), "ElPuma4410") };
        (yours, theirs, bracket(1, -49, (2, 0), "bo"))
    }

    fn alone(yours: &Yours, theirs: &Theirs, marked: &[Theirs], now: i64) -> Vec<(usize, usize)> {
        matched(std::slice::from_ref(yours), std::slice::from_ref(theirs), marked, now).pairs
    }

    #[test]
    fn sgg_soon_single_no_name_fits_the_only_set_after_the_call_is_paired_at_the_first_look() {
        let (yours, theirs, earlier) = other_name();
        let look = theirs.reported + 5 * MIN;
        assert_eq!(alone(&yours, &theirs, std::slice::from_ref(&earlier), look), [(0, 0)], "SGG-soon-single: not paired at the first look");
        assert_eq!(alone(&yours, &theirs, &[], look), [], "SGG-soon-single: paired with no other mark of its tournament");
        assert_eq!(alone(&Yours { won: 2, lost: 1, ..yours }, &theirs, &[earlier], look), [], "SGG-soon-single: paired with another score");
    }

    #[test]
    fn sgg_soon_warmup_the_only_set_ended_before_the_call_waits_a_day() {
        let (yours, theirs, earlier) = other_name();
        let warm_up = Yours { start: T + 15 * MIN, end: T + 25 * MIN, ..yours };
        let marked = [earlier];
        assert_eq!(alone(&warm_up, &theirs, &marked, theirs.reported + A_DAY_S - 1), [], "SGG-soon-warmup: a warm-up paired before a day");
        assert_eq!(alone(&warm_up, &theirs, &marked, theirs.reported + A_DAY_S), [(0, 0)], "SGG-soon-warmup: not paired a day later");
    }

    #[test]
    fn sgg_soon_nocall_with_no_call_time_it_waits_a_day() {
        let (yours, theirs, earlier) = other_name();
        let (not_called, marked) = (Theirs { called: None, ..theirs }, [earlier]);
        assert_eq!(alone(&yours, &not_called, &marked, not_called.reported + 5 * MIN), [], "SGG-soon-nocall: paired before a day with no call time");
        assert_eq!(alone(&yours, &not_called, &marked, not_called.reported + A_DAY_S), [(0, 0)], "SGG-soon-nocall: not paired a day later");
    }

    #[test]
    fn sgg_soon_wl_a_win_or_a_loss_no_name_fits_waits_a_day() {
        let (yours, theirs, earlier) = other_name();
        let (lost, marked) = (Theirs { won: ONLY_A_WINNER, lost: ONLY_A_WINNER, winner: Some(false), ..theirs }, [earlier]);
        assert_eq!(alone(&yours, &lost, &marked, lost.reported + 5 * MIN), [], "SGG-soon-wl: a W/L set no name fits paired before a day");
        assert_eq!(alone(&yours, &lost, &marked, lost.reported + A_DAY_S), [(0, 0)], "SGG-soon-wl: not paired a day later");
    }

    #[test]
    fn sgg_soon_yield_a_later_bracket_set_whose_name_fits_takes_the_set() {
        let (yours, theirs, earlier) = other_name();
        let right = Theirs { id: 2, called: Some(T + 30 * MIN), reported: T + 50 * MIN, ..bracket(1, 0, (1, 2), "Nublado4410") };
        let found = matched(std::slice::from_ref(&yours), &[theirs, right], &[earlier], T + 55 * MIN);
        assert_eq!(found.pairs, [(0, 1)], "SGG-soon-yield: the set whose name fits does not take it");
    }

    #[test]
    fn sgg_soon_late_right_set_a_second_set_in_time_pairs_neither() {
        let (yours, theirs, earlier) = other_name();
        let second = Yours { start: T + 30 * MIN, end: T + 40 * MIN, opponents: names("someone"), ..yours.clone() };
        for now in [theirs.reported + 5 * MIN, theirs.reported + A_DAY_S] {
            let found = matched(&[second.clone(), yours.clone()], std::slice::from_ref(&theirs), std::slice::from_ref(&earlier), now);
            assert_eq!(found.pairs, [], "SGG-soon-late-right-set: one of two sets in time paired at {now}");
        }
    }

    #[test]
    fn sgg_rule_the_right_opponent_time_and_score() {
        let yours = [set(5, (2, 0), "bo"), set(20, (2, 1), "Cy Two#LAN".replace(' ', "").as_str()), set(22, (2, 1), "dee")];
        assert_eq!(pairs(&yours, &[bracket(1, 21, (2, 1), "cytwo")], SOON), [(1, 0)]);
        assert_eq!(pairs(&yours, &[bracket(1, 21, (2, 1), "someone")], NEXT_DAY), []);
        assert_eq!(matched(&yours, &[bracket(1, 21, (2, 1), "someone")], &[], SOON).other_name, [(1, 0)]);
        assert_eq!(matched(&yours, &[bracket(1, 21, (3, 1), "someone")], &[], SOON).other_name, []);
    }

    #[test]
    fn sgg_rule_a_warm_up_with_the_same_score_and_a_rematch() {
        let warm_up = [set(5, (2, 0), "bo"), set(20, (2, 0), "bo")];
        assert_eq!(pairs(&warm_up, &[bracket(1, 21, (2, 0), "bo")], SOON), [(1, 0)]);
        let early_report = [set(20, (2, 0), "bo"), set(34, (2, 0), "bo")];
        assert_eq!(pairs(&early_report, &[bracket(1, 21, (2, 0), "bo")], SOON), [(0, 0)]);
        let rematch = [bracket(1, 36, (2, 0), "bo"), bracket(1, 21, (2, 0), "bo")];
        assert_eq!(pairs(&[set(20, (2, 0), "bo"), set(35, (2, 0), "bo")], &rematch, SOON), [(1, 0), (0, 1)]);
    }

    #[test]
    fn sgg_rule_two_sets_there_and_neither_score_fits() {
        let yours = [set(5, (2, 0), "bo"), set(20, (2, 1), "bo")];
        assert_eq!(pairs(&yours, &[bracket(1, 21, (0, 2), "bo")], NEXT_DAY), []);
    }

    #[test]
    fn sgg_rule_the_edges_of_the_window() {
        let at = |end, theirs: &Theirs| !pairs(&[set(end, (2, 0), "bo")], std::slice::from_ref(theirs), SOON).is_empty();
        let called = bracket(1, 60, (2, 0), "bo");
        assert_eq!([37, 38].map(|end| at(end, &called)), [false, true], "10 minutes before the call, at minute 48");
        assert_eq!([81, 82].map(|end| at(end, &called)), [true, false], "begun 15 minutes after the report");
        let not_called = Theirs { called: None, ..called };
        assert_eq!([-1, 0].map(|end| at(end, &not_called)), [false, true], "an hour before the report");
    }

    #[test]
    fn sgg_rule_a_duo_is_either_of_them() {
        let duo = [bracket(1, 21, (2, 1), "cy dee")];
        assert_eq!(pairs(&[set(20, (2, 1), "dee")], &duo, SOON), [(0, 0)]);
        assert_eq!(pairs(&[set(20, (2, 1), "dee bo")], &duo, SOON), [(0, 0)]);
    }

    #[test]
    fn sgg_warmup_never_takes_the_place_of_the_set_to_come() {
        let (warm_up, right) = (set(12, (2, 0), "bo"), set(29, (2, 1), "bo"));
        let theirs = [bracket(1, 30, (2, 1), "bo")];
        assert_eq!(pairs(std::slice::from_ref(&warm_up), &theirs, T + 45 * MIN), []);
        assert_eq!(pairs(&[warm_up.clone(), right], &theirs, SOON), [(1, 0)]);
        let reported = T + 30 * MIN;
        assert_eq!(pairs(std::slice::from_ref(&warm_up), &theirs, reported + A_DAY_S - 1), []);
        assert_eq!(pairs(&[warm_up], &theirs, reported + A_DAY_S), [(0, 0)], "a finished one, alone, a day later");
        assert_eq!(pairs(&[set(12, (1, 0), "bo")], &theirs, NEXT_DAY), [], "nobody won 2 games");
        assert_eq!(pairs(&[set(12, (1, 2), "bo")], &theirs, NEXT_DAY), [(0, 0)]);
    }

    #[test]
    fn sgg_warmup_a_set_another_bracket_set_wants_is_nobodys() {
        let wanted = [bracket(1, 30, (2, 1), "bo"), bracket(1, 40, (0, 2), "bo")];
        assert_eq!(pairs(&[set(25, (2, 0), "bo")], &wanted, NEXT_DAY), []);
        let not_a_day_old = Theirs { reported: T + 33 * MIN, ..wanted[1].clone() };
        let a_day_after_the_first = T + 30 * MIN + A_DAY_S;
        assert_eq!(pairs(&[set(25, (2, 0), "bo")], &[wanted[0].clone(), not_a_day_old], a_day_after_the_first), []);
    }

    #[test]
    fn sgg_overlap_two_tournaments_taking_turns() {
        let results = [(2, 0), (2, 1), (0, 2), (2, 0), (1, 2)];
        let yours: Vec<Yours> = (0..5).map(|i| set(10 + 12 * i as i64, results[i], ["bo", "cy", "dee"][i % 3])).collect();
        let theirs: Vec<Theirs> = (0..5).map(|i| bracket(1 + i as i64 % 2, 11 + 12 * i as i64, results[i], ["bo", "cy", "dee"][i % 3])).collect();
        assert_eq!(pairs(&yours, &theirs, SOON), [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4)]);
    }

    #[test]
    fn sgg_overlap_the_same_opponent_and_score_in_two_of_three() {
        let yours = [set(10, (2, 0), "bo"), set(18, (2, 0), "bo"), set(26, (2, 0), "cy")];
        let theirs = [bracket(2, 19, (2, 0), "bo"), bracket(1, 11, (2, 0), "bo"), bracket(3, 27, (2, 0), "cy")];
        assert_eq!(pairs(&yours, &theirs, SOON), [(1, 0), (0, 1), (2, 2)]);
    }

    #[test]
    fn sgg_both_one_set_that_counted_for_two_tournaments() {
        let one = [set(10, (2, 0), "bo")];
        let two = [bracket(1, 11, (2, 0), "bo"), bracket(2, 14, (2, 0), "bo")];
        assert_eq!(pairs(&one, &two, SOON), [(0, 0)], "only one at once");
        assert_eq!(pairs(&one, &two, NEXT_DAY), [(0, 0), (0, 1)]);
        let same_tourney = [two[0].clone(), Theirs { tourney: 1, ..two[1].clone() }];
        assert_eq!(pairs(&one, &same_tourney, NEXT_DAY), [(0, 0)]);
        assert_eq!(pairs(&one, &two[1..], NEXT_DAY), [(0, 0)], "with the first one left out");
    }

    #[test]
    fn sgg_both_a_final_and_its_reset_joined_into_one() {
        let finals = [bracket(1, 30, (3, 1), "bo"), bracket(1, 50, (3, 2), "bo")];
        assert_eq!(pairs(&[set(49, (6, 3), "bo")], &finals, NEXT_DAY), [(0, 0), (0, 1)]);
        assert_eq!(pairs(&[set(49, (6, 3), "bo")], &finals, SOON), []);
        let split = [set(29, (3, 1), "bo"), set(49, (3, 2), "bo")];
        assert_eq!(pairs(&split, &finals, NEXT_DAY), [(0, 0), (1, 1)]);
        let does_not_add_up = [finals[0].clone(), Theirs { lost: 1, ..finals[1].clone() }];
        assert_eq!(pairs(&[set(49, (5, 3), "bo")], &does_not_add_up, NEXT_DAY), []);
    }

    #[test]
    fn sgg_wl_fit_a_win_or_a_loss_pairs_with_the_set_whose_winner_agrees() {
        let you_won = [bracket_wl(1, 21, true, "bo")];
        assert_eq!(pairs(&[set(20, (2, 0), "bo")], &you_won, SOON), [(0, 0)], "SGG-wl-fit: a set the winner agrees with is not paired at once");
        assert_eq!(pairs(&[set(20, (0, 2), "bo")], &[bracket_wl(1, 21, false, "bo")], SOON), [(0, 0)], "SGG-wl-fit: a loss is not paired at once");
        for (tie, you_won) in [((1, 1), true), ((1, 1), false), ((0, 0), false)] {
            let theirs = [bracket_wl(1, 21, you_won, "bo")];
            assert_eq!(pairs(&[set(20, tie, "bo")], &theirs, NEXT_DAY), [], "SGG-wl-fit: a tied set {tie:?} took a W/L set");
        }
    }

    #[test]
    fn sgg_wl_disagree_a_winner_that_differs_is_no_fit_and_the_only_set_a_day_later() {
        let you_lost = [bracket_wl(1, 21, false, "bo")];
        assert_eq!(pairs(&[set(20, (2, 0), "bo")], &you_lost, SOON), [], "SGG-wl-disagree: a disagreeing winner paired at once");
        assert_eq!(pairs(&[set(20, (2, 0), "bo")], &you_lost, NEXT_DAY), [(0, 0)], "SGG-wl-disagree: the only finished set not paired a day later");
    }

    #[test]
    fn sgg_wl_nosum_a_win_or_a_loss_never_adds_up_with_another_set() {
        let final_and_reset = [bracket(1, 30, (2, 1), "bo"), bracket_wl(1, 50, false, "bo")].map(|set| Theirs { round_no: Some(4), phase_group: Some(7), ..set });
        let as_older_apps_read_it = final_and_reset.clone().map(|set| Theirs { winner: None, ..set });
        for (who, theirs) in [("this app", final_and_reset), ("an app that does not know winner", as_older_apps_read_it)] {
            assert_eq!(pairs(&[set(44, (1, 0), "bo")], &theirs, SOON), [], "SGG-wl-nosum: a W/L set joined into a sum, read by {who}");
        }
    }

    #[test]
    fn sgg_wl_gf_a_grand_final_and_its_reset_as_wins_or_losses_go_to_the_one_whose_winner_fits() {
        let final_and_reset = |first, reset| {
            [bracket_wl(1, 30, first, "bo"), bracket_wl(1, 50, reset, "bo")].map(|set| Theirs { round_no: Some(4), phase_group: Some(7), ..set })
        };
        let lost = [set(49, (3, 5), "bo")];
        assert_eq!(pairs(&lost, &final_and_reset(true, false), SOON), [(0, 1)], "SGG-wl-gf: the reset the player lost does not take the set");
        assert_eq!(pairs(&lost, &final_and_reset(true, false), NEXT_DAY), [(0, 1)], "SGG-wl-gf: the set changes a day later");
        assert_eq!(pairs(&lost, &final_and_reset(true, true), NEXT_DAY), [], "SGG-wl-gf: two wins took a lost set");
    }

    #[test]
    fn tour_split_an_event_named_a_redemption_bracket_is_a_side_one_and_any_other_a_main_one() {
        for side in ["Redemption Bracket", "REDEMPTION bracket", "2XKO redemption"] {
            assert!(is_side(Some(side)), "TOUR-split: {side} is a main bracket");
        }
        for main in [Some("2XKO"), Some("Losers bracket"), Some(""), None] {
            assert!(!is_side(main), "TOUR-split: {main:?} is a side bracket");
        }
    }

    #[test]
    fn trn_series_editions_are_one_whatever_their_number_or_name() {
        let series = |names: &[&str]| {
            let all: Vec<Series> = names.iter().map(|name| series_of(name)).collect();
            let keys: BTreeSet<&str> = all.iter().map(|series| series.key.as_str()).collect();
            assert_eq!(keys.len(), 1, "{names:?}: {keys:?}");
            all.last().unwrap().name.clone()
        };
        assert_eq!(series(&["TNS 2XKO #91", "TNS 2XKO Tournament (Crossplay) #102", "TNS 2XKO Tournament (PC) #88", "TNS 2XKO #140"]), "TNS 2XKO");
        assert_eq!(series(&["($10 pot bonus) Tuco Tuesday Vol. 12", "Tuco Tuesday Vol. 31", "tuco tuesdays vol 8"]), "tuco tuesdays");
        assert_eq!(series(&["HOT COFFEE TOURNAMENT #2", "Hot Coffee 2XKO #9"]), "Hot Coffee 2XKO");
        assert_eq!(series(&["BREAKOUT Rivals Fall 2026 | Fall Final", "BREAKOUT Rivals Fall 2026: 2XKO | Week #3"]), "BREAKOUT Rivals Fall 2026: 2XKO");
        assert_eq!(series(&["Some Academy: 2XKO (Crossplay | Singles + Duos) #2", "Some Academy: 2XKO #1 (Crossplay | Singles)"]), "Some Academy: 2XKO");
        assert_eq!(series(&["The Last Lan 3", "LAN"]), "LAN");
        assert_ne!(series_of("BREAKOUT Rivals").key, series_of("BREAKOUT Series").key);
    }

    #[test]
    fn trn_series_a_name_with_nothing_left_is_its_own() {
        let (one, other) = (series_of("2XKO Tournament #3"), series_of("Torneo 2XKO #8"));
        assert_eq!((one.key.as_str(), one.name.as_str()), ("2xko tournament #3", "2XKO Tournament"));
        assert_ne!(one.key, other.key);
        assert_eq!(series_of("#5"), Series { key: "#5".into(), name: "#5".into() });
        assert_eq!(series_of("Open (beta Vol. 2"), Series { key: "open beta".into(), name: "Open (beta".into() });
    }
}
