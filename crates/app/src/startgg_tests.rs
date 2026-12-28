//! What leaves the PC for start.gg, when, and what is kept of the answer.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::sync::mpsc;

use journal_core::api::read_match;
use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::machine::tracker::{Story, StoryKind};
use journal_core::roster::Roster;
use journal_core::tourney::{Series, Theirs};
use journal_sources::feedback::SendError;
use journal_store::feed;
use journal_store::journal::AnomalyClass;
use journal_store::state::Sent;

use super::*;

const DAY_MS: i64 = A_DAY_S * SECOND_MS;
const CODE: &str = "a1b2c3d4";
const LINK: &str = "https://www.start.gg/user/A1B2C3D4/results?page=2";

type Answer = Result<(u16, Value), SendError>;
type Account = (Option<(String, i64)>, BTreeSet<i64>);

/// The site, with a start.gg that knows one profile. Two sets a page.
#[derive(Default)]
struct Site {
    sets: RefCell<Vec<BracketSet>>,
    /// The next answers, before its own.
    instead: RefCell<VecDeque<Answer>>,
    asked: RefCell<Vec<Value>>,
    /// Runs once, while the next question waits for its answer.
    meanwhile: RefCell<Option<Box<dyn FnOnce()>>>,
    /// The web account the keys `k` open: its profile's code and player, and the bracket sets removed there.
    account: RefCell<Account>,
    /// What the account was told.
    told: RefCell<Vec<Value>>,
}

impl Server for &Site {
    fn ask(&self, path: &str, key: Option<&str>, body: &Value) -> Result<Reply, SendError> {
        if path != "startgg" {
            return Ok(Reply { status: 200, body: json!({ "key": "k", "riotId": "Ana#LAN" }) });
        }
        if let Some(key) = key {
            assert_eq!(key, "k");
            self.told.borrow_mut().push(body.clone());
            if let Some(meanwhile) = self.meanwhile.take() {
                meanwhile();
            }
            let instead = self.instead.borrow_mut().pop_front();
            let (status, body) = instead.unwrap_or_else(|| Ok((200, self.holds(body))))?;
            return Ok(Reply { status, body });
        }
        self.asked.borrow_mut().push(body.clone());
        if let Some(meanwhile) = self.meanwhile.take() {
            meanwhile();
        }
        let instead = self.instead.borrow_mut().pop_front();
        let (status, body) = instead.unwrap_or_else(|| Ok(self.answer(body)))?;
        Ok(Reply { status, body })
    }
}

impl Site {
    fn answer(&self, body: &Value) -> (u16, Value) {
        match body["profile"].as_str() {
            Some(CODE) => return (200, json!({ "player": 77 })),
            Some(_) => return (404, json!({ "error": "not a profile" })),
            None => {}
        }
        let (since, page) = (body["since"].as_i64().unwrap(), body["page"].as_u64().unwrap() as usize);
        let sets: Vec<BracketSet> = self.sets.borrow().iter().filter(|b| b.set.reported > since).cloned().collect();
        let sets: Vec<BracketSet> = if body["player"] == 77 { sets } else { Vec::new() };
        (200, json!({ "sets": sets.iter().skip(2 * (page - 1)).take(2).collect::<Vec<_>>(), "pages": sets.len().div_ceil(2) }))
    }

    /// The account's part, short: `crates/web` has the real one.
    fn holds(&self, body: &Value) -> Value {
        let mut account = self.account.borrow_mut();
        let mine = body.get("mine").map(|mine| mine["user"].as_str().map(|user| (user.to_string(), mine["player"].as_i64().unwrap())));
        let stays = body["first"] == true && account.0.is_some();
        if let Some(mine) = mine.filter(|mine| !stays && *mine != account.0) {
            *account = (mine, BTreeSet::new());
        }
        let numbers = |what: &str| -> Vec<i64> { serde_json::from_value(body[what].clone()).unwrap() };
        account.1.extend(numbers("removed"));
        for undone in numbers("undone") {
            account.1.remove(&undone);
        }
        json!({ "startgg": account.0.as_ref().map(|(user, player)| json!({ "user": user, "player": player })), "removed": account.1 })
    }

    fn told(&self) -> Vec<Value> {
        self.told.take()
    }

    /// What was asked since the last time this was.
    fn asked(&self) -> Vec<Value> {
        self.asked.take()
    }
}

struct Pc {
    _dir: tempfile::TempDir,
    data: DataDir,
    site: &'static Site,
    marked: Rc<Cell<usize>>,
}

fn now() -> i64 {
    SystemClock.now().0
}

impl Pc {
    fn new() -> Pc {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::at(dir.path());
        data.create().unwrap();
        let mut journal = Journal::create(&data.journal_db()).unwrap();
        feed::begin(&mut journal, "ana-1", LogTime(0)).unwrap();
        for rival in ["Bo", "Cy"] {
            journal.put_name(&format!("{rival}-1"), &format!("{rival}#LAN"), LogTime(0)).unwrap();
        }
        Pc { _dir: dir, data, site: Box::leak(Box::default()), marked: Rc::default() }
    }

    fn journal(&self) -> Journal {
        Journal::open(&self.data.journal_db()).unwrap().unwrap()
    }

    /// A private set whose first game starts at `start`, five minutes a game, `w` and `l` for each. Its games are called `id`
    /// and their number. `closed`: the game said that it ended.
    fn plays(&self, id: &str, start: i64, rival: &str, results: &str, closed: bool) {
        let real = include_str!("../../../fixtures/api/00000000-0000-6000-8000-000000000003.json");
        let games: Vec<_> = (0..).zip(results.chars()).map(|(i, result)| {
            let mut json = real.replace("00000000-0000-6000-8000-000000000003", &format!("{id}{i}"));
            let rival = format!("{rival}-1").to_lowercase();
            let players = if result == 'w' { ["ana-1", "mate", &rival, "other"] } else { [&*rival, "other", "ana-1", "mate"] };
            for (n, player) in ["205", "203", "206", "001"].into_iter().zip(players) {
                json = json.replace(&format!("00000000-0000-5000-8000-000000000{n}"), player);
            }
            let mut game = read_match(&json, "ana-1", &Roster::bundled()).unwrap();
            (game.started_ms, game.ended_ms) = (start + i * 5 * MINUTE_MS, start + (i + 1) * 5 * MINUTE_MS - SECOND_MS);
            (game.set_game.started_ms, game.set_game.ended_ms) = (game.started_ms, game.ended_ms);
            game
        }).collect();
        let told: Vec<_> = (0..games.len()).map(|i| Some(i > 0)).collect();
        let mut journal = self.journal();
        assert_eq!(feed::append(&mut journal, None, &games, &told).unwrap(), feed::Fed::Done);
        if closed {
            feed::close_idle(&mut journal, LogTime(now()), 0).unwrap();
        }
    }

    /// A set of `results` on start.gg too, reported a minute after it ended.
    fn both(&self, id: &str, start: i64, rival: &str, results: &str, bracket_set: i64) {
        self.plays(id, start, rival, results, true);
        self.reported(bracket_set, start + results.len() as i64 * 5 * MINUTE_MS + MINUTE_MS, rival, results);
    }

    fn reported(&self, id: i64, at: i64, rival: &str, results: &str) {
        let wins = results.matches('w').count() as i64;
        let opponents: BTreeSet<String> = [rival.to_lowercase()].into();
        let set = Theirs { id, called: None, reported: at / 1000, won: wins, lost: results.len() as i64 - wins, opponents, tourney: 9, round_no: None, phase_group: None, winner: None };
        let bracket = BracketSet {
            set,
            series: Series { key: "cup".into(), name: "Cup".into() },
            tourney: "Cup #9".into(),
            round: "Winners Round 1".into(),
            url: format!("https://www.start.gg/tournament/cup-9/event/main/set/{id}"),
            event: None,
            event_id: None,
            placement: Some(5),
            entrants: Some(16),
            place_final: Some(true),
            icon: None,
        };
        self.site.sets.borrow_mut().insert(0, bracket);
    }

    fn connect(&self) {
        connect(&self.data, &self.site, LINK, || true).unwrap();
    }

    /// One turn of an app that has just started.
    fn turn(&self, at: i64) -> Option<i64> {
        self.running().turn(at, false).unwrap()
    }

    fn running(&self) -> Looking<&'static Site, impl Fn()> {
        let marked = self.marked.clone();
        Looking::new(self.data.clone(), self.site, move || marked.set(marked.get() + 1))
    }

    /// Links it to the web account. `known`: which knows this PC's games.
    fn link(&self, known: bool) {
        let mut state = self.state();
        crate::link::link(&mut state, &self.site, "ABCD2345", "the secret", "PC").unwrap();
        if known {
            let link = state.link().unwrap().unwrap();
            assert!(state.put_sent((&link, &link), Some(("ana-1", "yours")), Sent::Sets, &[]).unwrap());
        }
    }

    /// Linked, and past the first contact.
    fn sharing() -> Pc {
        let pc = Pc::new();
        pc.link(true);
        pc.turn(now());
        pc.site.told();
        pc
    }

    fn profile(&self) -> Option<String> {
        self.shown().map(|shown| shown.profile.trim_start_matches("start.gg/user/").into())
    }

    /// The watcher's part, and then the journal's sets with a mark.
    fn marks(&self) -> Vec<String> {
        let mut journal = self.journal();
        put_in(&self.state(), &mut journal, now()).unwrap();
        let db = Reader::open_whole(&self.data.journal_db()).unwrap().unwrap();
        db.rows("SELECT series_id || ' ' || bracket_set FROM set_tourney ORDER BY 1", [], |r| r.get(0)).unwrap()
    }

    fn state(&self) -> StateDb {
        StateDb::open(&self.data.state_db()).unwrap()
    }

    fn shown(&self) -> Option<Shown> {
        info(&self.data, true).startgg
    }

    /// Everything `state.db` has of start.gg.
    fn kept(&self) -> Vec<String> {
        let sql = "SELECT key FROM settings WHERE key LIKE 'startgg%' UNION ALL SELECT 'set ' || bracket_set FROM web_tourney";
        self.state().db().rows(sql, [], |r| r.get(0)).unwrap()
    }
}

/// TOUR-old: the site is deployed before the app is released, and either can be rolled back.
#[test]
fn tour_old_an_app_and_a_site_that_do_not_know_the_placements_and_the_icons_work_as_before() {
    /// A bracket set as 1.6.0 reads it.
    #[derive(Deserialize)]
    struct Old {
        set: Theirs,
        series: Series,
        tourney: String,
        round: String,
        url: String,
        #[serde(default)]
        event: Option<String>,
        #[serde(default)]
        event_id: Option<i64>,
    }
    let pc = Pc::new();
    pc.reported(7, now() - DAY_MS, "Bo", "ww");
    let new = BracketSet { event: Some("2XKO".into()), event_id: Some(3), icon: Some("https://images.start.gg/a.png".into()), ..pc.site.sets.borrow()[0].clone() };
    let mut sent = json!(new);
    assert_eq!((sent["placement"].clone(), sent["place_final"].clone()), (json!(5), json!(true)));
    let old: Old = serde_json::from_value(sent.clone()).expect("TOUR-old: 1.6.0 drops the page of a new site");
    assert_eq!((old.set, old.series, old.tourney, old.round, old.url), (new.set.clone(), new.series.clone(), new.tourney.clone(), new.round.clone(), new.url.clone()));
    assert_eq!((old.event, old.event_id), (new.event.clone(), new.event_id));

    for field in ["placement", "entrants", "place_final", "icon"] {
        sent.as_object_mut().unwrap().remove(field);
    }
    pc.site.instead.borrow_mut().push_back(Ok((200, json!({ "sets": [sent], "pages": 1 }))));
    let Ok((read, _)) = sets_since(&pc.site, 77, 0, 1) else { panic!("TOUR-old: this app drops the page of an older site") };
    assert_eq!(read, [BracketSet { placement: None, entrants: None, place_final: None, icon: None, ..new }]);
}

#[test]
fn wsg_ask_only_the_profiles_code_goes_out_and_a_link_to_no_profile_asks_nothing() {
    let pc = Pc::new();
    for wrong in ["", "https://www.start.gg/tournament/cup-9", "https://example.com/user/a1b2c3d4", "start.gg/user/"] {
        assert_eq!(connect(&pc.data, &pc.site, wrong, || true), Err(NOT_A_PROFILE.into()), "{wrong}");
    }
    assert_eq!((pc.site.asked().len(), pc.data.state_db().exists()), (0, false));
    assert_eq!(connect(&pc.data, &pc.site, "start.gg/user/ffffffff", || true), Err(NOT_A_PROFILE.into()));
    assert_eq!((pc.site.asked(), pc.shown()), (vec![json!({ "profile": "ffffffff" })], None));

    pc.plays("a", now() - 3 * DAY_MS, "Bo", "ww", true);
    pc.connect();
    pc.turn(now());
    let asked = pc.site.asked();
    assert_eq!(asked[0], json!({ "profile": CODE }));
    let since = asked[1]["since"].as_i64().unwrap();
    assert_eq!(asked[1..], [json!({ "player": 77, "since": since, "page": 1 })]);
    assert!(since % A_DAY_S == 0 && (now() / 1000 - since) / A_DAY_S <= 4, "the day and not the hour: {since}");
}

#[test]
fn wsg_ask_nothing_while_a_game_is_played() {
    let pc = Pc::new();
    pc.plays("a", now() - 3 * DAY_MS, "Bo", "ww", true);
    pc.connect();
    let at = now() - 5 * MINUTE_MS;
    let started = StoryKind::GameStarted { series: SeriesId("b".into()), game: GameId("b0".into()), index: 1, picks: Default::default() };
    pc.journal().apply("web", at, 0, &Story { at: LogTime(at), kind: started }, AnomalyClass::Tracking).unwrap();
    pc.site.asked();
    assert_eq!((pc.turn(now()), pc.site.asked().len()), (Some(at + 15 * MINUTE_MS), 0));
    pc.turn(at + 15 * MINUTE_MS);
    assert_eq!(pc.site.asked().len(), 1, "the game was left there");
}

#[test]
fn wsg_first_past_sets_get_their_marks_page_by_page() {
    let pc = Pc::new();
    for day in 0..5 {
        pc.both(&format!("s{day}"), now() - (10 - day) * DAY_MS, "Bo", "wlw", 100 + day);
    }
    pc.plays("t", now() - 2 * DAY_MS, "Cy", "ww", true);
    pc.connect();
    assert!(pc.shown().unwrap().looking);
    pc.turn(now());
    let pages: Vec<_> = pc.site.asked()[1..].iter().map(|page| (page["since"].clone(), page["page"].as_i64().unwrap())).collect();
    assert_eq!(pages.iter().map(|(_, page)| *page).collect::<Vec<_>>(), [1, 2, 3]);
    assert!(pages.iter().all(|(since, _)| *since == pages[0].0), "{pages:?}");
    assert_eq!(pc.marks(), ["s00 100", "s10 101", "s20 102", "s30 103", "s40 104"]);
    let shown = pc.shown().unwrap();
    assert_eq!((&*shown.profile, shown.sets, shown.tourneys, shown.looking, shown.trouble), ("start.gg/user/a1b2c3d4", 5, 1, false, false));
    assert!(pc.marked.get() > 0, "the watcher is told");
}

#[test]
fn sgg_rest_the_app_reads_twenty_pages_before_a_minutes_rest() {
    let pc = Pc::new();
    pc.both("s", now() - 3 * DAY_MS, "Bo", "wlw", 100);
    for i in 0..40 {
        pc.reported(200 + i, now() - 2 * DAY_MS + i * MINUTE_MS, "Nobody", "ww");
    }
    pc.connect();
    pc.site.asked();
    let at = pc.turn(now()).unwrap();
    assert!((MINUTE_MS - 5 * SECOND_MS..=MINUTE_MS).contains(&(at - now())), "{}", at - now());
    assert_eq!((pc.site.asked().last().unwrap()["page"].clone(), pc.marks().len()), (json!(20), 0));
    pc.turn(at);
    assert_eq!((pc.site.asked()[0]["page"].clone(), pc.marks()), (json!(21), vec!["s0 100".to_string()]));
}

#[test]
fn mrg_before_mark_a_look_on_windows_makes_two_lobbies_one_marked_set() {
    let pc = Pc::new();
    let start = now() - 3 * DAY_MS;
    pc.plays("a", start, "Bo", "wlw", true);
    pc.plays("b", start + 20 * MINUTE_MS, "Bo", "wl", true);
    pc.reported(1, start + 31 * MINUTE_MS, "Bo", "wwwll");
    pc.connect();
    pc.turn(now());
    assert_eq!(pc.marks(), ["a0 1"], "MRG-before-mark: the bracket set over both lobbies is not on one set on Windows");
    let db = Reader::open_whole(&pc.data.journal_db()).unwrap().unwrap();
    let sets: Vec<String> = db.rows("SELECT series_id FROM sets", [], |r| r.get(0)).unwrap();
    assert_eq!(sets, ["a0"]);
}

#[test]
fn wsg_first_someone_elses_profile_marks_none() {
    let pc = Pc::new();
    pc.plays("a", now() - 3 * DAY_MS, "Bo", "ww", true);
    pc.reported(1, now() - 3 * DAY_MS + 11 * MINUTE_MS, "Di", "ww");
    pc.connect();
    pc.turn(now());
    let shown = pc.shown().unwrap();
    assert_eq!((pc.marks().len(), shown.sets, shown.looking), (0, 0, false));
}

#[test]
fn wsg_leave_everything_goes_and_the_sets_stay() {
    let pc = Pc::new();
    pc.both("a", now() - 3 * DAY_MS, "Bo", "ww", 1);
    pc.connect();
    pc.turn(now());
    assert_eq!(pc.marks(), ["a0 1"]);
    assert!(leave(&pc.data).unwrap());
    assert_eq!((pc.marks().len(), pc.shown(), pc.journal().newest_start().unwrap().is_some()), (0, None, true));
    assert_eq!((pc.turn(now()), pc.kept()), (None, vec![]));
}

#[test]
fn wsg_leave_an_answer_still_on_its_way_is_thrown_away() {
    let pc = Pc::new();
    pc.both("a", now() - 3 * DAY_MS, "Bo", "ww", 1);
    pc.connect();
    let data = pc.data.clone();
    *pc.site.meanwhile.borrow_mut() = Some(Box::new(move || assert!(leave(&data).unwrap())));
    pc.turn(now());
    assert_eq!((pc.marks().len(), pc.shown()), (0, None));

    // Another profile meanwhile: the first one's sets are not theirs.
    pc.connect();
    let state = pc.state();
    *pc.site.meanwhile.borrow_mut() = Some(Box::new(move || assert!(change(&state, None, now(), |marks| marks.connect("ffffffff", 88)).unwrap().1)));
    pc.turn(now());
    pc.turn(now() + SECOND_MS);
    let shown = pc.shown().unwrap();
    assert_eq!((pc.marks().len(), &*shown.profile, shown.looking), (0, "start.gg/user/ffffffff", false));
}

#[test]
fn wsg_when_a_set_is_looked_for_after_five_minutes_and_after_a_day_also_one_played_while_the_app_was_closed() {
    let pc = Pc::new();
    pc.plays("a", now() - 3 * DAY_MS, "Bo", "ww", true);
    pc.connect();
    assert_eq!((pc.turn(now()), pc.site.asked().len()), (None, 2));
    pc.both("b", now() - 20 * MINUTE_MS, "Bo", "ww", 2);
    let back = now();
    assert_eq!((pc.turn(back), pc.site.asked().len()), (Some(back + 5 * MINUTE_MS), 0));
    let soon = back + 5 * MINUTE_MS;
    assert_eq!((pc.turn(soon), pc.site.asked().len()), (Some(soon + DAY_MS), 1));
    assert_eq!(pc.marks(), ["b0 2"]);
    assert_eq!((pc.turn(soon + DAY_MS), pc.site.asked().len()), (None, 1));
    assert_eq!(pc.turn(soon + 2 * DAY_MS), None, "nothing changed, nothing is due");
}

#[test]
fn wsg_when_a_set_that_never_closed_is_over_fifteen_minutes_after_its_last_game() {
    let pc = Pc::new();
    pc.plays("a", now() - 3 * DAY_MS, "Bo", "ww", true);
    pc.connect();
    pc.turn(now());
    pc.site.asked();
    let start = now() - 12 * MINUTE_MS;
    pc.plays("b", start, "Bo", "ww", false);
    pc.reported(2, start + 11 * MINUTE_MS, "Bo", "ww");
    let over = start + 25 * MINUTE_MS - SECOND_MS;
    assert_eq!(pc.turn(now()), Some(over));
    assert_eq!(pc.turn(over), Some(over + 5 * MINUTE_MS));
    pc.turn(over + 5 * MINUTE_MS);
    assert_eq!((pc.site.asked().len(), pc.marks()), (1, vec!["b0 2".to_string()]));
}

#[test]
fn wsg_down_the_profile_is_kept_and_asked_for_again() {
    let no_answers: Vec<Answer> = vec![
        Err(SendError::NoConnection),
        Err(SendError::Timeout),
        Ok((500, Value::Null)),
        Ok((424, json!({ "error": "no answer from start.gg" }))),
        Ok((404, json!({ "error": "not found" }))),
        Ok((200, Value::Null)),
    ];
    for no_answer in no_answers {
        let pc = Pc::new();
        pc.both("a", now() - 3 * DAY_MS, "Bo", "ww", 1);
        pc.site.instead.borrow_mut().push_back(no_answer.clone());
        pc.connect();
        let shown = pc.shown().unwrap();
        assert_eq!((&*shown.profile, shown.looking, shown.trouble), ("start.gg/user/a1b2c3d4", false, true), "{no_answer:?}");
        let again = pc.turn(now()).unwrap();
        assert!((59..=60).contains(&((again - now()) / MINUTE_MS)), "{no_answer:?}");
        // And in the middle of a look.
        pc.site.instead.borrow_mut().extend([Ok((200, json!({ "player": 77 }))), no_answer.clone()]);
        assert_eq!(pc.turn(again), Some(again + HOUR_MS), "{no_answer:?}");
        assert!(pc.shown().unwrap().trouble, "{no_answer:?}");
        pc.turn(again + HOUR_MS);
        assert_eq!((pc.marks(), pc.shown().unwrap().trouble), (vec!["a0 1".to_string()], false), "{no_answer:?}");
    }
}

#[test]
fn wsg_down_too_many_questions_wait_for_as_long_as_the_site_says_and_go_on_from_there() {
    let pc = Pc::new();
    for day in 0..3 {
        pc.both(&format!("s{day}"), now() - (10 - day) * DAY_MS, "Bo", "wlw", 100 + day);
    }
    let busy = || Ok((429, json!({ "error": "busy", "wait": 30 })));
    pc.site.instead.borrow_mut().push_back(busy());
    pc.connect();
    let shown = pc.shown().unwrap();
    assert_eq!((shown.looking, shown.trouble), (true, false));
    let again = pc.turn(now()).unwrap();
    assert!((29..=30).contains(&((again - now() + 999) / SECOND_MS)));
    let first = pc.site.answer(&json!({ "player": 77, "since": A_DAY_S, "page": 1 }));
    pc.site.instead.borrow_mut().extend([Ok((200, json!({ "player": 77 }))), Ok(first), busy()]);
    assert_eq!(pc.turn(again), Some(again + 30 * SECOND_MS));
    pc.site.asked();
    pc.turn(again + 30 * SECOND_MS);
    assert_eq!(pc.site.asked().iter().map(|page| page["page"].clone()).collect::<Vec<_>>(), [2]);
    assert_eq!(pc.marks().len(), 3);
}

#[test]
fn wsg_down_a_profile_that_turns_out_to_be_none_is_let_go_of() {
    let pc = Pc::new();
    pc.site.instead.borrow_mut().push_back(Err(SendError::NoConnection));
    assert!(info(&pc.data, true).nothing_connected());
    connect(&pc.data, &pc.site, "start.gg/user/ffffffff", || true).unwrap();
    assert!(!info(&pc.data, true).nothing_connected());
    pc.turn(now() + HOUR_MS);
    assert!(info(&pc.data, true).nothing_connected(), "the menu offers it again");
    let shown = pc.shown().unwrap();
    assert_eq!((shown.unknown, shown.looking, pc.turn(now() + 2 * HOUR_MS)), (true, false, None));
}

#[test]
fn wsg_remove_not_this_one_stays_off_after_the_next_look_until_it_is_undone() {
    let pc = Pc::new();
    pc.both("a", now() - 3 * DAY_MS, "Bo", "ww", 1);
    pc.both("b", now() - 2 * DAY_MS, "Bo", "ww", 2);
    pc.connect();
    pc.turn(now());
    assert!(mark(&pc.data, 1, false).unwrap());
    assert_eq!(pc.marks(), ["b0 2"]);
    change(&pc.state(), None, now(), |marks| marks.look_now(0)).unwrap();
    pc.turn(now() + SECOND_MS);
    assert_eq!(pc.marks(), ["b0 2"]);
    assert!(mark(&pc.data, 1, true).unwrap());
    pc.turn(now() + 2 * SECOND_MS);
    assert_eq!(pc.marks(), ["a0 1", "b0 2"]);
}

#[test]
fn tour_stamp_a_new_placement_reaches_the_journal_with_no_new_game() {
    let pc = Pc::new();
    pc.both("a", now() - 3 * DAY_MS, "Bo", "ww", 1);
    pc.connect();
    let look = |placement: i64| {
        pc.site.sets.borrow_mut()[0].placement = Some(placement);
        change(&pc.state(), None, now(), |marks| marks.look_now(0)).unwrap();
        pc.turn(now() + SECOND_MS);
        assert_eq!(pc.marks(), ["a0 1"]);
        let db = Reader::open_whole(&pc.data.journal_db()).unwrap().unwrap();
        db.query_row("SELECT placement FROM set_tourney", [], |r| r.get::<_, i64>(0)).unwrap()
    };
    assert_eq!([look(9), look(5)], [9, 5], "TOUR-stamp: the journal does not have what start.gg says now");
}

#[test]
fn wsg_again_marks_that_are_there_are_not_written_again() {
    let pc = Pc::new();
    let put = || put_in(&pc.state(), &mut pc.journal(), now()).unwrap();
    assert!(!put(), "none, and none there");
    pc.both("a", now() - 3 * DAY_MS, "Bo", "ww", 1);
    pc.connect();
    pc.turn(now());
    assert_eq!([put(), put()], [true, false]);
    mark(&pc.data, 1, false).unwrap();
    assert_eq!([put(), put()], [true, false]);
}

#[test]
fn wsg_again_the_journal_can_be_replaced_while_the_site_answers() {
    let pc = Pc::new();
    pc.plays("a", now() - 3 * DAY_MS, "Bo", "ww", true);
    pc.connect();
    let data = pc.data.clone();
    let replace = move || std::fs::rename(data.journal_db(), data.journal_db().with_extension("aside")).expect("nobody holds it");
    *pc.site.meanwhile.borrow_mut() = Some(Box::new(replace));
    let at = now();
    assert_eq!(pc.turn(at), Some(at + MINUTE_MS), "there is none to look in: it is being made");
}

#[test]
fn wsg_when_many_changes_are_one_look_a_minute_later_and_the_player_waits_for_none() {
    let (tx, rx) = mpsc::channel();
    let sleep = |rx: &mpsc::Receiver<Wake>, now, next| worker::sleep(rx, now, next, LONGEST_MS, &Wake::Changed);
    tx.send(Wake::Changed).unwrap();
    tx.send(Wake::Changed).unwrap();
    assert_eq!(sleep(&rx, now() - MINUTE_MS + 50, None), Some(vec![]));
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Empty));
    tx.send(Wake::Changed).unwrap();
    tx.send(Wake::Asked).unwrap();
    tx.send(Wake::Asked).unwrap();
    assert_eq!(sleep(&rx, now(), Some(now() + HOUR_MS)), Some(vec![Wake::Asked; 2]));
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Empty), "one look for all of them");
    drop(tx);
    assert_eq!(sleep(&rx, now(), None), None);
}

fn mine(code: &str, player: i64) -> Value {
    json!({ "user": code, "player": player })
}

#[test]
fn wsg_both_a_profile_connected_on_the_web_is_here_at_the_next_contact_and_one_connected_here_is_there() {
    let pc = Pc::sharing();
    assert!(info(&pc.data, true).shared);
    pc.both("a", now() - 3 * DAY_MS, "Bo", "ww", 100);
    let mut running = pc.running();
    running.turn(now(), false).unwrap();
    *pc.site.account.borrow_mut() = (Some((CODE.into(), 77)), BTreeSet::new());
    pc.site.told();
    running.turn(now(), false).unwrap();
    assert_eq!((pc.site.told(), pc.profile()), (vec![], None), "nothing asked for it");
    running.turn(now(), true).unwrap();
    assert_eq!(pc.site.told(), [json!({ "first": false, "removed": [], "undone": [] })]);
    assert_eq!((pc.profile().as_deref(), pc.marks()), (Some(CODE), vec!["a0 100".to_string()]), "with its look");

    let pc = Pc::sharing();
    pc.connect();
    pc.turn(now());
    assert_eq!(pc.site.told()[0], json!({ "first": false, "mine": mine(CODE, 77), "removed": [], "undone": [] }));
    assert_eq!(pc.site.account.borrow().0, Some((CODE.into(), 77)));
}

#[test]
fn wsg_both_without_a_link_whose_games_the_site_knows_nothing_is_said() {
    let pc = Pc::new();
    *pc.site.account.borrow_mut() = (Some(("ffffffff".into(), 5)), BTreeSet::new());
    pc.connect();
    pc.turn(now());
    pc.link(false);
    pc.turn(now());
    assert_eq!((pc.site.told(), pc.profile().as_deref(), info(&pc.data, true).shared), (vec![], Some(CODE), false));
}

#[test]
fn wsg_both_nothing_is_said_while_a_game_is_played() {
    let pc = Pc::new();
    pc.link(true);
    let at = now() - 5 * MINUTE_MS;
    let started = StoryKind::GameStarted { series: SeriesId("b".into()), game: GameId("b0".into()), index: 1, picks: Default::default() };
    pc.journal().apply("web", at, 0, &Story { at: LogTime(at), kind: started }, AnomalyClass::Tracking).unwrap();
    assert_eq!((pc.turn(now()), pc.site.told()), (Some(at + 15 * MINUTE_MS), vec![]));
}

#[test]
fn wsg_both_link_the_first_contact_shares_the_one_there_is_and_the_webs_stays_when_there_are_two() {
    let web = || Some(("ffffffff".to_string(), 5));
    for (here, there, then) in [(true, None, Some(CODE)), (false, web(), Some("ffffffff")), (true, web(), Some("ffffffff")), (false, None, None)] {
        let pc = Pc::new();
        *pc.site.account.borrow_mut() = (there, BTreeSet::new());
        if here {
            pc.connect();
            mark(&pc.data, 4, false).unwrap();
        }
        pc.link(true);
        pc.turn(now());
        let first = json!({ "first": true, "mine": if here { mine(CODE, 77) } else { Value::Null }, "removed": if here { vec![4] } else { vec![] }, "undone": [] });
        assert_eq!(pc.site.told(), [first]);
        assert_eq!((pc.profile().as_deref(), pc.site.account.borrow().0.as_ref().map(|(code, _)| &**code)), (then, then));
        assert!(info(&pc.data, true).shared);
    }
}

#[test]
fn wsg_both_link_a_new_link_is_a_new_first_contact() {
    let pc = Pc::sharing();
    pc.connect();
    pc.turn(now());
    pc.site.told();
    *pc.site.account.borrow_mut() = Default::default();
    let mut state = pc.state();
    crate::link::unlink(&mut state, Some(&pc.site)).unwrap();
    assert_eq!((pc.profile().as_deref(), state.setting(SHARED_WITH).unwrap()), (Some(CODE), None), "each keeps what it has");
    pc.link(true);
    pc.turn(now());
    assert_eq!(pc.site.told()[0]["first"], true);
    assert_eq!(pc.profile().as_deref(), Some(CODE));
}

#[test]
fn wsg_both_leave_disconnect_not_this_one_and_undo_reach_the_other_side() {
    let pc = Pc::sharing();
    pc.both("a", now() - 3 * DAY_MS, "Bo", "ww", 100);
    pc.connect();
    pc.turn(now());
    pc.site.told();

    // Here, for the web. 4 has no mark.
    mark(&pc.data, 100, false).unwrap();
    mark(&pc.data, 4, false).unwrap();
    pc.turn(now());
    assert_eq!(pc.site.told()[0], json!({ "first": false, "removed": [4, 100], "undone": [] }));
    mark(&pc.data, 4, true).unwrap();
    pc.turn(now());
    assert_eq!(pc.site.told()[0], json!({ "first": false, "removed": [], "undone": [4] }));
    assert_eq!(pc.site.account.borrow().1, [100].into());

    // On the web, for here.
    pc.site.account.borrow_mut().1 = [5].into();
    pc.turn(now());
    let removed = |pc: &Pc| Marks(&Here::new(&pc.state(), None, now())).removed().unwrap();
    assert_eq!((removed(&pc), pc.marks()), (vec![5], vec!["a0 100".to_string()]));
    pc.site.told();
    pc.turn(now());
    assert_eq!(pc.site.told(), [json!({ "first": false, "removed": [], "undone": [] })], "what came from there is not told again");

    *pc.site.account.borrow_mut() = Default::default();
    pc.turn(now());
    assert_eq!((pc.profile(), pc.marks().len()), (None, 0));
    pc.turn(now());
    assert_eq!(pc.site.account.borrow().0, None, "and it is not connected again from here");

    pc.connect();
    pc.turn(now());
    leave(&pc.data).unwrap();
    pc.turn(now());
    assert_eq!((pc.site.told().pop().unwrap()["mine"].clone(), pc.site.account.borrow().0.clone()), (Value::Null, None));
}

#[test]
fn wsg_both_late_what_was_done_offline_is_told_later_and_counts() {
    let pc = Pc::sharing();
    *pc.site.account.borrow_mut() = (Some((CODE.into(), 77)), BTreeSet::new());
    pc.turn(now());
    leave(&pc.data).unwrap();
    pc.site.instead.borrow_mut().push_back(Err(SendError::NoConnection));
    let mut running = pc.running();
    let at = now();
    pc.site.told();
    assert_eq!(running.turn(at, false).unwrap(), Some(at + LONGEST_MS));
    assert_eq!((running.turn(at + 1, false).unwrap(), pc.site.told().len(), pc.profile()), (Some(at + LONGEST_MS), 1, None));
    running.turn(at + LONGEST_MS, false).unwrap();
    assert_eq!((pc.site.told()[0]["mine"].clone(), pc.site.account.borrow().0.clone(), pc.profile()), (Value::Null, None, None));
}

#[test]
fn wsg_both_late_what_is_done_while_the_site_answers_is_told_next() {
    let pc = Pc::sharing();
    pc.connect();
    pc.turn(now());
    pc.site.told();
    let data = pc.data.clone();
    *pc.site.meanwhile.borrow_mut() = Some(Box::new(move || assert!(leave(&data).unwrap())));
    let (mut running, at) = (pc.running(), now());
    running.turn(at, false).unwrap();
    assert_eq!(pc.profile(), None, "the answer was from before");
    running.turn(at, false).unwrap();
    assert_eq!((pc.site.told().pop().unwrap()["mine"].clone(), pc.site.account.borrow().0.clone()), (Value::Null, None));
}

#[test]
fn wsg_both_late_a_profile_start_gg_did_not_answer_for_is_told_once_it_has_its_player() {
    let pc = Pc::sharing();
    pc.site.instead.borrow_mut().push_back(Err(SendError::NoConnection));
    pc.connect();
    let later = now() + HOUR_MS + MINUTE_MS;
    pc.turn(now());
    assert_eq!((pc.site.told(), pc.profile().as_deref()), (vec![], Some(CODE)), "the web's answer would take it away");
    pc.turn(later);
    assert_eq!(pc.site.told()[0]["mine"], mine(CODE, 77));
}

#[test]
fn wsg_both_late_an_answer_without_a_profile_field_or_for_another_link_changes_nothing() {
    let pc = Pc::sharing();
    pc.connect();
    pc.turn(now());
    for answer in [(200, json!({ "removed": [] })), (200, json!({})), (424, json!({})), (409, json!({ "error": "not known" }))] {
        pc.site.instead.borrow_mut().push_back(Ok(answer));
        pc.turn(now());
        assert_eq!(pc.profile().as_deref(), Some(CODE));
    }
    *pc.site.account.borrow_mut() = Default::default();
    let data = pc.data.clone();
    let unlink = move || crate::link::unlink(&mut StateDb::open(&data.state_db()).unwrap(), None::<&&Site>).unwrap();
    *pc.site.meanwhile.borrow_mut() = Some(Box::new(unlink));
    pc.turn(now());
    assert_eq!((pc.profile().as_deref(), pc.state().setting(SHARED_WITH).unwrap()), (Some(CODE), None));
}

#[test]
fn wsg_ask_a_connect_that_is_answered_late_changes_nothing_after_another_press() {
    let pc = Pc::new();
    pc.connect();
    assert_eq!(connect(&pc.data, &pc.site, "start.gg/user/ffffffff", || false), Err(NOT_A_PROFILE.into()), "its own box still says so");
    pc.site.instead.borrow_mut().push_back(Ok((200, json!({ "player": 5 }))));
    assert_eq!(connect(&pc.data, &pc.site, "start.gg/user/ffffffff", || false), Ok(false));
    assert_eq!(pc.profile().as_deref(), Some(CODE));
}

#[test]
fn wsg_both_the_box_says_both_only_while_the_site_was_told() {
    let pc = Pc::sharing();
    pc.connect();
    assert!(!info(&pc.data, true).shared, "the site does not have it yet");
    pc.turn(now());
    assert!(info(&pc.data, true).shared);
    pc.site.instead.borrow_mut().push_back(Err(SendError::NoConnection));
    pc.connect();
    assert!(!info(&pc.data, true).shared, "nobody knows yet whose it is");
}

#[test]
fn wsg_down_the_account_is_not_asked_before_the_site_said_and_a_refused_link_not_again() {
    let pc = Pc::sharing();
    let (mut running, at) = (pc.running(), now());
    pc.site.instead.borrow_mut().push_back(Ok((429, json!({ "error": "busy", "wait": 60 }))));
    assert_eq!(running.turn(at, true).unwrap(), Some(at + MINUTE_MS));
    assert_eq!((running.turn(at + SECOND_MS, true).unwrap(), pc.site.told().len()), (Some(at + MINUTE_MS), 1), "also when the player asks");
    pc.site.instead.borrow_mut().push_back(Ok((401, json!({ "error": "not linked" }))));
    assert!(!running.refused);
    running.turn(at + MINUTE_MS, true).unwrap();
    assert_eq!(pc.site.told().len(), 1);
    assert!(running.refused, "the rest of the app is told");
    assert_eq!((running.turn(at + HOUR_MS, true).unwrap(), pc.site.told().len()), (None, 0));
    assert_eq!(crate::link::info(Some(&pc.state()), true).state, crate::link::LinkState::Refused);
}

#[test]
fn tour_tab_a_state_that_cannot_be_read_is_not_one_with_no_profile() {
    let pc = Pc::new();
    pc.connect();
    assert!(read_info(&pc.data, true).unwrap().startgg.is_some());
    drop(pc.state());
    std::fs::write(pc.data.state_db(), vec![7; 4096]).unwrap();
    for beside in ["state.db-wal", "state.db-shm"] {
        let _ = std::fs::remove_file(pc.data.state_db().with_file_name(beside));
    }
    assert_eq!(read_info(&pc.data, true), None, "TOUR-tab: the window would take the tab away");
}
