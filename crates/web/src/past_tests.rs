//! What a linked PC gets of the games its player's journal has here.

use std::future::Future;

use futures_util::future::join;
use serde_json::{json, Value};

use crate::pc::{self, PcAsk, BODY_MAX};
use crate::pc_tests::{ana_holds, ana_links, linked, page, pc, two, ANA, ANA_AT, BO, BO_AT, CODED, MIN, NOW};
use crate::site::{every_half_hour, Answer};
use crate::testworld::{block_on, World};
use crate::tests::make_old;

const CODED_BO: &str = "^bo-2";

fn ids_of(n: i64) -> Vec<String> {
    (0..n).map(|i| format!("m{i:03}")).collect()
}

/// Ana, who imported these games, and the key of her PC.
fn ana_imported(games: &[(&str, i64)]) -> (World, String) {
    let world = ana_holds(games);
    let key = ana_links(&world, games[0].0);
    world.run();
    (world, key)
}

fn games(world: &World, key: &str, body: Value) -> Value {
    let answer = pc(world, key, "games", body);
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    answer.body
}

/// Every page of the list.
fn pages(world: &World, key: &str) -> Vec<Value> {
    let mut pages = vec![games(world, key, json!({}))];
    while let Some(from) = pages.last().unwrap().get("next").cloned() {
        pages.push(games(world, key, json!({ "from": from })));
        assert!(pages.len() < 100, "it never ends");
    }
    pages
}

fn sets_of(pages: &[Value]) -> Vec<Value> {
    pages.iter().flat_map(|page| page["sets"].as_array().unwrap().clone()).collect()
}

/// The ids of each set's games.
fn ids(sets: &[Value]) -> Vec<Vec<String>> {
    let id = |game: &Value| game["id"].as_str().unwrap().to_string();
    sets.iter().map(|set| set["games"].as_array().unwrap().iter().map(id).collect()).collect()
}

fn is(answer: &Answer, status: u16, error: &str) -> bool {
    (answer.status, &answer.body) == (status, &json!({ "error": error }))
}

// --- the list ---------------------------------------------------------------------------------------------

#[test]
fn pst_list_every_finished_set_comes_once_in_pages_the_oldest_first_and_the_open_one_does_not() {
    let names = ids_of(239);
    let mut all: Vec<(&str, i64)> = names.iter().zip(0..).map(|(id, i)| (id.as_str(), 60 + 30 * (238 - i))).collect();
    // A set of two, whose first game's id comes last.
    all.extend([("z-first", 30_000), ("a-second", 29_995)]);
    let (world, key) = ana_imported(&all);
    let now = world.now_ms.get();
    world.plays("open", now - 5 * MIN, ["p1", "p2", BO, ANA]);
    page(&world, ANA_AT, "me", json!({}));
    let held = |world: &World, game: &str| {
        world.journal(CODED).query_row("SELECT count(*) FROM games WHERE game_id = ?1", [game], |r| r.get::<_, i64>(0)).unwrap() == 1
    };
    world.run_until(|world| held(world, "open"));
    assert!(held(&world, "open") && world.now_ms.get() < now + 5 * MIN);

    let pages_now = pages(&world, &key);
    let sizes: Vec<usize> = pages_now.iter().map(|page| page["sets"].as_array().unwrap().len()).collect();
    assert_eq!(sizes, [100, 100, 40], "240 finished sets, and one that is not");
    let listed = ids(&sets_of(&pages_now));
    assert_eq!(listed[0], ["z-first", "a-second"], "in the order they were played");
    assert_eq!(listed[1..].concat(), names, "the oldest set first");
    let first = &pages_now[0]["sets"][0];
    assert_eq!(first["games"][0], json!({ "id": "z-first", "players": [CODED_BO, CODED, "p1", "p2"] }), "the own side first");
    let same_set = "SELECT series_id FROM games WHERE game_id = 'a-second'";
    assert_eq!(first["id"], json!(world.journal(CODED).query_row(same_set, [], |r| r.get::<_, String>(0)).unwrap()));
    let told = |page: &Value| [&page["rev"], &page["edition"], &page["you"], &page["import"], &page["names"]].map(Value::clone);
    let everyone = json!({ (CODED): "Ana#LAN", (CODED_BO): "Bo#LAN" });
    let rev: i64 = world.meta(CODED, "rev").unwrap().parse().unwrap();
    for page in &pages_now {
        assert_eq!(told(page)[0], json!(rev));
        assert_eq!(told(page)[2..], [json!(CODED), json!("done"), everyone.clone()], "p1 and p2 have no name");
        assert_eq!(told(page)[1], told(&pages_now[0])[1]);
    }

    world.now_ms.set(now + 20 * MIN);
    assert_eq!(games(&world, &key, json!({ "from": pages_now[0]["next"] })), pages_now[1], "over between two pages: it waits for the next list");
    let later = pages(&world, &key);
    assert_eq!(ids(&sets_of(&later)).last().unwrap(), &["open"], "it is over now");
    assert!(later[0]["rev"].as_i64().unwrap() > rev, "and the number has moved on");
}

#[test]
fn pst_list_what_the_pc_has_already_is_answered_with_one_word() {
    let (world, key) = ana_imported(&[("m1", 300), ("m2", 200)]);
    let list = games(&world, &key, json!({}));
    let has = |edition: &Value, rev: &Value| games(&world, &key, json!({ "edition": edition, "rev": rev }));
    assert_eq!(has(&list["edition"], &list["rev"]), json!({ "same": true }));
    let before = json!(list["rev"].as_i64().unwrap() - 1);
    for (edition, rev) in [(&list["edition"], &before), (&json!("another"), &list["rev"]), (&list["edition"], &Value::Null), (&Value::Null, &list["rev"])] {
        assert_eq!(has(edition, rev), list, "{edition} {rev}");
    }
    world.plays("m3", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.now_ms.set(world.now_ms.get() + 60 * MIN);
    page(&world, ANA_AT, "me", json!({}));
    world.run();
    assert_eq!(ids(&sets_of(&[has(&list["edition"], &list["rev"])])).concat(), ["m1", "m2", "m3"], "a new game");
}

#[test]
fn pst_list_a_page_ends_at_200_kb_and_holds_one_set_at_least() {
    let (world, key) = ana_imported(&[("m1", 500), ("m2", 400), ("m3", 300), ("m4", 200), ("m5", 100)]);
    let journal = world.journal(CODED);
    let long = |game: &str, bytes: usize| {
        let players = json!(["x".repeat(bytes)]).to_string();
        let sql = "UPDATE web_matches SET set_game = json_set(set_game, '$.players', json(?2)) WHERE match_id = ?1";
        assert_eq!(journal.execute(sql, [game, &players]).unwrap(), 1);
    };
    for (game, bytes) in [("m1", 90_000), ("m2", 90_000), ("m3", 90_000), ("m4", 300_000)] {
        long(game, bytes);
    }
    let pages = pages(&world, &key);
    let of_each: Vec<Vec<String>> = pages.iter().map(|page| ids(page["sets"].as_array().unwrap()).concat()).collect();
    assert_eq!(of_each, [vec!["m1", "m2"], vec!["m3"], vec!["m4"], vec!["m5"]]);
}

#[test]
fn pst_list_a_place_to_go_on_from_that_is_none_is_refused() {
    let (world, key) = ana_imported(&[("m1", 300)]);
    for wrong in [json!(""), json!("m1"), json!("x.m1"), json!("9007199254740992.m1"), json!(7), json!(null), json!(["1.m1"])] {
        assert!(is(&pc(&world, &key, "games", json!({ "from": wrong })), 400, "from"), "{wrong}");
    }
}

#[test]
fn pst_known_only_a_key_whose_games_are_known_as_its_players_gets_any() {
    let (world, known) = ana_imported(&[("m1", 300)]);
    let key = linked(&world, ANA_AT, "NEW");
    for body in [json!({}), json!({ "from": "0.m1" })] {
        assert!(is(&pc(&world, &key, "games", body.clone()), 409, "not known"), "{body}");
        assert!(is(&pc(&world, "0", "games", body.clone()), 401, "not linked"), "{body}");
        assert_eq!(games(&world, &known, body)["sets"].as_array().unwrap().len(), 1);
    }
    let ask = |method, body| block_on(pc::answer(&world, &PcAsk { method, path: "/pc/v1/games", key: Some(&known), from: "here", body })).0.status;
    let too_long = "x".repeat(BODY_MAX + 1);
    assert_eq!((ask("GET", Some("{}")), ask("POST", Some(&too_long)), ask("POST", None)), (405, 413, 413));

    world.journal(CODED).execute_batch("DROP TABLE web_meta").unwrap();
    world.restart();
    assert!(is(&pc(&world, &known, "games", json!({})), 409, "not known"), "no journal yet");
    let made = "SELECT count(*) FROM sqlite_master WHERE name = 'web_meta'";
    assert_eq!(world.journal(CODED).query_row(made, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn pst_wait_while_an_import_brings_games_in_the_answer_is_later_and_one_that_stands_still_holds_nothing_up() {
    let world = two();
    for (i, id) in (0..).zip(ids_of(40)) {
        world.plays(&id, NOW - (100 + 30 * (40 - i)) * MIN, ["p1", "p2", BO, ANA]);
    }
    world.plays("new", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.now_ms.set(NOW + 2 * 60 * MIN);
    page(&world, ANA_AT, "me", json!({}));
    world.run();
    let key = ana_links(&world, "new");
    world.run();
    let state = |world: &World| page(world, ANA_AT, "me", json!({})).body["import"]["state"].as_str().map(str::to_string);
    let says = |import: &str, least: usize| {
        let list = games(&world, &key, json!({}));
        assert_eq!(list["import"], import);
        let sets = list["sets"].as_array().unwrap().len();
        assert!(sets >= least && sets <= 41, "{sets}");
        sets
    };
    let later = || assert_eq!(games(&world, &key, json!({})), json!({ "later": true }));
    assert_eq!(says("none", 1), 1, "never imported");

    page(&world, ANA_AT, "import", json!({}));
    assert_eq!(state(&world).unwrap(), "listing");
    later();
    let fetched = "SELECT count(*) FROM web_matches WHERE state <> 'listed'";
    world.run_until(|world| world.journal(CODED).query_row(fetched, [], |r| r.get::<_, i64>(0)).unwrap() > 11);
    assert_eq!(state(&world).unwrap(), "running");
    later();
    page(&world, ANA_AT, "pause", json!({}));
    world.run();
    let so_far = says("part", 2);
    assert!(so_far < 41, "what is in so far");

    world.riot.borrow_mut().instead = vec![("/".into(), 403)];
    page(&world, ANA_AT, "continue", json!({}));
    later();
    world.run_until(|world| world.meta(CODED, "riot_refused").is_some());
    assert_eq!(says("part", 2), so_far, "Riot's key is refused");

    world.riot.borrow_mut().instead.clear();
    world.now_ms.set(world.now_ms.get() + 30 * MIN);
    block_on(every_half_hour(&world)).unwrap();
    later();
    world.run_until(|world| state(world).unwrap() == "names" && world.meta(CODED, "rebuild").is_none());
    assert_eq!(says("part", 41), 41, "only names are left");
    let rev = world.meta(CODED, "rev");
    world.run();
    assert_eq!(says("done", 41), 41);
    assert_ne!(world.meta(CODED, "rev"), rev, "a PC that has the list hears that the import is over");
}

#[test]
fn pst_wait_a_recount_that_runs_or_is_due_is_waited_for() {
    let (world, key) = ana_imported(&[("m1", 300), ("m2", 200)]);
    let list = games(&world, &key, json!({}));
    let has = json!({ "edition": list["edition"], "rev": list["rev"] });
    let waits = |why: &str| {
        for body in [json!({}), json!({ "from": "0.m1" }), has.clone()] {
            assert_eq!(games(&world, &key, body), json!({ "later": true }), "{why}");
        }
    };
    world.set_meta(CODED, "rebuild", "wanted");
    waits("wanted");
    world.set_meta(CODED, "rebuild", "running");
    waits("running");
    make_old(&world);
    world.restart();
    waits("a journal of another version");
    page(&world, ANA_AT, "me", json!({}));
    world.run();
    let again = games(&world, &key, json!({}));
    assert_eq!((&again["sets"], &again["edition"]), (&list["sets"], &list["edition"]));
}

#[test]
fn pst_edition_once_someone_is_forgotten_the_edition_is_another_and_the_list_has_neither_their_id_nor_a_name() {
    let (world, key) = ana_imported(&[("m1", 300), ("m2", 200)]);
    let before = games(&world, &key, json!({}));
    assert_eq!(before["names"][CODED_BO], "Bo#LAN");
    world.index.execute("INSERT INTO forget_requests VALUES (?1, 0)", [BO]).unwrap();
    block_on(every_half_hour(&world)).unwrap();
    assert_eq!(games(&world, &key, json!({})), json!({ "later": true }));
    world.run();
    let after = games(&world, &key, json!({ "edition": before["edition"], "rev": before["rev"] }));
    assert_ne!(after["edition"], before["edition"]);
    let alias = after["sets"][0]["games"][0]["players"][0].as_str().unwrap().to_string();
    assert!(alias.starts_with("deleted-") && !after.to_string().contains(CODED_BO), "{after}");
    assert_eq!(after["names"], json!({ (CODED): "Ana#LAN" }));

    world.journal(CODED).execute("INSERT INTO web_names VALUES (?1, 'Bo#LAN', 1, 1)", [&alias]).unwrap();
    assert_eq!(games(&world, &key, json!({}))["names"], json!({ (CODED): "Ana#LAN" }), "whatever is kept, it is not told");
}

// --- the saved games --------------------------------------------------------------------------------------

fn asks_for(wanted: &[&str]) -> Value {
    json!({ "games": wanted })
}

/// The ids of the games an answer brings, and of those it says are gone.
fn brought(answer: &Value) -> (Vec<String>, Vec<String>) {
    let text = |id: &Value| id.as_str().unwrap().to_string();
    let of = |key: &str| answer[key].as_array().unwrap().clone();
    (of("games").iter().map(|game| text(&game["id"])).collect(), of("gone").iter().map(text).collect())
}

#[test]
fn pst_own_a_game_comes_as_it_is_kept_and_one_that_is_not_in_the_players_journal_never_does() {
    let (world, key) = ana_imported(&[("m1", 300), ("m2", 200)]);
    // Ana played it, and only Bo's journal has it.
    world.plays("bos", NOW - 9_000 * MIN, ["p1", "p2", BO, ANA]);
    world.plays("strangers", NOW - 8_000 * MIN, ["p1", "p2", BO, "p3"]);
    page(&world, BO_AT, "import", json!({}));
    world.run();
    assert!(["bos", "strangers"].iter().all(|id| world.kept.borrow().contains_key(*id)));

    let list = games(&world, &key, json!({}));
    let answer = games(&world, &key, asks_for(&["strangers", "m2", "bos", "nobodys", "m1"]));
    let (came, gone) = brought(&answer);
    assert_eq!((came, gone), (vec!["m2".to_string(), "m1".into()], vec!["strangers".to_string(), "bos".into(), "nobodys".into()]));
    assert_eq!(answer["edition"], list["edition"]);
    let kept: Value = serde_json::from_str(&world.kept.borrow()["m2"]).unwrap();
    assert!(answer["games"][0]["match"] == kept && kept["info"]["stats"]["playerData"].is_array(), "the whole copy");
}

#[test]
fn pst_own_a_game_left_out_of_the_journal_and_a_copy_that_is_lost_or_does_not_name_the_player_are_gone_too() {
    let (world, key) = ana_imported(&[("m0", 400), ("m1", 300), ("m2", 200), ("m3", 100)]);
    // Of the set a full list cut off.
    world.journal(CODED).execute("UPDATE web_matches SET state = 'edge' WHERE match_id = 'm0'", []).unwrap();
    world.kept.borrow_mut().remove("m1");
    let without = world.kept.borrow()["m2"].replace(ANA, "deleted-0123456789ab");
    world.kept.borrow_mut().insert("m2".into(), without);
    let answer = games(&world, &key, asks_for(&["m0", "m1", "m2", "m3"]));
    assert_eq!(brought(&answer), (vec!["m3".to_string()], ["m0", "m1", "m2"].map(str::to_string).to_vec()));
}

#[test]
fn pst_own_one_to_ten_games_a_call_and_only_for_a_known_key() {
    let (world, known) = ana_imported(&[("m1", 300)]);
    let many = |n: i64| ids_of(n).into_iter().map(Value::String).collect::<Vec<_>>();
    for wrong in [json!([]), json!(many(11)), json!("m1"), json!([7]), json!(null)] {
        assert!(is(&pc(&world, &known, "games", json!({ "games": wrong })), 400, "games"), "{wrong}");
    }
    assert_eq!(brought(&games(&world, &known, json!({ "games": many(10) }))).1.len(), 10);
    let key = linked(&world, ANA_AT, "NEW");
    assert!(is(&pc(&world, &key, "games", asks_for(&["m1"])), 409, "not known"));
    assert!(is(&pc(&world, "0", "games", asks_for(&["m1"])), 401, "not linked"));
}

#[test]
fn pst_own_a_read_that_fails_is_a_failed_call_and_no_log_line_names_a_game_or_a_player() {
    let (world, key) = ana_imported(&[("m1", 300), ("m2", 200)]);
    world.reads.borrow_mut().fails = Some("m2".into());
    let body = asks_for(&["m1", "m2", "nobodys"]).to_string();
    let ask = PcAsk { method: "POST", path: "/pc/v1/games", key: Some(&key), from: "here", body: Some(&body) };
    let (answer, line) = block_on(pc::answer(&world, &ask));
    assert!(is(&answer, 500, "failed"));
    assert_eq!(line.unwrap(), "/pc/v1/games: the read failed");
    assert_eq!(brought(&games(&world, &key, asks_for(&["m1", "m2", "nobodys"]))).0, ["m1", "m2"]);
    let logged = world.logged.borrow().join("\n");
    assert!(["m1", "m2", "nobodys", ANA, CODED, "Ana#LAN"].iter().all(|name| !logged.contains(name)), "{logged}");
}

/// Ana's PC asks for a game, and while its copy is read something else goes on.
fn while_read(world: &World, key: &str, meanwhile: impl Future<Output = ()>) -> Answer {
    world.reads.borrow_mut().wait = true;
    world.reads.borrow_mut().late.push("m1".into());
    let body = asks_for(&["m1"]).to_string();
    let ask = PcAsk { method: "POST", path: "/pc/v1/games", key: Some(key), from: "here", body: Some(&body) };
    let meanwhile = async {
        world.reads.borrow_mut().wait = false;
        meanwhile.await;
    };
    let ((answer, _), ()) = block_on(join(pc::answer(world, &ask), meanwhile));
    answer
}

#[test]
fn pst_own_a_player_who_leaves_while_their_game_is_read_gets_nothing() {
    let (world, key) = ana_imported(&[("m1", 300)]);
    let answer = while_read(&world, &key, async {
        page(&world, ANA_AT, "disconnect", json!({}));
    });
    assert!(is(&answer, 409, "not known"), "{:?}", answer.body);

    let (world, key) = ana_imported(&[("m1", 300)]);
    let answer = while_read(&world, &key, async {
        page(&world, ANA_AT, "disconnect", json!({}));
        world.now_ms.set(world.now_ms.get() + 1);
        page(&world, ANA_AT, "connect", json!({}));
    });
    assert_eq!(answer.body, json!({ "later": true }), "and one who is back by then has another journal");
}

#[test]
fn pst_wait_games_asked_for_during_a_recount_are_not_called_gone() {
    let (world, key) = ana_imported(&[("m1", 300), ("m2", 200)]);
    world.set_meta(CODED, "rebuild", "wanted");
    assert_eq!(games(&world, &key, asks_for(&["m1"])), json!({ "later": true }), "due");
    world.now_ms.set(world.now_ms.get() + 2 * MIN);
    page(&world, ANA_AT, "me", json!({}));
    world.run();
    assert_eq!(brought(&games(&world, &key, asks_for(&["m1"]))).0, ["m1"]);
    let forget = async {
        world.index.execute("INSERT INTO forget_requests VALUES (?1, 0)", [BO]).unwrap();
        every_half_hour(&world).await.unwrap();
    };
    let answer = while_read(&world, &key, forget);
    assert_eq!(answer.body, json!({ "later": true }), "someone in it is forgotten while it is read");
    world.run();
    let forget = async {
        world.index.execute("INSERT INTO forget_requests VALUES ('p1', 0)", []).unwrap();
        every_half_hour(&world).await.unwrap();
        world.run();
    };
    let answer = while_read(&world, &key, forget);
    assert_eq!(answer.body, json!({ "later": true }), "and the recount is over before the read is");
    let list = games(&world, &key, json!({}));
    let answer = games(&world, &key, asks_for(&["m1"]));
    assert_eq!((brought(&answer).0, &answer["edition"]), (vec!["m1".to_string()], &list["edition"]));
    assert!(!answer.to_string().contains(BO));
}

#[test]
fn pst_wait_an_import_under_way_holds_up_no_game_that_is_in() {
    let (world, key) = ana_imported(&[("m1", 300)]);
    world.set_meta(CODED, "import", "listing");
    for body in [json!({}), json!({ "from": "0.m1" })] {
        assert_eq!(games(&world, &key, body), json!({ "later": true }));
    }
    assert_eq!(brought(&games(&world, &key, asks_for(&["m1"]))).0, ["m1"]);
}
