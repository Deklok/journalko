//! What the player chose of which sets are one, and what a journal makes of it.

use rusqlite::Connection;

use crate::db::Db;
use crate::merges::{self, bring, By, Choice, Kind};

fn groups(of: &[&[&str]]) -> Vec<Vec<String>> {
    of.iter().map(|group| group.iter().map(|game| game.to_string()).collect()).collect()
}

fn choice(at: i64, kind: Kind, of: &[&[&str]]) -> Choice {
    Choice { at, kind, by: By::Hand, groups: groups(of) }
}

#[test]
fn mrg_choice_choices_are_kept_once_and_read_in_order() {
    let db = Connection::open_in_memory().unwrap();
    let db: &dyn Db = &db;
    db.execute_batch(merges::TABLE).unwrap();
    let merge = choice(20, Kind::Merge, &[&["a0", "a1", "a2"], &["b0", "b1"]]);
    let split = Choice { by: By::Startgg, ..choice(30, Kind::Split, &[&["a0", "a1", "a2"], &["b0", "b1"]]) };
    assert!(merges::add(db, &split, false).unwrap());
    assert!(merges::add(db, &merge, true).unwrap());
    assert!(!merges::add(db, &merge, false).unwrap(), "MRG-choice: the same choice twice is kept twice");
    assert_eq!(merges::all(db).unwrap(), [merge, split], "MRG-choice: not read back as written, in order");
}

#[test]
fn mrg_choice_the_latest_choice_wins_for_every_game_it_names() {
    let (a, b, c): (&[&str], &[&str], &[&str]) = (&["a0", "a1", "a2"], &["b0", "b1"], &["c0"]);
    let merge = choice(1, Kind::Merge, &[a, b]);
    assert_eq!(merges::merged(std::slice::from_ref(&merge)), [groups(&[a, b])]);
    assert_eq!(merges::merged(&[merge.clone(), choice(2, Kind::Split, &[a, b])]), Vec::<Vec<Vec<String>>>::new(), "MRG-choice: a split left the merge");
    let twice = [merge.clone(), choice(2, Kind::Merge, &[a, b, c])];
    assert_eq!(merges::merged(&twice), [groups(&[a, b, c])], "MRG-choice: a set merged again is one merge of three");
    let again = [merge.clone(), choice(2, Kind::Split, &[a, b]), choice(3, Kind::Merge, &[a, b])];
    assert_eq!(merges::merged(&again), [groups(&[a, b])], "MRG-choice: Merge after Split");
    let joins = merges::joins(&[merge, choice(2, Kind::Split, &[a, b]), choice(3, Kind::Merge, &[b, c])]);
    let said: std::collections::BTreeMap<&str, bool> = joins.iter().map(|(game, joins)| (game.as_str(), *joins)).collect();
    assert_eq!(said, [("b0", false), ("c0", true)].into(), "MRG-choice: what the web's grouping is told");
}

// --- a journal following them ---------------------------------------------------------------------------------------

use crate::journal::Journal;
use crate::testdata::{fresh, mark, play_set, private, rec, DAY};

const FIRST: &str = "dc90d0ee";
const SECOND: &str = "e2565201";

/// `results` of a private set against one opponent, its games named `<id>-<n>`.
fn games(id: &str, from: usize, results: &[bool]) -> Vec<journal_core::summary::GameRecord> {
    let game = |(i, won): (usize, &bool)| rec(&format!("{id}-{}", from + i), id, ["lux", "vi"], ["akali", "ekko"], *won, 100);
    private(results.iter().enumerate().map(game).collect())
}

/// The Losers Final of TNS #59 as the game logged it: a 2-1, then a 1-1 against the same opponent, both closed. Its games
/// start a minute apart, as one set of five would.
fn halves() -> (tempfile::TempDir, Journal) {
    let (tmp, mut j) = fresh();
    play_set(&mut j, FIRST, DAY, &games(FIRST, 0, &[true, false, true]), true);
    play_set(&mut j, SECOND, DAY + 3 * 60_000, &games(SECOND, 0, &[true, false]), true);
    (tmp, j)
}

fn the_merge() -> Choice {
    let ids = |id: &str, n: usize| (0..n).map(|i| format!("{id}-{i}")).collect::<Vec<_>>();
    Choice { at: 5, kind: Kind::Merge, by: By::Hand, groups: vec![ids(FIRST, 3), ids(SECOND, 2)] }
}

fn the_split() -> Choice {
    Choice { at: 9, kind: Kind::Split, ..the_merge() }
}

/// Each set: its id, score and games in order.
fn sets(j: &Journal) -> Vec<(String, i64, i64, String)> {
    let sql = "SELECT s.series_id, s.wins, s.losses, (SELECT group_concat(game_id || ':' || idx, ' ') FROM \
               (SELECT game_id, idx FROM games g WHERE g.series_id = s.series_id ORDER BY idx)) FROM sets s ORDER BY s.started_at";
    j.connection().rows(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap()
}

/// Everything counted from the sets, by table, without when.
fn counted(j: &Journal) -> Vec<String> {
    let tables = [
        "team_totals", "team_fuses", "char_totals", "char_special", "partner_totals", "versus_totals", "set_contrib",
        "set_tags", "game_opps", "game_champs",
    ];
    let mut rows = Vec::new();
    for table in tables {
        let all = format!("SELECT * FROM {table}");
        let columns = j.connection().prepare(&format!("SELECT name FROM pragma_table_info('{table}')")).unwrap()
            .query_map([], |r| r.get::<_, String>(0)).unwrap().map(|name| name.unwrap()).collect::<Vec<_>>();
        let quoted: Vec<String> = columns.iter().map(|c| format!("quote(\"{c}\")")).collect();
        let sql = format!("SELECT '{table} ' || {} FROM ({all}) ORDER BY 1", quoted.join(" || ' ' || "));
        rows.extend(j.connection().rows(&sql, [], |r| r.get::<_, String>(0)).unwrap());
    }
    rows
}

#[test]
fn mrg_apply_the_halves_are_one_set_counted_as_if_logged_as_one() {
    let (_tmp, mut j) = halves();
    assert!(bring(&mut j, &[the_merge()]).unwrap());
    let one = format!("{FIRST}-0:1 {FIRST}-1:2 {FIRST}-2:3 {SECOND}-0:4 {SECOND}-1:5");
    assert_eq!(sets(&j), [(FIRST.to_string(), 3, 2, one)], "MRG-apply: not one set of five, 3-2, under the first id");
    let (_tmp, mut logged_as_one) = fresh();
    let mut five = games(FIRST, 0, &[true, false, true]);
    five.extend(games(SECOND, 0, &[true, false]).into_iter().map(|mut r| {
        r.series = journal_core::ids::SeriesId(FIRST.into());
        r
    }));
    play_set(&mut logged_as_one, FIRST, DAY, &five, true);
    assert_eq!(counted(&j), counted(&logged_as_one), "MRG-apply: the counts are not those of one set of five");
    assert!(!bring(&mut j, &[the_merge()]).unwrap(), "MRG-apply: a merge made is made again");
}

#[test]
fn mrg_split_split_gives_every_lobby_its_own_set_and_counts_as_before() {
    let (_tmp, mut j) = halves();
    let (before_sets, before) = (sets(&j), counted(&j));
    bring(&mut j, &[the_merge()]).unwrap();
    assert!(bring(&mut j, &[the_merge(), the_split()]).unwrap());
    assert_eq!(sets(&j), before_sets, "MRG-split: the lobbies are not their own sets again");
    assert_eq!(counted(&j), before, "MRG-split: the counts are not as before the merge");
    let parts: i64 = j.connection().query_row("SELECT count(*) FROM set_parts", [], |r| r.get(0)).unwrap();
    assert_eq!(parts, 0);
}

#[test]
fn mrg_apply_a_set_logged_again_under_a_merged_away_id_joins_the_merged_set() {
    let (_tmp, mut j) = halves();
    bring(&mut j, &[the_merge()]).unwrap();
    // A replayed run, or a late game: the log names the second lobby again.
    play_set(&mut j, SECOND, DAY + 5 * 60_000, &games(SECOND, 2, &[true]), true);
    assert!(bring(&mut j, &[the_merge()]).unwrap(), "MRG-apply: the late game of the merged-away lobby did not join the merged set");
    let ids: Vec<String> = sets(&j).into_iter().map(|(id, won, lost, _)| format!("{id} {won}-{lost}")).collect();
    assert_eq!(ids, [format!("{FIRST} 4-2")], "MRG-apply: the late game of the merged-away lobby did not join the merged set");
    bring(&mut j, &[the_merge(), the_split()]).unwrap();
    let ids: Vec<String> = sets(&j).into_iter().map(|(id, won, lost, _)| format!("{id} {won}-{lost}")).collect();
    assert_eq!(ids, [format!("{FIRST} 2-1"), format!("{SECOND} 2-1")], "MRG-split: the late game is not with its lobby");
}

#[test]
fn mrg_before_mark_the_mark_of_both_halves_finds_the_merged_set() {
    let (_tmp, mut j) = halves();
    let choice = the_merge();
    let all: Vec<&str> = choice.groups.iter().flatten().map(String::as_str).collect();
    let homeless = crate::marks::put_in(&mut j, &[mark(900_000_925, "tns", "TNS 2XKO #59", &all, 20)], &[choice]).unwrap();
    assert_eq!(homeless, [], "MRG-before-mark: the mark found no set of its five games");
    let on: Vec<String> = j.connection().rows("SELECT series_id FROM set_tourney", [], |r| r.get(0)).unwrap();
    assert_eq!(on, [FIRST]);
}

#[test]
fn mrg_choice_a_choice_whose_games_are_gone_is_kept_and_changes_nothing() {
    let (_tmp, mut j) = halves();
    let before = sets(&j);
    let gone = Choice { groups: vec![vec!["x-0".into()], vec![format!("{SECOND}-0"), format!("{SECOND}-1")]], ..the_merge() };
    assert!(!bring(&mut j, &[gone]).unwrap());
    assert_eq!(sets(&j), before);
}

// --- what Set detail offers -----------------------------------------------------------------------------------------

/// When the first half's last game started: the end Merge measures the gap from (the log has no game ends here).
fn first_last(j: &Journal) -> i64 {
    let sql = "SELECT max(coalesce(ended_at, started_at)) FROM games WHERE series_id = ?1";
    j.connection().query_row(sql, [FIRST], |r| r.get(0)).unwrap()
}

/// The two halves with the second changed by `second` (its games, whether it closed) and started `gap` ms after the first's
/// last game; then what Set detail offers after the first and before the second.
fn offers(second: impl Fn(Vec<journal_core::summary::GameRecord>) -> (Vec<journal_core::summary::GameRecord>, bool), gap: i64) -> [Option<String>; 2] {
    let (_tmp, mut j) = fresh();
    play_set(&mut j, FIRST, DAY, &games(FIRST, 0, &[true, false, true]), true);
    let (records, closed) = second(games(SECOND, 0, &[true, false]));
    let start = first_last(&j) + gap;
    play_set(&mut j, SECOND, start, &records, closed);
    let near = |series, after| merges::neighbour(j.connection(), series, after).unwrap().map(|(id, w, l)| format!("{id} {w}-{l}"));
    [near(FIRST, true), near(SECOND, false)]
}

#[test]
fn mrg_offer_the_next_set_against_the_same_opponent_within_30_minutes_is_offered_both_ways() {
    let same = |records| (records, true);
    let edge = offers(same, merges::MERGE_GAP_MS);
    assert_eq!(edge, [Some(format!("{SECOND} 1-1")), Some(format!("{FIRST} 2-1"))], "MRG-offer: no merge offered at 30 min");
    assert_eq!(offers(same, merges::MERGE_GAP_MS + 1), [None, None], "MRG-offer: a set 30 min and 1 ms later is offered");
}

#[test]
fn mrg_offer_another_opponent_an_open_set_or_a_casual_one_is_not_offered() {
    let other = |mut records: Vec<journal_core::summary::GameRecord>| {
        records.iter_mut().for_each(|r| r.them.players = vec![crate::testdata::opp_player(2)]);
        (records, true)
    };
    assert_eq!(offers(other, 60_000), [None, None], "MRG-offer: a set against another opponent is offered");
    assert_eq!(offers(|records| (records, false), 60_000), [None, None], "MRG-offer: an open set is offered");
    let casual = |mut records: Vec<journal_core::summary::GameRecord>| {
        records.iter_mut().for_each(|r| r.lobby = journal_core::summary::Lobby::Casual);
        (records, true)
    };
    assert_eq!(offers(casual, 60_000), [None, None], "MRG-offer: a casual set is offered");
}

#[test]
fn mrg_offer_a_set_between_them_stops_the_offer() {
    let (_tmp, mut j) = halves();
    let mut between = games("b1d0c0de", 0, &[false]);
    between[0].them.players = vec![crate::testdata::opp_player(2)];
    play_set(&mut j, "b1d0c0de", DAY + 150_000, &between, true);
    let near = |series, after| merges::neighbour(j.connection(), series, after).unwrap();
    assert_eq!([near(FIRST, true), near(SECOND, false)], [None, None], "MRG-offer: a merge is offered over a set between them");
}

#[test]
fn mrg_choice_merge_from_either_half_keeps_the_halves_in_time_order_and_split_names_the_parts() {
    let (_tmp, mut j) = halves();
    let expected = Choice { at: 7, ..the_merge() };
    assert_eq!(merges::to_merge(j.connection(), FIRST, SECOND, 7).unwrap().as_ref(), Some(&expected), "MRG-choice: Merge on the first half");
    assert_eq!(merges::to_merge(j.connection(), SECOND, FIRST, 7).unwrap().as_ref(), Some(&expected), "MRG-choice: Merge on the second half");
    assert_eq!(merges::to_merge(j.connection(), FIRST, "b1d0c0de", 7).unwrap(), None, "MRG-choice: Merge with a set that is no neighbour");
    assert_eq!(merges::to_split(j.connection(), FIRST, 8).unwrap(), None, "MRG-choice: Split on a set that is not merged");
    bring(&mut j, &[the_merge()]).unwrap();
    assert_eq!(merges::played_as(j.connection(), FIRST).unwrap(), Some(2), "MRG-choice: the merged set does not say it was played as 2 sets");
    let split = Choice { at: 8, kind: Kind::Split, ..the_merge() };
    assert_eq!(merges::to_split(j.connection(), FIRST, 8).unwrap(), Some(split), "MRG-split: Split does not name the logged lobbies");
}

#[test]
fn mrg_split_split_takes_the_bracket_mark_off() {
    let (_tmp, mut j) = halves();
    let choice = the_merge();
    let all: Vec<&str> = choice.groups.iter().flatten().map(String::as_str).collect();
    let marks = [mark(900_000_925, "tns", "TNS 2XKO #59", &all, 20)];
    crate::marks::put_in(&mut j, &marks, std::slice::from_ref(&choice)).unwrap();
    let split = [choice, the_split()];
    let on = |j: &Journal| -> i64 { j.connection().query_row("SELECT count(*) FROM set_tourney", [], |r| r.get(0)).unwrap() };
    // A rebuild brings the journal to the choices before the marks are put again: the split alone takes the mark off.
    bring(&mut j, &split).unwrap();
    assert_eq!(on(&j), 0, "MRG-split: a split set keeps the bracket mark");
    let homeless = crate::marks::put_in(&mut j, &marks, &split).unwrap();
    assert_eq!(on(&j), 0, "MRG-split: the bracket mark is put back on a split set");
    assert_eq!(homeless.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [900_000_925], "MRG-split: the mark of the split set is not homeless, so it is not dropped");
}

// --- what goes to the site ------------------------------------------------------------------------------------------

#[test]
fn sync_others_a_merged_set_is_reported_as_the_sets_the_game_logged() {
    let (tmp, mut j) = halves();
    let reported = || {
        let sets = crate::views::Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap().grouped_sets().unwrap();
        sets.into_iter().map(|set| (set.id, set.games.len(), set.closed_at, set.end)).collect::<Vec<_>>()
    };
    let before = reported();
    bring(&mut j, &[the_merge()]).unwrap();
    assert_eq!(merges::played_as(j.connection(), FIRST).unwrap(), Some(2));
    assert_eq!(reported(), before, "SYNC-others: the PC reports the merged set, not the sets the game logged");
}

#[test]
fn mrg_split_sticks_a_start_gg_merge_never_beats_a_split_whatever_its_time() {
    let (a, b): (&[&str], &[&str]) = (&["a0", "a1", "a2"], &["b0", "b1"]);
    let by_startgg = |at| Choice { by: By::Startgg, ..choice(at, Kind::Merge, &[a, b]) };
    // The web's look merged, the player split there, and the PC's look merged later.
    let night = [by_startgg(1), choice(2, Kind::Split, &[a, b]), by_startgg(3)];
    assert_eq!(merges::merged(&night), Vec::<Vec<Vec<String>>>::new(), "MRG-split-sticks: a later start.gg merge beat the Split");
    assert_eq!(merges::joins(&night).get("b0"), Some(&false), "MRG-split-sticks: the web's grouping follows the later start.gg merge");
    let again = [night.as_slice(), &[choice(4, Kind::Merge, &[a, b])]].concat();
    assert_eq!(merges::merged(&again), [groups(&[a, b])], "a Merge by hand after the Split holds");
}

#[test]
fn mrg_split_a_lobby_logged_again_after_the_merge_splits_with_its_late_game() {
    let (_tmp, mut j) = halves();
    bring(&mut j, &[the_merge()]).unwrap();
    // The second lobby goes on after the merge, and the player splits before anything folds it back.
    play_set(&mut j, SECOND, DAY + 5 * 60_000, &games(SECOND, 2, &[true]), true);
    assert!(bring(&mut j, &[the_merge(), the_split()]).unwrap(), "MRG-split: the split of a lobby logged again failed");
    let ids: Vec<String> = sets(&j).into_iter().map(|(id, won, lost, _)| format!("{id} {won}-{lost}")).collect();
    assert_eq!(ids, [format!("{FIRST} 2-1"), format!("{SECOND} 2-1")], "MRG-split: the late game is not with its lobby");
}

#[test]
fn mrg_apply_a_late_game_of_the_merged_away_lobby_gives_the_merged_set_its_end() {
    let (_tmp, mut j) = halves();
    bring(&mut j, &[the_merge()]).unwrap();
    play_set(&mut j, SECOND, DAY + 5 * 60_000, &games(SECOND, 2, &[true]), false);
    bring(&mut j, &[the_merge()]).unwrap();
    let closed: Option<i64> = j.connection().query_row("SELECT closed_at FROM sets WHERE series_id = ?1", [FIRST], |r| r.get(0)).unwrap();
    assert_eq!(closed, None, "MRG-apply: the merged set is over while its last lobby still goes on");
}
