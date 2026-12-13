//! Sets as PCs saw them, in the journals of everyone in them.

use std::collections::{BTreeMap, BTreeSet};

use journal_core::sets::SetGame;
use journal_store::db::Db;
use journal_store::totals::{read_kept, recompute_from_rows};
use serde_json::{json, Value};

use crate::host::Act;
use crate::pc::End;
use crate::pc_tests::{linked, page, proof, report, set, two, ANA, ANA_AT, BO, BO_AT, CODED, MIN, NOW};
use crate::sets::{told, Said, Told};
use crate::testworld::World;

// --- what a report decides --------------------------------------------------------------------------------

/// A game of `players` in cabinet `c`, the `i`th of a journal.
fn game(id: &str, i: i64, players: &[&str]) -> SetGame {
    let players = players.iter().map(|p| p.to_string()).collect();
    SetGame { game: id.into(), lobby: "l".into(), cabinet: "c".into(), players, started_ms: i * 10 * MIN, ended_ms: i * 10 * MIN + 3 * MIN }
}

/// `n` games of me against x: `a`, `b`, `c`...
fn games(n: usize) -> Vec<SetGame> {
    ["a", "b", "c", "d", "e"][..n].iter().enumerate().map(|(i, id)| game(id, i as i64, &["me", "x"])).collect()
}

/// A set as `player`'s PC reported it at `at`.
fn by(player: &str, set: &str, games: &[&str], end: End, at: i64) -> Vec<Said> {
    let one = |(idx, game): (usize, &&str)| Said { game: game.to_string(), player: player.into(), set: set.into(), idx: idx as i64, end, at };
    games.iter().enumerate().map(one).collect()
}

fn joins(held: &[SetGame], reports: &[Vec<Said>]) -> Vec<Option<bool>> {
    told("me", held, &reports.concat()).into_iter().map(|told| told.joins).collect()
}

const YES: Option<bool> = Some(true);
const NO: Option<bool> = Some(false);

#[test]
fn sets_feed_a_reported_game_continues_the_one_before_it_or_not() {
    let held = games(5);
    let reports = [by("me", "s1", &["a", "b"], End::Open, 1), by("me", "s2", &["c", "d"], End::Cut, 1)];
    assert_eq!(joins(&held, &reports), [NO, YES, NO, YES, None]);
    let over = [by("me", "s1", &["a", "b"], End::Over, 1)];
    assert_eq!(joins(&held, &over), [NO, YES, NO, None, None], "nothing continues a set that is over");
    assert_eq!(joins(&held, &[]), [None; 5]);
    let whole = told("me", &held, &over.concat());
    assert_eq!((whole[0].first, whole[1].first), (true, false));
    assert_eq!((whole[1].end, whole[2]), (Some(End::Over), Told { joins: NO, ..Told::default() }));
}

#[test]
fn sets_feed_a_set_whose_first_games_are_not_here_is_still_one() {
    let held = games(3);
    let told = told("me", &held, &by("me", "s", &["before", "a", "b"], End::Over, 1));
    assert_eq!((told[0].first, told[1].joins, told[2].joins), (false, YES, NO));
}

#[test]
fn sets_refuse_a_report_that_does_not_fit_the_games() {
    let mut held = games(4);
    let fits = [by("x", "s", &["a", "b", "c"], End::Cut, 1)];
    assert_eq!(joins(&held, &fits), [NO, YES, YES, None]);
    for (why, games) in [("a skipped game", ["a", "c", "d"]), ("the wrong order", ["b", "a", "c"])] {
        assert_eq!(joins(&held, &[by("x", "s", &games, End::Cut, 1)]), [None; 4], "{why}");
    }
    assert_eq!(joins(&held, &[by("stranger", "s", &["a", "b"], End::Cut, 1)]), [None; 4], "someone who was not there");
    type Change = fn(&mut SetGame);
    let changes: [(&str, Change); 3] = [
        ("other players", |game| game.players = vec!["me".into(), "x".into(), "y".into()]),
        ("another lobby", |game| game.lobby = "l2".into()),
        ("another cabinet", |game| game.cabinet = "c2".into()),
    ];
    for (why, change) in changes {
        let was = held[1].clone();
        change(&mut held[1]);
        assert_eq!(joins(&held, &fits), [None; 4], "{why}");
        held[1] = was;
    }
    let one_bad = [by("x", "s1", &["b", "a"], End::Cut, 1), by("x", "s2", &["c", "d"], End::Cut, 1)];
    assert_eq!(joins(&held, &one_bad), [None, None, NO, YES], "the rest of what they said is kept");
}

#[test]
fn opp_own_their_own_pc_comes_before_the_others_and_of_those_the_last_to_speak() {
    let held: Vec<SetGame> = games(3).into_iter().map(|g| SetGame { players: vec!["me".into(), "x".into(), "y".into()], ..g }).collect();
    let split = by("x", "s1", &["a"], End::Over, 9);
    let joined = by("y", "s2", &["a", "b"], End::Cut, 5);
    assert_eq!(joins(&held, &[split.clone(), joined.clone()]), [NO, NO, None]);
    let later = by("y", "s2", &["a", "b"], End::Cut, 10);
    assert_eq!(joins(&held, &[split.clone(), later]), [NO, YES, None]);
    let own = by("me", "s3", &["a", "b", "c"], End::Cut, 1);
    assert_eq!(joins(&held, &[split, joined, own]), [NO, YES, YES]);
}

// --- in a journal -----------------------------------------------------------------------------------------

/// Someone's sets in order, each the ids of its games, with a `.` after one that is closed.
pub(super) fn sets_of(world: &World, coded: &str) -> Vec<String> {
    let sql = "SELECT group_concat(g.game_id, '') || CASE WHEN s.closed_at IS NULL THEN '' ELSE '.' END \
               FROM sets s JOIN (SELECT * FROM games ORDER BY started_at) g ON g.series_id = s.series_id \
               GROUP BY s.series_id ORDER BY s.started_at";
    let db = world.journal(coded);
    let mut statement = db.prepare(sql).unwrap();
    let rows = statement.query_map([], |r| r.get(0)).unwrap();
    rows.map(|row| row.unwrap()).collect()
}

fn rev(world: &World) -> i64 {
    world.journal(CODED).query_row("SELECT value FROM web_meta WHERE key = 'rev'", [], |r| r.get::<_, String>(0)).unwrap().parse().unwrap()
}

/// The games start at these minutes, all of Ana and p2 against Bo and p1.
fn plays(world: &World, games: &[(&str, i64)]) {
    for (id, at) in games {
        world.plays(id, NOW + at * MIN, ["p1", BO, "p2", ANA]);
    }
}

/// Ana with three games imported that the guess cuts in two: the second starts 8 minutes after the first ended, the
/// third 12 after the second. Her PC's key is the second part.
fn cut_in_two() -> (World, String) {
    let world = two();
    plays(&world, &[("a", -100), ("b", -87), ("c", -70)]);
    page(&world, ANA_AT, "import", json!({}));
    world.run();
    assert_eq!(sets_of(&world, CODED), ["ab.", "c."]);
    let key = linked(&world, ANA_AT, "PC");
    (world, key)
}

fn says(world: &World, key: &str, sets: &[Value]) {
    let answer = report(world, key, sets);
    assert_eq!((answer.status, &answer.body["whose"]), (200, &json!("yours")));
}

#[test]
fn sets_again_a_report_makes_the_journal_again_once_and_the_same_one_changes_nothing() {
    let (world, key) = cut_in_two();
    let whole = [set("s", &["a", "b", "c"], NOW - 66 * MIN, "over")];
    says(&world, &key, &whole);
    let asked = world.riot.borrow().asked.len();
    world.run();
    assert_eq!(sets_of(&world, CODED), ["abc."]);
    let series: String = world.journal(CODED).query_row("SELECT series_id FROM sets", [], |r| r.get(0)).unwrap();
    assert_eq!((series.as_str(), world.riot.borrow().asked.len()), ("a", asked), "named by its first game, with nothing asked of Riot");
    let (before, all) = (rev(&world), world.dump(CODED, false));
    says(&world, &key, &whole);
    world.run();
    assert_eq!((rev(&world), world.dump(CODED, false)), (before, all));
}

#[test]
fn sets_same_what_the_guess_already_had_or_games_not_here_make_nothing_again() {
    let (world, key) = cut_in_two();
    let before = rev(&world);
    let sets = [set("s1", &["a", "b"], 1, "over"), set("s2", &["c"], 2, "over"), set("s3", &["x", "y"], 3, "over")];
    says(&world, &key, &sets);
    world.run();
    assert_eq!((sets_of(&world, CODED), rev(&world)), (vec!["ab.".into(), "c.".into()], before));
    assert_eq!(world.meta(CODED, "check_sets"), None);
}

#[test]
fn sets_again_the_screens_say_so_until_it_is_whole_also_when_another_report_comes_meanwhile() {
    let world = two();
    let many: Vec<(String, i64)> = (0..450).map(|i| (format!("m{i:03}"), (i - 460) * 60)).collect();
    plays(&world, &many.iter().map(|(id, at)| (id.as_str(), *at)).collect::<Vec<_>>());
    page(&world, ANA_AT, "import", json!({}));
    world.run();
    let key = linked(&world, ANA_AT, "PC");
    let rebuilding = || page(&world, ANA_AT, "me", json!({})).body["rebuilding"] == true;
    says(&world, &key, &[set("s", &["m000", "m001"], 1, "over")]);
    assert!(!rebuilding());
    world.next_alarm();
    assert!(rebuilding());
    assert_eq!(sets_of(&world, CODED).len(), 199, "the first 200 games are back");
    says(&world, &key, &[set("t", &["m002", "m003"], 2, "over")]);
    world.next_alarm();
    assert!(rebuilding());
    assert_eq!(sets_of(&world, CODED).len(), 198, "from the start again");
    says(&world, &key, &[set("u", &["m448", "m449"], 2, "over")]);
    world.next_alarm();
    assert_eq!(sets_of(&world, CODED).len(), 398, "what is not back yet comes in as reported: it goes on");
    world.run();
    assert!(!rebuilding());
    assert_eq!(sets_of(&world, CODED).len(), 447);
}

#[test]
fn sets_again_during_an_import_it_waits_for_the_rest() {
    let world = two();
    let many: Vec<(String, i64)> = (0..60).map(|i| (format!("m{i:02}"), (i - 70) * 60)).collect();
    plays(&world, &many.iter().map(|(id, at)| (id.as_str(), *at)).collect::<Vec<_>>());
    page(&world, ANA_AT, "import", json!({}));
    world.run_until(|world| sets_of(world, CODED).len() >= 20);
    let key = linked(&world, ANA_AT, "PC");
    says(&world, &key, &[set("s", &["m00", "m01"], 1, "over"), set("t", &["m58", "m59"], 1, "over")]);
    world.run_until(|world| sets_of(world, CODED).len() >= 40);
    assert_eq!(page(&world, ANA_AT, "me", json!({})).body["rebuilding"], false, "not torn down while more is coming");
    world.run();
    let sets = sets_of(&world, CODED);
    assert_eq!((sets.len(), sets[0].as_str(), sets[57].as_str()), (58, "m00m01.", "m58m59."));
}

#[test]
fn sets_again_a_set_left_out_as_cut_off_comes_in_once_it_is_known_to_be_whole() {
    let world = two();
    plays(&world, &[("x", -100), ("y", -92), ("z", -40)]);
    page(&world, ANA_AT, "import", json!({}));
    world.riot.borrow_mut().instead.extend(["x", "y", "z"].map(|id| (format!("/matches/{id}"), 429)));
    world.run_until(|world| world.meta(CODED, "import").as_deref() == Some("fetching"));
    // As if Riot's list were full.
    world.set_meta(CODED, "import_listed", "1000");
    world.riot.borrow_mut().instead.clear();
    world.run();
    assert_eq!(sets_of(&world, CODED), ["z."]);
    let key = linked(&world, ANA_AT, "PC");
    says(&world, &key, &[set("s", &["y", "z"], 1, "cut")]);
    world.run();
    assert_eq!(sets_of(&world, CODED), ["yz."], "the one before it stays out");
    says(&world, &key, &[set("r", &["x"], 1, "over"), set("s", &["y", "z"], 1, "cut")]);
    world.run();
    assert_eq!(sets_of(&world, CODED), ["x.", "yz."]);
}

#[test]
fn sets_kept_reports_outlive_the_journal_being_made_again() {
    let (world, key) = cut_in_two();
    says(&world, &key, &[set("s", &["a", "b", "c"], 1, "over")]);
    world.run();
    crate::tests::make_old(&world);
    page(&world, ANA_AT, "me", json!({}));
    world.run();
    assert_eq!(sets_of(&world, CODED), ["abc."]);
}

/// Ana, with a game that started a minute after she connected.
fn playing() -> (World, String) {
    let world = two();
    plays(&world, &[("a", 1)]);
    look_at(&world, 7);
    assert_eq!(sets_of(&world, CODED), ["a"]);
    let key = linked(&world, ANA_AT, "PC");
    (world, key)
}

/// Ana opens the page at that minute.
fn look_at(world: &World, minute: i64) {
    world.now_ms.set(NOW + minute * MIN);
    page(world, ANA_AT, "me", json!({}));
    world.run_until(|world| world.alarm_of(CODED).is_none_or(|at| at > NOW + (minute + 1) * MIN));
}

#[test]
fn sets_over_the_set_closes_once_it_is_said_to_be_over() {
    let (world, key) = playing();
    says(&world, &key, &[set("s", &["a"], NOW + 6 * MIN, "open")]);
    world.run();
    assert_eq!(sets_of(&world, CODED), ["a"]);
    says(&world, &key, &[set("s", &["a"], NOW + 6 * MIN, "over")]);
    world.run();
    assert_eq!(sets_of(&world, CODED), ["a."]);
}

#[test]
fn sets_silent_a_set_said_to_go_on_closes_after_half_an_hour_without_a_game() {
    let (world, key) = playing();
    says(&world, &key, &[set("s", &["a"], NOW + 6 * MIN, "open")]);
    world.run();
    // It ended at 5:37.
    look_at(&world, 35);
    assert_eq!(sets_of(&world, CODED), ["a"]);
    look_at(&world, 36);
    assert_eq!(sets_of(&world, CODED), ["a."]);
    plays(&world, &[("b", 40)]);
    says(&world, &key, &[set("s", &["a", "b"], NOW + 45 * MIN, "open")]);
    look_at(&world, 46);
    assert_eq!(sets_of(&world, CODED), ["ab"], "and a reported game still joins it");
}

#[test]
fn sets_cut_a_game_nobody_reported_joins_by_the_time_between() {
    let (world, key) = playing();
    says(&world, &key, &[set("s", &["a"], NOW + 6 * MIN, "cut")]);
    plays(&world, &[("b", 13), ("c", 30)]);
    look_at(&world, 36);
    assert_eq!(sets_of(&world, CODED), ["ab.", "c"]);
}

// --- a game that just ended -------------------------------------------------------------------------------

/// How many seconds after `from` Riot was asked for its list, from the calls the gate let out for nothing else.
fn looks(world: &World, from: i64) -> Vec<i64> {
    world.calls_out.borrow().iter().filter(|(at, n)| *at >= from && *n == 1).map(|(at, _)| (at - from) / 1000).collect()
}

/// Ana, connected, with nothing played, at 10 minutes; her PC's key.
fn waiting() -> (World, String, i64) {
    let world = two();
    let key = linked(&world, ANA_AT, "PC");
    let from = NOW + 10 * MIN;
    world.now_ms.set(from);
    (world, key, from)
}

#[test]
fn fast_ask_a_finished_game_is_looked_for_at_once_and_at_each_step_until_the_last() {
    let (world, key, from) = waiting();
    page(&world, ANA_AT, "me", json!({}));
    world.run();
    let looked = looks(&world, from).len();
    assert_eq!(looked, 1, "the visit's own");
    assert_eq!(report(&world, &key, &[set("s", &["a"], from - 1000, "open")]).body["whose"], "unknown");
    world.run();
    assert_eq!(looks(&world, from)[looked..], [0, 5, 15, 35, 75, 155, 455], "past the once a minute of a visit");
    assert_eq!((world.meta(CODED, "awaited"), world.alarm_of(CODED)), (None, None));
}

#[test]
fn fast_ask_it_ends_when_the_game_is_in_and_says_how_long_riot_took() {
    let (world, key, from) = waiting();
    report(&world, &key, &[set("s", &["a"], from - 1000, "open")]);
    world.run_until(|world| world.now_ms.get() >= from + 15_000);
    plays(&world, &[("a", 5)]);
    world.run();
    assert_eq!(sets_of(&world, CODED), ["a"]);
    assert_eq!((world.meta(CODED, "awaited"), world.now_ms.get()), (None, from + 35_000));
    assert_eq!(*world.logged.borrow(), ["a reported game was in after 35 s"]);
}

#[test]
fn fast_ask_an_old_game_one_that_is_in_and_the_same_one_again_start_nothing() {
    let (world, key, from) = waiting();
    report(&world, &key, &[set("s", &["a"], from - 15 * MIN, "open")]);
    world.run();
    assert_eq!(world.meta(CODED, "awaited"), None);
    plays(&world, &[("b", 2)]);
    look_at(&world, 10);
    report(&world, &key, &[set("t", &["b"], from - 1000, "open")]);
    world.run();
    assert_eq!(world.meta(CODED, "awaited"), None);
    report(&world, &key, &[set("u", &["c"], from - 1000, "open")]);
    world.run_until(|world| world.now_ms.get() >= from + 15_000);
    let before = world.meta(CODED, "awaited");
    report(&world, &key, &[set("u", &["c"], from - 1000, "over")]);
    assert_eq!(world.meta(CODED, "awaited"), before, "its steps go on");
}

#[test]
fn fast_ask_riot_down_is_looked_for_at_the_next_step_and_a_refused_key_stops() {
    for status in [503, 403] {
        let (world, key, from) = waiting();
        world.riot.borrow_mut().instead.push(("/ids".into(), status));
        report(&world, &key, &[set("s", &["a"], from - 1000, "open")]);
        world.run_until(|world| world.now_ms.get() >= from + 600_000 || world.alarm_of(CODED).is_none());
        let asked = looks(&world, from).len();
        assert!(if status == 403 { asked == 1 } else { (7..14).contains(&asked) }, "{status}: {asked}");
        assert_eq!(world.meta(CODED, "awaited"), None, "{status}");
    }
}

#[test]
fn fast_ask_trouble_before_the_look_does_not_bring_the_next_try_forward() {
    let (world, key, from) = waiting();
    report(&world, &key, &[set("s", &["a"], from - 1000, "open")]);
    world.index.execute_batch("ALTER TABLE pc_sets RENAME TO away").unwrap();
    for _ in 0..3 {
        let before = world.now_ms.get();
        world.next_alarm();
        assert!(world.alarm_of(CODED).unwrap() >= before + 30_000);
    }
    world.index.execute_batch("ALTER TABLE away RENAME TO pc_sets").unwrap();
    plays(&world, &[("a", 1)]);
    world.run();
    assert_eq!(sets_of(&world, CODED), ["a"]);
}

#[test]
fn fast_order_newer_games_wait_behind_one_riot_lists_and_does_not_have_yet() {
    let (world, key, from) = waiting();
    plays(&world, &[("n", 2), ("o", 8)]);
    world.riot.borrow_mut().instead.push(("/matches/n".into(), 404));
    report(&world, &key, &[set("s", &["n"], from - 5 * MIN, "open")]);
    report(&world, &key, &[set("s", &["n", "o"], from - 1000, "open")]);
    world.run_until(|world| world.riot.borrow().asked_for("/matches/n") == 2);
    // A visit between two looks.
    world.now_ms.set(from + 7_000);
    page(&world, ANA_AT, "me", json!({}));
    world.next_alarm();
    assert_eq!((sets_of(&world, CODED).len(), world.riot.borrow().asked_for("/matches/o")), (0, 0));
    world.riot.borrow_mut().instead.clear();
    world.run();
    assert_eq!(sets_of(&world, CODED), ["no"]);
    assert_eq!((world.now_ms.get(), world.meta(CODED, "rebuild")), (from + 15_000, None));
    let begun = world.journal(CODED).query_row("SELECT count(*) FROM web_matches WHERE state = 'stored'", [], |r| r.get::<_, i64>(0));
    assert_eq!(begun.unwrap(), 0);
}

#[test]
fn fast_order_after_the_last_step_a_game_that_never_comes_holds_up_no_other() {
    let (world, key, from) = waiting();
    plays(&world, &[("n", 2), ("o", 8)]);
    world.riot.borrow_mut().instead.push(("/matches/n".into(), 404));
    report(&world, &key, &[set("s", &["n"], from - 1000, "open")]);
    world.run_until(|world| !sets_of(world, CODED).is_empty());
    assert_eq!((sets_of(&world, CODED), world.now_ms.get()), (vec!["o".to_string()], from + 455_000));
}

#[test]
fn fast_order_during_an_import_it_waits_its_turn() {
    let world = two();
    let many: Vec<(String, i64)> = (0..60).map(|i| (format!("m{i:02}"), (i - 70) * 60)).collect();
    plays(&world, &many.iter().map(|(id, at)| (id.as_str(), *at)).collect::<Vec<_>>());
    page(&world, ANA_AT, "import", json!({}));
    world.run_until(|world| sets_of(world, CODED).len() >= 20);
    let key = linked(&world, ANA_AT, "PC");
    plays(&world, &[("new", 1)]);
    report(&world, &key, &[set("s", &["new"], world.now_ms.get(), "open")]);
    world.run_until(|world| {
        assert_eq!(world.meta(CODED, "rebuild"), None);
        sets_of(world, CODED).len() == 61
    });
    assert_eq!(sets_of(&world, CODED)[60], "new");
}

#[test]
fn sets_over_said_before_its_last_game_is_here_it_closes_once_the_game_is() {
    let (world, key) = playing();
    let now = world.now_ms.get();
    says(&world, &key, &[set("s", &["a", "b"], now - 1000, "over")]);
    world.run_until(|world| world.now_ms.get() >= now + 35_000);
    assert_eq!(sets_of(&world, CODED), ["a"], "open while a reported game is to come");
    plays(&world, &[("b", 6)]);
    world.run();
    assert_eq!(sets_of(&world, CODED), ["ab."]);
}

#[test]
fn sets_over_closes_without_a_game_that_is_given_up() {
    let (world, key) = playing();
    says(&world, &key, &[set("s", &["a", "b"], world.now_ms.get() - 1000, "over")]);
    world.run();
    assert_eq!(sets_of(&world, CODED), ["a."]);
    plays(&world, &[("b", 30)]);
    look_at(&world, 40);
    assert_eq!(sets_of(&world, CODED), ["ab."], "and it still joins its set, late");
}

// --- the other players in them ----------------------------------------------------------------------------

const CODED_BO: &str = "^bo-2";

/// Ana and Bo with the games `cut_in_two` has, both journals cut in two. Ana's PC's key.
fn both_cut() -> (World, String) {
    let (world, key) = cut_in_two();
    page(&world, BO_AT, "import", json!({}));
    world.run();
    assert_eq!(sets_of(&world, CODED_BO), ["ab.", "c."]);
    (world, key)
}

const WHOLE: [&str; 3] = ["a", "b", "c"];

#[test]
fn opp_sets_a_report_mends_the_set_in_the_journal_of_everyone_in_it() {
    let (world, key) = both_cut();
    says(&world, &key, &[set("s", &WHOLE, 1, "over")]);
    world.run();
    assert_eq!((sets_of(&world, CODED), sets_of(&world, CODED_BO)), (vec!["abc.".into()], vec!["abc.".into()]));
}

#[test]
fn opp_later_who_imports_after_the_report_gets_the_set_whole() {
    let (world, key) = cut_in_two();
    says(&world, &key, &[set("s", &WHOLE, 1, "over")]);
    page(&world, BO_AT, "import", json!({}));
    world.run_until(|world| !sets_of(world, CODED_BO).is_empty());
    assert_eq!(sets_of(&world, CODED_BO)[0][..3], *"abc", "whole from the first");
}

#[test]
fn opp_later_a_correction_and_a_withdrawal_reach_them_too() {
    let (world, key) = both_cut();
    let after = |sets: &[Value]| {
        says(&world, &key, sets);
        world.run();
        sets_of(&world, CODED_BO)
    };
    assert_eq!(after(&[set("s", &WHOLE, 1, "over")]), ["abc."]);
    assert_eq!(after(&[set("s", &["a"], 1, "over"), set("t", &["b", "c"], 1, "over")]), ["a.", "bc."]);
    assert_eq!(report(&world, &key, &[json!({ "id": "t", "games": [] })]).status, 200);
    world.run();
    assert_eq!(sets_of(&world, CODED_BO), ["a.", "b.", "c."], "a's set is over, and nobody joins b and c: 12 minutes");
}

#[test]
fn opp_own_the_others_pc_changes_nothing_their_own_said() {
    let (world, key) = both_cut();
    let bos = linked(&world, BO_AT, "Bo's");
    says(&world, &bos, &[set("s", &["a"], 1, "over"), set("t", &["b", "c"], 1, "over")]);
    world.run();
    says(&world, &key, &[set("s", &WHOLE, 1, "over")]);
    world.run();
    assert_eq!((sets_of(&world, CODED), sets_of(&world, CODED_BO)), (vec!["abc.".into()], vec!["a.".into(), "bc.".into()]));
}

#[test]
fn opp_fast_their_new_game_is_looked_for_as_soon_as_it_is_known() {
    let (world, key) = both_cut();
    says(&world, &key, &[set("s", &WHOLE, 1, "over")]);
    world.run();
    world.now_ms.set(NOW + 10 * MIN);
    plays(&world, &[("new", 5)]);
    says(&world, &key, &[set("u", &["new"], NOW + 10 * MIN - 1000, "open")]);
    let before = world.riot.borrow().asked_for("/matches/new");
    let calls = world.calls.borrow().len();
    world.run();
    assert_eq!((sets_of(&world, CODED), sets_of(&world, CODED_BO)), (vec!["abc.".into(), "new".into()], vec!["abc.".into(), "new".into()]));
    assert_eq!((world.now_ms.get(), world.riot.borrow().asked_for("/matches/new") - before), (NOW + 10 * MIN, 1));
    assert_eq!(world.meta(CODED_BO, "awaited"), None);
    let told = world.calls.borrow()[calls..].iter().filter(|call| matches!(call.act, Act::Reported { .. })).count();
    assert_eq!(told, 1, "Bo is, once");
}

#[test]
fn opp_fast_who_was_not_in_the_newest_set_looks_for_nothing() {
    let (world, key) = both_cut();
    world.run();
    world.now_ms.set(NOW + 10 * MIN);
    says(&world, &key, &[set("s", &WHOLE, 1, "over"), set("u", &["elsewhere"], NOW + 10 * MIN, "open")]);
    assert_eq!((world.meta(CODED, "awaited").is_some(), world.meta(CODED_BO, "awaited")), (true, None));
}

#[test]
fn leave_all_disconnecting_deletes_keys_codes_and_reports_and_the_others_go_back_to_the_guess() {
    let (world, key) = both_cut();
    says(&world, &key, &[set("s", &WHOLE, 1, "over")]);
    world.run();
    page(&world, ANA_AT, "pc-code", proof(&world, "secret"));
    assert_eq!(page(&world, ANA_AT, "disconnect", json!({})).body["state"], "connect");
    for table in ["pcs", "pc_codes", "pc_sets"] {
        let left = world.index.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0));
        assert_eq!(left.unwrap(), 0, "{table}");
    }
    world.run();
    assert_eq!(sets_of(&world, CODED_BO), ["ab.", "c."]);
    assert_eq!(report(&world, &key, &[]).status, 401);
}

#[test]
fn leave_all_one_that_stopped_halfway_still_tells_the_others() {
    let (world, key) = both_cut();
    says(&world, &key, &[set("s", &WHOLE, 1, "over")]);
    world.run();
    world.wipe_fails.set(true);
    assert_eq!(page(&world, ANA_AT, "disconnect", json!({})).status, 500);
    world.index.execute("INSERT INTO pc_sets VALUES ('a', '^an^a-1', 's', 0, 'over', 1, 1, 1)", []).unwrap();
    world.wipe_fails.set(false);
    page(&world, ANA_AT, "me", json!({}));
    world.run();
    assert_eq!(sets_of(&world, CODED_BO), ["ab.", "c."]);
    assert!(!world.everything().contains("^an^a-1 "));
    let left = world.index.query_row("SELECT count(*) FROM pc_sets", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(left, 0);
}

#[test]
fn leave_all_a_report_on_its_way_in_leaves_nothing_behind() {
    let (world, _) = both_cut();
    world.index.execute("UPDATE players SET leaving = 1 WHERE player = '^an^a-1'", []).unwrap();
    let late = crate::pc::Report { id: "s".into(), games: vec!["a".into()], ended_ms: 1, end: End::Over };
    crate::testworld::block_on(crate::index::put_sets(&world, CODED, &[&late])).unwrap();
    let left = world.index.query_row("SELECT count(*) FROM pc_sets", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(left, 0);
}

#[test]
fn leave_all_a_report_deletes_only_its_own_marks_and_none_of_someone_leaving() {
    let (world, _) = both_cut();
    let marks = "INSERT INTO pc_sets VALUES ('a', '^an^a-1', 's', 0, 'over', 1, 1, 1), ('b', '^an^a-1', 't', 0, 'over', 1, 1, 1)";
    world.index.execute(marks, []).unwrap();
    let left = |leaving: i64| {
        world.index.execute("UPDATE players SET leaving = ?1 WHERE player = '^an^a-1'", [leaving]).unwrap();
        crate::testworld::block_on(crate::index::drop_gone(&world, CODED, &["s".to_string()])).unwrap();
        world.index.query_row("SELECT group_concat(set_id) FROM pc_sets", [], |r| r.get::<_, String>(0)).unwrap()
    };
    assert_eq!([left(1), left(0)], ["s,t", "t"]);
}

#[test]
fn leave_all_who_asks_to_be_forgotten_takes_their_reports_along() {
    let (world, key) = both_cut();
    says(&world, &key, &[set("s", &WHOLE, 1, "over")]);
    world.run();
    crate::tests::forget(&world, ANA);
    assert_eq!(sets_of(&world, CODED_BO), ["ab.", "c."]);
    assert!(!world.everything().contains(CODED));
}

// --- everything at once -----------------------------------------------------------------------------------

/// A client summary under the API's names.
fn as_api(summary: &Value) -> Value {
    match summary {
        Value::Array(items) => items.iter().map(as_api).collect(),
        Value::Object(fields) => {
            let renamed = fields.iter().filter(|(key, _)| !["SeriesInfo", "RankInfo"].contains(&key.as_str())).map(|(key, value)| {
                let name = if key == "PUUID" { "puuid".to_string() } else { key[..1].to_lowercase() + &key[1..] };
                // The API keeps the client's names below these two.
                let value = if key == "ChampionData" || key == "Champions" { value.clone() } else { as_api(value) };
                (name, value)
            });
            Value::Object(renamed.collect())
        }
        other => other.clone(),
    }
}

/// Imports the summaries in `dir` as Riot's matches, with or without each game's real set reported. How many of the
/// real sets came out whole and alone, how many there are, and how many sets the journal has.
fn exact(dir: &std::path::Path, reported: bool) -> (usize, usize, usize) {
    let mut played: Vec<(i64, String, String, Vec<String>, Value)> = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let summary: Value = serde_json::from_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap()).unwrap();
        let text = |path: &str| summary.pointer(path).and_then(Value::as_str).unwrap().to_lowercase();
        let start = journal_core::sets::utc_ms(summary.pointer("/Stats/GameStartUtc").unwrap().as_str().unwrap()).unwrap();
        let players = summary["Stats"]["PlayerData"].as_array().unwrap().iter().map(|p| p["PUUID"].as_str().unwrap().to_string()).collect();
        played.push((start, text("/GameInfo/GameID"), text("/SeriesInfo/SeriesID"), players, json!({ "info": as_api(&summary) })));
    }
    played.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let everyone = played.iter().map(|(_, _, _, players, _)| players.iter().cloned().collect::<BTreeSet<_>>());
    let own = everyone.reduce(|a, b| &a & &b).unwrap().into_iter().next().unwrap();
    let coded = journal_core::api::coded_id(&own);

    let world = World::new();
    world.riot_knows(ANA_AT, "Ana#LAN", &own);
    let mut real: BTreeMap<&str, (Vec<&str>, i64)> = BTreeMap::new();
    for (start, id, series, players, json) in &played {
        world.riot.borrow_mut().matches.insert(id.clone(), (*start, players.clone(), json.to_string()));
        let set = real.entry(series).or_default();
        set.0.push(id);
        set.1 = *start;
    }
    page(&world, ANA_AT, "connect", json!({}));
    page(&world, ANA_AT, "import", json!({}));
    world.run();
    if reported {
        let key = linked(&world, ANA_AT, "PC");
        let sets: Vec<Value> = real.iter().map(|(id, (games, at))| set(id, games, *at, "over")).collect();
        says(&world, &key, &sets);
        world.run();
    }
    page(&world, ANA_AT, "me", json!({}));
    let db = world.journal(&coded);
    let db: &dyn Db = &*db;
    assert_eq!(read_kept(db).unwrap(), recompute_from_rows(db).unwrap(), "the totals equal the rows");
    let mut made: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let rows: Vec<(String, String)> = db.rows("SELECT series_id, game_id FROM games ORDER BY started_at, game_id", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(rows.len(), played.len(), "every game is in");
    for (series, game) in rows {
        made.entry(series).or_default().push(game);
    }
    let whole = real.values().filter(|(games, _)| made.values().any(|set| set == games)).count();
    (whole, real.len(), made.len())
}

#[test]
fn sets_exact_every_set_of_the_recorded_games_comes_out_as_it_was_played() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/summaries");
    assert_eq!(exact(dir.as_ref(), true), (6, 6, 6));
    assert_eq!(exact(dir.as_ref(), false), (4, 6, 5), "the guess joins two of them");
}

/// One player's real summaries, unpacked, from the folder `JOURNALKO_EXACT_ORACLE` names.
#[test]
fn sets_exact_every_set_of_one_players_real_games_comes_out_as_it_was_played() {
    let Some(dir) = std::env::var_os("JOURNALKO_EXACT_ORACLE") else {
        eprintln!("SETS-exact: JOURNALKO_EXACT_ORACLE not set, no real game was looked at");
        return;
    };
    let (guessed, reported) = (exact(dir.as_ref(), false), exact(dir.as_ref(), true));
    eprintln!("SETS-exact: {}/{} by the guess, {}/{} reported", guessed.0, guessed.1, reported.0, reported.1);
    assert!(guessed.0 < guessed.1, "nothing here that the guess gets wrong, so this proves nothing");
    assert_eq!((reported.0, reported.2), (reported.1, reported.1));
}
