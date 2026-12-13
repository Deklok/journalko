//! The player's bracket sets, from start.gg through journalko.com, which has the key.
//!
//! `journal_store::marks` says what to ask and when, and decides. This asks, and keeps the marks in `state.db`. Only the
//! watcher writes the journal: it is told when the marks are others, and puts them there.
//!
//! A linked app and its web account have one connection: what is done here is told there, and then what holds there is taken.
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use journal_core::tourney::{profile_code, BracketSet, A_DAY_S, LAST_PAGE, NOT_A_PROFILE};
use journal_sources::server::Reply;
use journal_store::db::{Db, OptionalExtension};
use journal_store::feed::has_tourneys;
use journal_store::journal::{Journal, TourneyRow};
use journal_store::marks::{self, Homeless, Marks, Over, Place, Sets, Shown, Step, UNCLOSED_MS};
use journal_store::paths::DataDir;
use journal_store::state::StateDb;
use journal_store::views::Reader;
use journal_store::StoreError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::applog;
use crate::link::{open_state, playing_until, KnownLink, Server, MINUTE_MS, SECOND_MS};
use crate::runtime::{Clock, SystemClock};
use crate::watcher::store_error_text;

const HOUR_MS: i64 = 60 * MINUTE_MS;
/// The longest sleep: a PC that was asleep does not count that time.
const LONGEST_MS: i64 = 10 * MINUTE_MS;

/// The sets as they were compared last, so that what changed while the app was closed is found.
const SEEN: &str = "startgg_seen";

/// The link, as `state.db` had it, whose web account has the same connection since a first contact.
pub(crate) const SHARED_WITH: &str = "startgg_shared_with";
/// `Untold`.
const UNTOLD: &str = "startgg_untold";

/// What the window shows of start.gg.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartggInfo {
    /// This copy has somewhere to ask.
    pub can_connect: bool,
    /// `None`: not connected.
    pub startgg: Option<Shown>,
    /// The web account has the same connection.
    pub shared: bool,
}

/// What `Marks` needs, on this PC.
struct Here<'a> {
    state: &'a StateDb,
    /// `None` where no set is read.
    journal: Option<Rc<dyn Db>>,
    now: i64,
    /// The journal to put the marks in, for the watcher.
    writes: Option<RefCell<&'a mut Journal>>,
    /// The marks are others now, or may be.
    moved: Cell<bool>,
}

impl Here<'_> {
    fn new(state: &StateDb, journal: Option<Rc<dyn Db>>, now: i64) -> Here<'_> {
        Here { state, journal, now, writes: None, moved: Cell::new(false) }
    }
}

impl Place for Here<'_> {
    fn now_ms(&self) -> i64 {
        self.now
    }

    fn db(&self) -> &dyn Db {
        self.state.db()
    }

    fn note(&self, key: &str) -> journal_store::Result<Option<String>> {
        self.state.setting(key)
    }

    fn set_note(&self, key: &str, value: &str) -> journal_store::Result<()> {
        self.state.set_setting(key, value)
    }

    fn unset_note(&self, key: &str) -> journal_store::Result<()> {
        self.state.unset_setting(key)
    }

    fn over_since(&self, from: i64) -> journal_store::Result<Vec<Over>> {
        let journal = self.journal.as_ref().ok_or_else(|| StoreError::Other("no journal to look in".into()))?;
        // The PC asks nobody for names: it has them from the replays.
        let names = "(SELECT lower(puuid) AS player, name, 0 AS asked_at FROM names)";
        marks::over_since(&**journal, names, from, self.now - UNCLOSED_MS)
    }

    /// Anyone but the watcher leaves it to the watcher, which finds the homeless.
    fn put(&self, marks: &[TourneyRow]) -> journal_store::Result<Vec<Homeless>> {
        let Some(journal) = &self.writes else {
            self.moved.set(true);
            return Ok(Vec::new());
        };
        let mut journal = journal.borrow_mut();
        if has_tourneys(&journal, marks)? {
            return Ok(Vec::new());
        }
        self.moved.set(true);
        marks::put_in(&mut journal, marks)
    }
}

/// Changes the marks, whole or not at all. The second part: whether the watcher has to put them in the journal again.
fn change<T>(
    state: &StateDb,
    journal: Option<Rc<dyn Db>>,
    now: i64,
    work: impl FnOnce(&Marks<Here>) -> journal_store::Result<T>,
) -> Result<(T, bool), String> {
    let here = Here::new(state, journal, now);
    let done = state.alone(|| work(&Marks(&here))).map_err(|e| store_error_text(&e))?;
    Ok((done, here.moved.get()))
}

impl StartggInfo {
    pub(crate) fn nothing_connected(&self) -> bool {
        self.startgg.as_ref().is_none_or(|shown| shown.unknown)
    }
}

pub(crate) fn info(data: &DataDir, can_connect: bool) -> StartggInfo {
    let shown = |state: StateDb| {
        let here = Here::new(&state, None, SystemClock.now().0);
        let read = || Ok((Marks(&here).shown()?, KnownLink::of(&state)?.is_some_and(|link| has_same(&state, &here, &link).unwrap_or(false))));
        read().map_err(|e: StoreError| store_error_text(&e))
    };
    let (startgg, shared) = open_state(data).and_then(|state| state.map_or(Ok((None, false)), shown)).unwrap_or_else(|e| {
        applog::warn(&format!("start.gg: not read: {e}"));
        (None, false)
    });
    StartggInfo { can_connect, startgg, shared }
}

/// Puts the marks of `state` in `journal`. Answers whether it wrote there.
pub(crate) fn put_in(state: &StateDb, journal: &mut Journal, now: i64) -> journal_store::Result<bool> {
    let here = Here { writes: Some(RefCell::new(journal)), ..Here::new(state, None, now) };
    state.alone(|| Marks(&here).put_back())?;
    Ok(here.moved.get())
}

// --- what is asked of the site --------------------------------------------------------------------------

/// Why there is no answer.
enum Said {
    /// Too many questions: how long to wait.
    Busy(i64),
    Down(String),
}

fn ask(server: &impl Server, body: &Value) -> Result<Reply, Said> {
    let reply = server.ask("startgg", None, body).map_err(|e| Said::Down(format!("{e:?}")))?;
    match reply.status {
        200 => Ok(reply),
        // A site without this route answers 404 too.
        404 if reply.body["error"] == NOT_A_PROFILE => Ok(reply),
        429 => Err(Said::Busy(busy_ms(&reply))),
        status => Err(Said::Down(format!("the site said {status}"))),
    }
}

fn busy_ms(reply: &Reply) -> i64 {
    reply.body["wait"].as_i64().unwrap_or(60).clamp(1, HOUR_MS / SECOND_MS) * SECOND_MS
}

fn no_answer() -> Said {
    Said::Down("an answer that is none".into())
}

/// The player of a profile; `None`: start.gg knows no such profile.
fn player_of(server: &impl Server, code: &str) -> Result<Option<i64>, Said> {
    let reply = ask(server, &json!({ "profile": code }))?;
    match reply.body["player"].as_i64() {
        Some(player) => Ok(Some(player)),
        None if reply.status == 404 => Ok(None),
        None => Err(no_answer()),
    }
}

/// One page of `player`'s bracket sets reported since the day `since_s` is in, and how many pages there are.
fn sets_since(server: &impl Server, player: i64, since_s: i64, page: i64) -> Result<(Vec<BracketSet>, i64), Said> {
    #[derive(Deserialize)]
    struct Page {
        sets: Vec<BracketSet>,
        pages: i64,
    }
    let day = (since_s - since_s.rem_euclid(A_DAY_S)).max(A_DAY_S);
    let reply = ask(server, &json!({ "player": player, "since": day, "page": page }))?;
    let page: Page = serde_json::from_value(reply.body).map_err(|_| no_answer())?;
    Ok((page.sets, page.pages.min(LAST_PAGE)))
}

// --- one connection with the web account ----------------------------------------------------------------

/// What was done here and the site was not told yet. Each change has a number, so that one made while the site answers
/// is not taken for told.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Untold {
    last: i64,
    /// Connected, or disconnected.
    profile: Option<i64>,
    /// Bracket sets: whether each was removed, or that was undone.
    sets: BTreeMap<i64, (i64, bool)>,
}

impl Untold {
    fn read(state: &StateDb) -> journal_store::Result<Untold> {
        Ok(state.setting(UNTOLD)?.map(|json| serde_json::from_str(&json)).transpose()?.unwrap_or_default())
    }

    fn write(&self, state: &StateDb) -> journal_store::Result<()> {
        if self.is_empty() { state.unset_setting(UNTOLD) } else { state.set_setting(UNTOLD, &serde_json::to_string(self)?) }
    }

    fn is_empty(&self) -> bool {
        self.profile.is_none() && self.sets.is_empty()
    }

    fn told(&mut self, until: i64) {
        self.profile = self.profile.filter(|n| *n > until);
        self.sets.retain(|_, (n, _)| *n > until);
    }

    fn numbers(&self, removed: bool) -> impl Iterator<Item = i64> + '_ {
        self.sets.iter().filter(move |(_, (_, is))| *is == removed).map(|(bracket_set, _)| *bracket_set)
    }

    /// The first contact with a web account tells everything, so nothing is noted before there is one.
    fn note(state: &StateDb, what: impl FnOnce(&mut Untold, i64)) -> journal_store::Result<()> {
        if state.link()?.is_none() {
            return Ok(());
        }
        let mut untold = Untold::read(state)?;
        untold.last += 1;
        let number = untold.last;
        what(&mut untold, number);
        untold.write(state)
    }

    /// Another profile, or none: what was said of the sets of the one before is nothing to it.
    fn note_profile(state: &StateDb) -> journal_store::Result<()> {
        Untold::note(state, |untold, number| (untold.profile, untold.sets) = (Some(number), BTreeMap::new()))
    }
}

fn is_shared(state: &StateDb, link: &KnownLink) -> journal_store::Result<bool> {
    Ok(state.setting(SHARED_WITH)?.is_some_and(|with| link.was(&with)))
}

/// Whether the web account has the connection there is here.
fn has_same(state: &StateDb, here: &Here, link: &KnownLink) -> journal_store::Result<bool> {
    Ok(is_shared(state, link)? && Untold::read(state)?.is_empty() && !Marks(here).waiting()?)
}

/// What the site is told next.
struct Contact {
    link: KnownLink,
    body: Value,
    /// The number of the last change it tells.
    until: i64,
    /// The site has not heard of it, also if nobody asked for this contact.
    urgent: bool,
}

/// `None` without a web account that is sure to be this player's, and while whose profile it is, is still asked for.
fn contact(state: &StateDb, marks: &Marks<Here>) -> journal_store::Result<Option<Contact>> {
    let Some(link) = KnownLink::of(state)? else { return Ok(None) };
    if marks.waiting()? {
        return Ok(None);
    }
    let (first, untold) = (!is_shared(state, &link)?, Untold::read(state)?);
    let removed = if first { marks.removed()? } else { untold.numbers(true).collect() };
    let mut body = json!({ "first": first, "removed": removed, "undone": untold.numbers(false).collect::<Vec<_>>() });
    if first || untold.profile.is_some() {
        body["mine"] = marks.profile()?.map_or(Value::Null, |(user, player)| json!({ "user": user, "player": player }));
    }
    Ok(Some(Contact { link, body, until: untold.last, urgent: first || !untold.is_empty() }))
}

/// What holds on the site.
#[derive(Deserialize)]
struct Holds {
    /// Not `Option` alone: an answer without it would read as a Disconnect.
    #[serde(deserialize_with = "Option::deserialize")]
    startgg: Option<Profile>,
    removed: Vec<i64>,
}

#[derive(Deserialize)]
struct Profile {
    user: String,
    player: i64,
}

/// Takes what holds on the site, unless something was done here since it was told. False: there is more to tell.
fn take(marks: &Marks<Here>, told: &Contact, holds: &Holds) -> journal_store::Result<bool> {
    let state = marks.0.state;
    if KnownLink::of(state)?.is_none_or(|link| !link.was(&told.link.text)) {
        return Ok(true);
    }
    state.set_setting(SHARED_WITH, &told.link.text)?;
    let mut untold = Untold::read(state)?;
    untold.told(told.until);
    untold.write(state)?;
    if !untold.is_empty() || marks.waiting()? {
        return Ok(false);
    }
    let here = marks.profile()?;
    match &holds.startgg {
        Some(there) if here.as_ref().map(|(_, player)| *player) != Some(there.player) => marks.connect(&there.user, there.player)?,
        None if here.is_some() => marks.leave()?,
        _ => {}
    }
    let undone: Vec<i64> = marks.removed()?.into_iter().filter(|id| !holds.removed.contains(id)).collect();
    if holds.startgg.is_some() { marks.remove_and_undo(&holds.removed, &undone) } else { Ok(()) }.map(|()| true)
}

// --- what the player does -------------------------------------------------------------------------------

/// Connects the profile `link` leads to, also when nobody can say now whose it is. `NOT_A_PROFILE` is the one error the window
/// words. Like the next two, answers whether the watcher has to put the marks in the journal again.
/// `newest`: whether the player has connected no other and disconnected nothing since.
pub(crate) fn connect(data: &DataDir, server: &impl Server, link: &str, newest: impl Fn() -> bool) -> Result<bool, String> {
    let code = profile_code(link).ok_or(NOT_A_PROFILE)?;
    let said = player_of(server, &code);
    if let Ok(None) = said {
        return Err(NOT_A_PROFILE.into());
    }
    let (wait_ms, trouble) = match &said {
        Err(Said::Busy(ms)) => (*ms, false),
        _ => (HOUR_MS, true),
    };
    if let Err(Said::Down(why)) = &said {
        applog::warn(&format!("start.gg: {why}"));
    }
    let state = StateDb::open(&data.state_db()).map_err(|e| store_error_text(&e))?;
    let connected = change(&state, None, SystemClock.now().0, |marks| match said {
        _ if !newest() => Ok(()),
        Ok(Some(player)) => {
            marks.connect(&code, player)?;
            Untold::note_profile(&state)
        }
        _ => {
            marks.connect_later(&code)?;
            marks.put_off(wait_ms, trouble).map(drop)
        }
    });
    Ok(connected?.1)
}

pub(crate) fn leave(data: &DataDir) -> Result<bool, String> {
    let Some(state) = open_state(data)? else { return Ok(false) };
    let work = |marks: &Marks<Here>| marks.leave().and_then(|()| Untold::note_profile(&state));
    Ok(change(&state, None, SystemClock.now().0, work)?.1)
}

/// Takes this bracket set off whatever set it was, for good, or with `undo` lets it be one again.
pub(crate) fn mark(data: &DataDir, bracket_set: i64, undo: bool) -> Result<bool, String> {
    let Some(state) = open_state(data)? else { return Ok(false) };
    let work = |marks: &Marks<Here>| {
        if undo { marks.undo(bracket_set) } else { marks.remove(bracket_set) }?;
        Untold::note(&state, |untold, number| {
            untold.sets.insert(bracket_set, (number, !undo));
        })
    };
    Ok(change(&state, None, SystemClock.now().0, work)?.1)
}

// --- the thread that looks ------------------------------------------------------------------------------

struct Looking<S, M> {
    data: DataDir,
    server: S,
    /// The watcher has to put the marks in the journal again.
    on_marks: M,
    /// The failure logged last, so an evening without internet is one line.
    failed: Option<String>,
    /// The web account is to be asked what holds there, also with nothing to tell it.
    ask_account: bool,
    /// Not before this, unless the player asks.
    ask_account_at: i64,
    /// Nor before this: the site said how long to wait.
    account_busy_until: i64,
}

impl<S: Server, M: Fn()> Looking<S, M> {
    fn new(data: DataDir, server: S, on_marks: M) -> Looking<S, M> {
        Looking { data, server, on_marks, failed: None, ask_account: true, ask_account_at: 0, account_busy_until: 0 }
    }

    /// Shares the connection with the web account, notes which sets changed, and looks if it is time to. `asked`: as
    /// `Wake::Asked`. Answers when to come back, if not only at the next change.
    fn turn(&mut self, now: i64, asked: bool) -> Result<Option<i64>, String> {
        if asked {
            (self.ask_account, self.ask_account_at) = (true, 0);
        }
        let Some(state) = open_state(&self.data)? else { return Ok(None) };
        let here = Here::new(&state, None, now);
        let marks = Marks(&here);
        let waits = || marks.connected().and_then(|is| Ok(is || marks.next_look()?.is_some())).map_err(|e| store_error_text(&e));
        if waits()? || self.contact(&state, now)?.is_some() {
            let Some(journal) = self.journal()? else { return Ok(Some(now + MINUTE_MS)) };
            let playing = newest_played_until(&*journal, now).map_err(|e| store_error_text(&e))?;
            if playing.is_some() {
                return Ok(playing);
            }
        }
        let next_contact = self.share(&state, now)?;
        if !waits()? {
            let forgotten = state.setting(SEEN).and_then(|seen| if seen.is_some() { state.unset_setting(SEEN) } else { Ok(()) });
            return forgotten.map(|()| next_contact).map_err(|e| store_error_text(&e));
        }
        let Some(journal) = self.journal()? else { return Ok(Some(now + MINUTE_MS)) };
        let open_until = self.compare(&state, journal, now)?;
        let next = self.look(&state, now)?;
        // A profile can have got its player in the look.
        let next_contact = self.share(&state, now)?;
        Ok(next.into_iter().chain(open_until).chain(next_contact).min())
    }

    /// What the web account is to be told or asked now, if anything.
    fn contact(&self, state: &StateDb, now: i64) -> Result<Option<Contact>, String> {
        let contact = contact(state, &Marks(&Here::new(state, None, now))).map_err(|e| store_error_text(&e))?;
        Ok(contact.filter(|contact| contact.urgent || self.ask_account))
    }

    /// Tells the web account what was done here, and takes what holds there. Answers when to go on with that.
    fn share(&mut self, state: &StateDb, now: i64) -> Result<Option<i64>, String> {
        let Some(contact) = self.contact(state, now)? else { return Ok(None) };
        let not_before = self.ask_account_at.max(self.account_busy_until);
        if now < not_before {
            return Ok(Some(not_before));
        }
        let Some(key) = contact.link.key() else { return Ok(None) };
        let why = match self.server.ask("startgg", Some(&key), &contact.body) {
            Ok(Reply { status: 200, body }) => match Holds::deserialize(body) {
                Ok(holds) => {
                    let whole = self.change(state, None, now, |marks| take(marks, &contact, &holds))?;
                    self.ask_account = !whole;
                    return Ok((!whole).then_some(now));
                }
                Err(_) => "an answer that is none".into(),
            },
            Ok(reply) if reply.status == 429 => {
                self.account_busy_until = now + busy_ms(&reply);
                return Ok(Some(self.account_busy_until));
            }
            Ok(reply) if reply.status == 401 => return contact.link.refuse(&self.data).map(|()| None),
            Ok(reply) => format!("the site said {}", reply.status),
            Err(e) => format!("{e:?}"),
        };
        self.ask_account_at = now + LONGEST_MS;
        self.log_once(Some(format!("the account: {why}")));
        Ok(Some(self.ask_account_at))
    }

    fn log_once(&mut self, why: Option<String>) {
        if why.is_some() && self.failed != why {
            applog::warn(&format!("start.gg: {}", why.as_deref().unwrap_or_default()));
            self.failed = why;
        }
    }

    /// Read anew each time: while it is open a rebuild can't replace it. `None` while one does.
    fn journal(&self) -> Result<Option<Rc<dyn Db>>, String> {
        Reader::open_whole(&self.data.journal_db()).map_err(|e| store_error_text(&e))
    }

    fn change<T>(
        &self,
        state: &StateDb,
        journal: Option<Rc<dyn Db>>,
        now: i64,
        work: impl FnOnce(&Marks<Here>) -> journal_store::Result<T>,
    ) -> Result<T, String> {
        let (done, moved) = change(state, journal, now, work)?;
        if moved {
            (self.on_marks)();
        }
        Ok(done)
    }

    /// Compares the sets with how they were the last time. Answers when one that is still open will count as over.
    fn compare(&self, state: &StateDb, journal: Rc<dyn Db>, now: i64) -> Result<Option<i64>, String> {
        let read = || Ok::<_, StoreError>((marks::seen(&*journal, now - UNCLOSED_MS)?, marks::marked(&*journal)?));
        let (sets, marked) = read().map_err(|e| store_error_text(&e))?;
        self.change(state, None, now, |marks| {
            let before = marks.0.note(SEEN)?.map(|json| serde_json::from_str::<Sets>(&json)).transpose()?;
            if before.as_ref() == Some(&sets) {
                return Ok(());
            }
            // The first time, whatever is there is what connecting looks for.
            if let Some(before) = before {
                marks.sets_changed(&before, &sets, &marked)?;
            }
            marks.0.set_note(SEEN, &serde_json::to_string(&sets)?)
        })?;
        Ok(sets.values().filter(|set| !set.over).map(|set| set.end + UNCLOSED_MS).min())
    }

    fn look(&mut self, state: &StateDb, now: i64) -> Result<Option<i64>, String> {
        loop {
            let Some(journal) = self.journal()? else { return Ok(Some(now + MINUTE_MS)) };
            let step = self.change(state, Some(journal), now, |marks| marks.step())?;
            let said = match step {
                Step::Wait(at) => return Ok(at),
                Step::Profile { code } => match player_of(&self.server, &code) {
                    Ok(player) => {
                        self.change(state, None, now, |marks| {
                            let wanted = marks.waits_for(&code)?;
                            marks.took_profile(&code, player)?;
                            if wanted && player.is_some() { Untold::note_profile(state) } else { Ok(()) }
                        })?;
                        Ok(())
                    }
                    Err(said) => Err(said),
                },
                Step::Page { began, player, since_s, page } => match sets_since(&self.server, player, since_s, page) {
                    Ok((sets, pages)) => {
                        self.change(state, None, now, |marks| marks.took_page(began, sets, pages))?;
                        Ok(())
                    }
                    Err(said) => Err(said),
                },
                // The names are from the replays: there is nobody to ask.
                Step::Names { began, .. } => {
                    let Some(journal) = self.journal()? else { return Ok(Some(now + MINUTE_MS)) };
                    self.change(state, Some(journal), now, |marks| marks.decide(began))?;
                    Ok(())
                }
            };
            let (wait_ms, why) = match said {
                Ok(()) => {
                    self.failed = None;
                    continue;
                }
                Err(Said::Busy(ms)) => (ms, None),
                Err(Said::Down(why)) => (HOUR_MS, Some(why)),
            };
            self.change(state, None, now, |marks| marks.put_off(wait_ms, why.is_some()))?;
            self.log_once(why);
        }
    }
}

/// `playing_until` of the game played last, whatever the account.
fn newest_played_until(journal: &dyn Db, now: i64) -> journal_store::Result<Option<i64>> {
    let sql = "SELECT g.started_at, g.ended_at IS NOT NULL OR s.closed_at IS NOT NULL \
               FROM games g JOIN sets s ON s.series_id = g.series_id ORDER BY g.started_at DESC LIMIT 1";
    Ok(journal.query_row(sql, [], |r| Ok(playing_until(r.get(0)?, r.get(1)?, now))).optional()?.flatten())
}

/// Wakes the thread that looks.
pub(crate) struct StartggHandle(mpsc::Sender<Wake>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wake {
    /// The journal changed. While a game is played it does so many times a minute.
    Changed,
    /// The player did something or opened About, or a set was sent to the web account.
    Asked,
}

impl StartggHandle {
    pub(crate) fn poke(&self, why: Wake) {
        // Nobody listens only when the thread did not start, which was logged.
        let _ = self.0.send(why);
    }
}

/// Looks on a thread of its own. `on_marks`: as in `Looking`. `on_change`: the window has something new to say.
pub(crate) fn spawn(
    data: DataDir,
    server: impl Server + Send + 'static,
    on_marks: impl Fn() + Send + 'static,
    on_change: impl Fn() + Send + 'static,
) -> StartggHandle {
    let (tx, rx) = mpsc::channel();
    let thread = std::thread::Builder::new().name("startgg".into()).spawn(move || {
        let (mut looking, mut shown, mut asked) = (Looking::new(data.clone(), server, on_marks), info(&data, true), false);
        loop {
            let now = SystemClock.now().0;
            let next = looking.turn(now, asked).unwrap_or_else(|e| {
                applog::warn(&format!("start.gg: {e}"));
                Some(now + LONGEST_MS)
            });
            let says = info(&data, true);
            if says != shown {
                on_change();
                shown = says;
            }
            asked = match sleep(&rx, now, next) {
                Some(asked) => asked,
                None => return,
            };
        }
    });
    if let Err(e) = thread {
        applog::error(&format!("the start.gg thread did not start: {:?}", e.kind()));
    }
    StartggHandle(tx)
}

/// Until `next`, until the player asks, or until a minute after `now` once the journal changed. Answers whether the
/// player asked; `None`: the app is gone.
fn sleep(rx: &mpsc::Receiver<Wake>, now: i64, next: Option<i64>) -> Option<bool> {
    let mut until = next.map(|at| at.clamp(now + SECOND_MS, now + LONGEST_MS));
    loop {
        let woken = match until {
            Some(at) => rx.recv_timeout(Duration::from_millis((at - SystemClock.now().0).max(0).unsigned_abs())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match woken {
            Ok(Wake::Changed) => until = Some(until.unwrap_or(i64::MAX).min(now + MINUTE_MS)),
            Ok(Wake::Asked) => {
                // One turn does for all that was asked meanwhile.
                rx.try_iter().for_each(drop);
                return Some(true);
            }
            Err(RecvTimeoutError::Timeout) => return Some(false),
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

#[cfg(test)]
#[path = "startgg_tests.rs"]
mod tests;
