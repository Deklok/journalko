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

/// A reported bracket set of the player's, with a score for both sides and an opponent start.gg names, by a linked Riot ID or a gamer tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theirs {
    pub id: i64,
    pub called: Option<i64>,
    pub reported: i64,
    pub won: i64,
    pub lost: i64,
    pub opponents: BTreeSet<String>,
    pub tourney: i64,
}

/// A reported bracket set of the player's, as `matched` compares it, and what is shown of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BracketSet {
    pub set: Theirs,
    pub series: Series,
    pub tourney: String,
    pub round: String,
    pub url: String,
}

/// Places in the two lists: the player's set, then the bracket set.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub pairs: Vec<(usize, usize)>,
    /// Time and score fit and the opponent's name does not: they may have changed it.
    pub other_name: Vec<(usize, usize)>,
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

pub fn matched(yours: &[Yours], theirs: &[Theirs], now_s: i64) -> Found {
    let mut order: Vec<usize> = (0..theirs.len()).collect();
    order.sort_by_key(|x| (theirs[*x].reported, theirs[*x].id));
    let same_score = |k: usize, x: usize| (yours[k].won, yours[k].lost) == (theirs[x].won, theirs[x].lost);
    let both_scores = |k: usize, x: usize, y: usize| {
        (yours[k].won, yours[k].lost) == (theirs[x].won + theirs[y].won, theirs[x].lost + theirs[y].lost)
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
    for (x, near) in &left {
        let &[k] = &near[..] else { continue };
        let x = *x;
        if given[x].is_some() || !a_day_old(x) {
            continue;
        }
        // It counted for two tournaments.
        if let Some(y) = taken[k] {
            if theirs[y].tourney != theirs[x].tourney && same_score(k, x) {
                given[x] = Some(k);
            }
            continue;
        }
        let mut others = left.iter().filter(|(y, others)| *y != x && given[*y].is_none() && others.contains(&k));
        // Two bracket sets with nothing in between were joined into one set.
        let other_half = others.clone().find(|(y, others)| others == near && a_day_old(*y) && both_scores(k, x, *y));
        if let Some((y, _)) = other_half {
            (taken[k], given[x], given[*y]) = (Some(x), Some(k), Some(k));
        } else if others.next().is_none() && yours[k].won.max(yours[k].lost) >= FINISHED {
            (taken[k], given[x]) = (Some(x), Some(k));
        }
    }

    let mut found = Found::default();
    for (x, _) in left.iter().filter(|(x, _)| given[*x].is_none()) {
        let mut alike = (0..yours.len()).filter(|k| taken[*k].is_none() && in_time(&yours[*k], &theirs[*x]) && same_score(*k, *x));
        found.other_name.extend(closest(*x, &mut alike).map(|k| (k, *x)));
    }
    found.pairs = given.iter().enumerate().filter_map(|(x, k)| Some(((*k)?, x))).collect();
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
        Theirs { id: reported, called: Some(reported - 12 * MIN), reported, won, lost, opponents: names(of), tourney }
    }

    fn pairs(yours: &[Yours], theirs: &[Theirs], now: i64) -> Vec<(usize, usize)> {
        matched(yours, theirs, now).pairs
    }

    #[test]
    fn sgg_rule_the_right_opponent_time_and_score() {
        let yours = [set(5, (2, 0), "bo"), set(20, (2, 1), "Cy Two#LAN".replace(' ', "").as_str()), set(22, (2, 1), "dee")];
        assert_eq!(pairs(&yours, &[bracket(1, 21, (2, 1), "cytwo")], SOON), [(1, 0)]);
        assert_eq!(pairs(&yours, &[bracket(1, 21, (2, 1), "someone")], NEXT_DAY), []);
        assert_eq!(matched(&yours, &[bracket(1, 21, (2, 1), "someone")], SOON).other_name, [(1, 0)]);
        assert_eq!(matched(&yours, &[bracket(1, 21, (3, 1), "someone")], SOON).other_name, []);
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
