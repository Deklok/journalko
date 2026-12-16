//! Sharing a profile, and finding one.

use serde_json::{json, Value};

use crate::access::KeyCache;
use crate::index;
use crate::host::Host;
use crate::pace::{GateAsk, Kind};
use crate::site::{answer, every_half_hour, refresh_names, Answer, Ask};
use crate::testworld::{block_on, doors, token, World, NOW_S};
use crate::tests::{ana_bo_and_cy, make_old};

const ANA: &str = "ana@example.com";
const BO: &str = "bo@example.com";
const CY: &str = "x@example.com";
const CODED_ANA: &str = "^an^a-1";
const MIN: i64 = 60_000;

fn says(world: &World, email: &str, what: &str, body: Value) -> Answer {
    let token = token(json!({ "email": email, "exp": NOW_S * 2 }));
    let (path, body) = (format!("/api/{what}"), body.to_string());
    let ask = Ask { method: if what == "me" { "GET" } else { "POST" }, path: &path, token: Some(&token), cookie: None, from: "", own_page: true, body: &body };
    block_on(answer(world, &doors(), &KeyCache::new(), &ask)).0
}

fn share(world: &World, email: &str, on: bool) -> Value {
    let answer = says(world, email, "share", json!({ "on": on }));
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    answer.body["profile"].clone()
}

fn choose(world: &World, email: &str, choices: Value) -> Answer {
    says(world, email, "choices", json!({ "choices": choices }))
}

fn find(world: &World, text: &str) -> Vec<String> {
    let found = says(world, BO, "find", json!({ "text": text })).body;
    found["players"].as_array().unwrap().iter().map(|hit| hit["riotId"].as_str().unwrap().to_string()).collect()
}

fn page(world: &World, riot_id: &str) -> Value {
    let answer = says(world, BO, "public", json!({ "riotId": riot_id, "before": null, "lang": "en" }));
    assert_eq!(answer.status, 200);
    answer.body
}

fn set(world: &World, riot_id: &str, set: &str) -> Value {
    says(world, BO, "public-set", json!({ "riotId": riot_id, "set": set, "lang": "en" })).body
}

fn first_set(world: &World, riot_id: &str) -> String {
    page(world, riot_id)["sets"]["rows"][0]["id"].as_str().unwrap().to_string()
}

/// How many numbers the whole set's board has on each card of `name`.
fn numbers(set: &Value, name: &str) -> Vec<usize> {
    let board = &set["boards"][0];
    let cards = ["left", "right"].into_iter().flat_map(|side| board[side].as_array().unwrap());
    cards.filter(|card| card["player"] == name).map(|card| card["cells"].as_array().unwrap().len()).collect()
}

fn sql(world: &World, sql: &str) {
    world.index.execute_batch(sql).unwrap();
}

fn rows(world: &World) -> i64 {
    world.index.query_row("SELECT count(*) FROM profiles", [], |r| r.get(0)).unwrap()
}

/// Someone who shares a profile as `name#tag`.
fn sharer(world: &World, player: &str, name: &str, tag: &str) {
    let email = format!("{player}@example.com");
    world.connected(&email, player);
    world.index.execute("UPDATE players SET name = ?2, tag = ?3 WHERE player = ?1", [player, name, tag]).unwrap();
    let person = block_on(index::person(world, &email)).unwrap().unwrap();
    block_on(index::share(world, &person.player.unwrap(), true)).unwrap();
}

/// Ana shares; Bo, who looks, does not.
fn ana_shares() -> World {
    let world = ana_bo_and_cy();
    share(&world, ANA, true);
    world
}

/// As if Ana's games, all duo ones, were hers alone: a duo's has no team.
fn alone(world: &World) {
    world.journal(CODED_ANA).execute_batch("UPDATE game_champs SET team = 'lux+thresh'").unwrap();
}

fn all() -> Value {
    json!({ "mainTeam": true, "teamStats": true, "overall": true, "characters": true, "sets": "twenty" })
}

// --- the question -----------------------------------------------------------------------------------------

#[test]
fn pub_ask_connecting_shares_only_when_it_says_so() {
    for (body, shared) in [(json!({}), false), (json!({ "share": false }), false), (json!({ "share": "true" }), false), (json!({ "share": true }), true)] {
        let world = World::new();
        world.riot_knows(ANA, "Ana#LAN", "AnA-1");
        let me = says(&world, ANA, "connect", body.clone()).body;
        assert_eq!(me["profile"], json!({ "shared": shared, "choices": all() }), "{body}");
        assert_eq!(says(&world, ANA, "me", json!({})).body["profile"]["shared"], shared);
        assert_eq!(page(&ana_bo_and_cy(), "Ana#LAN"), Value::Null);
    }
}

#[test]
fn pub_ask_keep_it_private_is_heard_when_an_earlier_press_already_shared() {
    let world = ana_shares();
    assert_eq!(says(&world, ANA, "connect", json!({ "share": false })).body["profile"]["shared"], false);
    assert_eq!(page(&world, "Ana#LAN"), Value::Null);
    share(&world, ANA, true);
    assert_eq!(says(&world, ANA, "connect", json!({})).body["profile"]["shared"], true, "a press that says nothing changes nothing");
}

#[test]
fn pub_defaults_everything_but_rivals_and_twenty_sets() {
    let world = ana_shares();
    alone(&world);
    let shown = page(&world, "Ana#LAN");
    let mut parts: Vec<&str> = shown.as_object().unwrap().keys().map(String::as_str).collect();
    parts.sort_unstable();
    assert_eq!(parts, ["characters", "mainTeam", "overall", "riotId", "sets"]);
    assert!(shown["mainTeam"]["totals"].is_object());
}

// --- sharing ----------------------------------------------------------------------------------------------

#[test]
fn pub_publish_the_page_is_there_at_once_and_twice_is_once() {
    let world = ana_bo_and_cy();
    assert_eq!(page(&world, "Ana#LAN"), Value::Null);
    assert_eq!(share(&world, ANA, true)["shared"], true);
    let shown = page(&world, "ana#lan");
    assert_eq!((&shown["riotId"], shown["sets"]["rows"].as_array().map(Vec::len)), (&json!("Ana#LAN"), Some(4)));
    assert_eq!(share(&world, ANA, true)["shared"], true);
    assert_eq!((rows(&world), page(&world, "ana#lan")), (1, shown));
}

#[test]
fn pub_publish_needs_something_to_show() {
    let world = ana_shares();
    let nothing = json!({ "mainTeam": false, "teamStats": true, "overall": false, "characters": false, "sets": "off" });
    for bad in [nothing, json!({}), json!({ "sets": "five" }), Value::Null, json!("all")] {
        assert_eq!(choose(&world, ANA, bad.clone()).status, 400, "{bad}");
    }
    assert_eq!(says(&world, ANA, "share", json!({})).status, 400);
    assert_eq!(says(&world, ANA, "me", json!({})).body["profile"], json!({ "shared": true, "choices": all() }));
}

#[test]
fn pub_publish_while_the_journal_is_made_again_says_so() {
    let world = ana_shares();
    make_old(&world);
    assert_eq!(page(&world, "Ana#LAN"), json!({ "updating": true }));
    assert_eq!(find(&world, "ana"), ["Ana#LAN"]);
}

#[test]
fn pub_live_a_choice_shows_on_the_next_look_and_outlives_a_stop() {
    let world = ana_bo_and_cy();
    let mut choices = all();
    choices["overall"] = json!(false);
    choices["sets"] = json!("off");
    assert_eq!(choose(&world, ANA, choices.clone()).body["profile"], json!({ "shared": false, "choices": choices }));
    assert_eq!(page(&world, "Ana#LAN"), Value::Null, "choosing is not sharing");
    share(&world, ANA, true);
    let shown = page(&world, "Ana#LAN");
    assert!(shown.get("overall").is_none() && shown.get("sets").is_none() && shown.get("characters").is_some());
    assert_eq!(choose(&world, ANA, all()).body["profile"]["shared"], true);
    let set_id = first_set(&world, "Ana#LAN");
    assert!(page(&world, "Ana#LAN").get("overall").is_some() && set(&world, "Ana#LAN", &set_id).is_object());
    choose(&world, ANA, choices.clone());
    assert_eq!(set(&world, "Ana#LAN", &set_id), Value::Null);
    share(&world, ANA, false);
    assert_eq!(share(&world, ANA, true), json!({ "shared": true, "choices": choices }));
}

#[test]
fn pub_unpublish_is_gone_at_once() {
    let world = ana_shares();
    let id = first_set(&world, "Ana#LAN");
    assert!(set(&world, "Ana#LAN", &id).is_object());
    for _twice in 0..2 {
        assert_eq!(share(&world, ANA, false)["shared"], false);
        assert_eq!((find(&world, "ana").len(), page(&world, "Ana#LAN"), set(&world, "Ana#LAN", &id)), (0, Value::Null, Value::Null));
    }
}

// --- renaming ---------------------------------------------------------------------------------------------

fn half_hour_after(world: &World, hours: i64) {
    world.now_ms.set(NOW_S * 1000 + hours * 60 * MIN);
    block_on(every_half_hour(world)).unwrap();
}

fn renamed(world: &World, from: &str, to: &str) {
    let accounts = &mut world.riot.borrow_mut().accounts;
    let puuid = accounts.remove(from).unwrap();
    accounts.insert(to.into(), puuid);
}

/// Ana alone, connected just now, whom Riot now knows by another name.
fn ana_renamed(shares: bool) -> World {
    let world = World::new();
    world.riot_knows(ANA, "Ana#LAN", "AnA-1");
    world.riot_knows(BO, "Bo#LAN", "Bo-2");
    says(&world, BO, "connect", json!({}));
    says(&world, ANA, "connect", json!({ "share": shares }));
    renamed(&world, "Ana#LAN", "Ánima#MX1");
    world
}

#[test]
fn pub_rename_the_address_follows_within_a_day() {
    let world = ana_renamed(true);
    half_hour_after(&world, 23);
    assert_eq!((find(&world, "ana"), world.riot.borrow().asked_for("accounts/by-puuid")), (vec!["Ana#LAN".to_string()], 0));
    half_hour_after(&world, 25);
    assert_eq!((find(&world, "ana").len(), find(&world, "anima")), (0, vec!["Ánima#MX1".to_string()]));
    assert_eq!((page(&world, "Ana#LAN"), &page(&world, "ánima#mx1")["riotId"]), (Value::Null, &json!("Ánima#MX1")));
    assert_eq!(says(&world, ANA, "me", json!({})).body["riotId"], "Ánima#MX1");
    half_hour_after(&world, 26);
    assert_eq!(world.riot.borrow().asked_for("accounts/by-puuid"), 1);
    share(&world, ANA, false);
    assert_eq!((share(&world, ANA, true)["shared"].clone(), find(&world, "anima").len()), (json!(true), 1));
}

#[test]
fn pub_rename_no_answer_keeps_the_name_and_is_asked_for_again() {
    for (status, asked) in [(500, 2), (404, 1)] {
        let world = ana_renamed(true);
        world.riot.borrow_mut().instead.push(("accounts/by-puuid".into(), status));
        half_hour_after(&world, 25);
        assert_eq!(find(&world, "ana"), ["Ana#LAN"]);
        half_hour_after(&world, 26);
        assert_eq!(world.riot.borrow().asked_for("accounts/by-puuid"), asked, "{status}");
    }
}

#[test]
fn pub_rename_asks_only_for_those_who_share_and_ten_at_a_time() {
    let world = ana_renamed(false);
    choose(&world, ANA, all());
    half_hour_after(&world, 25);
    assert_eq!(world.riot.borrow().asked_for("accounts/by-puuid"), 0);
    for i in 0..12 {
        world.now_ms.set(NOW_S * 1000);
        sharer(&world, &format!("p-{i}"), &format!("Same{i}"), "LAN");
    }
    half_hour_after(&world, 50);
    assert_eq!(world.riot.borrow().asked_for("accounts/by-puuid"), 10);
    half_hour_after(&world, 51);
    assert_eq!(world.riot.borrow().asked_for("accounts/by-puuid"), 12);
}

// --- leaving ----------------------------------------------------------------------------------------------

#[test]
fn pub_rename_with_no_calls_to_spare_keeps_nobody_waiting() {
    let world = ana_renamed(true);
    let visit = |player: &str, count| block_on(world.gate(GateAsk::Calls { player: player.into(), kind: Kind::Visit, count })).unwrap().granted;
    world.now_ms.set(world.now_ms.get() + 25 * 60 * MIN);
    assert_eq!(visit("another", 15), 15);
    block_on(refresh_names(&world)).unwrap();
    assert_eq!(world.riot.borrow().asked_for("accounts/by-puuid"), 0);
    world.now_ms.set(world.now_ms.get() + 3_000);
    assert_eq!(visit("one more", 1), 1);
}

#[test]
fn pub_leave_each_way_of_leaving_hides_the_page_the_search_and_the_name() {
    for gone in [
        "UPDATE players SET leaving = 1 WHERE email = 'ana@example.com'",
        "DELETE FROM invites WHERE email = 'ana@example.com'",
        "INSERT INTO forget_requests VALUES ('AnA-1', 0)",
        "UPDATE profiles SET shared = 0 WHERE player = '^an^a-1'",
    ] {
        let world = ana_shares();
        let id = first_set(&world, "Ana#LAN");
        let bos = share(&world, BO, true);
        assert_eq!(bos["shared"], true);
        let bos_set = first_set(&world, "Bo#LAN");
        assert_eq!(numbers(&set(&world, "Bo#LAN", &bos_set), "Ana"), [8]);
        sql(&world, gone);
        assert_eq!((find(&world, "ana").len(), page(&world, "Ana#LAN"), set(&world, "Ana#LAN", &id)), (0, Value::Null, Value::Null), "{gone}");
        let asked = gone.contains("forget_requests");
        assert_eq!(page(&world, "Bo#LAN").to_string().contains("\"Ana\""), !asked, "{gone}");
        let without: &[usize] = if asked { &[] } else { &[0] };
        assert_eq!(numbers(&set(&world, "Bo#LAN", &bos_set), "Ana"), without, "{gone}");
    }
}

#[test]
fn pub_leave_disconnecting_forgets_the_choices_and_connecting_again_shares_nothing() {
    let world = ana_shares();
    let mut choices = all();
    choices["sets"] = json!("all");
    choose(&world, ANA, choices);
    says(&world, ANA, "disconnect", json!({}));
    assert_eq!(rows(&world), 0);
    let again = says(&world, ANA, "connect", json!({})).body;
    assert_eq!(again["profile"], json!({ "shared": false, "choices": all() }));
    assert_eq!(page(&world, "Ana#LAN"), Value::Null);
}

#[test]
fn pub_leave_a_row_left_behind_shares_nothing_for_who_connects_again() {
    let world = ana_bo_and_cy();
    let left = "INSERT INTO profiles VALUES ('^cy-3', 1, 0, '{}', 'Cy', 'LAN', 'cy#lan', 'cy#lan', 0)";
    sql(&world, left);
    assert_eq!(says(&world, CY, "connect", json!({})).body["profile"]["shared"], false);
    assert_eq!(page(&world, "Cy#LAN"), Value::Null);
}

#[test]
fn pub_leave_someone_elses_try_at_the_same_player_changes_nothing() {
    let world = ana_shares();
    world.invited("ana2@example.com", "Ana#LAN");
    assert_eq!(says(&world, "ana2@example.com", "connect", json!({})).status, 409);
    assert_eq!(find(&world, "ana"), ["Ana#LAN"]);
}

#[test]
fn pub_leave_forgetting_deletes_what_they_shared_even_when_they_are_gone() {
    let world = ana_bo_and_cy();
    sql(&world, "INSERT INTO profiles VALUES ('^cy-3', 1, 0, '{}', 'Cy', 'LAN', 'cy#lan', 'cy#lan', 0)");
    sql(&world, "INSERT INTO forget_requests VALUES ('Cy-3', 0)");
    block_on(every_half_hour(&world)).unwrap();
    assert_eq!(rows(&world), 0);
}

#[test]
fn pub_leave_sharing_while_disconnecting_shares_nothing() {
    let world = ana_bo_and_cy();
    let person = block_on(index::person(&world, ANA)).unwrap().unwrap().player.unwrap();
    sql(&world, "UPDATE players SET leaving = 1 WHERE email = 'ana@example.com'");
    block_on(index::share(&world, &person, true)).unwrap();
    block_on(index::choose(&world, &person)).unwrap();
    assert_eq!(rows(&world), 0);
}

// --- finding ----------------------------------------------------------------------------------------------

#[test]
fn pub_search_from_three_letters_whatever_the_capitals_and_accents() {
    let world = ana_bo_and_cy();
    sharer(&world, "p-n", "Ñandú Mágico", "MX1");
    for text in ["ñan", "NAN", "  ñandu magico#mx1 ", "Nandú", "nandu mágico"] {
        assert_eq!(find(&world, text), ["Ñandú Mágico#MX1"], "{text}");
    }
    for text in ["", "ña", " ñ ", "andu", "ñandú mágico#mx12"] {
        assert_eq!(find(&world, text).len(), 0, "{text}");
    }
    assert_eq!(page(&world, "ÑANDÚ mágico#mx1"), Value::Null, "a journal that is not there");
}

#[test]
fn pub_search_reads_every_character_as_itself() {
    let world = ana_bo_and_cy();
    sharer(&world, "p-odd", "100%_real", "LAN");
    sharer(&world, "p-plain", "100 real", "LAN");
    assert_eq!(find(&world, "100%_"), ["100%_real#LAN"]);
    let pasted = "hey add me my name is 100%_real#LAN and I play every night until very late ".repeat(40);
    for text in ["%%%", "___", "100_", "'; DROP TABLE profiles; --", &pasted] {
        assert_eq!(find(&world, text).len(), 0, "{text}");
    }
}

#[test]
fn pub_search_ten_at_most_and_oneself_too() {
    let world = ana_bo_and_cy();
    for i in 0..12 {
        sharer(&world, &format!("p-{i:02}"), &format!("Same{i:02}"), "LAN");
    }
    let found = find(&world, "same");
    assert_eq!((found.len(), &found[0], &found[9]), (10, &"Same00#LAN".to_string(), &"Same09#LAN".to_string()));
    share(&world, BO, true);
    assert_eq!(find(&world, "bo#"), ["Bo#LAN"]);
}

#[test]
fn pub_search_shows_the_main_team_only_when_it_is_shared() {
    let world = ana_shares();
    alone(&world);
    let faces = || says(&world, BO, "find", json!({ "text": "ana" })).body["players"][0]["faces"].clone();
    assert_eq!(faces()[1]["slug"], "thresh");
    let mut choices = all();
    choices["mainTeam"] = json!(false);
    choose(&world, ANA, choices);
    world.calls.borrow_mut().clear();
    assert_eq!(faces(), json!([]));
    assert!(world.calls.borrow().is_empty(), "their journal is not even asked");
}

#[test]
fn pub_search_goes_on_past_a_journal_that_cannot_be_read() {
    let world = ana_shares();
    world.journal(CODED_ANA).execute_batch("DROP TABLE game_champs").unwrap();
    assert_eq!(says(&world, BO, "find", json!({ "text": "ana" })).body, json!({ "players": [{ "riotId": "Ana#LAN", "faces": [] }] }));
    assert_eq!(world.logged.borrow().len(), 1);
}

#[test]
fn pub_search_of_two_with_one_name_the_last_to_share_has_the_address() {
    let world = ana_bo_and_cy();
    sharer(&world, "p-first", "Twin", "LAN");
    world.now_ms.set(world.now_ms.get() + MIN);
    sharer(&world, "p-last", "twin", "lan");
    assert_eq!(find(&world, "twin"), ["twin#lan"]);
    world.calls.borrow_mut().clear();
    page(&world, "Twin#LAN");
    assert_eq!(world.calls.borrow()[0].player, "p-last");
}

#[test]
fn pub_same_whoever_does_not_share_reads_like_whoever_is_not_there() {
    let world = ana_bo_and_cy();
    let id = {
        share(&world, ANA, true);
        let id = first_set(&world, "Ana#LAN");
        share(&world, ANA, false);
        id
    };
    let answers = |riot_id: &str| {
        let asked = [
            ("find", json!({ "text": riot_id })),
            ("public", json!({ "riotId": riot_id, "before": null, "lang": "en" })),
            ("public-set", json!({ "riotId": riot_id, "set": id, "lang": "en" })),
        ];
        asked.map(|(what, body)| says(&world, BO, what, body))
    };
    let nobody = answers("zzz#lan");
    assert_eq!(nobody.clone().map(|a| (a.status, a.body.to_string())), [(200, r#"{"players":[]}"#.into()), (200, "null".into()), (200, "null".into())]);
    world.calls.borrow_mut().clear();
    for riot_id in ["Ana#LAN", "Cy#LAN"] {
        assert_eq!(answers(riot_id), nobody, "{riot_id}");
    }
    assert!(world.calls.borrow().is_empty(), "no journal is woken");
}

#[test]
fn pub_same_only_someone_connected_can_look() {
    let world = ana_shares();
    for what in ["find", "public", "public-set", "share", "choices"] {
        assert_eq!(says(&world, CY, what, json!({})).status, 409, "{what}");
        assert_eq!(says(&world, "who@example.com", what, json!({})).body["state"], "invite", "{what}");
    }
}

// --- what is shown ----------------------------------------------------------------------------------------

#[test]
fn pub_names_the_numbers_of_whoever_shares_show_until_they_stop() {
    let world = ana_shares();
    let id = first_set(&world, "Ana#LAN");
    says(&world, CY, "connect", json!({ "share": true }));
    assert_eq!(numbers(&set(&world, "Ana#LAN", &id), "Cy"), [8]);
    share(&world, CY, false);
    assert_eq!(numbers(&set(&world, "Ana#LAN", &id), "Cy"), [0]);
}

#[test]
fn name_all_who_never_signed_up_is_named_without_a_number_of_theirs() {
    let world = ana_shares();
    let id = first_set(&world, "Ana#LAN");
    let shown = set(&world, "Ana#LAN", &id);
    // Cy never signed up; Bo, Ana's duo partner, is connected and doesn't share.
    let row = &page(&world, "Ana#LAN")["sets"]["rows"][0];
    assert_eq!((&row["theirNames"], &row["duoPartner"]), (&json!(["Cy"]), &json!("Bo")));
    assert_eq!((numbers(&shown, "Cy"), numbers(&shown, "Bo"), numbers(&shown, "Ana")), (vec![0], vec![0], vec![8]));
    for board in shown["boards"].as_array().unwrap() {
        assert!(board["score"].is_array());
        for row in board["rows"].as_array().unwrap() {
            assert!(row.get("mine").is_none() && row.get("theirs").is_none() && row["lead"] == "none", "a duo's total gives the other's away: {row}");
        }
    }
    share(&world, BO, true);
    let shown = set(&world, "Ana#LAN", &id);
    assert_eq!(numbers(&shown, "Bo"), [8]);
    let row = &shown["boards"][0]["rows"][0];
    assert!(row["mine"].is_string() && row.get("theirs").is_none(), "{row}");
}

/// NAME-tag: the journal keeps Riot IDs; the screens and the shared pages say the name.
#[test]
fn name_tag_no_view_and_no_shared_set_has_one_and_the_profiles_title_and_the_search_do() {
    let world = ana_shares();
    says(&world, CY, "connect", json!({ "share": true }));
    let stored: i64 = world.journal(CODED_ANA).query_row("SELECT count(*) FROM names WHERE name LIKE '%#LAN'", [], |r| r.get(0)).unwrap();
    assert_eq!(stored, 3);
    let id = first_set(&world, "Ana#LAN");
    let (profile, shared) = (page(&world, "Ana#LAN"), set(&world, "Ana#LAN", &id));
    assert_eq!((&profile["riotId"], &shared["riotId"], find(&world, "ana")), (&json!("Ana#LAN"), &json!("Ana#LAN"), vec!["Ana#LAN".to_string()]));
    let history = says(&world, ANA, "view/history_page", json!({})).body;
    let detail = says(&world, ANA, "view/set_detail", json!({ "args": { "seriesId": history["rows"][0]["seriesId"] } })).body;
    let rivals = says(&world, ANA, "view/rivals_view", json!({ "args": { "sort": "games", "all": true, "search": null } })).body;
    for said in [&history, &detail, &rivals, &profile["sets"], &shared["boards"]] {
        let said = said.to_string();
        assert!(said.contains("\"Cy\"") && !said.contains('#'), "a tag, or no name: {said}");
    }
}

#[test]
fn name_wait_a_name_not_asked_for_yet_is_left_out_of_a_shared_page() {
    let world = ana_shares();
    world.journal(CODED_ANA).execute_batch("UPDATE web_names SET name = NULL, asked_at = NULL WHERE player = '^cy-3'; DELETE FROM names WHERE puuid = '^cy-3'").unwrap();
    assert!(says(&world, ANA, "view/history_page", json!({})).body.to_string().contains('…'));
    assert_eq!(page(&world, "Ana#LAN")["sets"]["rows"][0]["theirNames"], json!([]));
}

#[test]
fn name_closed_who_is_named_and_does_not_share_is_neither_found_nor_opened() {
    let world = ana_shares();
    choose(&world, BO, all());
    let id = first_set(&world, "Ana#LAN");
    let shown = set(&world, "Ana#LAN", &id).to_string();
    for name in ["Cy#LAN", "Bo#LAN"] {
        assert!(shown.contains(&format!("\"{}\"", name.trim_end_matches("#LAN"))), "{shown}");
        assert_eq!((find(&world, name).len(), page(&world, name), set(&world, name, &id)), (0, Value::Null, Value::Null), "{name}");
    }
}

#[test]
fn name_left_who_asked_to_be_forgotten_is_not_named_from_that_moment() {
    let world = ana_shares();
    says(&world, CY, "connect", json!({ "share": true }));
    let id = first_set(&world, "Ana#LAN");
    let named = || [page(&world, "Ana#LAN"), set(&world, "Ana#LAN", &id)].map(|said| said.to_string().contains("\"Cy\""));
    assert_eq!(named(), [true, true]);
    sql(&world, "INSERT INTO forget_requests VALUES ('Cy-3', 0)");
    assert_eq!(named(), [false, false]);
    let names = |world: &World| world.journal(CODED_ANA).query_row("SELECT count(*) FROM names WHERE name = 'Cy#LAN'", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(names(&world), 1, "no clean-up has run");
}

#[test]
fn name_left_who_was_forgotten_is_not_named_by_a_journal_that_still_knows_them() {
    let world = ana_shares();
    let id = first_set(&world, "Ana#LAN");
    let hash = block_on(world.digest("Cy-3")).unwrap();
    sql(&world, &format!("INSERT INTO forgotten VALUES ('{hash}', 0)"));
    for said in [page(&world, "Ana#LAN"), set(&world, "Ana#LAN", &id)] {
        let said = said.to_string();
        assert!(!said.contains("\"Cy\"") && !said.contains("Cy#") && said.contains("\"Bo\""), "{said}");
    }
}

#[test]
fn pub_names_no_id_is_in_any_answer() {
    let world = ana_shares();
    let id = first_set(&world, "Ana#LAN");
    for said in [page(&world, "Ana#LAN"), set(&world, "Ana#LAN", &id), says(&world, BO, "find", json!({ "text": "ana" })).body] {
        let said = said.to_string();
        for secret in [CODED_ANA, "AnA-1", "o-2", "cy-3", "Cy-3", "Unknown", "\"p2", "\"m0", "\"m3", ANA] {
            assert!(!said.contains(secret), "{secret} in {said}");
        }
    }
}

#[test]
fn pub_set_opens_by_its_own_id_and_not_by_riots() {
    let world = ana_shares();
    let id = first_set(&world, "Ana#LAN");
    let found = set(&world, "Ana#LAN", &id);
    assert_eq!((found["id"].as_str(), &found["riotId"]), (Some(id.as_str()), &json!("Ana#LAN")));
    let riots: String = world.journal(CODED_ANA).query_row("SELECT series_id FROM sets ORDER BY started_at DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!(riots.starts_with('m') || riots.contains('-'), "{riots}");
    for other in [riots.as_str(), "m3", "", "9"] {
        assert_eq!(set(&world, "Ana#LAN", other), Value::Null, "{other}");
    }
}
