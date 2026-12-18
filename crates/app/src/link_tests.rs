use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::machine::set::{ClosedSet, SetEnd};
use journal_core::machine::tracker::{Story, StoryKind};
use journal_store::journal::{AnomalyClass, Journal};
use journal_store::views::GroupedGame;

use super::*;

const NOW: i64 = 1_800_000_000_000;
const KEY: &str = "the key";

/// Knows the games that start with `knows`, answers as `status` says, and keeps every call.
struct Fake {
    knows: RefCell<&'static str>,
    status: Cell<u16>,
    online: Cell<bool>,
    sure: Cell<bool>,
    calls: RefCell<Vec<(String, Option<String>, Value)>>,
}

impl Server for &Fake {
    fn ask(&self, path: &str, key: Option<&str>, body: &Value) -> Result<Reply, SendError> {
        self.calls.borrow_mut().push((path.into(), key.map(str::to_string), body.clone()));
        if !self.online.get() {
            return Err(SendError::NoConnection);
        }
        let sets = body["sets"].as_array().cloned().unwrap_or_default();
        let game = sets.iter().find_map(|set| set["games"][0].as_str()).unwrap_or("new");
        let whose = match game {
            game if game.starts_with(*self.knows.borrow()) => "yours",
            game if game.starts_with("new") => "unknown",
            _ => "not-yours",
        };
        let body = match path {
            "link" => json!({ "key": KEY, "riotId": "Ana#LAN" }),
            "lab" => json!({ "sure": self.sure.get() }),
            "main-team" => json!({ "team": null }),
            "choices" => json!({ "choices": [] }),
            _ => json!({ "whose": whose, "riotId": "Ana#LAN" }),
        };
        Ok(Reply { status: self.status.get(), body: if self.status.get() == 200 { body } else { json!({ "error": "code" }) } })
    }
}

impl Fake {
    fn new() -> Fake {
        Fake { knows: RefCell::new("a"), status: Cell::new(200), online: Cell::new(true), sure: Cell::new(true), calls: RefCell::default() }
    }

    /// The sets of each call since the last time this was asked, as `id:games`.
    fn sent(&self) -> Vec<Vec<String>> {
        let said = |set: &Value| {
            let games: Vec<&str> = set["games"].as_array().unwrap().iter().map(|game| game.as_str().unwrap()).collect();
            format!("{}:{}", set["id"].as_str().unwrap(), games.join(","))
        };
        let calls = self.calls.take();
        calls.iter().filter(|(path, ..)| path == "sets").map(|(.., body)| body["sets"].as_array().unwrap().iter().map(said).collect()).collect()
    }

    /// The training of each call since the last time anything was asked: its games, and `-` those taken back.
    fn trained(&self) -> Vec<String> {
        let ids = |list: &Value, of: fn(&Value) -> &Value| list.as_array().unwrap().iter().map(|one| of(one).as_str().unwrap().to_string()).collect::<Vec<_>>();
        let said = |body: &Value| {
            let gone = ids(&body["gone"], |id| id).into_iter().map(|id| format!("-{id}"));
            ids(&body["games"], |game| &game["id"]).into_iter().chain(gone).collect::<Vec<_>>().join(" ")
        };
        self.calls.take().iter().filter(|(path, ..)| path == "lab").map(|(.., body)| said(body)).collect()
    }
}

fn game(id: &str, at: i64) -> GroupedGame {
    GroupedGame { id: id.into(), started_at: at, ended_at: Some(at + MINUTE_MS) }
}

/// A closed set of one account's: its games a minute long, `hours` ago.
fn set(id: &str, account: &str, games: &[&str], hours: i64) -> GroupedSet {
    let start = NOW - hours * 60 * MINUTE_MS;
    let games: Vec<_> = games.iter().zip(0..).map(|(id, i)| game(id, start + i * 2 * MINUTE_MS)).collect();
    let closed_at = games.last().unwrap().ended_at.map(|at| at + 1);
    GroupedSet { id: id.into(), account: account.into(), sure: true, with_another: false, closed_at, end: Some("after_game".into()), games }
}

struct Linked<'a> {
    state: StateDb,
    sending: Sending<&'a Fake>,
    /// What the journal has of each account.
    training: HashMap<&'static str, Vec<LabRow>>,
    /// Last: an open file in it would keep Windows from deleting it.
    _dir: tempfile::TempDir,
}

fn linked(fake: &Fake) -> Linked<'_> {
    let dir = tempfile::tempdir().unwrap();
    let mut state = StateDb::open(&dir.path().join("state.db")).unwrap();
    link(&mut state, &fake, "ABCD2345", "the secret", "PC").unwrap();
    Linked { _dir: dir, state, sending: Sending::new(fake), training: HashMap::new() }
}

impl Linked<'_> {
    fn look(&mut self, sets: &[GroupedSet], now: i64) -> Option<i64> {
        self.look_as(sets, now, false)
    }

    fn look_as(&mut self, sets: &[GroupedSet], now: i64, still_linked: bool) -> Option<i64> {
        let training = |account: &str| Ok(Some(self.training.get(account).cloned().unwrap_or_default()));
        self.sending.look(&mut self.state, sets, &training, &|_, _| Ok(Some(true)), now, still_linked)
    }

    fn says(&self) -> LinkState {
        info(Some(&self.state), true).state
    }
}

#[test]
fn send_whose_one_set_of_each_account_until_one_is_recognised_then_only_its_own() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let sets = [set("b2", "bo", &["b3"], 1), set("a2", "ana", &["a3"], 2), set("c1", "cat", &["c1"], 3), set("a1", "ana", &["a1", "a2"], 4)];
    assert_eq!(pc.says(), LinkState::Waiting);
    assert_eq!(pc.look(&sets, NOW), None);
    assert_eq!(fake.sent(), [["b2:b3"], ["a2:a3"], ["a1:a1,a2"]], "nothing of cat, and no more of bo");
    assert_eq!(pc.says(), LinkState::Linked);
    assert_eq!((pc.look(&sets, NOW), fake.sent().len()), (None, 0));
}

#[test]
fn send_whose_a_set_between_two_accounts_of_this_pc_does_not_say_which_is_linked() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let between = GroupedSet { with_another: true, ..set("b2", "bo", &["a7"], 1) };
    let own = GroupedSet { with_another: true, ..set("a2", "ana", &["a8"], 3) };
    pc.look(&[between, set("b1", "bo", &["b1"], 2), own, set("a1", "ana", &["a1"], 4)], NOW);
    assert_eq!(fake.sent(), [["b1:b1"], ["a1:a1"], ["a2:a8"]], "bo's is never sent, ana's goes once she is known");
}

#[test]
fn send_whose_a_set_whose_account_is_a_guess_never_goes() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let unsure = GroupedSet { sure: false, ..set("a2", "ana", &["a2"], 1) };
    pc.look(&[unsure, set("a1", "ana", &["a1"], 2)], NOW);
    assert_eq!(fake.sent(), [["a1:a1"]]);
}

#[test]
fn send_whose_an_account_the_server_does_not_know_yet_is_asked_about_later_and_later() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let mut sets = vec![set("n", "ana", &["new1"], 1), set("b", "bo", &["b1"], 2)];
    let mut now = NOW;
    for (wait, calls) in [(30, 2), (120, 1), (600, 1), (600, 1)] {
        assert_eq!((pc.look(&sets, now), fake.sent().len()), (Some(now + wait * SECOND_MS), calls));
        assert_eq!((pc.look(&sets, now + 1), fake.sent().len()), (Some(now + wait * SECOND_MS), 0), "not before");
        now += wait * SECOND_MS;
    }
    sets.insert(0, set("m", "ana", &["new2"], 0));
    assert_eq!((pc.look(&sets, now - 1), fake.sent()), (Some(now - 1 + 30 * SECOND_MS), vec![vec!["m:new2".to_string()]]), "a new set is");
    fake.knows.replace("new");
    pc.look(&sets, now + MINUTE_MS);
    assert_eq!(fake.sent(), [["m:new2"], ["n:new1"]]);
}

#[test]
fn send_diff_only_what_differs_from_what_was_taken() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let mut sets = vec![set("s3", "ana", &["a5"], 1), set("s2", "ana", &["a3", "a4"], 2), set("s1", "ana", &["a1", "a2"], 3)];
    (sets[0].closed_at, sets[0].end) = (None, None);
    pc.look(&sets, NOW);
    assert_eq!(fake.sent(), [vec!["s3:a5"], vec!["s2:a3,a4", "s1:a1,a2"]]);

    sets[0].games.push(game("a6", NOW - 50 * MINUTE_MS));
    pc.look(&sets, NOW);
    assert_eq!(fake.sent(), [["s3:a5,a6"]], "it grew");
    sets[0].closed_at = Some(NOW);
    pc.look(&sets, NOW);
    assert_eq!(fake.calls.borrow()[0].2["sets"][0]["end"], "cut", "nobody knows how it ended");
    assert_eq!(fake.sent().len(), 1);
    sets[0].end = Some("mid_game".into());
    pc.look(&sets, NOW);
    assert_eq!(fake.calls.borrow()[0].2["sets"][0]["end"], "over");
    assert_eq!(fake.sent().len(), 1);
    assert_eq!((pc.look(&sets.clone(), NOW), fake.sent().len()), (None, 0), "made again the same");
}

#[test]
fn send_diff_a_set_that_is_gone_or_someone_elses_is_taken_back_after_a_minute() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let all = [set("s3", "ana", &["a3"], 1), set("s2", "ana", &["a2"], 2), set("s1", "ana", &["a1"], 3)];
    pc.look(&all, NOW);
    fake.sent();
    let moved = GroupedSet { account: "bo".into(), ..all[1].clone() };
    let left = [moved, all[2].clone()];
    assert_eq!((pc.look(&left, NOW), fake.sent().len()), (Some(NOW + MINUTE_MS), 0));
    pc.look(&all, NOW + 1);
    assert_eq!(pc.look(&left, NOW + 2), Some(NOW + 2 + MINUTE_MS), "it was back meanwhile");
    assert_eq!(pc.look(&left, NOW + 2 + MINUTE_MS), None);
    assert_eq!(fake.sent(), [["s2:", "s3:"]]);
    assert_eq!((pc.look(&left, NOW + 10 * MINUTE_MS), fake.sent().len()), (None, 0));
}

#[test]
fn send_diff_nothing_goes_while_a_game_is_played() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let mut sets = [set("s2", "ana", &["a2"], 1), set("s1", "ana", &["a1"], 2)];
    (sets[0].closed_at, sets[0].games[0].ended_at) = (None, None);
    let start = sets[0].games[0].started_at;
    assert_eq!((pc.look(&sets, start + MINUTE_MS), fake.sent().len()), (Some(start + 15 * MINUTE_MS), 0));
    pc.look(&sets, start + 15 * MINUTE_MS);
    assert_eq!(fake.sent(), [["s1:a1"]], "one with no game over has nothing to say");
    sets[0].closed_at = Some(start + 16 * MINUTE_MS);
    pc.look(&sets, start + 16 * MINUTE_MS);
    assert_eq!(fake.sent(), [["s2:a2"]], "left in the middle of it");
}

#[test]
fn send_diff_a_call_stays_small_whatever_there_is() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let ids: Vec<String> = (0..1500).map(|i| format!("a{i:035}")).collect();
    let sets: Vec<_> = ids.iter().zip(1..).map(|(id, hours)| set(id, "ana", &[id, &format!("{id}2"), &format!("{id}3")], hours)).collect();
    pc.look(&sets, NOW);
    let calls = fake.calls.borrow();
    let sizes: Vec<(usize, usize)> =
        calls.iter().filter_map(|(.., body)| Some((body.to_string().len(), body.get("sets")?.as_array().unwrap().len()))).collect();
    assert!(sizes.iter().all(|(bytes, sets)| *bytes < 32 * 1024 && *sets <= 200), "{sizes:?}");
    assert_eq!(sizes.iter().map(|(_, sets)| sets).sum::<usize>(), 1500);
}

#[test]
fn send_only_a_set_is_its_id_its_games_when_it_ended_and_how() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    pc.look(&[set("s1", "ana", &["a1", "a2"], 1)], NOW);
    let (code, sets) = { let calls = fake.calls.borrow(); (calls[0].clone(), calls[1].clone()) };
    assert_eq!(code, ("link".into(), None, json!({ "code": "ABCD2345", "secret": "the secret", "pc": "PC" })));
    let ended = NOW - 57 * MINUTE_MS;
    let body = json!({ "sets": [{ "id": "s1", "games": ["a1", "a2"], "endedMs": ended, "end": "over" }] });
    assert_eq!(sets, ("sets".into(), Some(KEY.into()), body));
}

#[test]
fn send_offline_what_was_not_taken_goes_ten_minutes_later() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let sets = [set("s2", "ana", &["a2"], 1), set("s1", "ana", &["a1"], 2)];
    pc.look(&sets[1..], NOW);
    fake.sent();
    fake.online.set(false);
    assert_eq!(pc.look(&sets, NOW), Some(NOW + 10 * MINUTE_MS));
    fake.online.set(true);
    fake.status.set(503);
    assert_eq!(pc.look(&sets, NOW), Some(NOW + 10 * MINUTE_MS));
    fake.status.set(200);
    assert_eq!(fake.sent().len(), 2);
    assert_eq!((pc.look(&sets, NOW + 10 * MINUTE_MS), fake.sent()), (None, vec![vec!["s2:a2".to_string()]]));
}

/// Holds every call until the test lets it go.
struct Slow(Arc<AtomicUsize>, Arc<Mutex<()>>);

impl Server for Slow {
    fn ask(&self, _: &str, _: Option<&str>, _: &Value) -> Result<Reply, SendError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        drop(self.1.lock());
        Err(SendError::NoConnection)
    }
}

#[test]
fn send_offline_a_server_that_does_not_answer_holds_nobody_up() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::at(dir.path());
    data.create().unwrap();
    let fake = Fake::new();
    link(&mut StateDb::open(&data.state_db()).unwrap(), &&fake, "c", "s", "PC").unwrap();
    let mut journal = Journal::create(&data.journal_db()).unwrap();
    journal.put_run("r", LogTime(1), false).unwrap();
    journal.set_run_facts("r", None, Some("ana")).unwrap();
    let start = StoryKind::GameStarted {
        series: SeriesId("s".into()),
        game: GameId("a1".into()),
        index: 1,
        picks: Default::default(),
    };
    let closed = StoryKind::SetClosed(ClosedSet {
        series: SeriesId("s".into()),
        end: SetEnd::AfterGame,
        games: vec![],
    });
    for (pos, kind) in [(1, start), (2, closed)] {
        let story = Story { at: LogTime(pos), kind };
        journal.apply("r", pos, 0, &story, AnomalyClass::Tracking).unwrap();
    }
    journal.settle_accounts().unwrap();
    let (asked, held) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(())));
    let guard = held.lock().unwrap();
    let handle = spawn(data.clone(), Slow(asked.clone(), held.clone()), || (), || (), || (), || ());
    while asked.load(Ordering::SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    handle.poke(Wake::Changed);
    journal.put_run("later", LogTime(2), false).unwrap();
    drop(journal);
    std::fs::rename(data.journal_db(), dir.path().join("aside")).expect("the journal can be replaced meanwhile");
    drop(guard);
}

#[test]
fn send_new_link_starts_from_nothing_sent() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let sets = [set("b1", "bo", &["b1"], 1), set("a1", "ana", &["a1"], 2)];
    pc.look(&sets, NOW);
    assert_eq!(fake.sent(), [["b1:b1"], ["a1:a1"]]);
    fake.knows.replace("b");
    link(&mut pc.state, &&fake, "ZZZZ2345", "s", "PC").unwrap();
    assert_eq!(pc.says(), LinkState::Waiting);
    pc.look(&sets, NOW);
    assert_eq!(fake.sent(), [["b1:b1"]]);
}

#[test]
fn link_out_after_unlink_here_nothing_is_sent_also_without_internet() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let sets = [set("a1", "ana", &["a1"], 1)];
    fake.online.set(false);
    fake.calls.take();
    unlink(&mut pc.state, Some(&&fake)).unwrap();
    assert_eq!(fake.calls.take(), [("unlink".to_string(), Some(KEY.to_string()), json!({}))]);
    fake.online.set(true);
    assert_eq!((pc.look(&sets, NOW), fake.calls.take().len(), pc.says()), (None, 0, LinkState::None));
}

#[test]
fn link_out_after_unlink_there_the_key_goes_and_about_says_so() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let sets = [set("a1", "ana", &["a1"], 1)];
    fake.status.set(401);
    assert_eq!((pc.look(&sets, NOW), fake.sent().len(), pc.says()), (None, 1, LinkState::Refused));
    assert!(!pc.state.link().unwrap().unwrap().contains("\"key\":\""));
    assert_eq!((pc.look(&sets, NOW + 60 * MINUTE_MS), fake.sent().len()), (None, 0));
    fake.status.set(200);
    link(&mut pc.state, &&fake, "c", "s", "PC").unwrap();
    assert_eq!(pc.says(), LinkState::Waiting);
}

#[test]
fn link_out_opening_about_asks_so_it_is_true_with_nothing_to_send() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let sets = [set("a1", "ana", &["a1"], 1)];
    pc.look(&sets, NOW);
    fake.calls.take();
    assert_eq!(pc.look_as(&sets, NOW, true), None);
    let calls = [("sets", json!({ "sets": [] })), ("main-team", json!({})), ("choices", json!({ "choices": [] }))].map(|(path, body)| (path.to_string(), Some(KEY.to_string()), body));
    assert_eq!(fake.calls.take(), calls);
    assert_eq!(pc.says(), LinkState::Linked);
    fake.status.set(401);
    pc.look_as(&sets, NOW, true);
    assert_eq!(pc.says(), LinkState::Refused);
}

#[test]
fn link_out_an_answer_that_comes_after_the_unlink_is_not_kept() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let other = StateDb::open(&pc._dir.path().join("state.db")).unwrap();
    /// Unlinks while the call is under way.
    struct Meanwhile<'a>(&'a Fake, RefCell<StateDb>);
    impl Server for Meanwhile<'_> {
        fn ask(&self, path: &str, key: Option<&str>, body: &Value) -> Result<Reply, SendError> {
            unlink(&mut self.1.borrow_mut(), None::<&Site>).unwrap();
            self.0.ask(path, key, body)
        }
    }
    let mut sending = Sending::new(Meanwhile(&fake, RefCell::new(other)));
    assert_eq!(sending.look(&mut pc.state, &[set("a1", "ana", &["a1"], 1)], &|_| Ok(None), &|_, _| Ok(None), NOW, false), None);
    assert_eq!((pc.says(), pc.state.sent(Sent::Sets).unwrap().len()), (LinkState::None, 0));
}

#[test]
fn one_fail_a_code_that_was_not_taken_keeps_nothing_and_says_why() {
    let fake = Fake::new();
    let dir = tempfile::tempdir().unwrap();
    let mut state = StateDb::open(&dir.path().join("state.db")).unwrap();
    let mut tried = |status, online| {
        fake.status.set(status);
        fake.online.set(online);
        link(&mut state, &&fake, "the code", "the secret", "PC").unwrap_err()
    };
    let said = [tried(400, true), tried(429, true), tried(503, true), tried(200, false)];
    assert_eq!(said, ["the server said 400", "the server said 429", "the server said 503", "NoConnection"]);
    assert_eq!(state.link().unwrap(), None);
    assert_eq!(fake.calls.take()[0], ("link".into(), None, json!({ "code": "the code", "secret": "the secret", "pc": "PC" })));
}

#[test]
fn link_key_is_kept_so_that_the_file_alone_does_not_tell_it() {
    let sealed = secret::seal(KEY).unwrap();
    assert!(!sealed.contains(KEY) && !sealed.contains(&KEY.bytes().map(|b| format!("{b:02x}")).collect::<String>()));
    assert_eq!(secret::open(&sealed).as_deref(), Some(KEY));
    assert_eq!((secret::open("00ff"), secret::open("no"), secret::open("")), (None, None, None));
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let stored = Link { riot_id: "Ana#LAN".into(), key: Some("00ff".into()) };
    pc.state.set_link(Some(&stored.text()), None).unwrap();
    fake.calls.take();
    assert_eq!((pc.look(&[set("a1", "ana", &["a1"], 1)], NOW), fake.calls.take().len()), (None, 0));
    assert_eq!(pc.says(), LinkState::Refused, "a file from another PC");
}

/// A training game of a minute that ended at `end`.
fn lab(id: &str, end: i64) -> LabRow {
    let key = |key: &str| Some(key.to_string());
    let (id, series) = (id.to_string(), "online".to_string());
    LabRow { id, series, start_ms: end - MINUTE_MS, end_ms: end, active_ms: 50 * SECOND_MS, point: key("lux"), assist: None, fuse: key("2x-assist") }
}

/// Ana recognised, with one set sent and nothing trained yet.
fn recognised(fake: &Fake) -> (Linked<'_>, [GroupedSet; 1]) {
    let mut pc = linked(fake);
    let sets = [set("s1", "ana", &["a1", "a2"], 5)];
    assert_eq!((pc.look(&sets, NOW), fake.trained().len()), (None, 0), "nothing trained, nothing asked");
    (pc, sets)
}

#[test]
fn lab_sure_no_training_goes_before_the_server_says_whose_it_is() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    pc.training.insert("ana", vec![lab("t1", NOW - 9 * MINUTE_MS)]);
    fake.sure.set(false);
    let mut now = NOW;
    for wait in [30, 120, 600, 600] {
        assert_eq!((pc.look(&sets, now), fake.trained()), (Some(now + wait * SECOND_MS), vec![String::new()]));
        assert_eq!((pc.look(&sets, now + 1), fake.trained().len()), (Some(now + wait * SECOND_MS), 0), "not before");
        now += wait * SECOND_MS;
    }
    let two = [set("s2", "ana", &["a3"], 1), sets[0].clone()];
    assert_eq!((pc.look(&two, now - 1), fake.trained()), (Some(now - 1 + 30 * SECOND_MS), vec![String::new()]), "a new set says more");
    fake.sure.set(true);
    assert_eq!((pc.look(&two, now + MINUTE_MS), fake.trained()), (None, vec![String::new(), "t1".into()]));
    pc.training.get_mut("ana").unwrap().push(lab("t2", NOW));
    pc.look(&two, now + MINUTE_MS);
    assert_eq!(fake.trained(), ["t2"], "asked once since the app started");

    // Not sure anymore: what went with that call was not kept.
    pc.training.get_mut("ana").unwrap().push(lab("t3", NOW));
    fake.sure.set(false);
    assert_eq!(pc.look(&two, now + MINUTE_MS), Some(now + MINUTE_MS + 30 * SECOND_MS));
    fake.sure.set(true);
    pc.look(&two, now + 2 * MINUTE_MS);
    assert_eq!(fake.trained(), ["t3", "", "t3"]);
}

#[test]
fn lab_sure_the_proof_is_one_game_of_each_of_the_accounts_newest_sets() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    let ids: Vec<String> = (0..60).map(|i| format!("a{i:02}")).collect();
    let mut sets: Vec<_> = ids.iter().zip(2..).map(|(id, hours)| set(id, "ana", &[id, &format!("{id}-2")], hours)).collect();
    sets.insert(0, set("b", "bo", &["b1"], 1));
    sets.insert(1, GroupedSet { sure: false, ..set("guess", "ana", &["a-guess"], 1) });
    pc.training.insert("ana", vec![lab("t1", NOW - 9 * MINUTE_MS)]);
    pc.look(&sets, NOW);
    let calls = fake.calls.take();
    let proofs: Vec<&Value> = calls.iter().filter(|(path, ..)| path == "lab").map(|(.., body)| &body["proof"]).collect();
    assert_eq!(proofs, [&json!(ids[..50]); 2]);
}

#[test]
fn lab_all_every_training_game_goes_once_the_oldest_first_in_small_calls() {
    let fake = Fake::new();
    for count in [1, 450] {
        let (mut pc, sets) = recognised(&fake);
        let ids: Vec<String> = (0..count).map(|i| format!("{i:036}")).collect();
        pc.training.insert("ana", ids.iter().zip(0..).map(|(id, i)| lab(id, NOW - (9_000 - i) * MINUTE_MS)).collect());
        assert_eq!(pc.look(&sets, NOW), None);
        let calls = fake.calls.take();
        let bodies: Vec<&Value> = calls.iter().filter(|(path, ..)| path == "lab").map(|(.., body)| body).collect();
        assert!(bodies.iter().all(|body| body.to_string().len() < 32 * 1024));
        let sent: Vec<&str> = bodies.iter().flat_map(|body| body["games"].as_array().unwrap()).map(|game| game["id"].as_str().unwrap()).collect();
        assert_eq!((bodies[0]["games"].as_array().unwrap().len(), sent), (0, ids.iter().map(String::as_str).collect()));
        assert_eq!((pc.look(&sets, NOW), fake.trained().len()), (None, 0));
    }
}

#[test]
fn lab_whose_only_the_recognised_accounts_training_goes() {
    let fake = Fake::new();
    let mut pc = linked(&fake);
    pc.training.insert("ana", vec![lab("anas", NOW - 9 * MINUTE_MS)]);
    pc.training.insert("bo", vec![lab("bos", NOW - 9 * MINUTE_MS)]);
    let sets = [set("n", "ana", &["new"], 1), set("b", "bo", &["b1"], 2)];
    pc.look(&sets, NOW);
    assert_eq!(fake.trained().len(), 0, "nobody is recognised");
    fake.knows.replace("new");
    pc.look(&sets, NOW + MINUTE_MS);
    assert_eq!(fake.trained(), ["", "anas"]);
}

#[test]
fn lab_new_one_call_two_minutes_after_the_last_of_many_resets() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    pc.training.insert("ana", vec![lab("first", NOW - 2)]);
    assert_eq!((pc.look(&sets, NOW), fake.trained()), (None, vec!["".to_string(), "first".into()]), "the first ones wait for nothing");
    let start = NOW + 60 * MINUTE_MS;
    for i in 0..25 {
        let end = start + i * 48 * SECOND_MS;
        pc.training.get_mut("ana").unwrap().push(lab(&format!("t{i}"), end));
        assert_eq!((pc.look(&sets, end + 1), fake.trained().len()), (Some(end + 2 * MINUTE_MS), 0), "reset {i}");
    }
    let quiet = start + 24 * 48 * SECOND_MS + 2 * MINUTE_MS;
    assert_eq!(pc.look(&sets, quiet), None);
    let calls = fake.trained();
    assert_eq!((calls.len(), calls[0].split(' ').count()), (1, 25));
    assert_eq!((pc.look(&sets, quiet + 1), fake.trained().len()), (None, 0));
}

#[test]
fn lab_new_nothing_goes_while_an_online_game_is_played() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    pc.training.insert("ana", vec![lab("t1", NOW - 9 * MINUTE_MS)]);
    let mut playing = set("s2", "ana", &["a3"], 0);
    (playing.closed_at, playing.games[0].ended_at) = (None, None);
    let sets = [playing, sets[0].clone()];
    assert_eq!((pc.look(&sets, NOW + 1), fake.trained().len()), (Some(NOW + 15 * MINUTE_MS), 0));
}

#[test]
fn lab_only_a_training_game_is_its_ids_times_characters_and_fuse() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    let end = NOW - 9 * MINUTE_MS;
    pc.training.insert("ana", vec![lab("t1", end)]);
    pc.look(&sets, NOW);
    let game = json!({
        "id": "t1", "series": "online", "startMs": end - MINUTE_MS, "endMs": end, "activeMs": 50_000, "point": "lux", "assist": null,
        "fuse": "2x-assist",
    });
    let calls = fake.calls.take();
    assert_eq!(calls[0], ("lab".into(), Some(KEY.into()), json!({ "proof": ["a1"], "games": [], "gone": [] })));
    assert_eq!(calls[1], ("lab".into(), Some(KEY.into()), json!({ "proof": ["a1"], "games": [game], "gone": [] })));
}

#[test]
fn lab_gone_a_training_game_the_journal_lost_is_taken_back_after_a_minute() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    let all = vec![lab("t1", NOW - 30 * MINUTE_MS), lab("t2", NOW - 20 * MINUTE_MS), lab("t3", NOW - 10 * MINUTE_MS)];
    pc.training.insert("ana", all.clone());
    pc.look(&sets, NOW);
    fake.trained();
    let left = vec![all[1].clone()];
    pc.training.insert("ana", left.clone());
    assert_eq!((pc.look(&sets, NOW), fake.trained().len()), (Some(NOW + MINUTE_MS), 0));
    pc.training.insert("ana", all);
    assert_eq!(pc.look(&sets, NOW + 1), None);
    pc.training.insert("ana", left);
    assert_eq!(pc.look(&sets, NOW + 2), Some(NOW + 2 + MINUTE_MS), "they were back meanwhile");
    assert_eq!((pc.look(&sets, NOW + 2 + MINUTE_MS), fake.trained()), (None, vec!["-t1 -t3".to_string()]));
    assert_eq!((pc.look(&sets, NOW + 10 * MINUTE_MS), fake.trained().len()), (None, 0));
}

#[test]
fn lab_offline_what_was_not_taken_goes_again_whole_and_the_link_stays() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    pc.training.insert("ana", vec![lab("t1", NOW - 30 * MINUTE_MS)]);
    pc.look(&sets, NOW);
    fake.trained();
    pc.training.get_mut("ana").unwrap().extend([lab("t2", NOW - 20 * MINUTE_MS), lab("t3", NOW - 19 * MINUTE_MS)]);
    let mut now = NOW;
    for (online, status) in [(false, 200), (true, 503), (true, 404)] {
        fake.online.set(online);
        fake.status.set(status);
        assert_eq!(pc.look(&sets, now), Some(now + 10 * MINUTE_MS));
        pc.look(&sets, now + SECOND_MS);
        assert_eq!(fake.trained().len(), 1, "one call, whatever wakes it meanwhile");
        now += 10 * MINUTE_MS;
    }
    fake.online.set(true);
    fake.status.set(200);
    assert_eq!(pc.state.sent(Sent::Lab).unwrap().len(), 1);
    assert_eq!((pc.look(&sets, now), fake.trained()), (None, vec![String::new(), "t2 t3".into()]));
    assert_eq!(pc.says(), LinkState::Linked);
    pc.training.get_mut("ana").unwrap().push(lab("t4", NOW));
    fake.status.set(401);
    assert_eq!((pc.look(&sets, now), pc.says()), (None, LinkState::Refused));
}

#[test]
fn lab_gone_nothing_is_taken_back_while_the_journal_is_made_again() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    pc.training.insert("ana", vec![lab("t1", NOW - 9 * MINUTE_MS)]);
    pc.look(&sets, NOW);
    fake.trained();
    for now in [NOW, NOW + 2 * MINUTE_MS] {
        assert_eq!(pc.sending.look(&mut pc.state, &sets, &|_| Ok(None), &|_, _| Ok(None), now, false), Some(now + MINUTE_MS));
        assert_eq!(fake.trained().len(), 0);
    }
    assert_eq!((pc.look(&sets, NOW + 3 * MINUTE_MS), fake.trained().len()), (None, 0), "it was there all along");
}

#[test]
fn lab_relink_an_unlink_in_the_middle_of_a_first_send_ends_it() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    pc.training.insert("ana", (0..450).map(|i| lab(&format!("{i:036}"), NOW - (9_000 - i) * MINUTE_MS)).collect());
    let other = StateDb::open(&pc._dir.path().join("state.db")).unwrap();
    /// Unlinks while the first call with games is under way.
    struct Meanwhile<'a>(&'a Fake, RefCell<StateDb>);
    impl Server for Meanwhile<'_> {
        fn ask(&self, path: &str, key: Option<&str>, body: &Value) -> Result<Reply, SendError> {
            if body["games"].as_array().is_some_and(|games| !games.is_empty()) {
                unlink(&mut self.1.borrow_mut(), None::<&Site>).unwrap();
            }
            self.0.ask(path, key, body)
        }
    }
    let mut sending = Sending::new(Meanwhile(&fake, RefCell::new(other)));
    let games = pc.training["ana"].clone();
    assert_eq!(sending.look(&mut pc.state, &sets, &|_| Ok(Some(games.clone())), &|_, _| Ok(None), NOW, false), None);
    let calls = fake.trained();
    assert_eq!((calls.len(), calls[0].as_str(), calls[1].is_empty()), (2, "", false), "the question and one call");
    assert_eq!(pc.state.sent(Sent::Lab).unwrap().len(), 0);
}

#[test]
fn lab_relink_a_new_link_gets_everything_again() {
    let fake = Fake::new();
    let (mut pc, sets) = recognised(&fake);
    pc.training.insert("ana", vec![lab("t1", NOW - 30 * MINUTE_MS), lab("t2", NOW - 20 * MINUTE_MS)]);
    pc.look(&sets, NOW);
    assert_eq!(fake.trained(), ["", "t1 t2"]);
    unlink(&mut pc.state, None::<&Site>).unwrap();
    assert_eq!((pc.look(&sets, NOW), fake.trained().len()), (None, 0));
    link(&mut pc.state, &&fake, "ZZZZ2345", "s", "PC").unwrap();
    pc.look(&sets, NOW);
    assert_eq!(fake.trained(), ["", "t1 t2"]);
}
