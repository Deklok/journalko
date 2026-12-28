//! The day the Production key comes: every stored id moves to the new key's, once.

use journal_core::api::coded_id;
use serde_json::json;

use crate::host::{Act, Host};
use crate::move_key::{claim, due, run};
use crate::pace::KeyKind;
use crate::pc_tests::{linked, page, pc, proof, report, set, two, ANA, ANA_AT, BO, BO_AT, CODED, MIN, NOW};
use crate::rso::{self, AuthAsk};
use crate::site::{answer, every_half_hour, Answer, Ask};
use crate::access::KeyCache;
use crate::testworld::{block_on, riot_doors, World, PERSONAL_KEY, PRODUCTION_KEY};

fn marker(world: &World) -> Option<String> {
    world.index.query_row("SELECT value FROM site WHERE key = 'key'", [], |r| r.get(0)).ok()
}

fn digest(world: &World, text: &str) -> String {
    block_on(world.digest(text)).unwrap()
}

/// Approval day: the secrets hold the Production key, and the Personal one as the old key.
fn new_key_given(world: &World) {
    *world.riot_key_old.borrow_mut() = Some(PERSONAL_KEY.into());
    *world.riot_key.borrow_mut() = PRODUCTION_KEY.into();
}

fn is_due(world: &World) -> bool {
    block_on(due(world)).unwrap()
}

#[test]
fn move_runs_only_once_the_new_key_is_there() {
    let world = two();
    assert!(!is_due(&world), "MOVE-runs: the Personal key alone");
    block_on(every_half_hour(&world)).unwrap();
    assert_eq!(marker(&world), Some(digest(&world, PERSONAL_KEY)), "MOVE-runs: the half hour marks the key the ids are of");
    // The deploy went live with the Production switches, and RIOT_KEY is still the Personal key.
    world.key_kind.set(KeyKind::Production);
    *world.riot_key_old.borrow_mut() = Some(PERSONAL_KEY.into());
    assert!(!is_due(&world), "MOVE-runs: RIOT_KEY is still the key the ids are of");
    assert_eq!(marker(&world), Some(digest(&world, PERSONAL_KEY)), "MOVE-runs: the marker is unchanged");
    *world.riot_key.borrow_mut() = PRODUCTION_KEY.into();
    assert!(is_due(&world), "MOVE-runs: the new key is there");

    let first_seen_on_the_day = World::new();
    new_key_given(&first_seen_on_the_day);
    assert!(is_due(&first_seen_on_the_day), "MOVE-runs: no marker yet, and the old key given: the ids are the old key's");

    let mistyped = two();
    block_on(every_half_hour(&mistyped)).unwrap();
    *mistyped.riot_key_old.borrow_mut() = Some("a-mistyped-key".into());
    *mistyped.riot_key.borrow_mut() = PRODUCTION_KEY.into();
    block_on(every_half_hour(&mistyped)).unwrap();
    assert!(!is_due(&mistyped), "MOVE-runs: RIOT_KEY_OLD is not the key the ids are of");
    assert!(logged(&mistyped, "neither RIOT_KEY nor RIOT_KEY_OLD"), "MOVE-runs: and the log says so");
}

#[test]
fn move_claim_one_run_at_a_time() {
    let world = World::new();
    assert!(block_on(claim(&world)).unwrap(), "MOVE-claim: nobody holds it");
    world.now_ms.set(world.now_ms.get() + 1_000);
    assert!(!block_on(claim(&world)).unwrap(), "MOVE-claim: a fresh claim is not taken again");
    world.now_ms.set(world.now_ms.get() + 600_000);
    assert!(block_on(claim(&world)).unwrap(), "MOVE-claim: one left ten minutes ago by a run that was cut off");

    let after_a_run = World::new();
    new_key_given(&after_a_run);
    block_on(run(&after_a_run)).unwrap();
    assert!(block_on(claim(&after_a_run)).unwrap(), "MOVE-claim: a run gives it back");
}

fn auth_return(world: &World) -> rso::Page {
    let ask = AuthAsk { method: "GET", path: "/auth/riot", query: "code=c-1&state=s-1", cookie: None, own_page: false, languages: None };
    let doors = riot_doors();
    block_on(rso::answer(world, &doors.login, &doors.rso, &ask)).0
}

#[test]
fn move_later_nothing_is_written_under_a_player_id_while_the_move_is_due() {
    let world = two();
    let key = linked(&world, ANA_AT, "Desk");
    new_key_given(&world);
    let set = json!({ "sets": [{ "id": "s1", "games": ["m1"], "endedMs": 1, "end": "over" }] });
    assert_eq!((pc(&world, &key, "sets", set).status), 503, "MOVE-later: the PC's sets wait");
    assert_eq!(pc(&world, &key, "games", json!({})).body, json!({ "later": true }), "MOVE-later: and its list");
    for (what, body) in [("lab", json!({ "proof": [] })), ("main-team", json!({ "team": "ahri" })), ("link", json!({ "code": "AAAAAAAA" }))] {
        assert_eq!(pc(&world, &key, what, body).status, 503, "MOVE-later: {what}");
    }
    assert!(world.by_key(&key).is_some(), "MOVE-later: the PC stays linked");

    world.calls.borrow_mut().clear();
    block_on(every_half_hour(&world)).unwrap();
    assert!(!world.calls.borrow().iter().any(|call| call.act == Act::Poll), "MOVE-later: nobody is polled");

    let page = auth_return(&world);
    assert_eq!((page.status, page.text.as_str()), (503, "JournalKO is being updated. Try again in a minute."), "MOVE-later: sign-in");
    assert!(world.sign_in.borrow().posted.is_empty(), "MOVE-later: Riot's code is not traded");

    let cookie = rso::cookie_of(&world, ANA, "Ana#LAN");
    let ask = Ask { method: "GET", path: "/api/me", token: None, cookie: Some(&cookie), from: "", own_page: true, body: "" };
    assert_eq!(block_on(answer(&world, &riot_doors(), &KeyCache::new(), &ask)).0.status, 503, "MOVE-later: a Riot session's page waits");
}

const NEW_ANA: &str = "NeW-AnA-1";
const NEW_BO: &str = "NeW-Bo-2";

/// The Production key gives Ana and Bo new ids, and the secrets hold it.
fn new_ids_given(world: &World) {
    let mut riot = world.riot.borrow_mut();
    riot.production.insert("Ana#LAN".into(), NEW_ANA.into());
    riot.production.insert("Bo#LAN".into(), NEW_BO.into());
    drop(riot);
    new_key_given(world);
}

/// Ana and Bo, connected under the Personal key, on approval day.
fn moving_day() -> World {
    let world = two();
    new_ids_given(&world);
    world
}

fn kept_map(world: &World) -> Option<String> {
    world.index.query_row("SELECT value FROM site WHERE key LIKE 'map %'", [], |r| r.get(0)).ok()
}

/// Runs the move, and checks it changed nothing and can run again.
fn stops_with_nothing_moved(world: &World, cell: &str) {
    let before = world.everything();
    block_on(every_half_hour(world)).unwrap();
    assert!(kept_map(world).is_none() && world.everything() == before, "{cell}: nothing moved");
    assert_eq!(marker(world), Some(digest(world, PERSONAL_KEY)), "{cell}: the ids are still the old key's");
    assert!(is_due(world) && block_on(claim(world)).unwrap(), "{cell}: still due, and the claim given back");
}

fn logged(world: &World, text: &str) -> bool {
    world.logged.borrow().iter().any(|line| line.contains(text))
}

#[test]
fn move_forget_stops_while_anyone_is_to_be_forgotten() {
    for table in ["forget_requests", "forgotten"] {
        let world = moving_day();
        world.index.execute(&format!("INSERT INTO {table} VALUES ('someone', 0)"), []).unwrap();
        stops_with_nothing_moved(&world, "MOVE-forget");
        assert!(logged(&world, "1 rows in forget_requests and forgotten"), "MOVE-forget: {table} listed");
    }
}

#[test]
fn move_map_stops_when_a_player_is_not_found_under_either_key() {
    let world = moving_day();
    world.riot.borrow_mut().production.remove("Bo#LAN");
    stops_with_nothing_moved(&world, "MOVE-map");
    assert!(logged(&world, "move stopped: Bo#LAN not mapped: the new key: Missing"), "MOVE-map: {:?}", world.logged.borrow());

    let world = moving_day();
    world.riot.borrow_mut().instead.push(("by-puuid/Bo-2".into(), 400));
    stops_with_nothing_moved(&world, "MOVE-map");
    assert!(logged(&world, "move stopped: Bo#LAN not mapped: the old key: Wrong(400)"), "MOVE-map: {:?}", world.logged.borrow());
}

#[test]
fn move_same_ids_that_come_back_the_same_change_nothing() {
    let world = two();
    let mut riot = world.riot.borrow_mut();
    riot.production = riot.accounts.clone();
    drop(riot);
    new_key_given(&world);
    let before = world.everything();
    block_on(every_half_hour(&world)).unwrap();
    assert_eq!(marker(&world), Some(digest(&world, PRODUCTION_KEY)), "MOVE-same: the ids are the new key's");
    assert!(!is_due(&world) && kept_map(&world).is_none(), "MOVE-same: done");
    assert_eq!(world.everything(), before, "MOVE-same: nothing deleted");
}

/// Ana with everything that moves: games, a PC and what it said of her sets, training, a shared profile, a main team,
/// start.gg and a bracket set she took off, a code not used yet. Bo has games too. Then the new ids are given.
fn ana_with_everything() -> (World, String) {
    let world = two();
    for (i, players) in [["p1", BO, "p2", ANA], ["p3", "p4", BO, ANA], ["p5", "p6", "p7", ANA], ["p5", "p6", "p8", ANA]].into_iter().enumerate() {
        world.plays(&format!("m{i}"), NOW - (600 - 60 * i as i64) * MIN, players);
    }
    for email in [ANA_AT, BO_AT] {
        page(&world, email, "import", json!({}));
    }
    world.run();
    let key = linked(&world, ANA_AT, "Desk");
    assert_eq!(report(&world, &key, &[set("s1", &["m0", "m1"], NOW - 100 * MIN, "over")]).body["whose"], "yours");
    let trained = json!({ "id": "t1", "series": "lab-1", "startMs": NOW - 30 * MIN, "endMs": NOW - 20 * MIN, "activeMs": 8 * MIN,
        "point": "lux", "assist": null, "fuse": "2x-assist" });
    assert_eq!(pc(&world, &key, "lab", json!({ "proof": ["m0", "m1", "m2"], "games": [trained] })).body["sure"], true);
    assert_eq!(page(&world, ANA_AT, "share", json!({ "on": true })).status, 200);
    page(&world, ANA_AT, "pc-code", proof(&world, "another app"));
    for (note, value) in [("main_team", "ahri"), ("startgg_user", "ana"), ("startgg_player", "7"), ("startgg_link", "ana"), ("startgg_app_has_it", "1"), ("startgg_rule", journal_store::marks::RULE)] {
        world.set_meta(CODED, note, value);
    }
    let tourney = "INSERT INTO web_tourney(bracket_set, removed_at, games, url, at, tourney_id, placement, entrants, place_final, icon) \
                     VALUES (11, 5, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL), (12, NULL, '[\"m0\"]', 'https://x', 9, 7, 3, 58, 1, 'https://images.start.gg/a.png'); \
                   INSERT INTO web_merges(at, kind, by, groups, sent) VALUES (7, 'merge', 'hand', '[[\"m0\"],[\"m1\"]]', 1)";
    world.journal(CODED).execute_batch(tourney).unwrap();
    new_ids_given(&world);
    (world, key)
}

fn table(world: &World, player: &str, name: &str) -> Vec<journal_store::db::Row> {
    world.dump(player, true).remove(name).unwrap_or_default()
}

fn count(world: &World, sql: &str) -> i64 {
    world.index.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn move_carry_what_a_player_keeps_moves_to_the_new_id() {
    let (world, key) = ana_with_everything();
    let (lab, tourney, merges) = (table(&world, CODED, "web_lab"), table(&world, CODED, "web_tourney"), table(&world, CODED, "web_merges"));
    assert_eq!(merges.len(), 1);
    let (connected_at, edition) = (world.meta(CODED, "connected_at"), world.meta(CODED, "edition").unwrap_or("0".into()));
    let pc_sets = count(&world, &format!("SELECT count(*) FROM pc_sets WHERE player = '{CODED}'"));
    block_on(every_half_hour(&world)).unwrap();

    let new = coded_id(NEW_ANA);
    assert!(!lab.is_empty() && table(&world, &new, "web_lab") == lab, "MOVE-carry: training");
    assert_eq!(world.meta(&new, "main_team").as_deref(), Some("ahri"), "MOVE-carry: main team");
    for (note, value) in [("startgg_user", "ana"), ("startgg_player", "7"), ("startgg_link", "ana"), ("startgg_app_has_it", "1")] {
        assert_eq!(world.meta(&new, note).as_deref(), Some(value), "MOVE-carry: start.gg {note}");
    }
    assert_eq!(world.meta(&new, "startgg_looks"), None, "MOVE-carry: no start.gg look before she signs in");
    assert_eq!(table(&world, &new, "web_tourney"), tourney, "MOVE-carry: web_tourney, the one taken off too");
    assert_eq!(table(&world, &new, "web_merges"), merges, "MOVE-carry: web_merges, the merge and split choices");
    assert_eq!(count(&world, &format!("SELECT count(*) FROM profiles WHERE player = '{new}' AND shared = 1")), 1, "MOVE-carry: profiles");
    assert_eq!(world.by_key(&key).map(|linked| linked.player), Some(new.clone()), "MOVE-carry: pcs");
    assert_eq!(count(&world, &format!("SELECT count(*) FROM pc_sets WHERE player = '{new}'")), pc_sets, "MOVE-carry: pc_sets");
    assert_eq!(world.meta(&new, "connected_at"), connected_at, "MOVE-carry: connected date");
    assert_eq!(world.meta(&new, "edition"), Some((edition.parse::<i64>().unwrap() + 1).to_string()), "MOVE-carry: a new edition");
    let player = "SELECT puuid || ' ' || email || ' ' || name || '#' || tag FROM players WHERE player = ?1";
    let row: String = world.index.query_row(player, [&new], |r| r.get(0)).unwrap();
    assert_eq!(row, format!("{NEW_ANA} {ANA_AT} Ana#LAN"), "MOVE-carry: the players row, in place");
    assert_eq!(count(&world, "SELECT count(*) FROM carried"), 2, "MOVE-carry: both carried");
    assert_eq!(page(&world, ANA_AT, "me", json!({})).body["training"], json!(true), "MOVE-carry: training shows");
}

#[test]
fn move_fresh_games_start_again_from_riot() {
    let (world, _) = ana_with_everything();
    assert!(count(&world, "SELECT count(*) FROM match_players") > 0 && !world.kept.borrow().is_empty());
    world.kept.borrow_mut().insert("orphan".into(), "{}".into());
    block_on(every_half_hour(&world)).unwrap();
    assert_eq!(count(&world, "SELECT count(*) FROM match_players"), 0, "MOVE-fresh: match_players");
    assert!(world.kept.borrow().is_empty(), "MOVE-fresh: every kept match, one no row names too");
    assert_eq!(count(&world, "SELECT count(*) FROM pc_codes"), 0, "MOVE-fresh: codes not used");
    for old in [CODED, "^bo-2"] {
        assert!(world.dump(old, true).is_empty() && world.dump(old, false).is_empty(), "MOVE-fresh: {old}'s old journal is gone");
    }
    assert!(table(&world, &coded_id(NEW_ANA), "web_matches").is_empty(), "MOVE-fresh: no games in the new journal");
    assert_eq!(marker(&world), Some(digest(&world, PRODUCTION_KEY)), "MOVE-fresh: the ids are the new key's");
    assert!(!is_due(&world) && kept_map(&world).is_none(), "MOVE-fresh: done");
    assert!(logged(&world, "move done: 2 players carried"), "MOVE-fresh: the log says it is done");

    let nobody = World::new();
    nobody.kept.borrow_mut().insert("m1".into(), "{}".into());
    new_key_given(&nobody);
    block_on(every_half_hour(&nobody)).unwrap();
    assert!(nobody.kept.borrow().is_empty() && !is_due(&nobody), "MOVE-fresh: with nobody connected, the copies go too");
}

#[test]
fn move_again_a_run_cut_off_picks_up_where_it_stopped() {
    let (world, _) = ana_with_everything();
    let lab = table(&world, CODED, "web_lab");
    *world.call_fails.borrow_mut() = Some(coded_id(NEW_ANA));
    assert!(block_on(every_half_hour(&world)).is_err(), "cut off");
    assert!(is_due(&world) && kept_map(&world).is_some(), "MOVE-again: still due, the map kept");
    world.now_ms.set(world.now_ms.get() + 30 * MIN);
    block_on(every_half_hour(&world)).unwrap();
    assert_eq!(table(&world, &coded_id(NEW_ANA), "web_lab"), lab, "MOVE-again: training survives the cut");
    assert!(world.dump(CODED, true).is_empty(), "MOVE-again: the old journal is gone");
    assert!(!is_due(&world), "MOVE-again: done");
}

#[test]
fn move_same_a_mix_of_same_and_new_ids_moves_nothing() {
    let world = moving_day();
    world.riot.borrow_mut().production.insert("Ana#LAN".into(), ANA.into());
    stops_with_nothing_moved(&world, "MOVE-same");
    assert!(logged(&world, "1 of 2 ids came back the same"), "MOVE-same: listed");
}

#[test]
fn move_carry_every_column_of_web_merges_moves() {
    let world = two();
    let columns: Vec<String> = world.journal(CODED).prepare("SELECT name FROM pragma_table_info('web_merges')").unwrap()
        .query_map([], |r| r.get(0)).unwrap().map(|name| name.unwrap()).collect();
    assert_eq!(columns.join(", "), crate::move_key::MERGE_COLUMNS, "MOVE-carry: a column of web_merges the move would leave out");
}

#[test]
fn tour_carry_move_carry_every_column_of_web_tourney_moves() {
    let world = two();
    let columns: Vec<String> = world.journal(CODED).prepare("SELECT name FROM pragma_table_info('web_tourney')").unwrap()
        .query_map([], |r| r.get(0)).unwrap().map(|name| name.unwrap()).collect();
    assert_eq!(columns.join(", "), crate::move_key::TOURNEY_COLUMNS, "TOUR-carry: a column of web_tourney the move would leave out");
}

fn is_carried(world: &World, player: &str) -> bool {
    count(world, &format!("SELECT count(*) FROM carried WHERE player = '{player}'")) == 1
}

/// Signs in with Riot as `riot_id`, whom both keys know as `puuid` now.
fn signs_in_with_riot(world: &World, riot_id: &str, puuid: &str) {
    world.signs_in("code-1", riot_id, puuid);
    let doors = riot_doors();
    let auth = |path: &str, query: &str, cookie: Option<&str>| {
        let ask = AuthAsk { method: "GET", path, query, cookie, own_page: false, languages: None };
        block_on(rso::answer(world, &doors.login, &doors.rso, &ask)).0
    };
    let start = auth("/auth/riot/start", "", None);
    let state = start.location.as_deref().unwrap().split("state=").nth(1).unwrap().to_string();
    let held = start.cookies[0].split(';').next().unwrap().to_string();
    let back = auth("/auth/riot", &format!("code=code-1&state={state}"), Some(&held));
    assert_eq!(back.status, 302, "{back:?}");
}

/// What anyone gets of the profile at `riot_id`, under Riot sign-in.
fn public_page(world: &World, riot_id: &str) -> Answer {
    let body = json!({ "riotId": riot_id }).to_string();
    let ask = Ask { method: "POST", path: "/api/public", token: None, cookie: None, from: "203.0.113.9", own_page: true, body: &body };
    block_on(answer(world, &riot_doors(), &KeyCache::new(), &ask)).0
}

#[test]
fn move_pc_a_carried_players_pc_waits_and_stays_linked() {
    let (world, key) = ana_with_everything();
    block_on(every_half_hour(&world)).unwrap();
    assert_eq!(report(&world, &key, &[set("s2", &["m3"], NOW, "over")]).status, 503, "MOVE-pc: its sets wait");
    assert_eq!(pc(&world, &key, "games", json!({})).body, json!({ "later": true }), "MOVE-pc: its list waits");
    for (what, body) in [("lab", json!({ "proof": [] })), ("main-team", json!({ "team": "ahri" })), ("startgg", json!({ "first": true }))] {
        assert_eq!(pc(&world, &key, what, body).status, 503, "MOVE-pc: {what}");
    }
    assert!(world.by_key(&key).is_some_and(|linked| linked.carried), "MOVE-pc: still linked");
}

#[test]
fn move_wait_a_carried_player_waits_for_their_first_riot_sign_in() {
    let (world, key) = ana_with_everything();
    block_on(every_half_hour(&world)).unwrap();
    let (ana, bo) = (coded_id(NEW_ANA), coded_id(NEW_BO));
    world.calls.borrow_mut().clear();
    block_on(every_half_hour(&world)).unwrap();
    assert!(!world.calls.borrow().iter().any(|call| call.act == Act::Poll), "MOVE-wait: carried players are not polled");
    assert_eq!(public_page(&world, "Ana#LAN").body, serde_json::Value::Null, "MOVE-wait: nor shown");

    world.plays("n1", world.now_ms.get() - 10 * MIN, ["x1", NEW_ANA, "x2", NEW_BO]);
    signs_in_with_riot(&world, "Ana#LAN", NEW_ANA);
    assert!(!is_carried(&world, &ana) && is_carried(&world, &bo), "MOVE-wait: only Ana is no longer carried");
    world.run();
    assert_eq!(world.meta(&ana, "import").as_deref(), Some("done"), "MOVE-wait: her import started by itself");
    assert!(public_page(&world, "Ana#LAN").body.is_object(), "MOVE-wait: shown again");

    world.calls.borrow_mut().clear();
    assert_eq!(report(&world, &key, &[set("s3", &["n1"], world.now_ms.get(), "over")]).body["whose"], "yours", "her PC again");
    assert!(!world.calls.borrow().iter().any(|call| call.player == bo), "MOVE-wait: Bo's journal hears nothing of her sets");
}

#[test]
fn move_wait_a_carried_player_who_leaves_leaves_nothing_behind() {
    let world = moving_day();
    block_on(every_half_hour(&world)).unwrap();
    let (ana, bo) = (coded_id(NEW_ANA), coded_id(NEW_BO));
    world.index.execute("INSERT INTO forget_requests VALUES (?1, 0)", [NEW_BO]).unwrap();
    world.index.execute("UPDATE players SET leaving = 1 WHERE player = ?1", [&ana]).unwrap();
    block_on(every_half_hour(&world)).unwrap();
    for (player, how) in [(bo, "forgotten"), (ana, "half gone")] {
        let rows = count(&world, &format!("SELECT count(*) FROM players WHERE player = '{player}'"));
        assert_eq!((rows, is_carried(&world, &player)), (0, false), "MOVE-wait: {how}, the carried row goes too");
    }
}
