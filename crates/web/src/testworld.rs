//! A stand-in for everything outside: the index, the kept matches and every player's journal in memory, a
//! login that signs with its own name, and a Riot with whatever matches a test gives it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use journal_store::db::{Db, Row, Value};
use journal_store::{Result, StoreError};
use rusqlite::Connection;
use serde_json::json;

use crate::access::{to_base64url, Access};
use crate::host::{Act, Host, PlayerCall, RiotAnswer, RiotKey, SigningKey};
use crate::index::{self, SCHEMA};
use crate::pace::{GateAnswer, GateAsk, KeyKind, Pace, Tries};
use crate::player::Player;
use crate::rso::{Login, Rso};
use crate::site::Doors;
use crate::sample::match_json;

pub const NOW_S: i64 = 1_797_000_000;
pub const PERSONAL_KEY: &str = "personal-key";
pub const PRODUCTION_KEY: &str = "production-key";

struct Woken(AtomicBool);

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Runs `work` to its end.
pub fn block_on<T>(work: impl Future<Output = T>) -> T {
    let woken = Arc::new(Woken(AtomicBool::new(false)));
    let (waker, mut work) = (Waker::from(Arc::clone(&woken)), pin!(work));
    loop {
        match work.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(done) => return done,
            Poll::Pending => assert!(woken.0.swap(false, Ordering::Relaxed), "it waits for something that never comes"),
        }
    }
}

#[derive(Clone)]
pub struct World {
    inner: Rc<Inner>,
    /// The player whose journal this is the outside of.
    of: String,
}

type Meanwhile = Box<dyn FnOnce(&World)>;

/// What Riot's sign-in knows.
#[derive(Default)]
pub struct SignIn {
    /// A code Riot sends back → the token it trades for.
    pub codes: BTreeMap<String, String>,
    /// A token → `accounts/me`'s answer.
    pub tokens: BTreeMap<String, serde_json::Value>,
    pub down: bool,
    pub posted: Vec<Posted>,
}

/// A form posted: the address, the form and the `Authorization`.
pub type Posted = (String, Vec<(String, String)>, Option<String>);

/// What Riot knows.
#[derive(Default)]
pub struct Riot {
    /// Riot ID → exact player id.
    pub accounts: BTreeMap<String, String>,
    /// The same, as the Production key gives them.
    pub production: BTreeMap<String, String>,
    /// Each match's start, who is in it and its JSON.
    pub matches: BTreeMap<String, (i64, Vec<String>, String)>,
    /// Paths that hold this text answer this instead.
    pub instead: Vec<(String, u16)>,
    pub retry_after_s: Option<i64>,
    /// Every path asked for.
    pub asked: Vec<String>,
    /// Runs once, while the next call waits for its answer.
    pub meanwhile: Option<Meanwhile>,
}

impl Riot {
    pub fn asked_for(&self, text: &str) -> usize {
        self.asked.iter().filter(|path| path.contains(text)).count()
    }
}

/// What start.gg knows.
#[derive(Default)]
pub struct StartggSide {
    /// No key: the Worker does not offer it.
    pub no_key: bool,
    /// Profile code → player id.
    pub users: BTreeMap<String, i64>,
    /// Each player's reported sets, newest first: when each was reported, and itself.
    pub sets: BTreeMap<i64, Vec<(i64, serde_json::Value)>>,
    /// The next answers, before it gives its own.
    pub instead: Vec<(u16, String)>,
    /// The variables of every question.
    pub asked: Vec<serde_json::Value>,
    /// Runs once, while the next question waits for its answer.
    pub meanwhile: Option<Meanwhile>,
}

/// A statement on the index that is under way until it is polled again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slow {
    ToRun,
    ToAnswer,
}

/// How kept matches are read.
#[derive(Default)]
pub struct Reads {
    /// Each read waits once, and one of these, longer.
    pub wait: bool,
    pub late: Vec<String>,
    /// The next read of this one fails.
    pub fails: Option<String>,
    pub waiting: usize,
    /// The most that waited at once.
    pub most: usize,
}

/// Pending once.
async fn a_while() {
    let mut waited = false;
    std::future::poll_fn(|context| {
        if std::mem::replace(&mut waited, true) {
            return Poll::Ready(());
        }
        context.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

pub struct Inner {
    pub now_ms: Cell<i64>,
    pub login_down: Cell<bool>,
    pub key_requests: Cell<u32>,
    /// Every call to a player's journal.
    pub calls: RefCell<Vec<PlayerCall>>,
    pub riot: RefCell<Riot>,
    pub startgg: RefCell<StartggSide>,
    /// When the gate let calls to Riot out, and how many.
    pub calls_out: RefCell<Vec<(i64, usize)>>,
    pub kept: RefCell<BTreeMap<String, String>>,
    pub reads: RefCell<Reads>,
    /// Runs once, while a match is being kept.
    pub while_keeping: RefCell<Option<Meanwhile>>,
    /// Runs once, while matches are being dropped.
    pub while_dropping: RefCell<Option<Meanwhile>>,
    /// What the next statements on the index do; none left, and they answer at once.
    pub slow_index: RefCell<Vec<Slow>>,
    pub wipe_fails: Cell<bool>,
    /// The next call to this player's journal fails.
    pub call_fails: RefCell<Option<String>>,
    pub logged: RefCell<Vec<String>>,
    pub sign_in: RefCell<SignIn>,
    pub index: Connection,
    /// What each address asked for.
    tries: RefCell<HashMap<String, Tries>>,
    drawn: Cell<u64>,
    /// Under the names of `GateAsk::door`.
    paces: RefCell<HashMap<&'static str, Pace>>,
    /// `RIOT_KEY_KIND`.
    pub key_kind: Cell<KeyKind>,
    pub riot_key: RefCell<String>,
    pub riot_key_old: RefCell<Option<String>>,
    alarms: RefCell<BTreeMap<String, i64>>,
    journals: RefCell<HashMap<String, Rc<Connection>>>,
    players: RefCell<HashMap<String, Rc<Player<World>>>>,
}

impl std::ops::Deref for World {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.inner
    }
}

impl World {
    pub fn new() -> World {
        let index = Connection::open_in_memory().unwrap();
        index.execute_batch(SCHEMA).unwrap();
        let inner = Inner {
            now_ms: Cell::new(NOW_S * 1000),
            login_down: Cell::default(),
            key_requests: Cell::default(),
            calls: RefCell::default(),
            riot: RefCell::default(),
            startgg: RefCell::default(),
            calls_out: RefCell::default(),
            kept: RefCell::default(),
            reads: RefCell::default(),
            while_keeping: RefCell::default(),
            while_dropping: RefCell::default(),
            slow_index: RefCell::default(),
            wipe_fails: Cell::default(),
            call_fails: RefCell::default(),
            logged: RefCell::default(),
            sign_in: RefCell::default(),
            index,
            tries: RefCell::default(),
            drawn: Cell::default(),
            paces: RefCell::default(),
            key_kind: Cell::new(KeyKind::Personal),
            riot_key: RefCell::new(PERSONAL_KEY.into()),
            riot_key_old: RefCell::default(),
            alarms: RefCell::default(),
            journals: RefCell::default(),
            players: RefCell::default(),
        };
        World { inner: Rc::new(inner), of: String::new() }
    }

    pub fn invited(&self, email: &str, riot_id: &str) {
        self.index.execute("INSERT INTO invites VALUES (?1, ?2)", [email, riot_id]).unwrap();
    }

    pub fn connected(&self, email: &str, player: &str) {
        self.invited(email, "Somebody#LAN");
        let sql = "INSERT INTO players(player, email, puuid, name, tag, connected_at) VALUES (?1, ?2, ?1, 'Somebody', 'LAN', ?3)";
        self.index.execute(sql, rusqlite::params![player, email, self.now_ms.get()]).unwrap();
    }

    /// Someone invited, whom Riot knows as `riot_id` with the exact id `puuid`.
    pub fn riot_knows(&self, email: &str, riot_id: &str, puuid: &str) {
        self.invited(email, riot_id);
        self.riot.borrow_mut().accounts.insert(riot_id.into(), puuid.into());
    }

    /// Riot's sign-in answers `code` with the player `puuid`, named `riot_id`, and the app key knows them too.
    pub fn signs_in(&self, code: &str, riot_id: &str, puuid: &str) {
        let (name, tag) = riot_id.split_once('#').unwrap();
        let token = format!("token-{code}");
        let mut sign_in = self.sign_in.borrow_mut();
        sign_in.codes.insert(code.into(), token.clone());
        sign_in.tokens.insert(token, json!({ "puuid": puuid, "gameName": name, "tagLine": tag }));
        self.riot.borrow_mut().accounts.insert(riot_id.into(), puuid.into());
    }

    /// A match of `players` (four of them, two a side) that starts at `start` and takes 4 min 37 s.
    pub fn plays(&self, id: &str, start: i64, players: [&str; 4]) {
        let json = match_json(id, start, players);
        let players = players.map(String::from).to_vec();
        self.riot.borrow_mut().matches.insert(id.into(), (start, players, json));
    }

    pub fn ask(&self, player: &str, act: Act) -> Result<serde_json::Value> {
        block_on(self.player(PlayerCall { player: player.into(), act }))
    }

    pub fn journal(&self, player: &str) -> Rc<Connection> {
        let mut journals = self.journals.borrow_mut();
        Rc::clone(journals.entry(player.into()).or_insert_with(|| Rc::new(Connection::open_in_memory().unwrap())))
    }

    /// Every object is dropped; what it stored stays.
    pub fn restart(&self) {
        self.players.borrow_mut().clear();
    }

    fn object(&self, player: &str) -> Rc<Player<World>> {
        let db = self.journal(player);
        let mut players = self.players.borrow_mut();
        let host = || World { inner: Rc::clone(&self.inner), of: player.into() };
        Rc::clone(players.entry(player.into()).or_insert_with(|| Rc::new(Player::new(db, host()))))
    }

    /// When a player's journal is to wake up.
    pub fn alarm_of(&self, player: &str) -> Option<i64> {
        self.alarms.borrow().get(player).copied()
    }

    /// The next alarm goes off, at its time. False when there is none.
    pub fn next_alarm(&self) -> bool {
        let due = self.alarms.borrow().iter().min_by_key(|(_, at)| **at).map(|(player, at)| (player.clone(), *at));
        let Some((player, at)) = due else { return false };
        assert!(!player.is_empty());
        self.alarms.borrow_mut().remove(&player);
        self.now_ms.set(self.now_ms.get().max(at));
        block_on(self.object(&player).alarm());
        true
    }

    /// Every table of a player's journal, or the player's own ones beside it.
    pub fn dump(&self, player: &str, own: bool) -> BTreeMap<String, Vec<Row>> {
        let db = self.journal(player);
        let tables = "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name";
        let names: Vec<String> = db.prepare(tables).unwrap().query_map([], |r| r.get(0)).unwrap().map(|n| n.unwrap()).collect();
        let mut dump = BTreeMap::new();
        for name in names.into_iter().filter(|name| name.starts_with("web_") == own) {
            let mut rows = Vec::new();
            let sql = format!("SELECT * FROM {name} ORDER BY 1, 2");
            db.each_row(&sql, &[], &mut |row| {
                rows.push(row);
                Ok(())
            })
            .unwrap();
            dump.insert(name, rows);
        }
        dump
    }

    /// Everything stored anywhere, as text.
    pub fn everything(&self) -> String {
        let players: Vec<String> = self.journals.borrow().keys().cloned().collect();
        let journals: Vec<_> = players.iter().map(|player| (self.dump(player, false), self.dump(player, true))).collect();
        let mut index = Vec::new();
        for table in ["invites", "players", "profiles", "pcs", "pc_codes", "pc_sets", "match_players", "forget_requests", "forgotten"] {
            let mut add = |row| {
                index.push(row);
                Ok(())
            };
            self.index.each_row(&format!("SELECT * FROM {table}"), &[], &mut add).unwrap();
        }
        format!("{journals:?} {index:?} {:?}", self.kept.borrow())
    }

    /// Every alarm goes off until none is left or `until` holds.
    pub fn run_until(&self, until: impl Fn(&World) -> bool) {
        for _ in 0..5_000 {
            if until(self) || !self.next_alarm() {
                return;
            }
        }
        panic!("it never stops");
    }

    /// A note of a player's journal.
    pub fn meta(&self, player: &str, key: &str) -> Option<String> {
        let db = self.journal(player);
        db.query_row("SELECT value FROM web_meta WHERE key = ?1", [key], |r| r.get(0)).ok()
    }

    pub fn set_meta(&self, player: &str, key: &str, value: &str) {
        self.journal(player).execute("INSERT OR REPLACE INTO web_meta VALUES (?1, ?2)", [key, value]).unwrap();
    }

    /// Whose PC this key is.
    pub fn by_key(&self, key: &str) -> Option<index::Linked> {
        let hash = block_on(self.digest(key)).unwrap();
        block_on(index::by_key(self, &hash)).unwrap()
    }

    pub fn random_address(&self) -> Vec<u8> {
        self.random(8)
    }

    pub fn run(&self) {
        self.run_until(|_| false);
    }

    /// Every player's ids in `match_players` of the index, and who holds the match.
    pub fn holders(&self, match_id: &str) -> Vec<(String, bool)> {
        let sql = "SELECT player, holds FROM match_players WHERE match_id = ?1 ORDER BY player";
        let mut statement = self.index.prepare(sql).unwrap();
        let rows = statement.query_map([match_id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(|row| row.unwrap()).collect()
    }

    fn riot_answer(&self, path: &str, key: &str) -> RiotAnswer {
        let riot = self.riot.borrow();
        let accounts = if key == PRODUCTION_KEY { &riot.production } else { &riot.accounts };
        let answer = |status, body: String| RiotAnswer { status, retry_after_s: riot.retry_after_s, body };
        if let Some((_, status)) = riot.instead.iter().find(|(text, _)| path.contains(text)) {
            return answer(*status, "{}".into());
        }
        let account = |riot_id: &str, puuid: &str| {
            let (name, tag) = riot_id.split_once('#').unwrap();
            answer(200, json!({ "puuid": puuid, "gameName": name, "tagLine": tag }).to_string())
        };
        let nothing = answer(404, "{}".into());
        let parts: Vec<&str> = path.split('?').next().unwrap_or_default().split('/').skip(1).collect();
        match parts[..] {
            ["riot", "account", "v1", "accounts", "by-riot-id", name, tag] => {
                let riot_id = format!("{name}#{tag}");
                accounts.get(&riot_id).map_or(nothing, |puuid| account(&riot_id, puuid))
            }
            ["riot", "account", "v1", "accounts", "by-puuid", puuid] => {
                accounts.iter().find(|(_, known)| *known == puuid).map_or(nothing, |(riot_id, puuid)| account(riot_id, puuid))
            }
            ["2xko", "match", "v1", "matches", "by-puuid", puuid, "ids"] => {
                let query = |key: &str| path.split(['?', '&']).find_map(|p| p.strip_prefix(key)?.strip_prefix('='));
                let number = |key: &str| query(key).and_then(|n| n.parse::<i64>().ok()).unwrap_or(0);
                let mut mine: Vec<_> = riot.matches.iter().filter(|(_, (_, players, _))| players.iter().any(|p| p == puuid)).collect();
                mine.sort_by_key(|(_, (start, ..))| std::cmp::Reverse(*start));
                let ids = mine.into_iter().take(1_000).filter(|(_, (start, ..))| start / 1000 >= number("startTime"));
                let page: Vec<_> = ids.map(|(id, _)| id).skip(number("start") as usize).take(number("count") as usize).collect();
                answer(200, json!(page).to_string())
            }
            ["2xko", "match", "v1", "matches", id] => {
                riot.matches.get(id).map_or(nothing, |(_, _, json)| answer(200, json.clone()))
            }
            _ => panic!("Riot has no {path}"),
        }
    }
}

impl Host for World {
    fn now_ms(&self) -> i64 {
        self.now_ms.get()
    }

    async fn signing_keys(&self) -> Result<Vec<SigningKey>> {
        self.key_requests.set(self.key_requests.get() + 1);
        if self.login_down.get() {
            return Err(StoreError::Other("no answer".into()));
        }
        Ok(vec![SigningKey { kid: "key-1".into(), n: "n".into(), e: "e".into() }])
    }

    async fn rs256(&self, key: &SigningKey, _signed: &[u8], signature: &[u8]) -> Result<bool> {
        Ok(signature == key.kid.as_bytes())
    }

    async fn index(&self, sql: &str, params: Vec<Value>) -> Result<Vec<Row>> {
        let slow = self.slow_index.borrow_mut().pop();
        if slow == Some(Slow::ToRun) {
            a_while().await;
        }
        let mut rows = Vec::new();
        self.index.each_row(sql, &params, &mut |row| {
            rows.push(row);
            Ok(())
        })?;
        if slow == Some(Slow::ToAnswer) {
            a_while().await;
        }
        Ok(rows)
    }

    async fn player(&self, call: PlayerCall) -> Result<serde_json::Value> {
        self.calls.borrow_mut().push(call.clone());
        if self.call_fails.borrow_mut().take_if(|player| *player == call.player).is_some() {
            return Err(StoreError::Other("the journal did not answer".into()));
        }
        // One journal calls another: a future that could hold itself has to be boxed.
        Box::pin(self.object(&call.player).call(&call)).await
    }

    fn log(&self, line: &str) {
        self.logged.borrow_mut().push(line.to_string());
    }

    async fn gate(&self, ask: GateAsk) -> Result<GateAnswer> {
        let now = self.now_ms.get();
        let answer = self.paces.borrow_mut().entry(ask.door()).or_default().ask(now, self.key_kind.get(), &ask);
        if !matches!(ask, GateAsk::Startgg { .. }) {
            self.calls_out.borrow_mut().push((now, answer.granted));
        }
        Ok(answer)
    }

    fn riot_key(&self, which: RiotKey) -> Option<String> {
        match which {
            RiotKey::Current => Some(self.riot_key.borrow().clone()),
            RiotKey::Old => self.riot_key_old.borrow().clone(),
        }
    }

    async fn riot(&self, path: &str, key: RiotKey) -> Result<RiotAnswer> {
        let key = self.riot_key(key).ok_or_else(|| StoreError::Other("that Riot key is not set".into()))?;
        self.riot.borrow_mut().asked.push(path.to_string());
        let meanwhile = self.riot.borrow_mut().meanwhile.take();
        if let Some(meanwhile) = meanwhile {
            meanwhile(self);
        }
        Ok(self.riot_answer(path, &key))
    }

    async fn post_form(&self, url: &str, form: &[(&str, &str)], authorization: Option<&str>) -> Result<(u16, String)> {
        let mut sign_in = self.sign_in.borrow_mut();
        let form: Vec<(String, String)> = form.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let code = form.iter().find(|(k, _)| k == "code").map(|(_, v)| v.clone()).unwrap_or_default();
        sign_in.posted.push((url.into(), form, authorization.map(str::to_string)));
        if sign_in.down {
            return Err(StoreError::Other("no answer".into()));
        }
        assert_eq!(url, crate::rso::TOKEN);
        Ok(match sign_in.codes.get(&code) {
            Some(token) => (200, json!({ "access_token": token, "token_type": "Bearer" }).to_string()),
            None => (400, json!({ "error": "invalid_grant" }).to_string()),
        })
    }

    async fn get_bearer(&self, url: &str, token: &str) -> Result<(u16, String)> {
        let sign_in = self.sign_in.borrow();
        if sign_in.down {
            return Err(StoreError::Other("no answer".into()));
        }
        assert_eq!(url, crate::rso::ME);
        Ok(sign_in.tokens.get(token).map_or((401, "{}".into()), |account| (200, account.to_string())))
    }

    async fn hmac(&self, key: &[u8], text: &[u8]) -> Result<Vec<u8>> {
        let mut hash = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&(key, text), &mut hash);
        Ok(std::hash::Hasher::finish(&hash).to_be_bytes().to_vec())
    }

    fn has_startgg(&self) -> bool {
        !self.startgg.borrow().no_key
    }

    async fn startgg(&self, query: &str, variables: serde_json::Value) -> Result<(u16, String)> {
        self.startgg.borrow_mut().asked.push(variables.clone());
        let meanwhile = self.startgg.borrow_mut().meanwhile.take();
        if let Some(meanwhile) = meanwhile {
            meanwhile(self);
        }
        let mut side = self.startgg.borrow_mut();
        if !side.instead.is_empty() {
            return Ok(side.instead.remove(0));
        }
        if query.contains("user(") {
            let code = variables["slug"].as_str().unwrap().strip_prefix("user/").unwrap();
            let user = side.users.get(code).map(|id| json!({ "player": { "id": id } }));
            return Ok((200, json!({ "data": { "user": user } }).to_string()));
        }
        let number = |key: &str| variables[key].as_i64().unwrap();
        let sets = side.sets.get(&number("player")).cloned().unwrap_or_default();
        let sets: Vec<_> = sets.into_iter().filter(|(at, _)| *at > number("since")).map(|(_, set)| set).collect();
        let nodes: Vec<_> = sets.iter().skip(12 * (number("page") as usize - 1)).take(12).collect();
        let page = json!({ "pageInfo": { "totalPages": sets.len().div_ceil(12) }, "nodes": nodes });
        Ok((200, json!({ "data": { "player": { "sets": page } } }).to_string()))
    }

    async fn kept_match(&self, id: &str) -> Result<Option<String>> {
        if self.reads.borrow().wait {
            {
                let reads = &mut *self.reads.borrow_mut();
                reads.waiting += 1;
                reads.most = reads.most.max(reads.waiting);
            }
            let times = if self.reads.borrow().late.iter().any(|late| late == id) { 9 } else { 1 };
            for _ in 0..times {
                a_while().await;
            }
            self.reads.borrow_mut().waiting -= 1;
        }
        if self.reads.borrow_mut().fails.take_if(|fails| fails == id).is_some() {
            return Err(StoreError::Other("the read failed".into()));
        }
        Ok(self.kept.borrow().get(id).cloned())
    }

    async fn keep_match(&self, id: &str, json: &str) -> Result<()> {
        let meanwhile = self.while_keeping.borrow_mut().take();
        if let Some(meanwhile) = meanwhile {
            meanwhile(self);
        }
        self.kept.borrow_mut().insert(id.into(), json.into());
        Ok(())
    }

    async fn drop_matches(&self, ids: &[String]) -> Result<()> {
        let meanwhile = self.while_dropping.borrow_mut().take();
        if let Some(meanwhile) = meanwhile {
            meanwhile(self);
        }
        self.kept.borrow_mut().retain(|id, _| !ids.contains(id));
        Ok(())
    }

    async fn drop_every_match(&self) -> Result<()> {
        self.kept.borrow_mut().clear();
        Ok(())
    }

    fn random(&self, n: usize) -> Vec<u8> {
        let byte = |_| {
            self.drawn.set(self.drawn.get() + 1);
            let mut hash = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&self.drawn.get(), &mut hash);
            std::hash::Hasher::finish(&hash) as u8
        };
        (0..n).map(byte).collect()
    }

    async fn few(&self, what: &str, address: &str, most: usize) -> Result<Option<i64>> {
        Ok(self.tries.borrow_mut().entry(format!("{what} {address}")).or_default().ask(self.now_ms.get(), most))
    }

    async fn digest(&self, text: &str) -> Result<String> {
        let mut hash = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(text, &mut hash);
        Ok(format!("{:064x}", std::hash::Hasher::finish(&hash)).chars().rev().collect())
    }

    async fn wipe(&self) -> Result<()> {
        if self.wipe_fails.get() {
            return Err(StoreError::Other("it would not".into()));
        }
        let db = self.journal(&self.of);
        let tables = "SELECT name FROM sqlite_master WHERE type = 'table'";
        let names: Vec<String> = db.prepare(tables).unwrap().query_map([], |r| r.get(0)).unwrap().map(|n| n.unwrap()).collect();
        for name in names {
            db.execute_batch(&format!("DROP TABLE {name}")).unwrap();
        }
        self.alarms.borrow_mut().remove(&self.of);
        Ok(())
    }

    async fn wake(&self, at_ms: i64) -> Result<()> {
        let mut alarms = self.alarms.borrow_mut();
        let at = alarms.entry(self.of.clone()).or_insert(at_ms);
        *at = at_ms.min(*at);
        Ok(())
    }
}

pub fn doors() -> Doors {
    Doors { login: Ok(Login::Access), access: login(), rso: Rso::default() }
}

/// Riot sign-in, set up.
pub fn riot_doors() -> Doors {
    let set = |text: &str| Some(text.to_string());
    let rso = Rso { client_id: set("client-1"), secret: set("secret-1"), assertion: None, session_key: set("session-key-1") };
    Doors { login: Ok(Login::Riot), access: login(), rso }
}

pub fn login() -> Access {
    Access { team: "https://team.example".into(), audience: "this-app".into() }
}

/// A good token but for what `changed` says.
pub fn token(changed: serde_json::Value) -> String {
    token_by("key-1", "RS256", changed)
}

pub fn token_by(kid: &str, alg: &str, changed: serde_json::Value) -> String {
    let mut claims = json!({ "iss": login().team, "aud": ["this-app"], "email": "ana@example.com", "exp": NOW_S + 600, "nbf": NOW_S - 10 });
    claims.as_object_mut().unwrap().extend(changed.as_object().unwrap().clone());
    let header = json!({ "alg": alg, "kid": kid });
    let encoded = |text: &str| to_base64url(text.as_bytes());
    format!("{}.{}.{}", encoded(&header.to_string()), encoded(&claims.to_string()), encoded(kid))
}
