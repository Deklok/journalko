use std::future::Future;
use std::task::{Context, Waker};

use serde_json::{json, Value};

use crate::access::KeyCache;
use crate::host::{Act, Host, PlayerCall};
use crate::index;
use crate::site::{answer, every_half_hour, Answer, Ask};
use crate::testworld::{block_on, doors, token, Reads, Slow, World, NOW_S};

const MIN: i64 = 60_000;
const NOW: i64 = NOW_S * 1000;
const ANA: &str = "AnA-1";
const CODED: &str = "^an^a-1";
const BO: &str = "Bo-2";

fn posts(world: &World, email: &str, path: &str) -> Answer {
    let token = token(json!({ "email": email, "exp": NOW_S * 2 }));
    let method = if path == "/api/me" { "GET" } else { "POST" };
    let ask = Ask { method, path, token: Some(&token), cookie: None, from: "", own_page: true, body: "{}" };
    block_on(answer(world, &doors(), &KeyCache::new(), &ask)).0
}

/// Ana, connected, with `games` behind her: each match's id and how long ago it started, in minutes.
fn ana(games: &[(&str, i64)]) -> World {
    let world = World::new();
    world.riot_knows("ana@example.com", "Ana#LAN", ANA);
    world.riot_knows("bo@example.com", "Bo#LAN", BO);
    for (id, ago) in games {
        world.plays(id, NOW - ago * MIN, ["p1", "p2", BO, ANA]);
    }
    let connected = posts(&world, "ana@example.com", "/api/connect");
    assert_eq!(connected.status, 200, "{:?}", connected.body);
    world
}

fn do_it(world: &World, what: &str) -> Value {
    posts(world, "ana@example.com", &format!("/api/{what}")).body
}

fn progress(world: &World) -> Value {
    do_it(world, "me")["import"].clone()
}

/// One column of Ana's journal, as text.
fn column(world: &World, sql: &str) -> Vec<String> {
    let db = world.journal(CODED);
    let mut statement = db.prepare(sql).unwrap();
    let rows = statement.query_map([], |r| r.get::<_, rusqlite::types::Value>(0)).unwrap();
    rows.map(|v| match v.unwrap() {
        rusqlite::types::Value::Text(text) => text,
        rusqlite::types::Value::Integer(n) => n.to_string(),
        other => format!("{other:?}"),
    })
    .collect()
}

fn games(world: &World) -> Vec<String> {
    column(world, "SELECT game_id FROM games ORDER BY started_at")
}

/// `n` matches, the newest an hour ago and each 30 minutes after the one before it.
fn played(n: i64) -> Vec<(String, i64)> {
    (0..n).map(|i| (format!("m{i:04}"), 60 + 30 * (n - 1 - i))).collect()
}

fn ana_played(n: i64) -> World {
    let games = played(n);
    ana(&games.iter().map(|(id, ago)| (id.as_str(), *ago)).collect::<Vec<_>>())
}

// --- connecting -------------------------------------------------------------------------------------------

#[test]
fn web_connect_makes_an_empty_journal_under_the_players_own_name() {
    let world = ana(&[("m1", 60)]);
    let me = do_it(&world, "me");
    assert_eq!(me["state"], "ready");
    assert_eq!(me["riotId"], "Ana#LAN");
    assert_eq!(me["connectedAtMs"], NOW);
    assert_eq!((&me["import"], &me["rebuilding"]), (&Value::Null, &json!(false)));
    assert_eq!(me["shell"]["sets"], 0);
    assert_eq!(column(&world, "SELECT name FROM names"), ["Ana#LAN"]);
    let row = world.index.query_row("SELECT player || ' ' || puuid FROM players", [], |r| r.get::<_, String>(0));
    assert_eq!(row.unwrap(), format!("{CODED} {ANA}"));
}

#[test]
fn web_connect_twice_is_once() {
    let world = ana(&[]);
    world.now_ms.set(NOW + MIN);
    assert_eq!(do_it(&world, "connect")["connectedAtMs"], NOW);
    assert_eq!(world.riot.borrow().asked_for("by-riot-id"), 1);
}

#[test]
fn web_connect_needs_a_player_riot_knows_and_no_one_else_has() {
    let world = ana(&[]);
    world.invited("cy@example.com", "Cy#LAN");
    assert_eq!(posts(&world, "cy@example.com", "/api/connect").status, 404);
    world.invited("ana2@example.com", "Ana#LAN");
    assert_eq!(posts(&world, "ana2@example.com", "/api/connect").status, 409);
    world.riot.borrow_mut().instead.push(("by-riot-id".into(), 500));
    assert_eq!(posts(&world, "bo@example.com", "/api/connect").status, 503);
    assert_eq!(posts(&world, "bo@example.com", "/api/me").body["state"], "connect");
}

#[test]
fn web_optin_connecting_asks_for_no_past_game() {
    let world = ana(&[("m1", 60), ("m2", 30)]);
    world.run();
    assert_eq!(games(&world), [""; 0]);
    let asked = world.riot.borrow().asked.clone();
    let lists: Vec<&String> = asked.iter().filter(|path| path.contains("/ids")).collect();
    assert_eq!(lists, [&format!("/2xko/match/v1/matches/by-puuid/{ANA}/ids?start=0&count=100&startTime={NOW_S}")]);
}

// --- importing --------------------------------------------------------------------------------------------

#[test]
fn web_list_the_whole_list_is_kept_before_any_match_is_asked_for() {
    let world = ana_played(250);
    do_it(&world, "import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m") > 0);
    let asked = world.riot.borrow().asked.clone();
    let first_match = asked.iter().position(|path| path.contains("/matches/m")).unwrap();
    let lists = asked[..first_match].iter().filter(|path| path.contains("/ids?start=") && !path.contains("startTime"));
    assert_eq!(lists.count(), 4, "three pages, and an empty one");
    assert_eq!(column(&world, "SELECT count(*) FROM web_matches"), ["250"]);
    assert_eq!(column(&world, "SELECT match_id FROM web_matches ORDER BY ord LIMIT 2"), ["m0000", "m0001"]);
}

#[test]
fn web_list_a_restart_halfway_loses_no_id() {
    let world = ana_played(250);
    world.riot.borrow_mut().instead.push(("ids?start=200&".into(), 500));
    do_it(&world, "import");
    for _ in 0..3 {
        world.next_alarm();
    }
    assert_eq!(column(&world, "SELECT count(*) FROM web_matches"), ["200"]);
    world.restart();
    world.plays("new", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.riot.borrow_mut().instead.clear();
    world.run();
    assert_eq!(column(&world, "SELECT count(*) FROM web_matches WHERE match_id LIKE 'm%'"), ["250"]);
    assert_eq!(world.riot.borrow().asked_for("ids?start=0&count=100&startTime"), 1);
}

#[test]
fn web_resume_a_restart_goes_on_where_it_stopped() {
    let world = ana_played(40);
    do_it(&world, "import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m0019") > 0);
    world.restart();
    assert_eq!(progress(&world)["done"], world.riot.borrow().asked_for("/matches/m0"));
    world.run();
    assert_eq!(games(&world).len(), 40);
    assert_eq!(world.riot.borrow().asked_for("/matches/m0"), 40, "each match once");
    assert_eq!(progress(&world)["state"], "done");
}

#[test]
fn web_resume_a_paused_import_waits_to_be_continued() {
    let world = ana_played(40);
    do_it(&world, "import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m0009") > 0);
    let before = games(&world).len();
    assert_eq!(do_it(&world, "pause")["import"]["state"], "paused");
    world.run();
    assert_eq!(games(&world).len(), before);
    assert_eq!(do_it(&world, "continue")["import"]["state"], "running");
    world.run();
    assert_eq!(games(&world).len(), 40);
}

#[test]
fn web_cache_a_match_two_players_played_is_asked_for_once() {
    let world = ana_played(20);
    do_it(&world, "import");
    world.run();
    posts(&world, "bo@example.com", "/api/connect");
    posts(&world, "bo@example.com", "/api/import");
    world.run();
    let bo = posts(&world, "bo@example.com", "/api/me").body;
    assert_eq!(bo["import"]["total"], 20);
    assert_eq!(bo["import"]["state"], "done");
    assert_eq!(world.riot.borrow().asked_for("/matches/m"), 20);
    let held = [("^an^a-1", true), ("^bo-2", true), ("p1", false), ("p2", false)];
    assert_eq!(world.holders("m0003"), held.map(|(player, holds)| (player.to_string(), holds)));
}

#[test]
fn web_progress_says_how_far_the_import_is() {
    let world = ana_played(40);
    assert_eq!(do_it(&world, "import")["import"]["state"], "listing");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m0019") > 0);
    let done = world.riot.borrow().asked_for("/matches/m0") as i64;
    let start = |i: i64| NOW - (60 + 30 * (39 - i)) * MIN;
    let running = json!({
        "state": "running", "done": done, "total": 40, "cutOff": false, "fromMs": start(0), "upToMs": start(done - 1),
        "minutesLeft": 1, "ahead": 0, "named": 3, "toName": 3, "trouble": false,
    });
    assert_eq!(progress(&world), running);
    world.run_until(|world| games(world).len() == 40);
    assert_eq!(progress(&world)["state"], "names");
    world.run();
    let done = progress(&world);
    assert_eq!((&done["state"], &done["done"], &done["named"], &done["minutesLeft"]), (&json!("done"), &json!(40), &json!(3), &json!(0)));
}

#[test]
fn web_progress_a_second_import_waits_in_line_and_new_games_do_not() {
    let world = ana_played(120);
    for (i, (_, ago)) in played(30).iter().enumerate() {
        world.plays(&format!("z{i}"), NOW - (ago + 10_000) * MIN, ["q1", "q2", "q3", BO]);
    }
    do_it(&world, "import");
    world.next_alarm();
    posts(&world, "bo@example.com", "/api/connect");
    posts(&world, "bo@example.com", "/api/import");
    assert_eq!(posts(&world, "bo@example.com", "/api/me").body["state"], "ready");
    world.plays("new", NOW + MIN, ["q1", "q2", "q3", BO]);
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m0030") > 0);
    let waiting = posts(&world, "bo@example.com", "/api/me").body;
    assert_eq!((&waiting["import"]["state"], &waiting["import"]["ahead"]), (&json!("waiting"), &json!(1)));
    assert_eq!(world.riot.borrow().asked_for("/matches/z"), 0);
    world.run();
    let import = |email| posts(&world, email, "/api/me").body["import"].clone();
    assert_eq!((&import("ana@example.com")["state"], &import("bo@example.com")["state"]), (&json!("done"), &json!("done")));
    assert_eq!(import("bo@example.com")["total"], 151);
}

#[test]
fn web_progress_an_import_in_trouble_holds_up_no_other() {
    let world = ana_played(30);
    for i in 0..30 {
        world.plays(&format!("z{i}"), NOW - (20_000 - 60 * i) * MIN, ["q1", "q2", "q3", BO]);
    }
    do_it(&world, "import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m0000") > 0);
    world.riot.borrow_mut().instead.push(("/matches/m".into(), 503));
    posts(&world, "bo@example.com", "/api/connect");
    posts(&world, "bo@example.com", "/api/import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/z") == 30);
    assert_eq!(progress(&world)["trouble"], true);
    assert!(world.now_ms.get() - NOW < 10 * MIN, "{}", (world.now_ms.get() - NOW) / MIN);
}

#[test]
fn web_edge_the_set_a_full_list_cuts_off_is_left_out() {
    let world = World::new();
    world.riot_knows("ana@example.com", "Ana#LAN", ANA);
    // A set of three, of which Riot's list still holds two, then sets of one. All but 13 are no game at all.
    for i in 0..1_001i64 {
        let start = NOW - 60 * MIN * (1_002 - i);
        let start = if i == 1 || i == 2 { NOW - 60 * MIN * 1_002 + i * 8 * MIN } else { start };
        world.plays(&format!("m{i:04}"), start, ["p1", "p2", BO, ANA]);
        if i > 12 {
            let mut riot = world.riot.borrow_mut();
            let (_, _, json) = riot.matches.get_mut(&format!("m{i:04}")).unwrap();
            *json = json.replace("\"gameDurationFrames\":16639", "\"gameDurationFrames\":0");
            *json = json.replace("\"gameDurationFrames\": 16639", "\"gameDurationFrames\": 0");
        }
    }
    posts(&world, "ana@example.com", "/api/connect");
    do_it(&world, "import");
    world.run();
    let states = "SELECT match_id FROM web_matches WHERE state = 'edge' ORDER BY match_id";
    assert_eq!(column(&world, states), ["m0001", "m0002"]);
    assert_eq!(games(&world).len(), 10);
    let done = progress(&world);
    assert_eq!((&done["total"], &done["cutOff"], &done["state"]), (&json!(1_000), &json!(true), &json!("done")));
}

// --- pacing -----------------------------------------------------------------------------------------------

#[test]
fn web_pace_no_import_goes_past_the_keys_limits() {
    let world = ana_played(200);
    do_it(&world, "import");
    world.run();
    assert_eq!(games(&world).len(), 200);
    let out = world.calls_out.borrow();
    let most = |length: i64| {
        out.iter().map(|(from, _)| out.iter().filter(|(at, _)| (*from..from + length).contains(at)).map(|(_, n)| n).sum::<usize>()).max()
    };
    assert!(most(120_000) <= Some(80), "{:?}", most(120_000));
    assert!(most(2_000) <= Some(15), "{:?}", most(2_000));
}

#[test]
fn web_pace_too_many_calls_is_waited_out() {
    let world = ana_played(10);
    world.riot.borrow_mut().instead.push(("/matches/m".into(), 429));
    world.riot.borrow_mut().retry_after_s = Some(40);
    do_it(&world, "import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m") > 0);
    let at = world.now_ms.get();
    world.riot.borrow_mut().instead.clear();
    world.run();
    assert_eq!(games(&world).len(), 10);
    let next = world.calls_out.borrow().iter().find(|(when, n)| *when > at && *n > 0).map(|(when, _)| when - at);
    assert!(next >= Some(40_000), "{next:?}");
}

// --- trouble ----------------------------------------------------------------------------------------------

#[test]
fn web_resume_riot_down_is_tried_again_less_and_less_often() {
    let world = ana_played(5);
    do_it(&world, "import");
    world.riot.borrow_mut().instead.push(("/2xko/".into(), 503));
    let mut waits = Vec::new();
    for _ in 0..6 {
        world.next_alarm();
        waits.push((world.alarm_of(CODED).unwrap() - world.now_ms.get()) / 1000);
    }
    assert_eq!(waits, [30, 60, 120, 240, 300, 300]);
    let down = progress(&world);
    assert_eq!((&down["trouble"], &down["done"], &down["state"]), (&json!(true), &json!(0), &json!("listing")));
    world.riot.borrow_mut().instead.clear();
    world.run();
    assert_eq!(games(&world).len(), 5);
    assert_eq!(progress(&world)["trouble"], false);
}

#[test]
fn web_resume_a_refused_key_stops_everything_until_the_next_half_hour() {
    let world = ana_played(5);
    do_it(&world, "import");
    world.riot.borrow_mut().instead.push(("/matches/m".into(), 403));
    world.run();
    assert_eq!(world.alarm_of(CODED), None);
    world.riot.borrow_mut().instead.clear();
    assert_eq!(progress(&world)["trouble"], true);
    world.now_ms.set(world.now_ms.get() + 2 * MIN);
    block_on(every_half_hour(&world)).unwrap();
    world.run();
    assert_eq!(games(&world).len(), 5);
}

#[test]
fn web_resume_a_match_that_is_not_there_holds_nothing_up() {
    let world = ana_played(5);
    world.riot.borrow_mut().instead.extend([("/matches/m0001".into(), 404), ("/matches/m0002".into(), 500)]);
    do_it(&world, "import");
    world.run_until(|world| games(world).len() == 3);
    let state = |world: &World, id: &str| column(world, &format!("SELECT state FROM web_matches WHERE match_id = '{id}'"));
    assert_eq!((state(&world, "m0001"), state(&world, "m0002")), (vec!["listed".into()], vec!["listed".into()]));
    world.run_until(|world| progress(world)["state"] == "done");
    world.run();
    assert_eq!((state(&world, "m0001"), state(&world, "m0002")), (vec!["skipped".into()], vec!["unreadable".into()]));
}

#[test]
fn hold_game_an_old_one_riot_never_gives_is_let_go_within_the_hour() {
    let world = ana_played(5);
    world.riot.borrow_mut().instead.push(("/matches/m0002".into(), 500));
    do_it(&world, "import");
    world.run();
    let left = || column(&world, "SELECT match_id || ' ' || state FROM web_matches WHERE state <> 'fed'");
    assert_eq!(left(), ["m0002 unreadable"]);

    make_old(&world);
    world.now_ms.set(world.now_ms.get() + 60 * MIN);
    let (began, asked) = (world.now_ms.get(), world.riot.borrow().asked_for("/matches/m0002"));
    // One look for games, at the first try. At the others nothing else shows that Riot answers.
    block_on(every_half_hour(&world)).unwrap();
    world.run();
    assert_eq!((left(), games(&world).len()), (vec!["m0002 unreadable".to_string()], 4));
    assert_eq!(world.riot.borrow().asked_for("/matches/m0002") - asked, 5);
    assert!(world.now_ms.get() - began < 60 * MIN, "{}", (world.now_ms.get() - began) / MIN);
}

#[test]
fn hold_game_while_riot_gives_no_game_none_is_given_up() {
    let world = ana_played(5);
    do_it(&world, "import");
    world.run();
    world.plays("m-new", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.riot.borrow_mut().instead.push(("/matches/m".into(), 500));
    world.now_ms.set(NOW + 60 * MIN);
    world.ask(CODED, Act::Poll).unwrap();
    for half_hour in 3..=18 {
        let until = NOW + half_hour * 30 * MIN;
        world.run_until(|world| world.alarm_of(CODED).is_none_or(|at| at > until));
        world.now_ms.set(until);
        block_on(every_half_hour(&world)).unwrap();
    }
    assert_eq!(column(&world, "SELECT state FROM web_matches WHERE match_id = 'm-new'"), ["listed"]);
    world.riot.borrow_mut().instead.clear();
    world.run();
    assert_eq!(games(&world).len(), 6);
}

#[test]
fn hold_game_a_new_one_riot_fails_to_give_is_asked_for_during_six_hours() {
    let world = ana_played(5);
    do_it(&world, "import");
    world.run();
    world.plays("m-new", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.riot.borrow_mut().instead.push(("/matches/m-new".into(), 500));
    world.now_ms.set(NOW + 60 * MIN);
    world.ask(CODED, Act::Poll).unwrap();
    world.run_until(|world| world.now_ms.get() > NOW + 6 * 60 * MIN);
    world.riot.borrow_mut().instead.clear();
    world.run();
    assert_eq!(games(&world).len(), 6);
}

#[test]
fn hold_game_a_known_one_riot_no_longer_has_shows_that_it_answers() {
    let world = ana_played(5);
    do_it(&world, "import");
    world.run();
    world.plays("m-new", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.riot.borrow_mut().instead.extend([("/matches/m-new".into(), 500), ("/matches/m0004".into(), 404)]);
    world.now_ms.set(NOW + 60 * MIN);
    world.ask(CODED, Act::Poll).unwrap();
    world.run();
    assert_eq!(column(&world, "SELECT state FROM web_matches WHERE match_id = 'm-new'"), ["unreadable"]);
}

#[test]
fn hold_game_a_key_riot_refuses_for_the_known_one_is_refused() {
    let world = ana_played(5);
    do_it(&world, "import");
    world.run();
    world.plays("m-new", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.riot.borrow_mut().instead.extend([("/matches/m-new".into(), 500), ("/matches/m0004".into(), 403)]);
    world.now_ms.set(NOW + 60 * MIN);
    world.ask(CODED, Act::Poll).unwrap();
    world.run();
    assert_eq!(world.meta(CODED, "riot_refused").as_deref(), Some("1"));
}

#[test]
fn hold_game_with_none_given_before_an_answered_list_is_enough() {
    let world = ana_played(4);
    world.riot.borrow_mut().instead.extend([("/matches/m0000".into(), 500), ("/matches/m0001".into(), 500)]);
    do_it(&world, "import");
    for half_hour in 1..=2 {
        let until = NOW + half_hour * 30 * MIN;
        world.run_until(|world| world.alarm_of(CODED).is_none_or(|at| at > until));
        world.now_ms.set(until);
        block_on(every_half_hour(&world)).unwrap();
    }
    world.run_until(|world| games(world).len() == 2);
    assert_eq!(games(&world), ["m0002", "m0003"]);
}

#[test]
fn hold_name_one_riot_cannot_give_holds_up_no_other() {
    let world = ana_against_many(25);
    // The newest set's, so the first one asked for.
    world.riot.borrow_mut().instead.push(("by-puuid/foe-24".into(), 500));
    do_it(&world, "import");
    world.run_until(|world| games(world).len() == 25);
    for _ in 0..10 {
        world.next_alarm();
    }
    assert_eq!(column(&world, "SELECT player FROM web_names WHERE asked_at IS NULL"), ["foe-24"]);
}

// --- new games --------------------------------------------------------------------------------------------

#[test]
fn web_poll_a_new_game_joins_the_journal() {
    let world = ana(&[("m1", 60)]);
    world.run();
    world.plays("m2", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.now_ms.set(NOW + 30 * MIN);
    block_on(every_half_hour(&world)).unwrap();
    world.run();
    assert_eq!(games(&world), ["m2"]);
    let me = do_it(&world, "me");
    assert_eq!((&me["checkedAtMs"], &me["shell"]["sets"]), (&json!(NOW + 30 * MIN), &json!(1)));
    assert_eq!(column(&world, "SELECT name FROM names ORDER BY name"), ["Ana#LAN", "Bo#LAN"]);
}

#[test]
fn web_poll_no_more_than_once_a_minute() {
    let world = ana(&[]);
    world.run();
    let lists = || world.riot.borrow().asked_for("/ids");
    assert_eq!(lists(), 1);
    block_on(every_half_hour(&world)).unwrap();
    do_it(&world, "me");
    world.run();
    assert_eq!(lists(), 1);
    world.now_ms.set(NOW + MIN);
    do_it(&world, "me");
    block_on(every_half_hour(&world)).unwrap();
    world.run();
    assert_eq!(lists(), 2);
}

#[test]
fn web_poll_asks_from_two_hours_before_the_newest_game() {
    let world = ana(&[]);
    for (i, at) in [(1, NOW + 10 * MIN), (2, NOW + 300 * MIN)] {
        world.plays(&format!("m{i}"), at, ["p1", "p2", BO, ANA]);
    }
    for at in [NOW + 310 * MIN, NOW + 320 * MIN] {
        world.now_ms.set(at);
        do_it(&world, "me");
        world.run();
    }
    let last = world.riot.borrow().asked.iter().rfind(|path| path.contains("/ids")).cloned().unwrap();
    assert!(last.ends_with(&format!("startTime={}", NOW_S + 180 * 60)), "{last}");
    assert_eq!(games(&world), ["m1", "m2"]);
}

// --- names ------------------------------------------------------------------------------------------------

#[test]
fn web_names_each_player_is_asked_for_once_by_their_exact_id_and_again_after_30_days() {
    let world = ana_played(20);
    do_it(&world, "import");
    world.run();
    let names = || {
        let riot = world.riot.borrow();
        let mut asked: Vec<String> = riot.asked.iter().filter_map(|p| p.split("/accounts/by-puuid/").nth(1)).map(str::to_string).collect();
        asked.sort();
        asked
    };
    assert_eq!(names(), [BO, "p1", "p2"]);
    assert_eq!(column(&world, "SELECT puuid || ' ' || name FROM names ORDER BY puuid"), ["^an^a-1 Ana#LAN", "^bo-2 Bo#LAN"]);

    world.riot.borrow_mut().accounts.retain(|_, puuid| puuid != BO);
    world.riot.borrow_mut().accounts.insert("Bobby#LAN".into(), BO.into());
    world.now_ms.set(NOW + 31 * 24 * 60 * MIN);
    world.ask(CODED, Act::Poll).unwrap();
    world.run();
    assert_eq!(names(), [ANA, BO, BO, "p1", "p1", "p2", "p2"]);
    assert_eq!(column(&world, "SELECT name FROM names WHERE puuid = '^bo-2'"), ["Bobby#LAN"]);
}

/// Ana with `n` sets of one game, each against an opponent of its own, `foe-<i>`, whom Riot knows as `Foe<i>#LAN`.
fn ana_against_many(n: i64) -> World {
    let games = played(n);
    let world = ana(&[]);
    for (i, (id, ago)) in games.iter().enumerate() {
        let foe = format!("foe-{i:02}");
        world.plays(id, NOW - ago * MIN, [&foe, &foe, ANA, ANA]);
        world.riot.borrow_mut().accounts.insert(format!("Foe{i:02}#LAN"), foe);
    }
    world
}

/// What Riot was asked for, games and names, in order.
fn asked_of_riot(world: &World) -> Vec<String> {
    let riot = world.riot.borrow();
    let last = |path: &String| path.rsplit('/').next().unwrap().to_string();
    riot.asked.iter().filter(|p| p.contains("/matches/m") || p.contains("by-puuid/foe")).map(last).collect()
}

#[test]
fn name_early_the_names_of_each_batch_come_before_the_next_games_and_the_newest_first() {
    let world = ana_against_many(25);
    do_it(&world, "import");
    world.run();
    let asked = asked_of_riot(&world);
    let batches: Vec<&[String]> = asked.chunk_by(|a, b| a.starts_with('m') == b.starts_with('m')).collect();
    assert!(batches.len() >= 6, "{asked:?}");
    let number = |asked: &String| asked[asked.len() - 2..].parse::<u32>().unwrap();
    for batch in batches.chunks(2) {
        let [games, names] = batch else { panic!("games without their names: {asked:?}") };
        let newest_first: Vec<u32> = games.iter().rev().map(number).collect();
        assert_eq!(names.iter().map(number).collect::<Vec<_>>(), newest_first);
    }
    assert_eq!(asked.len(), 50, "each game and each name once");
    assert_eq!(column(&world, "SELECT count(*) FROM names"), ["26"]);
    assert_eq!(progress(&world)["state"], "done");
}

#[test]
fn name_early_the_time_left_counts_the_names_to_come() {
    let world = ana_against_many(90);
    do_it(&world, "import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m0019") > 0);
    let now = progress(&world);
    let left = 90 - now["done"].as_i64().unwrap();
    assert!(left > 60, "{now}");
    let due = now["toName"].as_i64().unwrap() - now["named"].as_i64().unwrap();
    assert_eq!(now["minutesLeft"], (left * 2 + due + 34) / 35);
}

#[test]
fn name_early_names_keep_the_imports_place_in_line() {
    let world = ana_against_many(40);
    for i in 0..30 {
        world.plays(&format!("z{i}"), NOW - (20_000 - 60 * i) * MIN, ["q1", "q2", "q3", BO]);
    }
    do_it(&world, "import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m0000") > 0);
    posts(&world, "bo@example.com", "/api/connect");
    posts(&world, "bo@example.com", "/api/import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/z") > 0);
    assert_eq!(world.riot.borrow().asked_for("/matches/m"), 40);
}

#[test]
fn name_early_names_riot_cannot_give_hold_up_no_game() {
    let world = ana_against_many(25);
    world.riot.borrow_mut().instead.push(("by-puuid/foe".into(), 503));
    do_it(&world, "import");
    world.run_until(|world| games(world).len() == 25);
    assert!(world.now_ms.get() - NOW < 5 * MIN, "{}", (world.now_ms.get() - NOW) / MIN);
    assert_eq!(world.riot.borrow().asked_for("by-puuid/foe"), 2);
    world.riot.borrow_mut().instead.clear();
    world.run();
    assert_eq!(column(&world, "SELECT count(*) FROM names"), ["26"]);
}

#[test]
fn name_wait_a_name_not_asked_for_yet_is_dots_and_one_riot_does_not_have_is_unknown() {
    let world = ana_against_many(3);
    world.riot.borrow_mut().accounts.remove("Foe01#LAN");
    do_it(&world, "import");
    world.run_until(|world| games(world).len() == 3);
    let names = || {
        let view = |name: &str, args| world.ask(CODED, Act::View { name: name.into(), args, lang: None }).unwrap();
        let each = |list: &Value, name: &str| list.as_array().unwrap().iter().map(|one| one.pointer(name).unwrap().as_str().unwrap().to_string()).collect::<Vec<_>>();
        let rivals = view("rivals_view", json!({ "sort": "recent", "all": true, "search": null }));
        [each(&view("history_page", json!({}))["rows"], "/theirNames/0"), each(&rivals["rivals"], "/name")]
    };
    assert_eq!(names(), [["…", "…", "…"], ["…", "…", "…"]]);
    world.run();
    let known = ["Foe02", "Unknown", "Foe00"];
    assert_eq!(names(), [known, known]);
}

#[test]
fn no_log_line_names_a_player() {
    let world = ana_played(5);
    world.riot.borrow_mut().instead.extend([("/matches/m0001".into(), 400), ("/accounts/by-puuid".into(), 500)]);
    do_it(&world, "import");
    for _ in 0..8 {
        world.next_alarm();
    }
    let logged = world.logged.borrow().join("\n");
    assert!(logged.contains("match m0001: Riot answered 400"), "{logged}");
    for secret in [ANA, CODED, BO, "Ana#LAN", "ana@example.com"] {
        assert!(!logged.contains(secret), "{logged}");
    }
}

// --- rebuilding -------------------------------------------------------------------------------------------

/// Ana, with 30 games imported and one played since.
fn ana_with_a_history() -> World {
    let world = ana_played(30);
    do_it(&world, "import");
    world.run();
    world.plays("new", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.now_ms.set(NOW + 60 * MIN);
    do_it(&world, "me");
    world.run();
    assert_eq!(games(&world).len(), 31);
    world
}

/// The journal's version is one this build cannot read.
pub(super) fn make_old(world: &World) {
    world.journal(CODED).execute_batch("UPDATE meta SET value = '1' WHERE key = 'schema_version'").unwrap();
}

#[test]
fn web_rebuild_an_old_journal_is_made_again_the_same() {
    let world = ana_with_a_history();
    let (before, asked) = (world.dump(CODED, false), world.riot.borrow().asked.len());
    make_old(&world);
    let me = do_it(&world, "me");
    assert_eq!((&me["rebuilding"], &me["shell"]), (&json!(true), &Value::Null));
    let history = posts(&world, "ana@example.com", "/api/view/history_page").body;
    assert_eq!((&history["rows"], &history["rebuilding"]), (&json!([]), &json!(true)));
    world.run();
    assert_eq!(world.dump(CODED, false), before);
    assert_eq!(world.riot.borrow().asked.len(), asked, "nothing is asked of Riot again");
    assert_eq!(do_it(&world, "me")["rebuilding"], false);
}

/// BLK-web: a journal of the version before blocked hits is made again from the kept matches, and its boards show Blocks.
#[test]
fn blk_web_an_old_journal_is_made_again_with_the_blocks_row() {
    let world = ana_played(3);
    do_it(&world, "import");
    world.run();
    // As the previous version left it: records without the field, rows without the number, schema 13.
    world
        .journal(CODED)
        .execute_batch(
            "UPDATE games SET record = replace(record, '\"blocked\":', '\"older\":'); UPDATE game_champs SET blocked = 0; \
             UPDATE meta SET value = '13' WHERE key = 'schema_version'",
        )
        .unwrap();
    assert_eq!(do_it(&world, "me")["rebuilding"], true);
    world.run();
    assert_eq!(do_it(&world, "me")["rebuilding"], false);
    let history = posts(&world, "ana@example.com", "/api/view/history_page").body;
    let args = json!({ "args": { "seriesId": history["rows"][0]["seriesId"] } });
    let detail = crate::pc_tests::page(&world, "ana@example.com", "view/set_detail", args).body;
    let boards: Vec<&Value> = detail["boards"].as_array().unwrap().iter().filter(|b| !b.is_null()).collect();
    assert!(!boards.is_empty(), "{detail}");
    for board in boards {
        let row = board["rows"].as_array().unwrap().iter().find(|r| r["label"] == "Blocks").expect("a Blocks row");
        // Ana 6 + Bo 13 against 28 + 34, as the kept match has them.
        assert_eq!((&row["label"], &row["mine"], &row["theirs"]), (&json!("Blocks"), &json!("19"), &json!("62")), "{board}");
    }
    assert_eq!(column(&world, "SELECT sum(blocked) FROM game_champs"), ["18"]);
}

/// Ana, whose 14 games are to be put back, two of them read long after the ones that follow. And her journal before.
fn ana_with_slow_reads() -> (World, std::collections::BTreeMap<String, Vec<journal_store::db::Row>>) {
    let world = ana_played(14);
    do_it(&world, "import");
    world.run();
    let before = world.dump(CODED, false);
    make_old(&world);
    *world.reads.borrow_mut() = Reads { wait: true, late: vec!["m0002".into(), "m0009".into()], ..Reads::default() };
    do_it(&world, "me");
    (world, before)
}

#[test]
fn rec_six_kept_matches_are_read_at_a_time_and_never_more() {
    let (world, _) = ana_with_slow_reads();
    world.run();
    assert_eq!((games(&world).len(), world.reads.borrow().most), (14, 6), "a recount");
    assert!(world.logged.borrow().iter().any(|line| line == "recount: 14 games in 0 ms"), "{:?}", world.logged.borrow());

    world.reads.borrow_mut().most = 0;
    for what in ["connect", "import"] {
        posts(&world, "bo@example.com", &format!("/api/{what}"));
    }
    world.run();
    assert_eq!(world.riot.borrow().asked_for("/matches/m"), 14, "Bo's are the copies kept for Ana");
    assert_eq!(world.reads.borrow().most, 6, "an import");
}

#[test]
fn rec_order_a_journal_made_again_is_the_same_whichever_read_answers_last() {
    let (world, before) = ana_with_slow_reads();
    world.run();
    assert_eq!(world.dump(CODED, false), before);
}

#[test]
fn rec_fails_one_read_that_fails_leaves_everything_for_the_next_try() {
    let (world, before) = ana_with_slow_reads();
    let (asked, stored) = (world.riot.borrow().asked.len(), "SELECT count(*) FROM web_matches WHERE state = 'stored'");
    world.reads.borrow_mut().fails = Some("m0007".into());
    world.next_alarm();
    assert_eq!((column(&world, stored), world.logged.borrow().last().unwrap().as_str()), (vec!["14".to_string()], "work: the read failed"));
    world.run();
    assert_eq!(world.dump(CODED, false), before);
    assert_eq!(world.riot.borrow().asked.len(), asked, "a match whose read failed is still kept");
}

/// A match of `sample` with one player a side, each on Juggernaut with both of its side's champions.
fn plays_juggernaut(world: &World, id: &str, start: i64) {
    let mut json: Value = serde_json::from_str(&crate::sample::match_json(id, start, ["p1", "gone", "gone", ANA])).unwrap();
    for team in json["info"]["gameInfo"]["teams"].as_array_mut().unwrap() {
        let players = team["players"].as_array_mut().unwrap();
        let picks: Vec<Value> = players.iter().flat_map(|p| p["champions"].as_array().unwrap().clone()).collect();
        players.retain(|p| p["puuid"] != "gone");
        players[0]["champions"] = json!(picks);
        team["modifier"] = json!("82748ba9-4ffe-f536-5766-c7a80661709a");
    }
    let players = json["info"]["stats"]["playerData"].as_array_mut().unwrap();
    for side in 0..2 {
        let picks: Vec<Value> =
            players.iter().filter(|p| p["teamIndex"] == side).flat_map(|p| p["championData"].as_array().unwrap().clone()).collect();
        let one = players.iter_mut().find(|p| p["teamIndex"] == side && p["puuid"] != "gone").unwrap();
        one["championData"] = json!(picks);
    }
    players.retain(|p| p["puuid"] != "gone");
    json["metadata"]["participants"] = json!(["p1", ANA]);
    world.riot.borrow_mut().matches.insert(id.into(), (start, vec!["p1".into(), ANA.into()], json.to_string()));
}

/// JUG-past: a web journal counted before the rule, with such a game, is made again from what is kept.
#[test]
fn jug_past_a_web_journal_of_the_version_before_is_counted_again_without_asking_riot() {
    let world = ana_played(3);
    plays_juggernaut(&world, "jug", NOW - 50 * MIN);
    do_it(&world, "import");
    world.run();
    let team = column(&world, "SELECT team FROM team_totals");
    assert!(team.len() == 1 && !team[0].contains('+'), "the duos have no team, and the Juggernaut game one champion: {team:?}");
    assert_eq!(column(&world, "SELECT count(*) FROM game_champs WHERE game_id = 'jug'"), ["1"]);
    let (before, asked) = (world.dump(CODED, false), world.riot.borrow().asked.len());
    let old = "UPDATE team_totals SET team = team || '+old'; UPDATE meta SET value = '10' WHERE key = 'schema_version'";
    world.journal(CODED).execute_batch(old).unwrap();
    assert_eq!(do_it(&world, "me")["rebuilding"], true);
    world.run();
    assert_eq!(world.dump(CODED, false), before);
    assert_eq!(world.riot.borrow().asked.len(), asked);
}

#[test]
fn web_rebuild_a_restart_goes_on_where_it_stopped() {
    let world = ana_played(450);
    do_it(&world, "import");
    world.run();
    let before = world.dump(CODED, false);
    make_old(&world);
    do_it(&world, "me");
    world.next_alarm();
    assert_eq!(column(&world, "SELECT count(*) FROM web_matches WHERE state = 'stored'"), ["250"]);
    world.restart();
    assert_eq!(do_it(&world, "me")["rebuilding"], true);
    world.run();
    assert_eq!(world.dump(CODED, false), before);
}

#[test]
fn web_rebuild_found_in_the_middle_of_an_import_comes_first() {
    let world = ana_played(60);
    do_it(&world, "import");
    world.run_until(|world| games(world).len() >= 20);
    let done = games(&world).len();
    make_old(&world);
    world.next_alarm();
    assert_eq!(games(&world).len(), done);
    world.run();
    assert_eq!((games(&world).len(), &progress(&world)["state"]), (60, &json!("done")));
    assert_eq!(world.riot.borrow().asked_for("/matches/m"), 60);
}

#[test]
fn web_rebuild_past_games_imported_after_newer_ones_fall_into_place() {
    let world = ana_played(30);
    world.plays("new", NOW + MIN, ["p1", "p2", BO, ANA]);
    world.now_ms.set(NOW + 60 * MIN);
    do_it(&world, "me");
    world.run();
    assert_eq!(games(&world), ["new"]);
    do_it(&world, "import");
    world.run_until(|world| world.riot.borrow().asked_for("/matches/m0029") > 0);
    assert_eq!(games(&world), ["new"], "not torn down while more is coming");
    world.run();
    let late = world.dump(CODED, false);

    let on_time = ana_with_a_history();
    let all_but_times = |mut dump: std::collections::BTreeMap<String, Vec<journal_store::db::Row>>| {
        dump.remove("names");
        dump
    };
    assert_eq!(all_but_times(late), all_but_times(on_time.dump(CODED, false)));
}

#[test]
fn web_rebuild_a_match_no_longer_kept_is_asked_for_again() {
    let world = ana_with_a_history();
    world.kept.borrow_mut().remove("m0007");
    make_old(&world);
    do_it(&world, "me");
    world.run();
    assert_eq!(games(&world).len(), 31);
    assert_eq!(world.riot.borrow().asked_for("/matches/m0007"), 2);
}

#[test]
fn web_rebuild_the_main_team_stays() {
    let world = ana_with_a_history();
    world.journal(CODED).execute_batch("INSERT INTO web_meta VALUES ('main_team', 'ahri+vi')").unwrap();
    make_old(&world);
    do_it(&world, "me");
    world.run();
    assert_eq!(column(&world, "SELECT value FROM web_meta WHERE key = 'main_team'"), ["ahri+vi"]);
}

// --- leaving ----------------------------------------------------------------------------------------------

fn assert_nothing_of_ana(world: &World) {
    let everything = world.everything();
    for trace in [CODED, ANA] {
        assert!(!everything.contains(trace), "{trace} in {everything}");
    }
    assert_eq!(world.alarm_of(CODED), None);
}

#[test]
fn web_leave_deletes_everything() {
    let world = ana_with_a_history();
    let answer = do_it(&world, "disconnect");
    assert_eq!(answer, json!({ "state": "connect", "email": "ana@example.com", "riotId": "Ana#LAN" }));
    assert_nothing_of_ana(&world);
    assert_eq!(world.kept.borrow().len(), 0);
    world.run();
    assert_nothing_of_ana(&world);
    let again = do_it(&world, "connect");
    assert_eq!((&again["shell"]["sets"], &again["import"]), (&json!(0), &Value::Null));
}

#[test]
fn web_leave_a_match_someone_else_holds_stays_theirs() {
    let world = ana_played(5);
    world.plays("alone", NOW - 900 * MIN, ["p1", "p2", "p3", ANA]);
    do_it(&world, "import");
    posts(&world, "bo@example.com", "/api/connect");
    posts(&world, "bo@example.com", "/api/import");
    world.run();
    do_it(&world, "disconnect");
    assert_eq!(world.kept.borrow().keys().collect::<Vec<_>>(), ["m0000", "m0001", "m0002", "m0003", "m0004"]);
    assert_eq!(world.holders("m0000")[0], (CODED.to_string(), false));
    assert_eq!(posts(&world, "bo@example.com", "/api/me").body["shell"]["sets"], 5);
    posts(&world, "bo@example.com", "/api/disconnect");
    assert_eq!(world.kept.borrow().len(), 0);
    assert_eq!(world.holders("m0000"), []);
}

#[test]
fn web_leave_in_the_middle_of_an_import_leaves_nothing_behind() {
    // Once for each call of a whole import: the player leaves while it waits for its answer.
    for nth in 0..18 {
        let world = ana_played(5);
        do_it(&world, "import");
        let from = world.riot.borrow().asked.len();
        world.run_until(|world| world.riot.borrow().asked.len() + 1 >= from + nth);
        world.riot.borrow_mut().meanwhile = Some(Box::new(|world| {
            do_it(world, "disconnect");
        }));
        world.run();
        let left = world.riot.borrow().meanwhile.is_none();
        if left {
            assert_nothing_of_ana(&world);
            assert_eq!((world.kept.borrow().len(), world.logged.borrow().len()), (0, 0), "{nth}: {:?}", world.logged.borrow());
        }
        assert!(left || nth > 8, "{nth}");
    }
}

#[test]
fn web_leave_while_a_match_is_being_kept_leaves_nothing_behind() {
    let world = ana_played(5);
    do_it(&world, "import");
    *world.while_keeping.borrow_mut() = Some(Box::new(|world| {
        do_it(world, "disconnect");
    }));
    world.run();
    assert!(world.while_keeping.borrow().is_none());
    assert_nothing_of_ana(&world);
    assert_eq!(world.kept.borrow().len(), 0);
}

#[test]
fn web_leave_and_come_back_at_once_starts_empty() {
    let world = ana_played(5);
    do_it(&world, "import");
    *world.while_keeping.borrow_mut() = Some(Box::new(|world| {
        do_it(world, "disconnect");
        assert_eq!(do_it(world, "connect")["state"], "ready");
    }));
    world.run();
    assert!(world.while_keeping.borrow().is_none());
    assert_eq!(games(&world), [""; 0]);
    assert_eq!(column(&world, "SELECT count(*) FROM web_matches"), ["0"]);
    assert_eq!(world.kept.borrow().len(), 0);
}

#[test]
fn web_leave_that_stopped_halfway_is_finished_by_the_next_visit_or_half_hour() {
    for visit in [true, false] {
        let world = ana_with_a_history();
        world.wipe_fails.set(true);
        assert_eq!(posts(&world, "ana@example.com", "/api/disconnect").status, 500);
        world.run();
        assert_eq!(posts(&world, "ana@example.com", "/api/me").status, 500, "not gone, so not free to connect");
        world.wipe_fails.set(false);
        if visit {
            assert_eq!(do_it(&world, "me")["state"], "connect");
        } else {
            block_on(every_half_hour(&world)).unwrap();
        }
        assert_nothing_of_ana(&world);
    }
}

#[test]
fn web_leave_a_visit_under_way_does_not_make_the_journal_again() {
    let world = ana_with_a_history();
    let mut polling = Context::from_waker(Waker::noop());
    world.slow_index.borrow_mut().push(Slow::ToRun);
    let mut leaving = Box::pin(world.player(PlayerCall { player: CODED.into(), act: Act::Disconnect }));
    assert!(leaving.as_mut().poll(&mut polling).is_pending());
    // The index still says they are connected.
    world.slow_index.borrow_mut().push(Slow::ToAnswer);
    let mut late = Box::pin(world.player(PlayerCall { player: CODED.into(), act: Act::Me }));
    assert!(late.as_mut().poll(&mut polling).is_pending());
    block_on(leaving).unwrap();
    assert!(block_on(late).is_err());
    assert_nothing_of_ana(&world);
}

#[test]
fn web_leave_a_match_someone_takes_hold_of_meanwhile_stays_theirs() {
    let world = ana_with_a_history();
    *world.while_dropping.borrow_mut() = Some(Box::new(|world| {
        world.index.execute("INSERT INTO match_players VALUES ('m0000', 'new', 1)", ()).unwrap();
    }));
    block_on(index::let_go(&world, CODED, "m0000")).unwrap();
    assert!(world.holders("m0000").contains(&("new".into(), true)));
}

// --- forgetting -------------------------------------------------------------------------------------------

pub(super) fn forget(world: &World, puuid: &str) {
    world.index.execute("INSERT INTO forget_requests VALUES (?1, 0)", [puuid]).unwrap();
    for _ in 0..4 {
        world.now_ms.set(world.now_ms.get() + 30 * MIN);
        block_on(every_half_hour(world)).unwrap();
        world.run();
    }
    let open = world.index.query_row("SELECT count(*) FROM forget_requests", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(open, 0, "the request is done");
}

/// Ana and Bo, both connected, who played each other and Cy, whose exact id is `Cy-3`.
pub(super) fn ana_bo_and_cy() -> World {
    let world = World::new();
    for (email, riot_id, puuid) in [("ana@example.com", "Ana#LAN", ANA), ("bo@example.com", "Bo#LAN", BO), ("x@example.com", "Cy#LAN", "Cy-3")] {
        world.riot_knows(email, riot_id, puuid);
    }
    for i in 0..4 {
        world.plays(&format!("m{i}"), NOW - (600 - 60 * i) * MIN, ["Cy-3", "p2", BO, ANA]);
    }
    for email in ["ana@example.com", "bo@example.com"] {
        posts(&world, email, "/api/connect");
        posts(&world, email, "/api/import");
    }
    world.run();
    world
}

fn names_in_the_history(world: &World, email: &str) -> String {
    posts(world, email, "/api/view/history_page").body["rows"].to_string()
}

#[test]
fn web_gdpr_someone_who_never_connected_is_forgotten_everywhere() {
    let world = ana_bo_and_cy();
    assert!(names_in_the_history(&world, "ana@example.com").contains("\"Cy\""));
    world.index.execute("DELETE FROM invites WHERE email = 'x@example.com'", []).unwrap();
    forget(&world, "Cy-3");
    let everything = world.everything();
    for trace in ["Cy-3", "^cy-3", "Cy#LAN"] {
        assert!(!everything.contains(trace), "{trace} in {everything}");
    }
    for email in ["ana@example.com", "bo@example.com"] {
        let history = names_in_the_history(&world, email);
        assert!(history.contains("Deleted player"), "{history}");
        assert_eq!(posts(&world, email, "/api/me").body["shell"]["sets"], 4);
    }
    assert!(!world.riot.borrow().asked.iter().any(|path| path.contains("deleted-")));
}

#[test]
fn web_gdpr_a_player_who_left_is_forgotten_in_the_matches_that_stayed() {
    let world = ana_bo_and_cy();
    do_it(&world, "disconnect");
    assert!(world.everything().contains(CODED));
    forget(&world, ANA);
    assert_nothing_of_ana(&world);
    assert!(!names_in_the_history(&world, "bo@example.com").contains("\"Ana"));
    assert_eq!(posts(&world, "bo@example.com", "/api/me").body["shell"]["sets"], 4);
}

#[test]
fn web_gdpr_a_connected_player_is_disconnected_and_no_longer_invited() {
    let world = ana_bo_and_cy();
    forget(&world, ANA);
    assert_nothing_of_ana(&world);
    assert_eq!(do_it(&world, "me")["state"], "invite");
}

#[test]
fn web_gdpr_a_later_import_does_not_bring_them_back() {
    let world = World::new();
    world.riot_knows("ana@example.com", "Ana#LAN", ANA);
    world.riot_knows("bo@example.com", "Bo#LAN", BO);
    forget(&world, BO);
    world.plays("m1", NOW - 60 * MIN, ["p1", "p2", BO, ANA]);
    posts(&world, "ana@example.com", "/api/connect");
    do_it(&world, "import");
    world.run();
    assert_eq!(games(&world), ["m1"]);
    let everything = world.everything();
    assert!(!everything.contains(BO) && !everything.contains("^bo-2"), "{everything}");
}

#[test]
fn web_gdpr_a_match_on_its_way_in_is_caught_too() {
    let world = ana_bo_and_cy();
    world.plays("late", world.now_ms.get() + MIN, ["Cy-3", "p2", "p3", ANA]);
    world.now_ms.set(world.now_ms.get() + 10 * MIN);
    world.ask(CODED, Act::Poll).unwrap();
    *world.while_keeping.borrow_mut() = Some(Box::new(|world| {
        world.index.execute("INSERT INTO forget_requests VALUES ('Cy-3', 0)", []).unwrap();
        block_on(every_half_hour(world)).unwrap();
    }));
    world.run();
    world.index.execute("DELETE FROM forget_requests", []).unwrap();
    forget(&world, "Cy-3");
    let everything = world.everything();
    assert!(!everything.contains("Cy-3") && !everything.contains("^cy-3"), "{everything}");
}

#[test]
fn web_gdpr_a_request_stays_open_while_matches_fetched_before_it_come_in() {
    let world = World::new();
    world.riot_knows("ana@example.com", "Ana#LAN", ANA);
    do_it(&world, "connect");
    let now = world.now_ms.get();
    world.plays("m1", now + MIN, ["p1", "p2", BO, ANA]);
    world.plays("m2", now + 10 * MIN, ["Cy-3", "p2", BO, ANA]);
    world.now_ms.set(now + 20 * MIN);
    world.ask(CODED, Act::Poll).unwrap();
    // Both are fetched together, and the first is being kept.
    *world.while_keeping.borrow_mut() = Some(Box::new(|world| {
        assert_eq!(world.holders("m2"), [], "nothing of Cy is here yet");
        assert!(world.riot.borrow().asked_for("m2") > 0, "and it was fetched already");
        world.index.execute("INSERT INTO forget_requests VALUES ('Cy-3', 0)", []).unwrap();
        block_on(every_half_hour(world)).unwrap();
    }));
    world.run();
    assert!(world.while_keeping.borrow().is_none());
    assert_eq!(games(&world), ["m1", "m2"]);
    for _ in 0..3 {
        world.now_ms.set(world.now_ms.get() + 30 * MIN);
        block_on(every_half_hour(&world)).unwrap();
        world.run();
    }
    let everything = world.everything();
    assert!(!everything.contains("Cy-3") && !everything.contains("^cy-3"), "{everything}");
    let open = world.index.query_row("SELECT count(*) FROM forget_requests", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(open, 0, "the request is done");
}

#[test]
fn web_gdpr_a_journal_that_takes_a_match_in_during_the_run_is_cleaned_too() {
    let world = ana_bo_and_cy();
    let bo_holds = |holds: i64| world.index.execute("UPDATE match_players SET holds = ?1 WHERE player = '^bo-2'", [holds]).unwrap();
    bo_holds(0);
    world.index.execute("INSERT INTO forget_requests VALUES ('Cy-3', 0)", []).unwrap();
    let mut polling = Context::from_waker(Waker::noop());
    // Each question to the index waits once, so something can come between any two.
    world.slow_index.borrow_mut().extend((0..200).map(|_| Slow::ToRun));
    let mut run = Box::pin(every_half_hour(&world));
    let edition = || column(&world, "SELECT count(*) FROM web_meta WHERE key = 'edition'");
    while edition() == ["0"] {
        assert!(run.as_mut().poll(&mut polling).is_pending());
    }
    assert!(world.holders("m0").iter().any(|(player, _)| player == "^cy-3"), "before the index is cleaned");
    bo_holds(1);
    world.slow_index.borrow_mut().clear();
    block_on(run).unwrap();
    world.run();
    for _ in 0..3 {
        world.now_ms.set(world.now_ms.get() + 30 * MIN);
        block_on(every_half_hour(&world)).unwrap();
        world.run();
    }
    let everything = world.everything();
    assert!(!everything.contains("Cy-3") && !everything.contains("^cy-3"), "{everything}");
}

#[test]
fn web_gdpr_who_comes_back_gets_the_games_others_kept_too() {
    let world = ana_bo_and_cy();
    forget(&world, ANA);
    world.invited("ana@example.com", "Ana#LAN");
    posts(&world, "ana@example.com", "/api/connect");
    posts(&world, "ana@example.com", "/api/import");
    world.run();
    assert_eq!(games(&world), ["m0", "m1", "m2", "m3"]);
    make_old(&world);
    do_it(&world, "me");
    world.run();
    assert_eq!(games(&world).len(), 4);
}

#[test]
fn web_gdpr_who_comes_back_on_purpose_is_known_again() {
    let world = ana_bo_and_cy();
    forget(&world, ANA);
    world.invited("ana@example.com", "Ana#LAN");
    posts(&world, "ana@example.com", "/api/connect");
    world.plays("again", world.now_ms.get() + MIN, ["p1", "p2", BO, ANA]);
    world.now_ms.set(world.now_ms.get() + 30 * MIN);
    do_it(&world, "me");
    world.run();
    assert_eq!(games(&world), ["again"]);
}
