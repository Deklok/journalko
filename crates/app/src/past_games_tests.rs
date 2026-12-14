//! What the app asks for the past games, what it keeps of the answers, and what the journal becomes with them.

use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use journal_sources::feedback::SendError;
use journal_store::state::Sent;

use super::*;
use crate::link::{self, link, unlink, Site as RealSite};
use crate::runtime::{Event, Wake as RtWake};
use crate::testkit::{fixture_lines, fixture_summaries, site, time_of, Rig, FIXTURE_SELF};

const OTHER_ACCOUNT: &str = "00000000-0000-5000-8000-000000000099";

type Meanwhile = Box<dyn FnOnce(&Account)>;

/// The web account: what it holds, and what it was asked.
struct Account {
    key: &'static str,
    site: RefCell<site::Site>,
    /// Sets in a page.
    page: Cell<usize>,
    /// What it answers, if not 200.
    status: Cell<u16>,
    later: Cell<bool>,
    /// What each call asked for: `list`, `list <rev>`, `from <set>`, or the count of games.
    asked: RefCell<Vec<String>>,
    /// Before the answer to the call with this number.
    meanwhile: RefCell<Option<(usize, Meanwhile)>>,
}

impl Account {
    fn with(site: site::Site) -> Account {
        Account {
            key: "k",
            site: RefCell::new(site),
            page: Cell::new(100),
            status: Cell::new(200),
            later: Cell::new(false),
            asked: RefCell::default(),
            meanwhile: RefCell::default(),
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.take()
    }

    /// Something happens while call `n` from now waits for its answer.
    fn during(&self, n: usize, what: impl FnOnce(&Account) + 'static) {
        self.meanwhile.replace(Some((n, Box::new(what))));
    }

    fn change(&self, what: impl FnOnce(&mut site::Site)) {
        what(&mut self.site.borrow_mut());
    }
}

impl Server for &Account {
    fn ask(&self, path: &str, key: Option<&str>, body: &Value) -> Result<Reply, SendError> {
        match path {
            "link" => return Ok(Reply { status: 200, body: json!({ "key": self.key, "riotId": "Yo#LAN" }) }),
            "unlink" => return Ok(Reply { status: 200, body: json!({}) }),
            _ => assert_eq!((path, key), ("games", Some(self.key))),
        }
        self.asked.borrow_mut().push(match (body["rev"].as_i64(), body["from"].as_u64(), body["games"].as_array()) {
            (Some(rev), _, _) => format!("list {rev}"),
            (_, Some(from), _) => format!("from {from}"),
            (_, _, Some(games)) => games.len().to_string(),
            _ => "list".into(),
        });
        let now = self.meanwhile.borrow().as_ref().is_some_and(|(n, _)| *n == self.asked.borrow().len());
        if now {
            let (_, what) = self.meanwhile.take().unwrap();
            what(self);
        }
        let body = if self.later.get() { json!({ "later": true }) } else { self.answer(body) };
        Ok(Reply { status: self.status.get(), body })
    }
}

impl Account {
    fn answer(&self, body: &Value) -> Value {
        let site = self.site.borrow();
        let past = &site.past;
        if let Some(wanted) = body["games"].as_array() {
            let wanted: Vec<&str> = wanted.iter().map(|id| id.as_str().unwrap()).collect();
            let (games, gone): (Vec<&str>, Vec<&str>) = wanted.into_iter().partition(|id| site.copies.contains_key(*id));
            let copy = |id: &&str| json!({ "id": id, "match": serde_json::from_str::<Value>(&site.copies[*id]).unwrap() });
            return json!({ "edition": past.edition, "games": games.iter().map(copy).collect::<Vec<_>>(), "gone": gone });
        }
        if body["edition"] == json!(past.edition) && body["rev"] == json!(past.rev) {
            return json!({ "same": true });
        }
        let from = body["from"].as_u64().unwrap_or(0) as usize;
        let until = past.sets.len().min(from + self.page.get());
        let mut page = json!({
            "edition": past.edition, "rev": past.rev, "you": past.you, "import": if past.imported { "done" } else { "none" },
            "sets": past.sets[from..until], "names": past.names,
        });
        if until < past.sets.len() {
            page["next"] = json!(until);
        }
        page
    }
}

/// What the thread told the rest of the app.
#[derive(Default)]
struct Told {
    settles: Cell<usize>,
    said: RefCell<Vec<Said>>,
    refused: Cell<usize>,
}

impl World for &Told {
    fn settle(&self) {
        self.settles.set(self.settles.get() + 1);
    }
    fn say(&self, said: Said) {
        self.said.borrow_mut().push(said);
    }
    fn refused(&self) {
        self.refused.set(self.refused.get() + 1);
    }
}

/// `sets` past sets of two games each, the first of them the newest.
fn past_site(sets: u32) -> site::Site {
    let set = |site: site::Site, n: u32| {
        let start = -100 * i64::from(sets - n + 1);
        site.with(n, &[site::won(2 * n, start), site::lost(2 * n + 1, start + 4)])
    };
    (1..=sets).fold(site::Site::new(FIXTURE_SELF), set)
}

/// A PC whose own games were played a while ago.
fn pc() -> Rig {
    let mut rig = Rig::new(fixture_summaries());
    rig.play_all(&fixture_lines("01.39.51"));
    rig.drive_for(60 * MINUTE_MS);
    rig
}

fn state_of(data: &DataDir) -> StateDb {
    StateDb::open(&data.state_db()).unwrap()
}

/// Linked, and the site has said whose this PC is.
fn link_to(rig: &Rig, account: &Account) {
    let mut state = state_of(&rig.places.data);
    link(&mut state, &account, "ABCD2345", "the secret", "PC").unwrap();
    let text = state.link().unwrap().unwrap();
    let whose = account.site.borrow().past.account.clone();
    assert!(state.put_sent((&text, &text), Some((&whose, "yours")), Sent::Sets, &[]).unwrap());
}

fn getting<'a>(rig: &Rig, account: &'a Account, told: &'a Told) -> Getting<&'a Account, &'a Told> {
    Getting::new(rig.places.data.clone(), account, told)
}

/// Whether the watcher made the journal again when it was told to compare.
fn settle(rig: &mut Rig) -> bool {
    let turn = rig.rt().handle(RtWake::Past).unwrap();
    let made = turn.events.iter().any(|e| matches!(e, Event::Rebuilt { .. }));
    rig.set_turn(turn);
    made
}

fn past_in(rig: &Rig) -> i64 {
    let journal = Reader::open_whole(&rig.places.data.journal_db()).unwrap().unwrap();
    journal.query_row("SELECT count(*) FROM games WHERE past = 1", [], |r| r.get(0)).unwrap()
}

/// Every row of every table.
fn tables(rig: &Rig) -> Vec<String> {
    let journal = Reader::open_whole(&rig.places.data.journal_db()).unwrap().unwrap();
    let names: Vec<String> =
        journal.rows("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name", [], |r| r.get(0)).unwrap();
    let mut all = Vec::new();
    for table in names {
        let columns: Vec<String> =
            journal.rows(&format!("SELECT quote(name) FROM pragma_table_info('{table}')"), [], |r| r.get(0)).unwrap();
        let row = columns.iter().map(|name| format!("quote({})", name.replace('\'', "\""))).collect::<Vec<_>>().join("||'|'||");
        let mut rows: Vec<String> = journal.rows(&format!("SELECT {row} FROM {table}"), [], |r| r.get(0)).unwrap();
        rows.sort();
        all.extend(rows.into_iter().map(|row| format!("{table}: {row}")));
    }
    assert!(all.len() > 50, "{}", all.len());
    all
}

/// The files there are, as `<folder>/<file>`.
fn files(data: &DataDir) -> usize {
    let Ok(entries) = std::fs::read_dir(data.past()) else { return 0 };
    let in_it = |path: PathBuf| if path.is_dir() { std::fs::read_dir(path).unwrap().count() } else { 1 };
    entries.map(|entry| in_it(entry.unwrap().path())).sum()
}

fn folders(data: &DataDir) -> usize {
    std::fs::read_dir(data.past()).unwrap().filter(|entry| entry.as_ref().unwrap().path().is_dir()).count()
}


/// One connection after the other, each answered with what `answer` makes of its body.
fn serve(answer: impl Fn(&Value) -> String + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/pc/v1/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut asked, mut part) = (Vec::new(), [0; 4096]);
            let body = loop {
                let n = stream.read(&mut part).unwrap();
                asked.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&asked).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                let length = head.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length:").map(|n| n.trim().parse::<usize>().unwrap()));
                if body.len() >= length.unwrap() {
                    break body.to_string();
                }
            };
            let said = answer(&serde_json::from_str(&body).unwrap());
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", said.len());
            // Whoever has read enough hangs up.
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(said.as_bytes()));
        }
    });
    url
}

/// PST-big: ten whole games come through the real call, and what is no answer of the site's keeps nothing.
#[test]
fn pst_big_ten_whole_games_arrive_and_a_broken_answer_is_a_failed_call() {
    let rig = pc();
    let account = Account::with(past_site(5));
    link_to(&rig, &account);
    let ten = account.answer(&json!({ "games": account.site.borrow().copies.keys().collect::<Vec<_>>() })).to_string();
    assert!(ten.len() > 2 * 64 * 1024, "{}", ten.len());
    let list = account.answer(&json!({})).to_string();
    let edition = site::EDITION;
    let first = account.site.borrow().past.games().next().unwrap().id.clone();
    let broken = [
        "null".to_string(),
        "{}".into(),
        "<html>".into(),
        ten[..ten.len() - 9].into(),
        json!({ "edition": edition }).to_string(),
        json!({ "edition": edition, "games": [{ "id": first, "match": null }] }).to_string(),
        format!("{ten}{}", " ".repeat(1024 * 1024)),
    ];
    let now = rig.clock.get().0;
    for games in broken {
        let (said, list) = (games.clone(), list.clone());
        let url = serve(move |body| if body.get("games").is_some() { said.clone() } else { list.clone() });
        let told = Told::default();
        let next = Getting::new(rig.places.data.clone(), RealSite(url), &told).turn(now, &[]);
        assert_eq!(next, Ok(Some(now + TRY_AGAIN_MS)), "{}", &games[..games.len().min(60)]);
        assert_eq!((told.settles.get(), files(&rig.places.data)), (0, 0), "{}", &games[..games.len().min(60)]);
    }
    let told = Told::default();
    let url = serve(move |body| if body.get("games").is_some() { ten.clone() } else { list.clone() });
    assert_eq!(Getting::new(rig.places.data.clone(), RealSite(url), &told).turn(now, &[]), Ok(None));
    assert_eq!((told.settles.get(), files(&rig.places.data)), (1, 11));
}

/// PST-resume: what is on the disk is not asked for again.
#[test]
fn pst_resume_the_next_start_asks_only_for_what_is_missing() {
    let mut rig = pc();
    let account = Account::with(past_site(15));
    link_to(&rig, &account);
    account.page.set(6);
    account.during(5, |site| site.status.set(503));
    let (now, told) = (rig.clock.get().0, Told::default());
    assert_eq!(getting(&rig, &account, &told).turn(now, &[]), Ok(Some(now + TRY_AGAIN_MS)));
    assert_eq!(account.asked(), ["list", "from 6", "from 12", "10", "10"]);
    assert_eq!((told.settles.get(), files(&rig.places.data)), (0, 10), "no list until all of it is here");
    assert!(!settle(&mut rig));
    // The newest are there.
    let held = past::copies(&rig.places.data, &std::fs::read_dir(rig.places.data.past()).unwrap().next().unwrap().unwrap().file_name().to_string_lossy()).unwrap();
    assert!((22..32).all(|n| held.contains(&site::game(n))), "{held:?}");

    account.status.set(200);
    let told = Told::default();
    let mut next_run = getting(&rig, &account, &told);
    assert_eq!(next_run.turn(now, &[]), Ok(None));
    assert_eq!(account.asked(), ["list", "from 6", "from 12", "10", "10"]);
    let progress = |have| Said { getting: Some(Progress { have, of: 30 }), import_more: false };
    assert_eq!(*told.said.borrow(), [progress(10), progress(20), Said::default()]);
    assert!(settle(&mut rig));
    assert_eq!(past_in(&rig), 30);

    // The site has no copy of one yet, and this PC knows another by itself.
    account.change(|site| {
        site.past.rev = 2;
        site.past.sets.push(past_site(16).past.sets.pop().unwrap());
        let journal = Reader::open_whole(&rig.places.data.journal_db()).unwrap().unwrap();
        let known: String = journal.query_row("SELECT game_id FROM games WHERE self_id IS NOT NULL LIMIT 1", [], |r| r.get(0)).unwrap();
        site.past.sets[15].games[0].id = known;
    });
    assert_eq!(next_run.turn(now + TRY_AGAIN_MS, &[Wake::Looked]), Ok(None));
    assert_eq!(account.asked(), ["list 1", "from 6", "from 12", "1"], "never one it has stats of");
    assert_eq!(told.settles.get(), 2);
}

/// PST-again: when it asks, and that nothing new is one call.
#[test]
fn pst_again_it_asks_at_a_start_at_the_window_and_after_sets_went_out() {
    let mut rig = pc();
    let account = Account::with(past_site(1));
    link_to(&rig, &account);
    let (start, told) = (rig.clock.get().0, Told::default());
    let mut getting = getting(&rig, &account, &told);
    let mut turn = |minutes: i64, wakes: &[Wake]| {
        let next = getting.turn(start + minutes * MINUTE_MS, wakes).unwrap().map(|at| (at - start) / MINUTE_MS);
        (next, account.asked().join(", "))
    };
    let nothing = String::new();
    assert_eq!(turn(0, &[]), (None, "list, 2".into()), "at a start");
    settle(&mut rig);
    assert_eq!(turn(1, &[Wake::Changed]), (None, nothing.clone()));
    assert_eq!(turn(9, &[Wake::Looked]), (Some(10), nothing.clone()), "not more than every ten minutes");
    assert_eq!(turn(10, &[]), (None, "list 1".into()));
    assert_eq!(turn(21, &[Wake::Looked]), (None, "list 1".into()), "at once after a while");
    assert_eq!(turn(40, &[Wake::Sent]), (Some(50), nothing.clone()), "Riot needs a while");
    assert_eq!(turn(45, &[Wake::Sent]), (Some(55), nothing.clone()), "after the last one");
    assert_eq!(turn(50, &[]), (Some(55), nothing.clone()));
    assert_eq!(turn(55, &[]), (None, "list 1".into()));
    account.later.set(true);
    assert_eq!(turn(70, &[Wake::Looked]), (Some(80), "list 1".into()));
    account.later.set(false);
    account.status.set(404);
    assert_eq!(turn(80, &[]), (Some(90), "list 1".into()), "a site without this");
    account.status.set(200);
    assert_eq!(turn(90, &[]), (None, "list 1".into()));
    assert_eq!(turn(101, &[Wake::Sent, Wake::Looked]), (Some(111), "list 1".into()), "a look does not stand in for it");
    assert_eq!(turn(111, &[]), (None, "list 1".into()));
    assert_eq!(told.settles.get(), 1);
}

/// PST-playing: no call with a game on, also not between two of a download.
#[test]
fn pst_playing_nothing_is_fetched_with_a_game_on() {
    let lines = fixture_lines("01.39.51");
    let second = lines.iter().enumerate().filter(|(_, line)| line.contains("game started [game-id:")).nth(1).unwrap().0;
    let rig = Rc::new(RefCell::new(Rig::new(fixture_summaries())));
    rig.borrow_mut().play_all(&lines[..second]);
    let account = Account::with(past_site(15));
    link_to(&rig.borrow(), &account);
    let (now, told) = (time_of(&lines[second]).0, Told::default());
    let mut getting = getting(&rig.borrow(), &account, &told);
    let (game, starts) = (rig.clone(), lines[second..second + 2].to_vec());
    account.during(2, move |_| game.borrow_mut().play_all(&starts));
    let busy_until = getting.turn(now, &[]).unwrap().unwrap();
    assert_eq!(busy_until, now + 15 * MINUTE_MS, "or until it ends");
    assert_eq!(account.asked(), ["list", "10"]);
    assert_eq!(getting.turn(now + MINUTE_MS, &[Wake::Looked]), Ok(Some(busy_until)));
    assert!(account.asked().is_empty());

    rig.borrow_mut().play_all(&lines[second + 2..]);
    assert_eq!(getting.turn(now + 2 * MINUTE_MS, &[]), Ok(None));
    assert_eq!(account.asked(), ["list", "10", "10"]);
}

/// PST-edition: copies of another edition are dropped and fetched again, and nothing of two editions is mixed.
#[test]
fn pst_edition_another_one_is_fetched_whole_and_the_older_goes_after_the_recount() {
    let mut rig = pc();
    let account = Account::with(past_site(6).named(7, "Rival#LAN"));
    link_to(&rig, &account);
    let (now, told) = (rig.clock.get().0, Told::default());
    let mut getting = getting(&rig, &account, &told);
    assert_eq!(getting.turn(now, &[]), Ok(None));
    settle(&mut rig);
    account.asked();
    // Someone is forgotten between the list and the copies.
    account.change(|site| (*site, site.past.rev) = (past_site(7).named(7, "Rival#LAN"), 3));
    account.during(2, |account| account.change(|site| {
        site.past.edition = "13-1-2".into();
        site.past.names.clear();
    }));
    let later = now + TRY_AGAIN_MS;
    assert_eq!(getting.turn(later, &[Wake::Looked]), Ok(Some(later + TRY_AGAIN_MS)), "comes back for the older ones");
    assert_eq!(account.asked(), ["list 1", "2", "list 1", "10", "4"]);
    assert_eq!(folders(&rig.places.data), 2, "the journal still is the older one's");
    assert!(settle(&mut rig));
    assert_eq!(getting.turn(later + TRY_AGAIN_MS, &[]), Ok(None));
    assert_eq!(account.asked(), ["list 3"]);
    assert_eq!((folders(&rig.places.data), files(&rig.places.data)), (1, 15));
    let journal = Reader::open_whole(&rig.places.data.journal_db()).unwrap().unwrap();
    let named: i64 = journal.query_row("SELECT count(*) FROM names WHERE name = 'Rival#LAN'", [], |r| r.get(0)).unwrap();
    assert_eq!((named, past_in(&rig)), (0, 14));
}

/// PST-edition: a list that moves on under each reading is a failure after three.
#[test]
fn pst_edition_a_list_that_never_stands_still_is_begun_three_times() {
    let rig = pc();
    let account = Account::with(past_site(4));
    link_to(&rig, &account);
    account.page.set(2);
    fn again(account: &Account) {
        account.change(|site| site.past.rev += 1);
        let n = account.asked.borrow().len();
        account.during(n + 2, again);
    }
    account.during(2, again);
    let (now, told) = (rig.clock.get().0, Told::default());
    assert_eq!(getting(&rig, &account, &told).turn(now, &[]), Ok(Some(now + TRY_AGAIN_MS)));
    assert_eq!(account.asked(), ["list", "from 2", "list", "from 2", "list", "from 2"]);
    assert_eq!((told.settles.get(), files(&rig.places.data)), (0, 0));
}

/// PST-unlink: the journal is what it would be had the PC never been linked, and nothing of the download stays.
#[test]
fn pst_unlink_every_table_is_that_of_a_pc_never_linked() {
    let (alone, mut rig) = (tables(&pc()), pc());
    assert_eq!(tables(&rig), alone);
    let account = Account::with(past_site(6));
    link_to(&rig, &account);
    let (now, told) = (rig.clock.get().0, Told::default());
    let mut getting = getting(&rig, &account, &told);
    assert_eq!(getting.turn(now, &[]), Ok(None));
    assert!(settle(&mut rig));
    assert_eq!(past_in(&rig), 12);
    assert_ne!(tables(&rig), alone);

    // Unlinked while the next ones are on their way.
    account.change(|site| (*site, site.past.rev) = (past_site(7), 2));
    let data = rig.places.data.clone();
    account.during(4, move |_| unlink(&mut state_of(&data), None::<&&Account>).unwrap());
    assert_eq!(getting.turn(now + TRY_AGAIN_MS, &[Wake::Looked]), Ok(Some(now + TRY_AGAIN_MS)));
    assert!(settle(&mut rig));
    assert_eq!(files(&rig.places.data), 0);
    assert_eq!(tables(&rig), alone);
    let settles = told.settles.get();
    assert_eq!(getting.turn(now + TRY_AGAIN_MS, &[]), Ok(None));
    assert_eq!(told.settles.get(), settles, "nothing left to remove");
    assert!(!account.asked().is_empty());
    assert_eq!(getting.turn(now + 2 * TRY_AGAIN_MS, &[Wake::Looked, Wake::Sent]), Ok(None));
    assert!(account.asked().is_empty(), "nobody to ask");
}

/// PST-refused: a key the site does not take anymore does what Unlink does, whichever thread hears it.
#[test]
fn pst_refused_the_games_go_when_the_site_does_not_take_the_link() {
    let alone = tables(&pc());
    for by_another_thread in [false, true] {
        let mut rig = pc();
        let account = Account::with(past_site(2));
        link_to(&rig, &account);
        let (now, told) = (rig.clock.get().0, Told::default());
        let mut getting = getting(&rig, &account, &told);
        assert_eq!(getting.turn(now, &[]), Ok(None));
        assert!(settle(&mut rig));
        account.asked();
        if by_another_thread {
            let known = KnownLink::of(&state_of(&rig.places.data)).unwrap().unwrap();
            known.refuse(&rig.places.data).unwrap();
            assert_eq!(getting.turn(now, &[Wake::Linked]), Ok(None));
            assert!(account.asked().is_empty());
        } else {
            account.status.set(401);
            assert_eq!(getting.turn(now + TRY_AGAIN_MS, &[Wake::Looked]), Ok(None));
        }
        assert_eq!((told.settles.get(), told.refused.get()), (2, usize::from(!by_another_thread)));
        assert_eq!(link::info(Some(&state_of(&rig.places.data)), true).state, link::LinkState::Refused);
        assert!(settle(&mut rig));
        assert_eq!((files(&rig.places.data), tables(&rig) == alone), (0, true));
    }
}

/// PST-relink: the same account gives them again; another one leaves none of the first one's.
#[test]
fn pst_relink_the_games_are_those_of_the_link_there_is() {
    let mut rig = pc();
    let account = Account::with(past_site(3));
    link_to(&rig, &account);
    let (now, told) = (rig.clock.get().0, Told::default());
    let mut one = getting(&rig, &account, &told);
    assert_eq!(one.turn(now, &[]), Ok(None));
    settle(&mut rig);
    let whole = tables(&rig);
    account.asked();

    // Nobody unlinked first: the new link took the place of the old one.
    link_to(&rig, &account);
    assert_eq!(one.turn(now + 1, &[Wake::Linked]), Ok(None), "at once");
    assert_eq!(account.asked(), ["list", "6"]);
    assert_eq!(told.settles.get(), 3, "once for the old link, once for what the new one gave");
    settle(&mut rig);
    assert_eq!(past_in(&rig), 6);
    assert_eq!(folders(&rig.places.data), 1);
    let but_the_stamp = |rows: &[String]| rows.iter().filter(|row| !row.starts_with("meta: ")).cloned().collect::<Vec<_>>();
    assert_eq!(but_the_stamp(&tables(&rig)), but_the_stamp(&whole));

    let other = Account { key: "other", ..Account::with(site::Site::new(OTHER_ACCOUNT)) };
    link_to(&rig, &other);
    let told = Told::default();
    let mut another = getting(&rig, &other, &told);
    assert_eq!(another.turn(now + 2, &[]), Ok(None));
    assert!(settle(&mut rig));
    assert_eq!((past_in(&rig), files(&rig.places.data)), (0, 1));
}
