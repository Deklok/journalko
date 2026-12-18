//! What a linked Windows app can do here, and what it cannot.

use serde_json::{json, Value};

use crate::access::KeyCache;
use crate::host::{Act, Host};
use crate::pc::{self, PcAsk, BODY_MAX};
use crate::site::{answer, Answer, Ask};
use crate::testworld::{block_on, doors, token, World, NOW_S};
use crate::tests::make_old;

pub(super) const MIN: i64 = 60_000;
pub(super) const NOW: i64 = NOW_S * 1000;
pub(super) const ANA: &str = "AnA-1";
pub(super) const CODED: &str = "^an^a-1";
pub(super) const BO: &str = "Bo-2";
pub(super) const ANA_AT: &str = "ana@example.com";
pub(super) const BO_AT: &str = "bo@example.com";

/// Ana and Bo, both connected.
pub(super) fn two() -> World {
    let world = World::new();
    for (email, riot_id, puuid) in [(ANA_AT, "Ana#LAN", ANA), (BO_AT, "Bo#LAN", BO)] {
        world.riot_knows(email, riot_id, puuid);
        assert_eq!(page(&world, email, "connect", json!({})).status, 200);
    }
    world.run();
    world
}

/// What someone's own page asks.
pub(super) fn page(world: &World, email: &str, what: &str, body: Value) -> Answer {
    let token = token(json!({ "email": email, "exp": NOW_S * 2 }));
    let (method, path) = (if what == "me" { "GET" } else { "POST" }, format!("/api/{what}"));
    let ask = Ask { method, path: &path, token: Some(&token), cookie: None, from: "", own_page: true, body: &body.to_string() };
    block_on(answer(world, &doors(), &KeyCache::new(), &ask)).0
}

fn pc_from(world: &World, from: &str, key: Option<&str>, what: &str, body: Value) -> Answer {
    let path = format!("/pc/v1/{what}");
    let ask = PcAsk { method: "POST", path: &path, key, from, body: Some(&body.to_string()) };
    block_on(pc::answer(world, &ask)).0
}

/// What a PC says, from an address of its own each time.
pub(super) fn pc(world: &World, key: &str, what: &str, body: Value) -> Answer {
    pc_from(world, &format!("{:?}", world.random_address()), Some(key), what, body)
}

const SECRET: &str = "the app's secret";

/// What an app with this secret gives the site.
pub(super) fn proof(world: &World, secret: &str) -> Value {
    json!({ "proof": block_on(world.digest(secret)).unwrap() })
}

fn code(world: &World, email: &str) -> String {
    page(world, email, "pc-code", proof(world, SECRET)).body["code"].as_str().unwrap().to_string()
}

fn link(world: &World, code: &str, name: &str) -> Answer {
    pc(world, "", "link", json!({ "code": code, "secret": SECRET, "pc": name }))
}

/// The key of a PC linked to whoever signs in with `email`.
pub(super) fn linked(world: &World, email: &str, name: &str) -> String {
    let answer = link(world, &code(world, email), name);
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    answer.body["key"].as_str().unwrap().to_string()
}

fn pcs(world: &World, email: &str) -> Vec<String> {
    let me = page(world, email, "me", json!({})).body;
    me["pcs"].as_array().unwrap().iter().map(|pc| pc["name"].as_str().unwrap().to_string()).collect()
}

fn refused(answer: &Answer) -> bool {
    (answer.status, &answer.body) == (400, &json!({ "error": "code" }))
}

#[test]
fn link_code_works_once_and_for_the_player_who_asked() {
    let world = two();
    let code = code(&world, ANA_AT);
    assert!(code.len() == 8 && !code.contains(['0', 'O', '1', 'I', 'L', 'U']), "{code}");
    let answer = link(&world, &code, " DESKTOP-7Q\n ");
    assert_eq!((answer.status, &answer.body["riotId"]), (200, &json!("Ana#LAN")));
    assert_eq!((pcs(&world, ANA_AT), pcs(&world, BO_AT)), (vec!["DESKTOP-7Q".to_string()], vec![]));
    assert!(refused(&link(&world, &code, "again")), "used");
}

#[test]
fn one_proof_a_code_works_only_with_the_secret_it_was_made_for_and_a_wrong_one_uses_nothing_up() {
    let world = two();
    let code = code(&world, ANA_AT);
    for secret in [json!("another"), json!(""), json!(null), proof(&world, SECRET)["proof"].clone()] {
        let answer = pc(&world, "", "link", json!({ "code": code, "secret": secret, "pc": "PC" }));
        assert!(refused(&answer), "a code with the secret {secret}: {:?}", answer.body);
    }
    assert!(refused(&pc(&world, "", "link", json!({ "code": code, "pc": "PC" }))), "a code alone");
    assert_eq!(link(&world, &code, "PC").status, 200, "and still with its own");
}

#[test]
fn one_carry_no_code_is_made_for_what_is_no_proof() {
    let world = two();
    let right = proof(&world, SECRET)["proof"].as_str().unwrap().to_string();
    let wrong = [json!(right[1..]), json!(format!("{right}0")), json!(right.to_uppercase()), json!(right.replace(&right[..1], "g")), json!(null), json!(7)];
    for proof in wrong {
        let answer = page(&world, ANA_AT, "pc-code", json!({ "proof": proof }));
        assert_eq!((answer.status, &answer.body), (400, &json!({ "error": "proof" })), "{proof}");
    }
    assert_eq!(world.index.query_row("SELECT count(*) FROM pc_codes", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn link_code_lasts_ten_minutes_and_a_new_one_ends_the_one_before() {
    let world = two();
    let old = code(&world, ANA_AT);
    world.now_ms.set(NOW + 10 * MIN);
    assert!(refused(&link(&world, &old, "late")));
    let (before, last) = (code(&world, ANA_AT), code(&world, ANA_AT));
    assert!(refused(&link(&world, &before, "replaced")));
    world.now_ms.set(NOW + 20 * MIN - 1);
    assert_eq!(link(&world, &last, "in time").status, 200);
    for unknown in ["ABCDEFGH", "", "'; DROP TABLE pcs"] {
        assert!(refused(&link(&world, unknown, "x")), "{unknown}");
    }
    assert!(refused(&pc(&world, "", "link", json!({ "pc": "no code" }))));
}

#[test]
fn link_code_a_player_who_is_leaving_or_no_longer_invited_gets_no_key() {
    for gone in ["UPDATE players SET leaving = 1", "DELETE FROM invites", "INSERT INTO forget_requests SELECT puuid, 0 FROM players"] {
        let world = two();
        let code = code(&world, ANA_AT);
        world.index.execute(gone, []).unwrap();
        assert!(refused(&link(&world, &code, "PC")), "{gone}");
        assert!(!world.everything().contains("PC"), "{gone}");
    }
}

#[test]
fn link_guess_after_ten_tries_a_minute_an_address_is_refused_a_right_code_too() {
    let world = two();
    let code = code(&world, ANA_AT);
    let from = |from: &str, code: &str| pc_from(&world, from, None, "link", json!({ "code": code, "secret": SECRET, "pc": "PC" }));
    for _ in 0..10 {
        assert!(refused(&from("1.2.3.4", "ABCDEFGH")));
    }
    let eleventh = from("1.2.3.4", &code);
    assert_eq!((eleventh.status, eleventh.body), (429, json!({ "error": "busy", "wait": 60 })));
    assert_eq!(from("5.6.7.8", &code).status, 200, "another address may");
    world.now_ms.set(NOW + MIN);
    assert!(refused(&from("1.2.3.4", "ABCDEFGH")), "and this one, a minute later");
}

#[test]
fn link_key_opens_only_its_own_player_and_only_its_hash_is_kept() {
    let world = two();
    let code = code(&world, ANA_AT);
    let key = linked(&world, ANA_AT, "PC");
    let everything = world.everything();
    for secret in [&key, &code] {
        assert!(!everything.contains(secret.as_str()), "{secret} in {everything}");
    }
    world.now_ms.set(NOW + 5 * MIN);
    let who = world.by_key(&key).unwrap();
    assert_eq!((who.player.as_str(), who.riot_id.as_str()), (CODED, "Ana#LAN"));
    let me = page(&world, ANA_AT, "me", json!({})).body;
    assert_eq!(me["pcs"][0]["seenAtMs"], NOW + 5 * MIN);
    assert_eq!(me["pcs"][0].as_object().unwrap().len(), 3, "{me}");
}

#[test]
fn link_key_is_refused_once_its_player_may_not_be_here() {
    for gone in [
        "DELETE FROM pcs",
        "DELETE FROM invites WHERE email = 'ana@example.com'",
        "UPDATE players SET leaving = 1",
        "INSERT INTO forget_requests VALUES ('AnA-1', 0)",
        "DELETE FROM players",
    ] {
        let world = two();
        let key = linked(&world, ANA_AT, "PC");
        assert!(world.by_key(&key).is_some());
        world.index.execute(gone, []).unwrap();
        assert_eq!(world.by_key(&key), None, "{gone}");
    }
    let world = two();
    linked(&world, ANA_AT, "PC");
    for key in ["", "0", "' OR 1=1 --"] {
        assert_eq!(world.by_key(key), None, "{key}");
    }
}

#[test]
fn link_out_from_either_side_the_key_stops_working() {
    let world = two();
    let (first, second) = (linked(&world, ANA_AT, "One"), linked(&world, ANA_AT, "Two"));
    assert_eq!(pc(&world, &first, "unlink", json!({})).status, 200);
    assert_eq!((world.by_key(&first), pcs(&world, ANA_AT)), (None, vec!["Two".to_string()]));
    let again = pc(&world, &first, "unlink", json!({}));
    assert_eq!((again.status, again.body), (401, json!({ "error": "not linked" })));

    let id = page(&world, ANA_AT, "me", json!({})).body["pcs"][0]["id"].clone();
    page(&world, BO_AT, "pc-unlink", json!({ "id": id }));
    assert!(world.by_key(&second).is_some(), "nobody unlinks another's PC");
    let me = page(&world, ANA_AT, "pc-unlink", json!({ "id": id }));
    assert_eq!((&me.body["state"], &me.body["pcs"]), (&json!("ready"), &json!([])));
    assert_eq!(world.by_key(&second), None);
}

#[test]
fn link_shown_a_pc_linked_again_is_one_and_a_sixth_takes_the_oldest_ones_place() {
    let world = two();
    let first = linked(&world, ANA_AT, "One");
    linked(&world, BO_AT, "Bo's");
    for (i, name) in ["Two", "Three", "Four", "Five"].into_iter().enumerate() {
        world.now_ms.set(NOW + (i as i64 + 1) * MIN);
        linked(&world, ANA_AT, name);
    }
    world.now_ms.set(NOW + 10 * MIN);
    let again = linked(&world, ANA_AT, "One");
    assert_eq!(world.by_key(&first), None);
    assert_eq!(pcs(&world, ANA_AT), ["One", "Five", "Four", "Three", "Two"]);
    world.now_ms.set(NOW + 11 * MIN);
    linked(&world, ANA_AT, "Six");
    assert_eq!(pcs(&world, ANA_AT), ["Six", "One", "Five", "Four", "Three"]);
    assert!(world.by_key(&again).is_some());
    assert_eq!(pcs(&world, BO_AT), ["Bo's"]);
}

// --- reports ----------------------------------------------------------------------------------------------

/// A set as the app sends it.
pub(super) fn set(id: &str, games: &[&str], ended_ms: i64, end: &str) -> Value {
    json!({ "id": id, "games": games, "endedMs": ended_ms, "end": end })
}

pub(super) fn report(world: &World, key: &str, sets: &[Value]) -> Answer {
    pc(world, key, "sets", json!({ "sets": sets }))
}

/// The key of a PC of Ana's that has reported `game`, so it is known as hers.
pub(super) fn ana_links(world: &World, game: &str) -> String {
    let key = linked(world, ANA_AT, "PC");
    assert_eq!(report(world, &key, &[set("a", &[game], 5, "over")]).body["whose"], "yours");
    key
}

/// What is kept of reports: who said it, the set, the game and its place, and how the set ended.
fn kept(world: &World) -> Vec<String> {
    let sql = "SELECT player || ' ' || set_id || ' ' || match_id || ' ' || idx || ' ' || end || CASE WHEN gone THEN ' gone' ELSE '' END \
               FROM pc_sets ORDER BY player, set_id, idx, match_id";
    let mut statement = world.index.prepare(sql).unwrap();
    let rows = statement.query_map([], |r| r.get(0)).unwrap();
    rows.map(|row| row.unwrap()).collect()
}

/// Ana and Bo with `games`, each with its start in minutes before now, held by Ana's journal.
pub(super) fn ana_holds(games: &[(&str, i64)]) -> World {
    let world = two();
    for (id, ago) in games {
        world.plays(id, NOW - ago * MIN, ["p1", "p2", BO, ANA]);
    }
    page(&world, ANA_AT, "import", json!({}));
    world.run();
    world
}

#[test]
fn sets_optin_a_report_of_games_from_before_connecting_fetches_none() {
    let world = two();
    for i in 0..3 {
        world.plays(&format!("m{i}"), NOW - 60 * 24 * 30 * MIN, ["p1", "p2", BO, ANA]);
    }
    let key = linked(&world, ANA_AT, "PC");
    let old = NOW - 60 * 24 * 30 * MIN;
    let answer = report(&world, &key, &[set("s0", &["m0"], old, "over"), set("s1", &["m1"], old, "over"), set("s2", &["m2"], old, "over")]);
    assert_eq!((answer.status, answer.body), (200, json!({ "whose": "unknown", "riotId": "Ana#LAN" })));
    world.run();
    assert_eq!(world.riot.borrow().asked_for("/matches/m"), 0);
    let listed = world.journal(CODED).query_row("SELECT count(*) FROM web_matches", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!((listed, kept(&world)), (0, vec![]));
}

#[test]
fn send_whose_the_games_say_whose_they_are_and_only_the_players_own_are_kept() {
    let world = ana_holds(&[("m1", 100), ("m2", 90)]);
    world.index.execute("INSERT INTO match_players VALUES ('theirs', '^bo-2', 1), ('theirs', 'p1', 0)", []).unwrap();
    let key = linked(&world, ANA_AT, "PC");
    let whose = |sets: &[Value]| report(&world, &key, sets).body["whose"].clone();
    assert_eq!(whose(&[set("b", &["theirs", "new"], 5, "over")]), "not-yours");
    assert_eq!(whose(&[set("n", &["new"], 5, "over")]), "unknown");
    assert_eq!(kept(&world), Vec::<String>::new());
    assert_eq!(whose(&[set("a", &["m1", "m2"], 5, "over")]), "yours");
    assert_eq!(kept(&world), ["^an^a-1 a m1 0 over", "^an^a-1 a m2 1 over"]);
    assert_eq!(whose(&[set("n", &["new"], 9, "open")]), "yours", "from a PC that is known, a set nobody has yet is the player's");
    assert_eq!(whose(&[set("b", &["theirs"], 5, "over")]), "not-yours");
    assert_eq!(kept(&world), ["^an^a-1 a m1 0 over", "^an^a-1 a m2 1 over", "^an^a-1 n new 0 open"]);
}

#[test]
fn link_key_a_report_is_the_keys_players_whatever_the_body_says() {
    let world = ana_holds(&[("m1", 100)]);
    let key = linked(&world, ANA_AT, "PC");
    let body = json!({ "sets": [set("a", &["m1"], 5, "over")], "player": "^bo-2", "riotId": "Bo#LAN" });
    assert_eq!(pc(&world, &key, "sets", body).body["riotId"], "Ana#LAN");
    assert_eq!(kept(&world), ["^an^a-1 a m1 0 over"]);
    for key in [None, Some("0")] {
        assert_eq!(pc_from(&world, "1.1.1.1", key, "sets", json!({ "sets": [] })).status, 401);
    }
}

#[test]
fn link_out_a_call_with_no_sets_only_says_whether_the_key_is_good() {
    let world = ana_holds(&[("m1", 100)]);
    let key = linked(&world, ANA_AT, "PC");
    let calls = world.calls.borrow().len();
    assert_eq!(report(&world, &key, &[]).status, 200);
    assert_eq!(world.calls.borrow().len(), calls, "no journal is woken for it");
}

#[test]
fn link_key_no_call_makes_a_journal() {
    let world = two();
    let key = linked(&world, ANA_AT, "PC");
    world.journal(CODED).execute_batch("DROP TABLE web_meta").unwrap();
    assert_eq!(report(&world, &key, &[set("a", &["m1"], NOW, "open")]).status, 200);
    let made = "SELECT count(*) FROM sqlite_master WHERE name = 'web_meta'";
    assert_eq!(world.journal(CODED).query_row(made, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn opp_later_a_set_said_again_replaces_what_was_said_of_it() {
    let world = ana_holds(&[("m1", 100), ("m2", 90), ("m3", 80)]);
    let key = linked(&world, ANA_AT, "PC");
    let said = |sets: &[Value]| {
        assert_eq!(report(&world, &key, sets).status, 200);
        kept(&world)
    };
    said(&[set("a", &["m1", "m2", "m3"], 5, "open")]);
    let at = || world.index.query_row("SELECT max(at) FROM pc_sets", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = at();
    world.now_ms.set(world.now_ms.get() + MIN);
    said(&[set("a", &["m1", "m2", "m3"], 5, "open")]);
    assert_eq!(at(), before, "the same said twice changes no row");
    assert_eq!(said(&[set("a", &["m1"], 5, "over"), set("b", &["m2"], 5, "cut")]), ["^an^a-1 a m1 0 over", "^an^a-1 b m2 0 cut"]);
    assert_eq!(said(&[json!({ "id": "a", "games": [] })]), ["^an^a-1 b m2 0 cut"], "taken back");
}

#[test]
fn opp_later_of_two_pcs_the_one_that_spoke_last_is_believed() {
    let world = ana_holds(&[("m1", 100), ("m2", 90)]);
    let (old, new) = (linked(&world, ANA_AT, "Old"), linked(&world, ANA_AT, "New"));
    report(&world, &old, &[set("a", &["m1", "m2"], 5, "cut")]);
    report(&world, &new, &[set("a", &["m1"], 5, "over"), set("b", &["m2"], 5, "over")]);
    assert_eq!(kept(&world), ["^an^a-1 a m1 0 over", "^an^a-1 b m2 0 over"]);
}

#[test]
fn link_key_a_call_that_is_too_much_or_makes_no_sense_is_refused() {
    let world = ana_holds(&[("m1", 100)]);
    let key = linked(&world, ANA_AT, "PC");
    let many = |n: usize| vec![set("a", &["m1"], 5, "over"); n];
    let long: Vec<String> = (0..201).map(|i| format!("g{i}")).collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    for wrong in [json!({}), json!({ "sets": many(201) }), json!({ "sets": [set("a", &long, 5, "over")] }), json!({ "sets": [set("a", &["m1"], 5, "lost")] })] {
        assert_eq!(pc(&world, &key, "sets", wrong).status, 400);
    }
    assert_eq!(kept(&world), Vec::<String>::new());
    let newer = json!({ "sets": [{ "id": "a", "games": ["m1"], "endedMs": 5, "end": "over", "lobby": "later" }], "v": 2 });
    assert_eq!(pc(&world, &key, "sets", newer).status, 200, "a field not known here is passed over");
}

#[test]
fn link_key_the_door_answers_nothing_else() {
    let world = two();
    let key = linked(&world, ANA_AT, "PC");
    for path in ["me", "view/home_view", "disconnect", "", "link/x"] {
        assert_eq!(pc(&world, &key, path, json!({})).status, 404, "{path}");
    }
    let ask = |method, body| PcAsk { method, path: "/pc/v1/link", key: None, from: "", body };
    assert_eq!(block_on(pc::answer(&world, &ask("GET", Some("")))).0.status, 405);
    assert_eq!(block_on(pc::answer(&world, &ask("POST", None))).0.status, 413);
    assert_eq!(block_on(pc::answer(&world, &ask("POST", Some(&"x".repeat(BODY_MAX + 1))))).0.status, 413);
    assert!(!world.calls.borrow().iter().any(|call| matches!(call.act, Act::Disconnect)));
}

const DAY_S: i64 = 24 * 3600;
const TODAY_S: i64 = NOW_S - NOW_S % DAY_S;

fn startgg(world: &World, from: &str, body: Value) -> (u16, Value) {
    let answer = pc_from(world, from, None, "startgg", body);
    (answer.status, answer.body)
}

/// A start.gg that knows one profile, whose player won one set today.
fn bracket() -> World {
    let world = World::new();
    let side = |player: i64, riot_id: &str, score: i64| {
        json!({ "entrant": { "participants": [{ "player": { "id": player }, "connectedAccounts": { "riot": { "value": riot_id } } }] },
                "standing": { "stats": { "score": { "value": score } } } })
    };
    let set = json!({
        "id": 900, "startedAt": TODAY_S, "completedAt": TODAY_S + 600, "fullRoundText": "Winners Round 1", "round": 1, "phaseGroup": { "id": 5 },
        "slots": [side(77, "Ana#LAN", 2), side(5, "Bo Bo#LAN", 1)],
        "event": { "id": 3, "name": "2XKO", "slug": "tournament/cup-3/event/2xko", "videogame": { "id": 64423 }, "tournament": { "id": 9, "name": "The Cup #3" } },
    });
    world.startgg.borrow_mut().users.insert("a1b2c3d4".into(), 77);
    world.startgg.borrow_mut().sets.insert(77, vec![(TODAY_S + 600, set)]);
    world
}

#[test]
fn wsg_route_a_profile_is_its_player_and_a_player_their_sets_with_no_key() {
    let world = bracket();
    assert_eq!(startgg(&world, "::1", json!({ "profile": "a1b2c3d4" })), (200, json!({ "player": 77 })));
    assert_eq!(startgg(&world, "::1", json!({ "profile": "00000000" })), (404, json!({ "error": "not a profile" })));
    let sets = json!([{
        "set": { "id": 900, "called": TODAY_S, "reported": TODAY_S + 600, "won": 2, "lost": 1, "opponents": ["bobo"], "tourney": 9, "round_no": 1, "phase_group": 5 },
        "series": { "key": "cup", "name": "The Cup" }, "tourney": "The Cup #3", "round": "Winners Round 1",
        "url": "https://www.start.gg/tournament/cup-3/event/2xko/set/900", "event": "2XKO", "event_id": 3,
    }]);
    assert_eq!(startgg(&world, "::1", json!({ "player": 77, "since": TODAY_S, "page": 1 })), (200, json!({ "sets": sets, "pages": 1 })));
    assert!(!world.everything().contains("a1b2c3d4"), "nothing is kept of it");
}

#[test]
fn wsg_route_what_makes_no_sense_never_reaches_start_gg() {
    let world = bracket();
    let page = |player: i64, since: i64, page: i64| json!({ "player": player, "since": since, "page": page });
    let wrong = [
        json!(null), json!({}), json!({ "profile": 7 }), json!({ "profile": "" }), json!({ "profile": "A1B2C3D4" }),
        json!({ "profile": "user/a1b2c3d4" }), json!({ "player": 77 }), json!({ "player": "77", "since": TODAY_S, "page": 1 }),
        page(0, TODAY_S, 1), page(77, TODAY_S + 1, 1), page(77, TODAY_S + DAY_S, 1), page(77, -DAY_S, 1), page(77, TODAY_S, 0),
        page(77, TODAY_S, 501),
    ];
    for (i, body) in wrong.into_iter().enumerate() {
        assert_eq!(startgg(&world, &format!("1.1.1.{i}"), body.clone()).0, 400, "{body}");
    }
    assert_eq!(world.startgg.borrow().asked, Vec::<Value>::new());
}

#[test]
fn wsg_route_no_answer_is_never_no_profile_and_never_no_sets() {
    let world = bracket();
    for (status, body, want) in [
        (500, "", (424, json!({ "error": "no answer from start.gg" }))),
        (200, "{\"errors\":[{}],\"data\":null}", (424, json!({ "error": "no answer from start.gg" }))),
        (429, "", (429, json!({ "error": "busy", "wait": 60 }))),
    ] {
        for ask in [json!({ "profile": "a1b2c3d4" }), json!({ "player": 77, "since": TODAY_S, "page": 1 })] {
            world.startgg.borrow_mut().instead.push((status, body.into()));
            assert_eq!(startgg(&world, "::1", ask), want, "{status}");
        }
    }
}

#[test]
fn wsg_few_one_address_asks_twenty_times_a_minute_whatever_it_asks() {
    let world = bracket();
    let nothing = |from: &str| startgg(&world, from, json!({})).0;
    for i in 0..20 {
        assert_eq!(nothing(&format!("2001:db8:1:2::{i:x}")), 400);
        world.now_ms.set(world.now_ms.get() + 1_000);
    }
    assert_eq!(startgg(&world, "2001:db8:1:2:ffff::1", json!({})), (429, json!({ "error": "busy", "wait": 40 })), "one line has all of these");
    assert_eq!(nothing("2001:db8:1:3::1"), 400, "another line");
    assert!(refused(&pc_from(&world, "2001:db8:1:2::1", None, "link", json!({ "code": "ABCDEFGH" }))), "links are counted apart");
    world.now_ms.set(NOW + 60_000);
    assert_eq!((nothing("2001:db8:1:2::1"), nothing("2001:db8:1:2::1")), (400, 429), "the first is a minute old");
}

#[test]
fn wsg_pace_apps_leave_start_gg_a_third_for_the_web() {
    let world = bracket();
    let profile = |i: i64| startgg(&world, &format!("1.1.1.{i}"), json!({ "profile": "a1b2c3d4" }));
    for i in 0..40 {
        assert_eq!(profile(i).0, 200);
    }
    assert_eq!(profile(40), (429, json!({ "error": "busy", "wait": 61 })), "a second counts until its end");
    assert_eq!(world.startgg.borrow().asked.len(), 40);
    let of_the_web = |_| block_on(crate::startgg::player_of(&world, crate::pace::Kind::Visit, "a1b2c3d4"));
    assert_eq!((0..21).map(of_the_web).filter(Result::is_ok).count(), 20);
}

const MINE: &str = "0a1b2c3d";
const OTHER: &str = "ffffffff";

/// Ana with a linked PC whose games are known to be hers, and start.gg with two profiles.
fn ana_shares() -> (World, String) {
    let world = two();
    world.plays("m1", NOW - 100 * MIN, ["p1", "p2", "p3", ANA]);
    page(&world, ANA_AT, "import", json!({}));
    world.run();
    world.startgg.borrow_mut().users.extend([(MINE.to_string(), 77), (OTHER.to_string(), 5)]);
    let key = ana_links(&world, "m1");
    (world, key)
}

/// What the PC says of its connection, and what holds here.
fn shares(world: &World, key: &str, body: Value) -> Value {
    let answer = pc(world, key, "startgg", body);
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    answer.body
}

fn holds(profile: Option<(&str, i64)>, removed: &[i64]) -> Value {
    json!({ "startgg": profile.map(|(user, player)| json!({ "user": user, "player": player })), "removed": removed })
}

fn on_the_web(world: &World, ask: Value) -> Value {
    page(world, ANA_AT, "startgg", ask).body["startgg"]["profile"].clone()
}

#[test]
fn wsg_both_the_app_and_the_web_have_one_connection() {
    let (world, key) = ana_shares();
    assert_eq!(shares(&world, &key, json!({ "first": true, "mine": null })), holds(None, &[]));
    let mine = json!({ "user": MINE, "player": 77 });
    assert_eq!(shares(&world, &key, json!({ "first": false, "mine": mine, "removed": [], "undone": [] })), holds(Some((MINE, 77)), &[]));
    let me = page(&world, ANA_AT, "me", json!({})).body;
    assert_eq!((&me["startgg"]["looking"], &me["startgg"]["shared"]), (&json!(true), &json!(true)), "it looks here too");
    world.run();
    assert!(!world.startgg.borrow().asked.is_empty());
    assert_eq!(on_the_web(&world, json!({ "link": format!("start.gg/user/{OTHER}") })), "start.gg/user/ffffffff");
    let shared = || page(&world, ANA_AT, "me", json!({})).body["startgg"]["shared"].clone();
    assert_eq!(shared(), Value::Null, "the app has not asked since");
    assert_eq!(shares(&world, &key, json!({ "first": false })), holds(Some((OTHER, 5)), &[]));
    assert_eq!(shared(), true);
}

#[test]
fn wsg_both_nothing_is_shared_before_the_pcs_games_are_known_or_without_a_key_that_is_good() {
    let (world, _) = ana_shares();
    let first = json!({ "first": true, "mine": { "user": OTHER, "player": 5 } });
    let key = linked(&world, ANA_AT, "NEW");
    on_the_web(&world, json!({ "link": format!("start.gg/user/{MINE}") }));
    let answer = pc(&world, &key, "startgg", first.clone());
    assert_eq!((answer.status, &answer.body), (409, &json!({ "error": "not known" })), "and the web's is not told");
    assert_eq!(pc(&world, "0", "startgg", first).status, 401);
    let bo = linked(&world, BO_AT, "BO");
    report(&world, &bo, &[set("a", &["m1"], 5, "over")]);
    assert_eq!(pc(&world, &bo, "startgg", json!({ "first": true, "mine": null })).status, 409, "someone else's games");
}

/// What the PC says of the main team, and what holds here.
fn agrees(world: &World, key: &str, body: Value) -> Value {
    let answer = pc(world, key, "main-team", body);
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    answer.body["team"].clone()
}

/// Ana's games as if she had played both champions: two with Ahri and Vi and one with Lux and Thresh, or as `teams` says.
fn ana_plays(teams: [&str; 3]) -> (World, String) {
    let world = ana_holds(&[("m1", 300), ("m2", 200), ("m3", 100)]);
    let key = ana_links(&world, "m1");
    world.run();
    for (game, team) in ["m1", "m2", "m3"].into_iter().zip(teams) {
        world.journal(CODED).execute("UPDATE game_champs SET team = ?2 WHERE game_id = ?1", [game, team]).unwrap();
        let total = "INSERT INTO team_totals VALUES (?1, ?2, 1, 0, 1, 0, 60, 5) ON CONFLICT DO UPDATE SET games_won = games_won + 1";
        world.journal(CODED).execute(total, [CODED, team]).unwrap();
    }
    (world, key)
}

/// The main team Home shows.
fn on_home(world: &World) -> Value {
    let days: Vec<i64> = (0..8).map(|i| NOW + i * 24 * 60 * MIN).collect();
    let args = json!({ "window": { "today": [days[0], days[1]], "week": days } });
    page(world, ANA_AT, "view/home_view", json!({ "args": args, "lang": "en" })).body["main"]["row"]["team"].clone()
}

#[test]
fn one_public_a_shared_profile_shows_the_team_a_pc_told() {
    let (world, key) = ana_plays(["ahri+vi", "ahri+vi", "lux+thresh"]);
    page(&world, ANA_AT, "share", json!({ "on": true }));
    let shown = || {
        let shared = page(&world, BO_AT, "public", json!({ "riotId": "Ana#LAN", "before": null, "lang": "en" })).body;
        shared["mainTeam"]["faces"].as_array().unwrap().iter().map(|face| face["slug"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!((shown(), on_home(&world)), (vec!["ahri".to_string(), "vi".into()], json!("ahri+vi")), "the most played");
    agrees(&world, &key, json!({ "team": "lux+thresh" }));
    assert_eq!((shown(), on_home(&world)), (vec!["lux".to_string(), "thresh".into()], json!("lux+thresh")));
}

#[test]
fn one_nogames_a_team_without_games_here_is_kept_and_the_most_played_shows() {
    let (world, key) = ana_plays(["ahri+vi", "ahri+vi", "lux+thresh"]);
    for team in ["sett+yasuo", "?+sett", "newchampion", "id:0123456789abcdef0123456789abcdef+vi"] {
        assert_eq!(agrees(&world, &key, json!({ "team": team })), team);
        assert_eq!((world.meta(CODED, "main_team").unwrap(), on_home(&world)), (team.to_string(), json!("ahri+vi")));
    }
    make_old(&world);
    assert_eq!(page(&world, ANA_AT, "me", json!({})).body["rebuilding"], true);
    assert_eq!(agrees(&world, &key, json!({ "team": "lux+thresh" })), "lux+thresh", "a recount is under way");
    world.run();
    assert_eq!(agrees(&world, &key, json!({})), "lux+thresh");
}

#[test]
fn one_nogames_a_word_that_is_no_team_changes_nothing() {
    let (world, key) = ana_shares();
    agrees(&world, &key, json!({ "team": "lux+thresh" }));
    let long = "x".repeat(121);
    for wrong in [json!(""), json!("+vi"), json!("lux+"), json!("a+b+c"), json!("lux thresh"), json!("lux\n+vi"), json!("lux\u{0}"), json!(long), json!(null), json!(7), json!(["lux"])] {
        let answer = pc(&world, &key, "main-team", json!({ "team": wrong }));
        assert_eq!((answer.status, &answer.body), (400, &json!({ "error": "team" })), "{wrong}");
    }
    assert_eq!(agrees(&world, &key, json!({})), "lux+thresh");
    assert_eq!(agrees(&world, &key, json!({ "team": long[1..] })), long[1..]);
}

#[test]
fn one_known_a_key_whose_games_are_not_known_as_its_players_says_and_hears_nothing() {
    let (world, known) = ana_shares();
    agrees(&world, &known, json!({ "team": "lux+thresh" }));
    let key = linked(&world, ANA_AT, "NEW");
    for body in [json!({ "team": "ahri+vi" }), json!({})] {
        let answer = pc(&world, &key, "main-team", body);
        assert_eq!((answer.status, &answer.body), (409, &json!({ "error": "not known" })));
    }
    assert_eq!(pc(&world, "0", "main-team", json!({ "team": "ahri+vi" })).status, 401);
    assert_eq!(agrees(&world, &known, json!({})), "lux+thresh");

    world.journal(CODED).execute_batch("DROP TABLE web_meta").unwrap();
    world.restart();
    assert_eq!(pc(&world, &known, "main-team", json!({ "team": "ahri+vi" })).status, 409, "no journal yet");
    let made = "SELECT count(*) FROM sqlite_master WHERE name = 'web_meta'";
    assert_eq!(world.journal(CODED).query_row(made, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn one_first_what_a_pc_tells_is_the_main_team_and_without_one_it_takes_the_webs() {
    let (world, key) = ana_shares();
    assert_eq!(agrees(&world, &key, json!({})), Value::Null, "nobody picked one");
    world.set_meta(CODED, "main_team", "ahri+vi");
    let rev = || world.meta(CODED, "rev").unwrap().parse::<i64>().unwrap();
    let before = rev();
    assert_eq!((agrees(&world, &key, json!({})), rev()), (json!("ahri+vi"), before), "only the web has one");
    assert_eq!((agrees(&world, &key, json!({ "team": "lux+thresh" })), rev()), (json!("lux+thresh"), before + 1), "they differ");
    assert_eq!((agrees(&world, &key, json!({ "team": "lux+thresh" })), rev()), (json!("lux+thresh"), before + 1), "they are the same");
    assert_eq!(world.meta(CODED, "main_team").unwrap(), "lux+thresh");
}

#[test]
fn wsg_both_a_body_that_makes_no_sense_changes_nothing() {
    let (world, key) = ana_shares();
    for wrong in [json!({ "mine": { "user": MINE } }), json!({ "mine": { "user": "../x", "player": 1 } }), json!({ "mine": { "user": MINE, "player": -1 } }), json!({ "removed": ["1"] }), json!({ "undone": 4 })] {
        assert_eq!(pc(&world, &key, "startgg", wrong).status, 400);
    }
    world.startgg.borrow_mut().no_key = true;
    assert_eq!(pc(&world, &key, "startgg", json!({ "first": false })).status, 424, "this site has no start.gg: nobody disconnected");
}

#[test]
fn wsg_both_link_the_webs_profile_stays_at_the_first_contact_and_never_after_it() {
    let (world, key) = ana_shares();
    on_the_web(&world, json!({ "link": format!("start.gg/user/{MINE}") }));
    let theirs = |first: bool| json!({ "first": first, "mine": { "user": OTHER, "player": 5 }, "removed": [8], "undone": [] });
    assert_eq!(shares(&world, &key, theirs(true)), holds(Some((MINE, 77)), &[]), "8 is the other profile's");
    assert_eq!(shares(&world, &key, json!({ "first": true, "mine": null, "removed": [8] })), holds(Some((MINE, 77)), &[]));
    let same = json!({ "first": true, "mine": { "user": MINE, "player": 77 }, "removed": [9], "undone": [] });
    assert_eq!(shares(&world, &key, same), holds(Some((MINE, 77)), &[9]), "both keep what was removed");
    assert_eq!(shares(&world, &key, theirs(false)), holds(Some((OTHER, 5)), &[8]));
}

#[test]
fn wsg_both_link_a_profile_the_web_still_asks_for_is_waited_for() {
    let (world, key) = ana_shares();
    world.startgg.borrow_mut().instead.push((503, String::new()));
    on_the_web(&world, json!({ "link": format!("start.gg/user/{MINE}") }));
    let answer = pc(&world, &key, "startgg", json!({ "first": true, "mine": { "user": OTHER, "player": 5 } }));
    assert_eq!((answer.status, &answer.body), (429, &json!({ "error": "busy", "wait": 60 })));
    assert_eq!(shares(&world, &key, json!({ "first": false, "mine": null })), holds(None, &[]), "disconnected there since");
}

#[test]
fn wsg_both_leave_disconnect_not_this_one_and_undo_from_either_side() {
    let (world, key) = ana_shares();
    let mine = json!({ "user": MINE, "player": 77 });
    shares(&world, &key, json!({ "first": true, "mine": mine }));
    assert_eq!(shares(&world, &key, json!({ "first": false, "removed": [4, 6] })), holds(Some((MINE, 77)), &[4, 6]));
    assert_eq!(shares(&world, &key, json!({ "first": false, "undone": [4, 7] })), holds(Some((MINE, 77)), &[6]));
    on_the_web(&world, json!({ "undo": 6 }));
    on_the_web(&world, json!({ "remove": 5 }));
    assert_eq!(shares(&world, &key, json!({ "first": false })), holds(Some((MINE, 77)), &[5]));
    on_the_web(&world, json!({ "leave": true }));
    assert_eq!(shares(&world, &key, json!({ "first": false, "removed": [4] })), holds(None, &[]));
    shares(&world, &key, json!({ "first": false, "mine": mine }));
    assert_eq!(shares(&world, &key, json!({ "first": false, "mine": null })), holds(None, &[]));
    assert_eq!(page(&world, ANA_AT, "me", json!({})).body["startgg"], Value::Null);
}

// --- merges and splits ------------------------------------------------------------------------------------------------

/// Ana's two lobbies against Bo, 20 minutes apart, reported by her PC as the game logged them: two sets.
fn ana_halves() -> (World, String, [Value; 2]) {
    let world = ana_holds(&[("m1", 100), ("m2", 95), ("m3", 90), ("n1", 70), ("n2", 65)]);
    let key = linked(&world, ANA_AT, "PC");
    let logged = [set("m1", &["m1", "m2", "m3"], NOW - 88 * MIN, "over"), set("n1", &["n1", "n2"], NOW - 63 * MIN, "over")];
    assert_eq!(report(&world, &key, &logged).body["whose"], "yours");
    world.run();
    (world, key, logged)
}

fn ana_sets(world: &World) -> Vec<String> {
    let sql = "SELECT series_id || ':' || (SELECT count(*) FROM games g WHERE g.series_id = s.series_id) FROM sets s ORDER BY started_at";
    let db = world.journal(CODED);
    let mut statement = db.prepare(sql).unwrap();
    let rows = statement.query_map([], |r| r.get(0)).unwrap();
    rows.map(|row| row.unwrap()).collect()
}

#[test]
fn sync_merge_a_merge_told_by_a_pc_is_kept_and_every_choice_by_hand_comes_back() {
    let (world, key, _) = ana_halves();
    assert_eq!(ana_sets(&world), ["m1:3", "n1:2"]);
    let merge = json!({ "at": 5, "kind": "merge", "by": "hand", "groups": [["m1", "m2", "m3"], ["n1", "n2"]] });
    let by_startgg = json!({ "at": 6, "kind": "merge", "by": "startgg", "groups": [["m1"], ["m2"]] });
    let answer = pc(&world, &key, "choices", json!({ "choices": [merge.clone(), by_startgg] }));
    assert_eq!((answer.status, answer.body), (200, json!({ "choices": [merge.clone()] })), "SYNC-merge: not every choice by hand kept here");
    world.run();
    assert_eq!(ana_sets(&world), ["m1:5"], "SYNC-merge: the web journal does not follow the PC's merge");
    assert_eq!(pc(&world, &key, "choices", json!({ "choices": [] })).body, json!({ "choices": [merge] }));
    assert_eq!(pc(&world, &key, "choices", json!({ "choices": [{ "at": 1 }] })).status, 400);
    assert_eq!(pc(&world, "0", "choices", json!({ "choices": [] })).status, 401);
}

#[test]
fn sync_web_groups_the_pcs_report_of_the_lobbies_does_not_undo_the_merge() {
    let (world, key, logged) = ana_halves();
    let merge = json!({ "at": 5, "kind": "merge", "by": "hand", "groups": [["m1", "m2", "m3"], ["n1", "n2"]] });
    pc(&world, &key, "choices", json!({ "choices": [merge] }));
    world.run();
    let rev = world.meta(CODED, "rev");
    // The PC says again what the game logged: a check of the sets follows.
    report(&world, &key, &[set("n1", &["n1", "n2"], NOW - 62 * MIN, "over"), logged[0].clone()]);
    world.run();
    assert_eq!(ana_sets(&world), ["m1:5"]);
    assert_eq!(world.meta(CODED, "rev"), rev, "SYNC-web-groups: the check of the sets made the merged journal again");
}

#[test]
fn sync_web_groups_games_that_come_after_the_merge_go_straight_into_the_merged_set() {
    let world = ana_holds(&[("m1", 20), ("m2", 15), ("m3", 10)]);
    let key = linked(&world, ANA_AT, "PC");
    assert_eq!(report(&world, &key, &[set("m1", &["m1", "m2", "m3"], NOW - 8 * MIN, "over")]).body["whose"], "yours");
    let merge = json!({ "at": 5, "kind": "merge", "by": "hand", "groups": [["m1", "m2", "m3"], ["n1", "n2"]] });
    assert_eq!(pc(&world, &key, "choices", json!({ "choices": [merge] })).status, 200);
    world.run();
    assert_eq!(ana_sets(&world), ["m1:3"], "a choice whose games are not here yet waits");
    // The second lobby, 15 minutes after the first: by the gap alone a set of its own.
    for (id, from_now) in [("n1", 5), ("n2", 10)] {
        world.plays(id, NOW + from_now * MIN, ["p1", "p2", BO, ANA]);
    }
    world.now_ms.set(NOW + 60 * MIN);
    world.ask(CODED, Act::Poll).unwrap();
    world.run();
    assert_eq!(ana_sets(&world), ["m1:5"], "SYNC-web-groups: the games of the second lobby came in as a set of their own");
}
