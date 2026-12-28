//! A player's start.gg profile: connecting it, when it looks, and what becomes of the marks.

use serde_json::{json, Value};

use crate::access::KeyCache;
use crate::host::Act;
use crate::site::{answer, every_half_hour, Answer, Ask};
use crate::testworld::{block_on, doors, token, World, NOW_S};

const MIN: i64 = 60_000;
const DAY: i64 = 24 * 60 * MIN;
const NOW: i64 = NOW_S * 1000;
const ANA: &str = "AnA-1";
const CODED: &str = "^an^a-1";
/// Ana's player id on start.gg.
const PLAYER: i64 = 77;
const CODE: &str = "0a1b2c3d";

fn posts(world: &World, path: &str, body: &Value) -> Answer {
    let token = token(json!({ "email": "ana@example.com", "exp": NOW_S * 2 }));
    let method = if path == "me" { "GET" } else { "POST" };
    let ask = Ask { method, path: &format!("/api/{path}"), token: Some(&token), cookie: None, from: "", own_page: true, body: &body.to_string() };
    block_on(answer(world, &doors(), &KeyCache::new(), &ask)).0
}

fn startgg(world: &World, body: Value) -> Value {
    let answer = posts(world, "startgg", &body);
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    answer.body["startgg"].clone()
}

fn connect(world: &World) -> Value {
    startgg(world, json!({ "link": format!("https://www.start.gg/user/{CODE}") }))
}

fn shown(world: &World) -> Value {
    posts(world, "me", &Value::Null).body["startgg"].clone()
}

/// Ana, connected, whose profile start.gg knows.
fn ana() -> World {
    let world = World::new();
    world.riot_knows("ana@example.com", "Ana#LAN", ANA);
    for name in ["Bo", "Cy", "Di", "Mate"] {
        world.riot.borrow_mut().accounts.insert(format!("{name}#LAN"), format!("{name}-2"));
    }
    world.startgg.borrow_mut().users.insert(CODE.into(), PLAYER);
    assert_eq!(posts(&world, "connect", &json!({})).status, 200);
    world
}

/// A private set against `rival` whose first game starts at `start`: `w` and `l` for each game. Its games are called
/// `id` and their number.
fn plays(world: &World, id: &str, start: i64, rival: &str, results: &str) {
    for (i, result) in (0..).zip(results.chars()) {
        let (rival, other) = (format!("{rival}-2"), format!("{rival}-3"));
        let players = if result == 'w' { [ANA, "Mate-2", &rival, &other] } else { [&rival, &other, ANA, "Mate-2"] };
        world.plays(&format!("{id}{i}"), start + i * 5 * MIN, players);
    }
}

fn casual(world: &World, id: &str) {
    let mut riot = world.riot.borrow_mut();
    let json = &mut riot.matches.get_mut(id).unwrap().2;
    *json = json.replace("\"private\"", "\"casual\"").replace("private_lobby", "casual");
}

/// A bracket set reported at `at` (ms), `won` to `lost` against `rival`.
fn reports(world: &World, id: i64, at: i64, (won, lost): (i64, i64), rival: &str, tourney: &str) {
    let tourney_id: i64 = tourney.bytes().map(i64::from).sum();
    let side = |player: i64, riot_id: &str, score: i64| {
        json!({ "entrant": { "standing": { "placement": 5, "isFinal": true }, "participants": [{ "player": { "id": player }, "connectedAccounts": { "riot": { "value": riot_id } } }] },
                "standing": { "stats": { "score": { "value": score } } } })
    };
    let set = json!({
        "id": id, "startedAt": at / 1000 - 900, "completedAt": at / 1000, "fullRoundText": "Winners Round 1",
        "slots": [side(PLAYER, "Ana#LAN", won), side(5, &format!("{rival}#LAN"), lost)],
        "event": { "slug": format!("tournament/t{tourney_id}/event/2xko"), "videogame": { "id": 64423 },
                   "tournament": { "id": tourney_id, "name": tourney } },
    });
    let mut side = world.startgg.borrow_mut();
    let sets = side.sets.entry(PLAYER).or_default();
    sets.push((at / 1000, set));
    sets.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
}

fn import(world: &World) {
    posts(world, "import", &json!({}));
    world.run();
}

/// The journal's marks: each set (its first game) and its bracket set.
fn marks(world: &World) -> Vec<String> {
    let db = world.journal(CODED);
    let mut rows = db.prepare("SELECT series_id || ' ' || bracket_set FROM set_tourney ORDER BY 1").unwrap();
    let rows = rows.query_map([], |r| r.get(0)).unwrap();
    rows.map(|row| row.unwrap()).collect()
}

/// How many questions start.gg was asked since the last time this was called.
fn asked(world: &World) -> usize {
    std::mem::take(&mut world.startgg.borrow_mut().asked).len()
}

fn rev(world: &World) -> Option<String> {
    world.meta(CODED, "rev")
}

/// `n` private sets of 2-1 against Bo, one a day, the newest two days ago, all imported, and start.gg has every one of them.
fn many(n: i64) -> World {
    let world = ana();
    for i in 0..n {
        let start = NOW - (n - i + 1) * DAY;
        plays(&world, &format!("s{i:02}-"), start, "Bo", "wlw");
        reports(&world, 100 + i, start + 16 * MIN, (2, 1), "Bo", &format!("Tuco Tuesday #{}", i % 9));
    }
    import(&world);
    world
}

// --- connecting -------------------------------------------------------------------------------------------

#[test]
fn sgg_link_only_a_profiles_link_connects() {
    let world = ana();
    assert_eq!(shown(&world), Value::Null);
    for link in ["https://www.start.gg/user/0a1b2c3d", "start.gg/user/0a1b2c3d/results", " http://start.gg/user/0A1B2C3D?tab=1 ", "0a1b2c3d", "user/0a1b2c3d"] {
        assert!(startgg(&world, json!({ "link": link })).is_object(), "{link}");
        assert_eq!(world.meta(CODED, "startgg_player").unwrap(), "77");
        assert_eq!(startgg(&world, json!({ "leave": true })), Value::Null);
    }
    let not_one = ["https://www.start.gg/tournament/0a1b2c3d", "https://www.start.gg/tournament/tns/event/2xko", "https://start.gg", "", "ffffffff", "https://example.com/user/0a1b2c3d"];
    for link in not_one {
        let answer = posts(&world, "startgg", &json!({ "link": link }));
        assert_eq!((answer.status, &answer.body["error"]), (400, &json!("not a profile")), "{link}");
    }
    assert_eq!(shown(&world), Value::Null);
    assert_eq!(posts(&world, "startgg", &json!({})).status, 400);
}

#[test]
fn sgg_link_without_a_key_there_is_nothing_to_connect() {
    let world = ana();
    world.startgg.borrow_mut().no_key = true;
    let me = posts(&world, "me", &Value::Null).body;
    assert!(me.get("startgg").is_none(), "{me}");
}

#[test]
fn sgg_first_every_page_is_read_and_every_set_marked() {
    let world = many(38);
    // A set it counted for twice is one set; a private one nobody reported is none.
    plays(&world, "extra", NOW - DAY, "Cy", "ww");
    assert_eq!(connect(&world), json!({ "sets": 0, "tourneys": 0, "profile": "start.gg/user/0a1b2c3d", "looking": true, "trouble": false }));
    asked(&world);
    let before: i64 = rev(&world).unwrap().parse().unwrap();
    world.run();
    assert_eq!(asked(&world), 4);
    assert_eq!(marks(&world).len(), 38);
    assert_eq!(rev(&world).unwrap(), (before + 1).to_string());
    assert_eq!(shown(&world), json!({ "sets": 38, "tourneys": 9, "profile": "start.gg/user/0a1b2c3d", "looking": false, "trouble": false }));
    // The same look again writes nothing.
    let before = world.dump(CODED, false);
    world.set_meta(CODED, "startgg_looks", r#"[{"after":0,"at":0,"from":0,"first":0}]"#);
    world.ask(CODED, Act::Continue).unwrap();
    world.run();
    assert_eq!(asked(&world), 4);
    assert_eq!((world.dump(CODED, false), rev(&world).unwrap()), (before.clone(), shown_rev(&world)));
}

fn shown_rev(world: &World) -> String {
    posts(world, "me", &Value::Null).body["rev"].to_string()
}

#[test]
fn sgg_rest_more_pages_than_one_alarm_reads_are_read_a_minute_later() {
    let world = many(1);
    for i in 0..250 {
        reports(&world, 1_000 + i, NOW - DAY + i * 1000, (2, 0), "Nobody", "TNS #1");
    }
    connect(&world);
    asked(&world);
    world.next_alarm();
    assert_eq!((asked(&world), marks(&world).len()), (20, 0), "nothing is decided before the last page");
    assert_eq!(shown(&world)["looking"], true);
    let at = world.now_ms.get();
    world.next_alarm();
    assert_eq!((world.now_ms.get() - at, asked(&world)), (MIN, 1));
    assert_eq!(marks(&world), ["s00-0 100"]);
}

#[test]
fn sgg_other_someone_elses_profile_marks_nothing() {
    let world = ana();
    plays(&world, "a", NOW - 2 * DAY, "Bo", "ww");
    import(&world);
    reports(&world, 1, NOW - 2 * DAY + 10 * MIN, (2, 0), "Stranger", "TNS #1");
    connect(&world);
    world.run();
    assert_eq!((marks(&world).len(), &shown(&world)["sets"]), (0, &json!(0)));
}

#[test]
fn sgg_leave_takes_the_marks_the_profile_and_nothing_else() {
    let world = many(3);
    let (journal, me) = (world.dump(CODED, false), posts(&world, "me", &Value::Null).body["shell"].clone());
    connect(&world);
    world.run();
    let db = world.journal(CODED);
    let first = r#"{"remove":100}"#;
    startgg(&world, serde_json::from_str(first).unwrap());
    assert_eq!(marks(&world).len(), 2);
    assert_eq!(startgg(&world, json!({ "leave": true })), Value::Null);
    assert_eq!(world.dump(CODED, false), journal);
    assert_eq!(posts(&world, "me", &Value::Null).body["shell"], me);
    let left: i64 = db.query_row("SELECT (SELECT count(*) FROM web_tourney) + (SELECT count(*) FROM web_meta WHERE key LIKE 'startgg%')", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
    // A new connection starts over: what was taken off is marked again.
    connect(&world);
    world.run();
    assert_eq!(marks(&world).len(), 3);
    posts(&world, "disconnect", &json!({}));
    let everything = world.everything();
    assert!(!everything.contains("Tuco") && !everything.contains(CODE), "{everything}");
}

#[test]
fn sgg_leave_during_a_look_throws_away_what_it_found() {
    let world = many(2);
    connect(&world);
    world.startgg.borrow_mut().meanwhile = Some(Box::new(|world| drop(startgg(world, json!({ "leave": true })))));
    world.run();
    assert_eq!((marks(&world).len(), shown(&world), world.meta(CODED, "startgg_page")), (0, Value::Null, None));
    // Out and in again: the old look's answer isn't the new one's.
    connect(&world);
    world.startgg.borrow_mut().meanwhile = Some(Box::new(|world| {
        startgg(world, json!({ "leave": true }));
        world.now_ms.set(world.now_ms.get() + 1);
        connect(world);
    }));
    asked(&world);
    world.run();
    assert_eq!((asked(&world), marks(&world).len()), (3, 2));
    // And the whole journal.
    connect(&world);
    world.startgg.borrow_mut().meanwhile = Some(Box::new(|world| drop(posts(world, "disconnect", &json!({})))));
    world.run();
    assert!(world.dump(CODED, true).is_empty() && world.dump(CODED, false).is_empty());
}

/// What the box says before start.gg said whose profile it is.
fn pending(looking: bool) -> Value {
    json!({ "sets": 0, "tourneys": 0, "profile": "start.gg/user/0a1b2c3d", "looking": looking, "trouble": !looking })
}

#[test]
fn wsg_down_a_profile_is_kept_until_start_gg_says_whose_it_is() {
    for (status, wait) in [(500, 60), (429, 1)] {
        let world = many(1);
        world.startgg.borrow_mut().instead = vec![(status, String::new()), (status, String::new())];
        assert_eq!(connect(&world), pending(status == 429), "{status}");
        for _ in 0..2 {
            assert_eq!(world.alarm_of(CODED), Some(world.now_ms.get() + wait * MIN), "{status}");
            assert_eq!((shown(&world), marks(&world).len()), (pending(status == 429), 0), "{status}");
            world.next_alarm();
        }
        world.run();
        assert_eq!((marks(&world), world.meta(CODED, "startgg_link")), (vec!["s00-0 100".to_string()], None), "{status}");
        assert_eq!((&shown(&world)["sets"], &shown(&world)["trouble"]), (&json!(1), &json!(false)), "{status}");
    }
}

#[test]
fn wsg_down_a_profile_nobody_has_is_said_when_it_is_known() {
    let world = many(1);
    world.startgg.borrow_mut().instead = vec![(500, String::new())];
    assert_eq!(startgg(&world, json!({ "link": "ffffffff" }))["trouble"], true);
    world.run();
    let not_one = json!({ "sets": 0, "tourneys": 0, "profile": "start.gg/user/", "looking": false, "trouble": false, "unknown": true });
    assert_eq!((shown(&world), world.meta(CODED, "startgg_link")), (not_one, None));
    asked(&world);
    world.run();
    assert_eq!(asked(&world), 0, "it is not asked again");
    connect(&world);
    world.run();
    assert_eq!((marks(&world).len(), shown(&world).get("unknown")), (1, None));
}

#[test]
fn wsg_down_leaving_before_start_gg_answered_is_leaving() {
    let world = many(1);
    world.startgg.borrow_mut().instead = vec![(500, String::new())];
    connect(&world);
    world.startgg.borrow_mut().meanwhile = Some(Box::new(|world| drop(startgg(world, json!({ "leave": true })))));
    world.run();
    assert_eq!((shown(&world), marks(&world).len()), (Value::Null, 0));
}

// --- when it looks ----------------------------------------------------------------------------------------

/// When start.gg is asked from here on, in minutes after `since`, with no one visiting.
fn looked_at(world: &World, since: i64) -> Vec<i64> {
    let mut at = Vec::new();
    asked(world);
    while world.next_alarm() {
        if asked(world) > 0 {
            at.push((world.now_ms.get() - since) / MIN);
        }
    }
    at
}

fn visit(world: &World) {
    block_on(every_half_hour(world)).unwrap();
}

#[test]
fn sgg_when_a_private_set_is_looked_for_twice_after_it_closes() {
    let world = ana();
    connect(&world);
    world.run();
    assert_eq!(asked(&world), 1, "only the profile: there is no set to look for");
    plays(&world, "a", NOW + 10 * MIN, "Bo", "ww");
    world.now_ms.set(NOW + 40 * MIN);
    visit(&world);
    assert!(world.next_alarm(), "the games come in, and the set is over");
    let closed = world.now_ms.get();
    world.restart();
    assert_eq!(looked_at(&world, closed), [5, 24 * 60 + 5]);
}

#[test]
fn sgg_when_a_set_a_visit_finds_over_is_looked_for_too() {
    let world = ana();
    connect(&world);
    world.run();
    plays(&world, "a", NOW + 10 * MIN, "Bo", "ww");
    world.now_ms.set(NOW + 21 * MIN);
    visit(&world);
    while world.next_alarm() {}
    assert_eq!(world.meta(CODED, "startgg_looks").as_deref(), Some("[]"), "it may go on");
    world.now_ms.set(NOW + 40 * MIN);
    posts(&world, "view/history_page", &json!({}));
    assert_eq!(looked_at(&world, NOW + 40 * MIN), [5, 24 * 60 + 5]);
}

#[test]
fn sgg_when_a_casual_set_is_not_looked_for() {
    let world = ana();
    connect(&world);
    plays(&world, "a", NOW + 10 * MIN, "Bo", "ww");
    casual(&world, "a0");
    casual(&world, "a1");
    world.now_ms.set(NOW + 40 * MIN);
    visit(&world);
    world.next_alarm();
    assert_eq!(world.meta(CODED, "startgg_looks").as_deref(), Some("[]"));
    assert!(looked_at(&world, 0).is_empty());
    let lobby = "SELECT lobby FROM sets WHERE closed_at IS NOT NULL";
    assert_eq!(world.journal(CODED).query_row(lobby, [], |r| r.get::<_, String>(0)).unwrap(), "casual");
}

#[test]
fn sgg_when_sets_that_close_together_share_a_look() {
    let world = ana();
    connect(&world);
    world.run();
    plays(&world, "a", NOW + 10 * MIN, "Bo", "ww");
    plays(&world, "b", NOW + 22 * MIN, "Cy", "ww");
    world.now_ms.set(NOW + 40 * MIN);
    visit(&world);
    world.next_alarm();
    let first = world.now_ms.get();
    world.now_ms.set(first + 3 * MIN);
    posts(&world, "view/history_page", &json!({}));
    // Minutes after the first of them closed.
    assert_eq!(looked_at(&world, first), [8, 24 * 60 + 8]);
}

#[test]
fn sgg_when_an_imports_end_looks_once_for_all_of_it() {
    let world = ana();
    connect(&world);
    world.run();
    for i in 0..15 {
        plays(&world, &format!("s{i}-"), NOW - (20 - i) * DAY, "Bo", "ww");
        reports(&world, i, NOW - (20 - i) * DAY + 10 * MIN, (2, 0), "Bo", "TNS #1");
    }
    posts(&world, "import", &json!({}));
    let at = looked_at(&world, NOW);
    assert_eq!(at.len(), 1, "{at:?}");
    assert_eq!(marks(&world).len(), 15);
}

#[test]
fn sgg_when_a_recent_set_found_by_connecting_is_looked_for_a_day_later_too() {
    let world = ana();
    plays(&world, "a", NOW - 60 * MIN, "Bo", "wlw");
    import(&world);
    // The score is wrong on start.gg: that is only likely to be the set, until a day went by.
    reports(&world, 1, NOW - 44 * MIN, (2, 0), "Bo", "TNS #1");
    connect(&world);
    world.next_alarm();
    assert!(marks(&world).is_empty());
    world.run();
    assert_eq!(marks(&world), ["a0 1"]);
}

// --- names and sets that don't fit -------------------------------------------------------------------------

#[test]
fn sgg_renamed_riot_is_asked_once_what_the_rival_is_called_now() {
    let world = ana();
    plays(&world, "a", NOW + 10 * MIN, "Bo", "ww");
    world.set_meta(CODED, "connected_at", "0");
    // Bo's name is known from before they played.
    let known = "INSERT INTO web_names VALUES ('^bo-2', 'Old#LAN', 1, ?1), ('^bo-3', 'Third#LAN', 1, ?2)";
    world.journal(CODED).execute(known, [NOW, NOW + 60 * MIN]).unwrap();
    connect(&world);
    world.run();
    world.now_ms.set(NOW + 40 * MIN);
    reports(&world, 1, NOW + 20 * MIN, (2, 0), "Bo", "TNS #1");
    visit(&world);
    world.next_alarm();
    let names = |world: &World| world.riot.borrow().asked_for("by-puuid/Bo-2") - world.riot.borrow().asked_for("by-puuid/Bo-2/ids");
    let before = names(&world);
    while marks(&world).is_empty() && world.next_alarm() {}
    assert_eq!((names(&world) - before, marks(&world)), (1, vec!["a0 1".to_string()]));
    assert_eq!(world.riot.borrow().asked_for("by-puuid/Bo-3"), 0, "that name is newer than the set");
}

#[test]
fn sgg_renamed_a_name_that_still_does_not_fit_is_not_asked_again() {
    let world = ana();
    plays(&world, "a", NOW + 10 * MIN, "Bo", "ww");
    let known = "INSERT INTO web_names VALUES ('^bo-2', 'Old#LAN', 1, ?1), ('^bo-3', 'Third#LAN', 1, ?1)";
    world.journal(CODED).execute(known, [NOW]).unwrap();
    connect(&world);
    world.now_ms.set(NOW + 40 * MIN);
    reports(&world, 1, NOW + 20 * MIN, (2, 0), "Zed", "TNS #1");
    visit(&world);
    world.run();
    assert!(marks(&world).is_empty());
    assert_eq!(world.riot.borrow().asked_for("by-puuid/Bo-2"), 1, "two looks, one question");
}

#[test]
fn sgg_none_what_start_gg_cannot_say_marks_nothing() {
    let world = many(1);
    world.startgg.borrow_mut().sets.clear();
    let at = NOW - 2 * DAY + 16 * MIN;
    // No set of hers, a walkover, and another game.
    reports(&world, 1, at - 5 * DAY, (2, 1), "Bo", "TNS #1");
    reports(&world, 2, at, (0, -1), "Bo", "TNS #1");
    reports(&world, 3, at, (2, 1), "Bo", "TNS #1");
    for (_, set) in world.startgg.borrow_mut().sets.get_mut(&PLAYER).unwrap().iter_mut().filter(|(_, set)| set["id"] == 3) {
        set["event"]["videogame"]["id"] = json!(1);
    }
    connect(&world);
    world.run();
    assert!(marks(&world).is_empty());
}

// --- taken off, and put back -------------------------------------------------------------------------------

#[test]
fn sgg_remove_one_taken_off_stays_off() {
    let world = many(3);
    connect(&world);
    world.run();
    let all = marks(&world);
    let look = |world: &World| {
        world.set_meta(CODED, "startgg_looks", r#"[{"after":0,"at":0,"from":0,"first":0}]"#);
        world.ask(CODED, Act::Continue).unwrap();
        world.run();
    };
    let kind = || posts(&world, "view/history_page", &json!({})).body["rows"][1]["lobbyKind"].clone();
    assert_eq!(kind(), "tournament");
    assert_eq!(startgg(&world, json!({ "remove": 101 }))["sets"], 2);
    assert_eq!((marks(&world), kind()), (vec![all[0].clone(), all[2].clone()], json!("private")));
    // Undo, before a look went by.
    assert_eq!(startgg(&world, json!({ "undo": 101 }))["sets"], 3);
    assert_eq!((marks(&world), kind()), (all.clone(), json!("tournament")));

    startgg(&world, json!({ "remove": 101 }));
    look(&world);
    assert_eq!(marks(&world).len(), 2);
    let kept = "SELECT coalesce(games, '') || coalesce(tourney, '') || coalesce(url, '') || coalesce(at, '') FROM web_tourney WHERE bracket_set = 101";
    assert_eq!(world.journal(CODED).query_row(kept, [], |r| r.get::<_, String>(0)).unwrap(), "", "only its number");
    world.set_meta(CODED, "rebuild", "wanted");
    world.ask(CODED, Act::Continue).unwrap();
    world.run();
    look(&world);
    assert_eq!(marks(&world).len(), 2);
    // Undo, once only the number is left: it looks.
    asked(&world);
    startgg(&world, json!({ "undo": 101 }));
    world.run();
    assert_eq!((asked(&world), marks(&world)), (1, all));
}

#[test]
fn tour_rule_a_journal_of_the_version_before_keeps_its_marks_and_reads_its_whole_history_once() {
    let world = many(3);
    connect(&world);
    world.run();
    let old = "UPDATE meta SET value = '15' WHERE key = 'schema_version'; \
               UPDATE web_tourney SET tourney_id = NULL, placement = NULL, entrants = NULL, place_final = NULL";
    world.journal(CODED).execute_batch(old).unwrap();
    world.set_meta(CODED, "startgg_rule", "4");
    let before = marks(&world);
    asked(&world);
    // start.gg is down when the journal is made again.
    world.startgg.borrow_mut().instead = vec![(500, String::new())];
    posts(&world, "me", &Value::Null);
    world.next_alarm();
    assert_eq!((marks(&world), &shown(&world)["tourneys"]), (before.clone(), &json!(3)), "TOUR-rule: not the marks it had, each its own tournament by name");
    world.run();
    let placed = "SELECT count(*) FROM set_tourney WHERE placement = 5 AND place_final = 1 AND tourney_id IS NOT NULL";
    let placed: i64 = world.journal(CODED).query_row(placed, [], |r| r.get(0)).unwrap();
    assert_eq!((marks(&world), placed), (before, 3), "TOUR-rule: the older marks did not get their placements");
    asked(&world);
    posts(&world, "me", &Value::Null);
    world.run();
    assert_eq!(asked(&world), 0, "TOUR-rule: the whole history is read again");
}

#[test]
fn tour_stamp_a_new_placement_reaches_open_pages_and_the_same_one_does_not() {
    let world = many(3);
    connect(&world);
    world.run();
    let look = |placement: i64| {
        for (_, set) in world.startgg.borrow_mut().sets.get_mut(&PLAYER).unwrap() {
            set["slots"][0]["entrant"]["standing"]["placement"] = json!(placement);
        }
        let before = rev(&world);
        world.set_meta(CODED, "startgg_looks", r#"[{"after":0,"at":0,"from":0,"first":0}]"#);
        world.ask(CODED, Act::Continue).unwrap();
        world.run();
        let placements = world.dump(CODED, false).remove("set_tourney").map_or(0, |rows| rows.len());
        assert_eq!(placements, 3);
        rev(&world) != before
    };
    assert!(!look(5), "TOUR-stamp: the same answer moved the number open pages look at");
    assert!(look(3), "TOUR-stamp: a new placement did not reach open pages");
}

#[test]
fn sgg_both_one_taken_off_leaves_the_other() {
    let world = ana();
    plays(&world, "a", NOW - 3 * DAY, "Bo", "ww");
    import(&world);
    reports(&world, 1, NOW - 3 * DAY + 10 * MIN, (2, 0), "Bo", "TNS #1");
    reports(&world, 2, NOW - 3 * DAY + 12 * MIN, (2, 0), "Bo", "Tuco #1");
    connect(&world);
    world.run();
    assert_eq!(marks(&world), ["a0 1", "a0 2"]);
    assert_eq!(shown(&world), json!({ "sets": 1, "tourneys": 2, "profile": "start.gg/user/0a1b2c3d", "looking": false, "trouble": false }));
    startgg(&world, json!({ "remove": 1 }));
    world.set_meta(CODED, "startgg_looks", r#"[{"after":0,"at":0,"from":0,"first":0}]"#);
    world.ask(CODED, Act::Continue).unwrap();
    world.run();
    assert_eq!(marks(&world), ["a0 2"]);
}

#[test]
fn sgg_again_a_journal_made_again_has_the_same_marks() {
    let world = many(3);
    connect(&world);
    world.run();
    let before = world.dump(CODED, false).remove("set_tourney");
    assert_eq!(before.as_ref().map(Vec::len), Some(3));
    asked(&world);
    world.startgg.borrow_mut().sets.clear();
    world.set_meta(CODED, "rebuild", "wanted");
    world.ask(CODED, Act::Continue).unwrap();
    world.run();
    assert_eq!((world.dump(CODED, false).remove("set_tourney"), asked(&world)), (before, 0));
}

#[test]
fn sgg_again_a_set_a_pc_splits_loses_the_mark_to_the_right_half() {
    let world = ana();
    plays(&world, "a", NOW - 3 * DAY, "Bo", "lll");
    import(&world);
    reports(&world, 1, NOW - 3 * DAY + 16 * MIN, (0, 2), "Bo", "TNS #1");
    connect(&world);
    world.run();
    assert_eq!(marks(&world), ["a0 1"], "a day later, its only set");
    // A PC says the first game was a warm-up.
    for (game, set, idx) in [("a0", "warm", 0), ("a1", "bracket", 0), ("a2", "bracket", 1)] {
        let sql = "INSERT INTO pc_sets(match_id, player, set_id, idx, end, ended_ms, at) VALUES (?1, ?2, ?3, ?4, 'over', ?5, ?5)";
        world.index.execute(sql, rusqlite::params![game, CODED, set, idx, NOW]).unwrap();
    }
    world.ask(CODED, Act::Reported { last: None }).unwrap();
    world.run();
    assert_eq!(marks(&world), ["a1 1"]);
}

#[test]
fn sgg_again_a_set_that_goes_on_after_its_mark_is_looked_for_again() {
    let world = ana();
    connect(&world);
    world.run();
    plays(&world, "a", NOW + 10 * MIN, "Bo", "wwl");
    let late = world.riot.borrow_mut().matches.remove("a2").unwrap();
    reports(&world, 1, NOW + 25 * MIN, (2, 1), "Bo", "TNS #1");
    reports(&world, 2, NOW + 24 * MIN, (2, 0), "Bo", "Tuco #1");
    world.now_ms.set(NOW + 40 * MIN);
    visit(&world);
    while marks(&world).is_empty() && world.next_alarm() {}
    assert_eq!(marks(&world), ["a0 2"], "what there is of it so far");
    world.riot.borrow_mut().matches.insert("a2".into(), late);
    let began = world.now_ms.get();
    visit(&world);
    while marks(&world) == ["a0 2"] && world.next_alarm() {}
    let waited = world.now_ms.get() - began;
    assert!(waited < 15 * MIN, "the wrong mark stayed {waited} ms");
    world.run();
    assert_eq!(marks(&world), ["a0 1"]);
}

#[test]
fn sgg_again_another_sets_games_leave_the_marks_alone() {
    let world = ana();
    plays(&world, "a", NOW - 3 * DAY, "Bo", "ww");
    reports(&world, 1, NOW - 3 * DAY + 12 * MIN, (2, 0), "Bo", "TNS #1");
    import(&world);
    connect(&world);
    world.run();
    world.journal(CODED).execute("UPDATE set_tourney SET round = 'untouched'", []).unwrap();
    let games = || world.journal(CODED).query_row("SELECT count(*) FROM games", [], |r| r.get::<_, i64>(0)).unwrap();
    plays(&world, "b", NOW + 10 * MIN, "Cy", "wl");
    let late = world.riot.borrow_mut().matches.remove("b1").unwrap();
    world.now_ms.set(NOW + 40 * MIN);
    visit(&world);
    while games() < 3 && world.next_alarm() {}
    world.riot.borrow_mut().matches.insert("b1".into(), late);
    world.now_ms.set(world.now_ms.get() + 40 * MIN);
    visit(&world);
    while games() < 4 && world.next_alarm() {}
    let round = world.journal(CODED).query_row("SELECT round FROM set_tourney", [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!((games(), round.as_str()), (4, "untouched"));
}

#[test]
fn sgg_again_sets_a_pc_tells_apart_are_looked_for_again() {
    let world = ana();
    plays(&world, "a", NOW - 3 * DAY, "Bo", "wwwwl");
    import(&world);
    reports(&world, 1, NOW - 3 * DAY + 11 * MIN, (2, 0), "Bo", "TNS #1");
    reports(&world, 2, NOW - 3 * DAY + 12 * MIN, (2, 0), "Bo", "Tuco #1");
    reports(&world, 3, NOW - 3 * DAY + 13 * MIN, (2, 0), "Bo", "Teapot #1");
    connect(&world);
    world.run();
    assert_eq!(marks(&world), [""; 0], "three brackets for one set");
    for (game, set, idx) in [("a0", "one", 0), ("a1", "one", 1), ("a2", "two", 0), ("a3", "two", 1), ("a4", "two", 2)] {
        let sql = "INSERT INTO pc_sets(match_id, player, set_id, idx, end, ended_ms, at) VALUES (?1, ?2, ?3, ?4, 'over', ?5, ?5)";
        world.index.execute(sql, rusqlite::params![game, CODED, set, idx, NOW]).unwrap();
    }
    world.ask(CODED, Act::Reported { last: None }).unwrap();
    world.run();
    assert_eq!(marks(&world), ["a0 1"]);
}

/// A look at every set from `from` on.
fn look(world: &World, from: i64) {
    let now = world.now_ms.get();
    world.set_meta(CODED, "startgg_looks", &json!([{ "after": 0, "at": now, "from": from, "first": now }]).to_string());
    visit(world);
    world.run();
}

#[test]
fn sgg_again_a_mark_outlives_the_name_it_was_made_with() {
    for names in ["UPDATE web_names SET name = 'New#LAN' WHERE player = '^bo-2'", "DELETE FROM web_names WHERE player = '^bo-2'"] {
        let world = ana();
        plays(&world, "a", NOW - 3 * DAY, "Bo", "wlw");
        import(&world);
        reports(&world, 1, NOW - 3 * DAY + 16 * MIN, (2, 0), "Bo", "TNS #1");
        connect(&world);
        world.run();
        assert_eq!(marks(&world), ["a0 1"]);
        world.journal(CODED).execute(names, []).unwrap();
        look(&world, 0);
        assert_eq!(marks(&world), ["a0 1"], "{names}");
        // start.gg no longer has it.
        world.startgg.borrow_mut().sets.clear();
        look(&world, 0);
        assert_eq!(marks(&world), [""; 0], "{names}");
    }
}

#[test]
fn sgg_again_a_mark_goes_when_start_gg_corrects_the_score() {
    let world = ana();
    plays(&world, "a", NOW - 3 * DAY, "Bo", "w");
    import(&world);
    reports(&world, 1, NOW - 3 * DAY + 6 * MIN, (1, 0), "Bo", "TNS #1");
    connect(&world);
    world.run();
    assert_eq!(marks(&world), ["a0 1"]);
    world.startgg.borrow_mut().sets.clear();
    reports(&world, 1, NOW - 3 * DAY + 6 * MIN, (2, 0), "Bo", "TNS #1");
    look(&world, 0);
    assert_eq!(marks(&world), [""; 0], "nobody won two games in it");
}

#[test]
fn sgg_warmup_a_set_just_before_the_ones_looked_at_can_be_the_one() {
    let start = NOW - 3 * DAY;
    let world = ana();
    plays(&world, "a", start, "Bo", "ww");
    plays(&world, "b", start + 22 * MIN, "Bo", "ww");
    import(&world);
    reports(&world, 1, start + 12 * MIN, (2, 1), "Bo", "TNS #1");
    connect(&world);
    world.set_meta(CODED, "startgg_looks", "[]");
    look(&world, start + 22 * MIN);
    assert_eq!(marks(&world), [""; 0], "either can be that bracket set");
    world.startgg.borrow_mut().sets.clear();
    reports(&world, 2, start + 12 * MIN, (2, 0), "Bo", "TNS #1");
    look(&world, start + 22 * MIN);
    assert_eq!(marks(&world), [""; 0], "that one is the first set's, which this look is not for");
    look(&world, start);
    assert_eq!(marks(&world), ["a0 2"]);
}

#[test]
fn sgg_renamed_riot_is_not_asked_who_a_deleted_player_is() {
    let world = ana();
    plays(&world, "a", NOW - 3 * DAY, "deleted-0a", "ww");
    import(&world);
    reports(&world, 1, NOW - 3 * DAY + 11 * MIN, (2, 0), "Bo", "TNS #1");
    connect(&world);
    world.run();
    assert_eq!((marks(&world).len(), world.riot.borrow().asked_for("by-puuid/deleted-")), (0, 0));
}

#[test]
fn sgg_leave_a_forgotten_player_is_not_kept_in_a_look_under_way() {
    let world = many(1);
    connect(&world);
    world.set_meta(CODED, "startgg_page", "{}");
    world.ask(CODED, Act::Scrub { player: "^bo-2".into(), alias: "deleted-0a".into() }).unwrap();
    assert_eq!(world.meta(CODED, "startgg_page"), None);
}

// --- when something is down -------------------------------------------------------------------------------

#[test]
fn sgg_down_nothing_is_marked_until_start_gg_answers() {
    let errors = json!({ "errors": [{ "message": "no" }], "data": null }).to_string();
    for (status, body, wait) in [(500, "", 60), (401, "", 60), (400, "", 60), (200, errors.as_str(), 60), (200, "{}", 60), (429, "", 1)] {
        let world = many(38);
        connect(&world);
        // The second page fails.
        world.startgg.borrow_mut().meanwhile = Some(Box::new({
            let body = body.to_string();
            move |world| {
                let mut side = world.startgg.borrow_mut();
                let set = side.sets[&PLAYER].iter().take(12).map(|(_, set)| set.clone()).collect::<Vec<_>>();
                let first = json!({ "data": { "player": { "sets": { "pageInfo": { "totalPages": 4 }, "nodes": set } } } });
                side.instead = vec![(200, first.to_string()), (status, body)];
            }
        }));
        asked(&world);
        world.next_alarm();
        let at = world.now_ms.get();
        assert_eq!((asked(&world), marks(&world).len()), (2, 0), "{status}");
        assert_eq!(world.alarm_of(CODED), Some(at + wait * MIN), "{status}");
        let trouble = wait == 60;
        assert_eq!(shown(&world), json!({ "sets": 0, "tourneys": 0, "profile": "start.gg/user/0a1b2c3d", "looking": !trouble, "trouble": trouble }), "{status}");
        world.run();
        assert_eq!((asked(&world), marks(&world).len()), (3, 38), "{status}: on from the same page");
        assert_eq!(shown(&world)["trouble"], false);
        assert!(world.logged.borrow().iter().all(|line| !line.contains("Bo") && !line.contains(CODE)));
    }
}

#[test]
fn sgg_down_riots_games_do_not_wait_and_neither_does_start_gg() {
    let world = many(1);
    connect(&world);
    world.startgg.borrow_mut().instead = vec![(500, String::new())];
    plays(&world, "b", NOW + 10 * MIN, "Cy", "ww");
    world.now_ms.set(NOW + 40 * MIN);
    visit(&world);
    world.next_alarm();
    let sets = || world.journal(CODED).query_row("SELECT count(*) FROM sets", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!((sets(), marks(&world).len(), world.meta(CODED, "riot_trouble")), (2, 0, None));
    world.riot.borrow_mut().instead.push(("2xko".into(), 403));
    world.now_ms.set(NOW + 45 * MIN);
    visit(&world);
    world.run();
    assert_eq!((world.meta(CODED, "riot_refused").as_deref(), marks(&world).len()), (Some("1"), 1));
}

/// BRK-event, TOUR-carry: a journal whose `web_tourney` was made before the event columns, or before the placement, gets what
/// it lacks at one call, and keeps its marks.
#[test]
fn tour_carry_brk_event_an_older_web_tourney_gains_every_column() {
    for events in ["", ", event TEXT, event_id INTEGER"] {
        let world = ana();
        let old = format!(
            "DROP TABLE web_tourney; CREATE TABLE web_tourney(bracket_set INTEGER PRIMARY KEY, removed_at INTEGER, games TEXT, \
             series_key TEXT, series_name TEXT, tourney TEXT, round TEXT, url TEXT, at INTEGER{events}); \
             INSERT INTO web_tourney(bracket_set, games) VALUES (7, '[]');"
        );
        world.journal(CODED).execute_batch(&old).unwrap();
        assert_eq!(posts(&world, "me", &Value::Null).status, 200);
        let columns = "SELECT group_concat(name, ', ') FROM pragma_table_info('web_tourney')";
        let columns: String = world.journal(CODED).query_row(columns, [], |r| r.get(0)).unwrap();
        assert_eq!(columns, crate::move_key::TOURNEY_COLUMNS, "TOUR-carry: a table made without{events} did not get every column");
        let kept: i64 = world.journal(CODED).query_row("SELECT bracket_set FROM web_tourney", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, 7, "TOUR-carry: the mark was not kept");
    }
}

// --- Merge and Split -----------------------------------------------------------------------------------------------

/// The journal's sets in order: first game and score.
fn sets(world: &World) -> Vec<String> {
    let db = world.journal(CODED);
    let mut rows = db.prepare("SELECT series_id || ' ' || wins || '-' || losses FROM sets ORDER BY started_at").unwrap();
    let rows = rows.query_map([], |r| r.get(0)).unwrap();
    rows.map(|row| row.unwrap()).collect()
}

#[test]
fn mrg_choice_merge_and_split_pressed_on_the_web() {
    let world = ana();
    plays(&world, "a", NOW - 3 * DAY, "Bo", "wlw");
    plays(&world, "b", NOW - 3 * DAY + 30 * MIN, "Bo", "wl");
    import(&world);
    assert_eq!(sets(&world), ["a0 2-1", "b0 1-1"]);
    let detail = posts(&world, "view/set_detail", &json!({ "args": { "seriesId": "b0" } })).body;
    assert_eq!(detail["mergeBefore"], json!({ "seriesId": "a0", "score": [2, 1] }), "MRG-offer: the web offers no Merge on the 1-1");
    assert_eq!(posts(&world, "merge", &json!({ "series": "b0", "with": "a0" })).status, 200);
    assert_eq!(sets(&world), ["a0 3-2"], "MRG-choice: Merge pressed on the web left two sets");
    let detail = posts(&world, "view/set_detail", &json!({ "args": { "seriesId": "a0" } })).body;
    assert_eq!(detail["playedAs"], 2);
    assert_eq!(posts(&world, "merge", &json!({ "series": "a0" })).status, 200);
    assert_eq!(sets(&world), ["a0 2-1", "b0 1-1"], "MRG-split: Split pressed on the web left one set");
    assert_eq!(posts(&world, "merge", &json!({})).status, 400);
}

#[test]
fn mrg_before_mark_a_look_on_the_web_makes_two_lobbies_one_marked_set() {
    let world = ana();
    plays(&world, "a", NOW - 3 * DAY, "Bo", "wlw");
    plays(&world, "b", NOW - 3 * DAY + 30 * MIN, "Bo", "wl");
    import(&world);
    reports(&world, 1, NOW - 3 * DAY + 36 * MIN, (3, 2), "Bo", "TNS #1");
    connect(&world);
    world.run();
    assert_eq!((marks(&world), sets(&world)), (vec!["a0 1".to_string()], vec!["a0 3-2".to_string()]), "MRG-before-mark: the bracket set over both lobbies is not on one set on the web");
}
