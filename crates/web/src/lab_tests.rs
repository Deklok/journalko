//! Training from a linked PC: whose it is, what is kept of it, and what becomes of it.

use journal_store::totals::{read_kept, recompute_from_rows, KeptTotals};
use serde_json::{json, Value};

use crate::pc_tests::{linked, page, pc, report, set, two, ANA, ANA_AT, BO, BO_AT, CODED, MIN, NOW};
use crate::testworld::World;
use crate::tests::make_old;

/// Ana and Bo, connected, with Ana's games: one against Bo, one with Bo at her side, and two without Bo.
fn played() -> World {
    let world = two();
    for (i, players) in [["p1", BO, "p2", ANA], ["p3", "p4", BO, ANA], ["p5", "p6", "p7", ANA], ["p5", "p6", "p8", ANA]].into_iter().enumerate() {
        world.plays(&format!("m{i}"), NOW - (600 - 60 * i as i64) * MIN, players);
    }
    for email in [ANA_AT, BO_AT] {
        page(&world, email, "import", json!({}));
    }
    world.run();
    world
}

/// Ana, with a PC linked.
fn anas() -> (World, String) {
    let world = played();
    let key = linked(&world, ANA_AT, "PC");
    (world, key)
}

const PROOF: [&str; 3] = ["m0", "m1", "m2"];

/// A training game of ten minutes, eight of them active, `ago` minutes ago.
fn trained(id: &str, series: &str, ago: i64) -> Value {
    let start = NOW - ago * MIN;
    json!({ "id": id, "series": series, "startMs": start, "endMs": start + 10 * MIN, "activeMs": 8 * MIN, "point": "lux", "assist": "vi", "fuse": "2x-assist" })
}

fn with(mut row: Value, change: Value) -> Value {
    row.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    row
}

/// The answer to one call: `sure`.
fn sends(world: &World, key: &str, proof: &[&str], games: &[Value], gone: &[&str]) -> bool {
    let answer = pc(world, key, "lab", json!({ "proof": proof, "games": games, "gone": gone }));
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    answer.body["sure"].as_bool().unwrap()
}

/// The ids kept for a player, and those in their journal.
fn kept(world: &World, player: &str) -> [String; 2] {
    let db = world.journal(player);
    ["web_lab", "lab_games"].map(|table| {
        let sql = format!("SELECT coalesce(group_concat(game_id, ' '), '') FROM (SELECT game_id FROM {table} ORDER BY 1)");
        db.query_row(&sql, [], |r| r.get(0)).unwrap()
    })
}

/// Ana's kept totals, which are always those of her rows.
fn totals(world: &World) -> KeptTotals {
    let db = world.journal(CODED);
    let kept = read_kept(&*db).unwrap();
    assert_eq!(kept, recompute_from_rows(&*db).unwrap(), "the totals are the rows'");
    kept[CODED].clone()
}

fn training(world: &World, email: &str) -> Value {
    page(world, email, "me", json!({})).body["training"].clone()
}

fn rev(world: &World) -> String {
    world.meta(CODED, "rev").unwrap()
}

#[test]
fn lab_sure_training_is_kept_only_for_the_one_player_who_is_in_every_set() {
    let (world, key) = anas();
    let game = [trained("g1", "s1", 60)];
    let sure = |proof: &[&str]| sends(&world, &key, proof, &game, &[]);
    world.index.execute("INSERT INTO match_players VALUES ('deleted', ?1, 1)", [CODED]).unwrap();
    for (why, proof) in [
        ("nothing to go by", vec![]),
        ("games nobody here has", vec!["x1", "x2"]),
        ("one set: its opponent is in it too", vec!["m0"]),
        ("one set named twice", vec!["m0", "m0"]),
        ("one set whose others are not known", vec!["deleted"]),
        ("a duo who never played apart", vec!["m0", "m1"]),
        ("two sets against the same opponents", vec!["m2", "m3"]),
    ] {
        assert!(!sure(&proof), "{why}");
        assert_eq!(kept(&world, CODED), ["", ""], "{why}");
        assert_eq!(training(&world, ANA_AT), false, "{why}");
    }
    assert!(sure(&["m0", "m1", "m2", "x1"]), "a game not here yet doesn't count");
    assert_eq!(kept(&world, CODED), ["g1"; 2]);
    assert_eq!((training(&world, ANA_AT), training(&world, BO_AT)), (json!(true), json!(false)));
}

#[test]
fn lab_sure_a_pc_linked_to_who_played_against_its_player_keeps_nothing_for_either() {
    let world = played();
    let key = linked(&world, BO_AT, "Ana's PC");
    assert_eq!(report(&world, &key, &[set("s", &["m0"], 5, "over")]).body["whose"], "yours", "the sets' own check lets it in");
    let body = json!({ "proof": PROOF, "games": [trained("g1", "s1", 60)], "gone": [], "player": BO, "sure": true });
    assert_eq!(pc(&world, &key, "lab", body).body, json!({ "sure": false }));
    for (player, email) in [("^bo-2", BO_AT), (CODED, ANA_AT)] {
        assert_eq!((kept(&world, player), training(&world, email)), (["", ""].map(String::from), json!(false)), "{player}");
    }
}

#[test]
fn lab_sure_a_game_with_someone_deleted_proves_nothing_either_way() {
    let world = played();
    let came_back = "deleted-0123456789ab";
    for player in [came_back, "^bo-2"] {
        world.index.execute("INSERT INTO match_players VALUES ('old', ?1, 1)", [player]).unwrap();
    }
    let game = [trained("g1", "s1", 60)];
    assert!(!sends(&world, &linked(&world, BO_AT, "Ana's PC"), &["old", "m0"], &game, &[]), "Bo is in both, and Ana may be");
    assert!(sends(&world, &linked(&world, ANA_AT, "PC"), &["old", "m0", "m1", "m2"], &game, &[]), "hers, whoever was deleted");
}

#[test]
fn lab_sure_asking_first_costs_the_journal_nothing() {
    let (world, key) = anas();
    let calls = world.calls.borrow().len();
    assert!(sends(&world, &key, &PROOF, &[], &[]));
    assert_eq!(world.calls.borrow().len(), calls);
}

#[test]
fn lab_once_the_same_game_again_or_from_another_pc_counts_once() {
    let (world, key) = anas();
    let games = [trained("g1", "s1", 60), trained("g2", "s1", 45), trained("g3", "s2", 30)];
    sends(&world, &key, &PROOF, &games, &[]);
    let once = totals(&world);
    assert_eq!(once.lab_teams.len(), 1);
    assert_eq!((once.lab_teams[0].active_ms, once.lab_teams[0].sessions), (24 * MIN, 2));
    let (rows, before) = (world.dump(CODED, true), rev(&world));
    let (second, again) = (linked(&world, ANA_AT, "Another"), linked(&world, ANA_AT, "PC"));
    for key in [&second, &again] {
        assert!(sends(&world, key, &PROOF, &games, &[]));
    }
    assert_eq!((totals(&world), world.dump(CODED, true), rev(&world)), (once, rows, before), "and nothing is written");
    sends(&world, &second, &PROOF, &[trained("g4", "s3", 10)], &[]);
    assert_eq!(totals(&world).lab_teams[0].active_ms, 32 * MIN, "two PCs add up");
}

#[test]
fn lab_fix_a_corrected_game_takes_the_place_of_the_old_one() {
    let (world, key) = anas();
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60), trained("g2", "s1", 45)], &[]);
    let before = rev(&world);
    let fixed = with(trained("g1", "s1", 60), json!({ "activeMs": 2 * MIN, "assist": null, "fuse": null }));
    sends(&world, &key, &PROOF, &[fixed], &[]);
    let teams: Vec<(String, i64, i64)> = totals(&world).lab_teams.iter().map(|t| (t.team.clone(), t.active_ms, t.sessions)).collect();
    assert_eq!(teams, [("?+lux".to_string(), 2 * MIN, 1), ("lux+vi".to_string(), 8 * MIN, 1)]);
    assert_ne!(rev(&world), before, "the open page asks again");
}

#[test]
fn lab_gone_one_a_pc_takes_back_leaves_the_rows_and_the_totals() {
    let (world, key) = anas();
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60), trained("g2", "s1", 45)], &[]);
    sends(&world, &key, &PROOF, &[], &["g1", "never there"]);
    assert_eq!((kept(&world, CODED), totals(&world).lab_teams[0].active_ms), (["g2"; 2].map(String::from), 8 * MIN));
    let before = rev(&world);
    sends(&world, &key, &PROOF, &[], &["g1"]);
    assert_eq!(rev(&world), before);
    sends(&world, &key, &PROOF, &[], &["g2"]);
    assert_eq!((training(&world, ANA_AT), totals(&world).lab_teams.len()), (json!(false), 0));
}

#[test]
fn lab_bad_a_row_that_makes_no_sense_is_passed_over_and_the_rest_kept() {
    let (world, key) = anas();
    let long = |n: usize| "x".repeat(n);
    let tomorrow = world.now_ms.get() + 24 * 60 * MIN;
    let bad = [
        json!({ "id": "" }),
        json!({ "id": long(65) }),
        json!({ "id": null }),
        json!({ "series": "" }),
        json!({ "series": long(65) }),
        json!({ "point": long(41) }),
        json!({ "assist": long(41) }),
        json!({ "fuse": long(41) }),
        json!({ "startMs": 0 }),
        json!({ "endMs": NOW - 61 * MIN, "activeMs": 0 }),
        json!({ "endMs": tomorrow + 1 }),
        json!({ "activeMs": -1 }),
        json!({ "activeMs": 10 * MIN + 1 }),
        json!({ "startMs": "today" }),
    ];
    let count = bad.len();
    let mut games: Vec<Value> = bad.into_iter().enumerate().map(|(i, change)| with(trained(&format!("b{i}"), "s1", 60), change)).collect();
    games.insert(3, with(trained("fine", &long(64), 60), json!({ "point": long(40), "endMs": tomorrow, "more": 1 })));
    games.push(json!(7));
    assert!(sends(&world, &key, &PROOF, &games, &[]));
    assert_eq!(kept(&world, CODED), ["fine"; 2]);
    assert_eq!(world.logged.borrow().last().unwrap(), &format!("lab: {} of {} games not kept", count + 1, games.len()));
    for body in [json!({}), json!({ "proof": "m0" }), json!({ "proof": PROOF, "games": {} }), json!({ "proof": PROOF, "gone": [1] }), json!({ "proof": vec!["m0"; 51] })] {
        assert_eq!(pc(&world, &key, "lab", body.clone()).status, 400, "{body}");
    }
}

#[test]
fn lab_bad_past_the_limit_no_new_game_is_kept_and_a_corrected_one_is() {
    let (world, key) = anas();
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60)], &[]);
    let many = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 19998) \
                INSERT INTO web_lab SELECT 'm' || i, 's', 1, 2, 1, NULL, NULL, NULL FROM n";
    world.journal(CODED).execute_batch(many).unwrap();
    let fixed = with(trained("g1", "s1", 60), json!({ "activeMs": 1 }));
    sends(&world, &key, &PROOF, &[trained("last", "s2", 50), trained("over", "s2", 40), fixed], &[]);
    let held = |what: &str| world.journal(CODED).query_row(&format!("SELECT count(*) FROM web_lab WHERE {what}"), [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!([held("1"), held("game_id = 'last'"), held("game_id = 'over'"), held("game_id = 'g1' AND active_ms = 1")], [20_000, 1, 0, 1]);
    assert_eq!(world.logged.borrow().last().unwrap(), "lab: 1 of 3 games not kept");
}

#[test]
fn lab_rebuild_the_journal_made_again_has_the_same_training_and_what_came_meanwhile() {
    let (world, key) = anas();
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60), trained("g2", "s1", 45)], &[]);
    let before = world.dump(CODED, false);
    make_old(&world);
    world.ask(CODED, crate::host::Act::Poll).unwrap();
    assert_eq!(training(&world, ANA_AT), true, "also while it is made again");
    world.run();
    assert_eq!(world.dump(CODED, false), before);

    world.set_meta(CODED, "rebuild", "running");
    world.journal(CODED).execute_batch("DELETE FROM lab_games; DELETE FROM lab_team_totals; DELETE FROM lab_team_fuses").unwrap();
    assert!(sends(&world, &key, &PROOF, &[trained("g3", "s2", 30)], &["g1"]));
    assert_eq!(kept(&world, CODED), ["g2 g3", ""], "the journal is filled at the end");
    assert_eq!(training(&world, ANA_AT), true);
    world.run();
    assert_eq!((kept(&world, CODED), totals(&world).lab_teams[0].active_ms), (["g2 g3"; 2].map(String::from), 16 * MIN));
}

#[test]
fn lab_rebuild_a_journal_from_before_training_was_kept_takes_it() {
    let (world, key) = anas();
    let older = || {
        world.journal(CODED).execute_batch("DROP TABLE web_lab").unwrap();
        world.restart();
    };
    older();
    assert_eq!(training(&world, ANA_AT), false);
    older();
    make_old(&world);
    world.ask(CODED, crate::host::Act::Poll).unwrap();
    older();
    world.run();
    assert_eq!(page(&world, ANA_AT, "me", json!({})).body["rebuilding"], false);
    older();
    assert!(sends(&world, &key, &PROOF, &[trained("g1", "s1", 60)], &[]));
    assert_eq!((kept(&world, CODED), training(&world, ANA_AT)), (["g1"; 2].map(String::from), json!(true)));
}

#[test]
fn lab_sure_no_journal_is_made_for_training_and_the_pc_is_not_told_it_was_kept() {
    let (world, key) = anas();
    world.journal(CODED).execute_batch("DROP TABLE web_meta").unwrap();
    assert!(!sends(&world, &key, &PROOF, &[trained("g1", "s1", 60)], &[]));
    let made = "SELECT count(*) FROM sqlite_master WHERE name = 'web_meta'";
    assert_eq!(world.journal(CODED).query_row(made, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn lab_unlink_what_is_here_stays_and_nothing_more_is_taken() {
    let (world, key) = anas();
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60)], &[]);
    let id = page(&world, ANA_AT, "me", json!({})).body["pcs"][0]["id"].clone();
    page(&world, ANA_AT, "pc-unlink", json!({ "id": id }));
    let answer = pc(&world, &key, "lab", json!({ "proof": PROOF, "games": [trained("g2", "s2", 30)], "gone": ["g1"] }));
    assert_eq!((answer.status, answer.body), (401, json!({ "error": "not linked" })));
    assert_eq!((kept(&world, CODED), training(&world, ANA_AT)), (["g1"; 2].map(String::from), json!(true)));
}

#[test]
fn lab_leave_it_goes_with_the_journal_and_does_not_come_back_with_the_player() {
    for forgotten in [false, true] {
        let (world, key) = anas();
        sends(&world, &key, &PROOF, &[trained("the-training", "s1", 60)], &[]);
        assert!(world.everything().contains("the-training"));
        if forgotten {
            crate::tests::forget(&world, ANA);
        } else {
            page(&world, ANA_AT, "disconnect", json!({}));
        }
        assert!(!world.everything().contains("the-training"), "forgotten: {forgotten}");
        if !forgotten {
            page(&world, ANA_AT, "connect", json!({}));
            assert_eq!(training(&world, ANA_AT), false);
        }
    }
}

fn view(world: &World, name: &str, args: Value) -> Value {
    let answer = page(world, ANA_AT, &format!("view/{name}"), json!({ "args": args, "lang": "en" }));
    assert_eq!(answer.status, 200, "{name}: {:?}", answer.body);
    answer.body
}

fn training_view(world: &World, range: &str) -> Value {
    let day = |i: i64| NOW - 10 * 24 * 60 * MIN + i * 24 * 60 * MIN;
    view(world, "training_view", json!({ "range": range, "window": { "week": [day(0), day(20)], "month": (0..=30).map(day).collect::<Vec<_>>() } }))
}

#[test]
fn lab_view_both_training_views_answer_on_the_web() {
    let (world, key) = anas();
    let empty = training_view(&world, "all");
    assert_eq!((&empty["empty"], &empty["allTime"]), (&json!(true), &json!("0m")));
    let other = with(trained("g3", "s2", 30), json!({ "point": "ahri", "assist": null, "fuse": null }));
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60), trained("g2", "s1", 45), other], &[]);
    let shown = training_view(&world, "all");
    let cards: Vec<Value> = shown["cards"].as_array().unwrap().iter().map(|c| json!([c["team"], c["lab"], c["sessions"], c["fuse"]])).collect();
    assert_eq!(cards, [json!(["lux+vi", "16m", "1", "2X Assist"]), json!(["?+ahri", "8m", "1", null])]);
    assert_eq!([&shown["week"], &shown["month"], &shown["allTime"]], ["24m"; 3]);
    let sessions = view(&world, "lab_sessions_page", json!({ "before": null }));
    assert_eq!(sessions["rows"].as_array().unwrap().iter().map(|s| s["key"].clone()).collect::<Vec<_>>(), ["s2/?+ahri", "s1/lux+vi"]);
}

#[test]
fn lab_compare_the_line_waits_for_the_games_of_its_range() {
    let (world, key) = anas();
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60)], &[]);
    let lines = || ["7d", "30d", "all"].map(|range| !training_view(&world, range)["cards"][0]["note"].as_str().unwrap().is_empty());
    assert_eq!(lines(), [true, true, true], "every past game is imported");
    let days = |n: i64| (NOW - n * 24 * 60 * MIN).to_string();
    world.set_meta(CODED, "connected_at", &days(10));
    assert_eq!(lines(), [true, true, true]);
    // As if Riot's list were full: from the oldest game it gave.
    world.set_meta(CODED, "import_listed", "1000");
    assert_eq!(lines(), [false, false, false]);
    world.journal(CODED).execute("UPDATE games SET started_at = ?1 WHERE game_id = 'm0'", [days(40)]).unwrap();
    assert_eq!(lines(), [true, true, false]);
    // Still coming in, and never asked for: from the day they connected.
    world.set_meta(CODED, "import", "fetching");
    assert_eq!(lines(), [true, false, false]);
    world.journal(CODED).execute("DELETE FROM web_meta WHERE key = 'import'", []).unwrap();
    assert_eq!(lines(), [true, false, false]);
}

#[test]
fn lab_home_a_team_only_labbed_can_be_the_main_one_and_characters_show_the_time() {
    let (world, key) = anas();
    assert_eq!(page(&world, ANA_AT, "main-team", json!({ "team": "lux+vi" })).status, 500);
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60)], &[]);
    assert_eq!(page(&world, ANA_AT, "main-team", json!({ "team": "lux+vi" })).status, 200);
    let day = |i: i64| NOW + i * 24 * 60 * MIN;
    let home = view(&world, "home_view", json!({ "window": { "today": [day(0), day(1)], "week": (0..8).map(day).collect::<Vec<_>>() } }));
    let main = &home["main"]["row"];
    assert_eq!((&main["team"], &main["lab"], &main["sets"]), (&json!("lux+vi"), &json!("8m"), &json!("0-0")), "{main}");
    let lux = view(&world, "character_detail", json!({ "slug": "lux", "range": "all" }));
    assert!(lux.to_string().contains("8m"), "{lux}");
    assert_eq!(training_view(&world, "all")["cards"][0]["main"], true);
}

#[test]
fn lab_private_what_ana_shares_is_the_same_bytes_with_training_and_without() {
    let (world, key) = anas();
    page(&world, ANA_AT, "share", json!({ "on": true }));
    let shown = |what: &str, body: Value| page(&world, BO_AT, what, body).body;
    let shared = || {
        let all = shown("public", json!({ "riotId": "Ana#LAN", "before": null, "lang": "en" }));
        let set = all["sets"]["rows"][0]["id"].clone();
        let one = shown("public-set", json!({ "riotId": "Ana#LAN", "set": set, "lang": "en" }));
        [all, one, shown("find", json!({ "text": "ana" }))].map(|said| said.to_string())
    };
    let before = shared();
    assert!(before[1].contains("boards") && before[2].contains("Ana#LAN"));
    sends(&world, &key, &PROOF, &[trained("g1", "s1", 60)], &[]);
    page(&world, ANA_AT, "main-team", json!({ "team": "lux+vi" }));
    assert_eq!(shared(), before);
}
