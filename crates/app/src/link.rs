//! The link to a web account on journalko.com: with it, the app sends which games make up each set, and the training, and both
//! have one main team.
//!
//! What goes out is found by comparing the journal with what the server already took, so there is no queue to lose: a
//! failed send, a closed app or a journal made again all end in the next comparison.
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use journal_sources::feedback::SendError;
use journal_sources::server::{post, Reply, SHORT};
use journal_store::journal::LabRow;
use journal_store::paths::DataDir;
use journal_store::state::{Sent, StateDb};
use journal_store::views::{GroupedSet, Reader};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::choices::{self, Choices};
use crate::main_team::{self, MainTeam, Played};
use crate::runtime::{Clock, SystemClock};
use crate::startgg::SHARED_WITH;
use crate::watcher::store_error_text;
use crate::worker::{self, Handle};
use crate::{applog, feedback, past_games};

/// Where a placed copy sends.
const LINK_URL: &str = "https://journalko.com/pc/v1/";
/// Points a debug or test build at a local server.
const TEST_URL_VAR: &str = "JOURNALKO_LINK_URL";

const TIMEOUT: Duration = Duration::from_secs(20);
/// The same for the account's games: the site may have a journal to count first.
const GAMES_TIMEOUT: Duration = Duration::from_secs(60);
const GAMES_MAX: u64 = 1024 * 1024;
/// What the server takes in one call.
const MOST: usize = 200;
/// The size one call stays under, half of what the server takes.
const BATCH_BYTES: usize = 32 * 1024;

pub(crate) const SECOND_MS: i64 = 1000;
pub(crate) const MINUTE_MS: i64 = 60 * SECOND_MS;
pub(crate) const TRY_AGAIN_MS: i64 = 10 * MINUTE_MS;
/// A game that has no end yet is being played until this long after its start: nothing is sent meanwhile.
const PLAYING_MS: i64 = 15 * MINUTE_MS;
/// A set or a training game has to be missing from the journal this long to be taken back: one that is still being read in
/// lacks some.
const MISSING_MS: i64 = MINUTE_MS;
/// Training goes out once none has ended for this long: online, every reset ends a game.
const QUIET_MS: i64 = 2 * MINUTE_MS;
/// The newest sets that show the server whose PC this is.
const PROOF_SETS: usize = 50;
/// How long until an account the server did not recognise is asked about again; the last repeats.
const ASK_AGAIN_MS: [i64; 3] = [30 * SECOND_MS, 2 * MINUTE_MS, TRY_AGAIN_MS];

const YOURS: &str = "yours";
const UNKNOWN: &str = "unknown";

pub(crate) fn target(placed: bool) -> Option<String> {
    feedback::target_of(LINK_URL, TEST_URL_VAR, placed)
}

/// The site of a `target`, up to its first slash: its pages and its server are always the same one's.
pub(crate) fn site_of(target: &str) -> &str {
    target.strip_suffix("pc/v1/").unwrap_or(target)
}

/// The link as `state.db` keeps it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    riot_id: String,
    /// Encrypted for this Windows user. `None`: the server does not take it anymore.
    key: Option<String>,
}

impl Link {
    fn text(&self) -> String {
        json!(self).to_string()
    }

    fn read(text: &str) -> Option<Link> {
        serde_json::from_str(text).ok()
    }
}

/// What About says of the link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    /// This copy has somewhere to send to.
    pub can_link: bool,
    pub state: LinkState,
    pub riot_id: Option<String>,
    /// The question's, while it waits for its answer.
    pub address: Option<String>,
    pub failed: Option<Failed>,
    pub past: past_games::Said,
}

/// Why the last attempt ended without a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Failed {
    Late,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkState {
    None,
    /// The question is open in the browser.
    Asking,
    /// It was answered: the code is being traded.
    Linking,
    /// Linked, with no game recognised yet.
    Waiting,
    Linked,
    /// The server does not know this PC anymore.
    Refused,
}

/// The server, so tests need none.
pub(crate) trait Server {
    /// `path` is the last part of the address.
    fn ask(&self, path: &str, key: Option<&str>, body: &Value) -> Result<Reply, SendError>;
}

pub(crate) struct Site(pub String);

impl Server for Site {
    fn ask(&self, path: &str, key: Option<&str>, body: &Value) -> Result<Reply, SendError> {
        let (timeout, most) = if path == past_games::PATH { (GAMES_TIMEOUT, GAMES_MAX) } else { (TIMEOUT, SHORT) };
        post(&format!("{}{path}", self.0), key, body, timeout, most)
    }
}

pub(crate) fn info(state: Option<&StateDb>, can_link: bool) -> LinkInfo {
    let read = |state: &StateDb| -> journal_store::Result<(LinkState, Option<String>)> {
        let Some(link) = state.link()?.as_deref().and_then(Link::read) else { return Ok((LinkState::None, None)) };
        let known = || Ok::<_, journal_store::StoreError>(state.whose()?.values().any(|whose| whose == YOURS));
        Ok(match link.key {
            None => (LinkState::Refused, None),
            Some(_) if known()? => (LinkState::Linked, Some(link.riot_id)),
            Some(_) => (LinkState::Waiting, Some(link.riot_id)),
        })
    };
    let (state, riot_id) = state.map(read).and_then(Result::ok).unwrap_or((LinkState::None, None));
    LinkInfo { can_link, state, riot_id, address: None, failed: None, past: past_games::Said::default() }
}

/// A link whose games the server knows as its player's.
pub(crate) struct KnownLink {
    /// As `state.db` keeps it.
    pub text: String,
    pub sealed: String,
    /// The player, as this PC knows them.
    pub account: String,
}

impl KnownLink {
    pub(crate) fn of(state: &StateDb) -> journal_store::Result<Option<KnownLink>> {
        let Some(text) = state.link()? else { return Ok(None) };
        let Some(sealed) = state.link_key()? else { return Ok(None) };
        let account = state.whose()?.into_iter().find(|(_, whose)| whose == YOURS).map(|(account, _)| account);
        Ok(account.map(|account| KnownLink { text, sealed, account }))
    }

    /// Whether `text` was this link: its player may have had another name then.
    pub(crate) fn was(&self, text: &str) -> bool {
        Link::read(text).and_then(|link| link.key).as_ref() == Some(&self.sealed)
    }

    /// The server does not take its key anymore.
    pub(crate) fn refuse(&self, data: &DataDir) -> Result<(), String> {
        let (Some(mut state), Some(link)) = (open_state(data)?, Link::read(&self.text)) else { return Ok(()) };
        refuse(&mut state, &link).map(drop).map_err(|_| "the refused link was not noted".into())
    }

    /// `None`: sealed by another Windows user or on another PC.
    pub(crate) fn key(&self) -> Option<String> {
        secret::open(&self.sealed)
    }
}

/// Trades the code for a key and keeps it, in place of an older link. The code works only with the `secret` it was made for.
/// Answers why not, for the log.
pub(crate) fn link(state: &mut StateDb, server: &impl Server, code: &str, secret: &str, pc: &str) -> Result<(), String> {
    let reply = server.ask("link", None, &json!({ "code": code, "secret": secret, "pc": pc })).map_err(|e| format!("{e:?}"))?;
    let (Some(key), Some(riot_id)) = (reply.body["key"].as_str(), reply.body["riotId"].as_str()) else {
        return Err(format!("the server said {}", reply.status));
    };
    let key = secret::seal(key).ok_or("the key was not encrypted")?;
    let link = Link { riot_id: riot_id.into(), key: Some(key) };
    state.set_link(Some(&link.text()), None).map(drop).map_err(|e| format!("not kept: {}", store_error_text(&e)))
}

/// Forgets the link here whatever the server answers; without an answer this PC can still be unlinked on the web.
pub(crate) fn unlink(state: &mut StateDb, server: Option<&impl Server>) -> Result<(), String> {
    let link = state.link().map_err(|e| store_error_text(&e))?;
    state.set_link(None, None).map_err(|e| store_error_text(&e))?;
    for with_it in [SHARED_WITH, main_team::AGREED, choices::AGREED] {
        state.unset_setting(with_it).map_err(|e| store_error_text(&e))?;
    }
    let key = link.as_deref().and_then(Link::read).and_then(|link| link.key).and_then(|key| secret::open(&key));
    if let (Some(server), Some(key)) = (server, key) {
        if let Err(e) = server.ask("unlink", Some(&key), &json!({})) {
            applog::warn(&format!("link: the server was not told of the unlink: {e:?}"));
        }
    }
    Ok(())
}

/// A set as it goes out, and as it is kept once taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Report<'a> {
    id: &'a str,
    games: Vec<&'a str>,
    ended_ms: i64,
    end: &'static str,
    #[serde(skip)]
    with_another: bool,
}

/// `None` while none of its games is over.
fn report(set: &GroupedSet) -> Option<Report<'_>> {
    let over = set.closed_at.is_some();
    let games: Vec<_> = set.games.iter().filter(|game| over || game.ended_at.is_some()).take(MOST).collect();
    let last = games.last()?;
    Some(Report {
        id: &set.id,
        games: games.iter().map(|game| game.id.as_str()).collect(),
        ended_ms: last.ended_at.or(set.closed_at).unwrap_or(last.started_at),
        end: match (over, set.end.as_deref()) {
            (false, _) => "open",
            (true, Some("after_game" | "mid_game")) => "over",
            (true, _) => "cut",
        },
        with_another: set.with_another,
    })
}

/// What one call carries: each set's id and its body, `None` to take it back.
type Batch = Vec<(String, Option<String>)>;

/// `beside`: the bytes each call has next to them.
fn batches(sets: Batch, beside: usize) -> Vec<Batch> {
    let (mut all, mut bytes) = (Vec::<Batch>::new(), 0);
    for set in sets {
        let size = set.1.as_ref().map_or(set.0.len() + 32, String::len) + 1;
        if all.last().is_none_or(|batch| batch.len() == MOST || bytes + size > BATCH_BYTES - beside) {
            all.push(Batch::new());
            bytes = 0;
        }
        bytes += size;
        all.last_mut().expect("just pushed").push(set);
    }
    all
}

fn sent_as(body: &str) -> Value {
    serde_json::from_str(body).expect("written by this module")
}

/// The body of a call with sets.
fn sets_body(batch: &Batch) -> Value {
    let set = |(id, body): &(String, Option<String>)| body.as_deref().map_or_else(|| json!({ "id": id, "games": [] }), sent_as);
    json!({ "sets": batch.iter().map(set).collect::<Vec<Value>>() })
}

/// The body of a call with training.
fn lab_body(proof: &Value, batch: &Batch) -> Value {
    let games: Vec<Value> = batch.iter().filter_map(|(_, body)| body.as_deref().map(sent_as)).collect();
    let gone: Vec<&String> = batch.iter().filter(|(_, body)| body.is_none()).map(|(id, _)| id).collect();
    json!({ "proof": proof, "games": games, "gone": gone })
}

/// What to send of `here`, in its order: what is new or not as the server has it, and then what it has to take back. The second
/// part: when there may be more to take back. `missing`: what the server has and the journal does not, since when.
fn differs(here: Vec<(String, String)>, sent: &HashMap<String, String>, missing: &mut HashMap<String, i64>, now: i64) -> (Batch, Option<i64>) {
    let ids: HashSet<&str> = here.iter().map(|(id, _)| id.as_str()).collect();
    let mut gone: Vec<String> = sent.keys().filter(|id| !ids.contains(id.as_str())).cloned().collect();
    gone.sort();
    missing.retain(|id, _| gone.binary_search(id).is_ok());
    let mut unsent: Batch = here.into_iter().filter(|(id, body)| sent.get(id) != Some(body)).map(|(id, body)| (id, Some(body))).collect();
    let mut next = None;
    for id in gone {
        let take_back_at = *missing.entry(id.clone()).or_insert(now) + MISSING_MS;
        if now >= take_back_at {
            unsent.push((id, None));
        } else {
            next = Some(take_back_at);
        }
    }
    (unsent, next)
}

/// The training games of an account. `None` while the journal is being made.
type Training<'a> = &'a dyn Fn(&str) -> Result<Option<Vec<LabRow>>, String>;

/// Why a look ended before everything was sent.
pub(crate) enum Stop {
    /// Another link, or none, took this one's place meanwhile.
    Replaced,
    Refused,
    Failed(String),
}

impl From<journal_store::StoreError> for Stop {
    fn from(e: journal_store::StoreError) -> Stop {
        Stop::Failed(store_error_text(&e))
    }
}

/// What the server did not recognise: the body it was asked with, how often, and when to ask again.
struct Asked {
    body: String,
    times: usize,
    again_at: i64,
}

impl Asked {
    /// `before`: the last time, with the same body.
    fn now(body: String, before: Option<Asked>, now: i64) -> Asked {
        let times = before.map_or(0, |asked| asked.times + 1);
        Asked { body, times, again_at: now + ASK_AGAIN_MS[times.min(ASK_AGAIN_MS.len() - 1)] }
    }
}

/// Compares and sends. What it remembers between looks can be lost: that only moves when it looks again.
pub(crate) struct Sending<S> {
    server: S,
    /// The key of the link the rest is about, as `Link` has it.
    sealed: Option<String>,
    asked: HashMap<String, Asked>,
    /// Sent sets the journal does not have, since when; and training games.
    missing: HashMap<String, i64>,
    missing_lab: HashMap<String, i64>,
    /// The server said this PC's training is the linked player's. Until then it gets none.
    sure: bool,
    /// The proof it was not sure with, or did not answer.
    unsure: Option<Asked>,
    /// The failure logged last, so an evening without internet is one line.
    failed: Option<String>,
    /// Sets went out since this was last asked.
    sent_sets: bool,
    pub(crate) main_team: MainTeam,
    pub(crate) choices: Choices,
}

impl<S: Server> Sending<S> {
    pub(crate) fn new(server: S) -> Sending<S> {
        Sending {
            server,
            sealed: None,
            asked: HashMap::new(),
            missing: HashMap::new(),
            missing_lab: HashMap::new(),
            sure: false,
            unsure: None,
            failed: None,
            sent_sets: false,
            main_team: MainTeam::new(),
            choices: Choices::new(),
        }
    }

    /// Sends what the server does not have yet. Answers when to look again, if not only at the next change. `still_linked`:
    /// asks the server that too, also with nothing to send.
    pub(crate) fn look(&mut self, state: &mut StateDb, sets: &[GroupedSet], training: Training, played: Played, now: i64, still_linked: bool) -> Option<i64> {
        let failed = match self.compare(state, sets, training, played, now, still_linked) {
            Ok(next) => {
                self.failed = None;
                return next;
            }
            Err(Stop::Replaced | Stop::Refused) => return None,
            Err(Stop::Failed(why)) => why,
        };
        if self.failed.as_ref() != Some(&failed) {
            applog::warn(&format!("link: not sent: {failed}"));
        }
        self.failed = Some(failed);
        Some(now + TRY_AGAIN_MS)
    }

    fn compare(&mut self, state: &mut StateDb, sets: &[GroupedSet], training: Training, played: Played, now: i64, still_linked: bool) -> Result<Option<i64>, Stop> {
        if still_linked {
            self.main_team.looked();
            self.choices.looked();
        }
        let Some(text) = state.link()? else { return Ok(None) };
        let Some(link) = Link::read(&text) else { return Ok(None) };
        let Some(sealed) = &link.key else { return Ok(None) };
        if self.sealed.as_ref() != Some(sealed) {
            (self.sealed, self.asked, self.sure, self.unsure) = (Some(sealed.clone()), HashMap::new(), false, None);
            (self.missing, self.missing_lab) = (HashMap::new(), HashMap::new());
        }
        // Sealed by another Windows user or on another PC.
        let Some(key) = secret::open(sealed) else { return Err(refuse(state, &link)?) };
        if let Some(until) = newest_played_until(sets, now) {
            return Ok(Some(until));
        }
        let mut to = To { state, link, key };
        if still_linked {
            self.send(&mut to, &Batch::new(), None)?;
        }
        // A set whose account is a guess could be someone else's.
        let reports: Vec<(&str, Report)> = sets.iter().filter(|set| set.sure).filter_map(|set| Some((&*set.account, report(set)?))).collect();
        let (yours, ask_again) = self.recognised(&mut to, &reports, now)?;
        let Some(yours) = yours else { return Ok(ask_again) };

        // The newest first.
        let own: Vec<&Report> = reports.iter().filter(|(account, _)| *account == yours).map(|(_, set)| set).collect();
        let here = own.iter().map(|set| (set.id.to_string(), json!(set).to_string())).collect();
        let (unsent, next) = differs(here, &to.state.sent(Sent::Sets)?, &mut self.missing, now);
        for batch in batches(unsent, 16) {
            self.send(&mut to, &batch, None)?;
        }
        let proof = json!(own.iter().take(PROOF_SETS).map(|set| set.games[0]).collect::<Vec<&str>>());
        let next_lab = self.send_training(&mut to, &proof, training, &yours, now)?;
        let next_team = self.main_team.agree(&self.server, &mut to, &yours, played, now)?;
        let next_choices = self.choices.agree(&self.server, &mut to, now)?;
        Ok(next.into_iter().chain(next_lab).chain(next_team).chain(next_choices).min())
    }

    /// Sends the training the server does not have yet, once it is sure whose it is. Answers like `look`.
    fn send_training(&mut self, to: &mut To, proof: &Value, training: Training, yours: &str, now: i64) -> Result<Option<i64>, Stop> {
        let said = proof.to_string();
        if let Some(asked) = self.unsure.as_ref().filter(|asked| asked.body == said && now < asked.again_at) {
            return Ok(Some(asked.again_at));
        }
        let Some(games) = training(yours).map_err(Stop::Failed)? else { return Ok(Some(now + MINUTE_MS)) };
        let sent = to.state.sent(Sent::Lab)?;
        let newest_end = games.iter().map(|game| game.end_ms).max().unwrap_or(0);
        if !sent.is_empty() && (newest_end..newest_end + QUIET_MS).contains(&now) {
            return Ok(Some(newest_end + QUIET_MS));
        }
        let here = games.iter().map(|game| (game.id.clone(), json!(game).to_string())).collect();
        let (unsent, next) = differs(here, &sent, &mut self.missing_lab, now);
        if unsent.is_empty() {
            return Ok(next);
        }
        let question = (!self.sure).then(Batch::new);
        for batch in question.into_iter().chain(batches(unsent, said.len() + 64)) {
            let asked = Asked::now(said.clone(), self.unsure.take().filter(|asked| asked.body == said), now);
            let again_at = asked.again_at;
            (self.sure, self.unsure) = (false, Some(asked));
            let answer = self.ask(to, "lab", &lab_body(proof, &batch))?;
            if answer["sure"] != true {
                return Ok(Some(again_at));
            }
            (self.sure, self.unsure) = (true, None);
            let link = to.link.text();
            if !to.state.put_sent((&link, &link), None, Sent::Lab, &batch)? {
                return Err(Stop::Replaced);
            }
            if !batch.is_empty() {
                applog::info(&format!("link: {} training games sent", batch.len()));
            }
        }
        Ok(next)
    }

    /// The account in the journal the link is for. While the server recognised none, it is asked about the newest set of
    /// each, and the second part says when to ask again.
    fn recognised(&mut self, to: &mut To, reports: &[(&str, Report)], now: i64) -> Result<(Option<String>, Option<i64>), Stop> {
        let whose = to.state.whose()?;
        if let Some((account, _)) = whose.iter().find(|(_, whose)| *whose == YOURS) {
            return Ok((Some(account.clone()), None));
        }
        let (mut seen, mut next) = (HashSet::new(), None::<i64>);
        for (account, set) in reports {
            // The server would know a set between two accounts of this PC for either's.
            if set.with_another || whose.contains_key(*account) || !seen.insert(*account) {
                continue;
            }
            let body = json!(set).to_string();
            let before = self.asked.remove(*account).filter(|asked| asked.body == body);
            let asked = match before {
                Some(asked) if now < asked.again_at => asked,
                before => match &*self.send(to, &vec![(set.id.to_string(), Some(body.clone()))], Some(account))? {
                    YOURS => return Ok((Some(account.to_string()), None)),
                    UNKNOWN => Asked::now(body, before, now),
                    _ => continue,
                },
            };
            next = Some(next.map_or(asked.again_at, |next| next.min(asked.again_at)));
            self.asked.insert(account.to_string(), asked);
        }
        Ok((None, next))
    }

    /// One call, and what the server says when it took it.
    fn ask(&self, to: &mut To, path: &str, body: &Value) -> Result<Value, Stop> {
        match call(&self.server, to, path, body)? {
            Reply { status: 200, body } => Ok(body),
            Reply { status, .. } => Err(Stop::Failed(format!("the server said {status}"))),
        }
    }

    /// One call with sets, and what the server says of whose they are. `account`: one it has not recognised yet, whose answer
    /// is kept unless it does not know, and whose sets count as sent only when they are the link's.
    fn send(&mut self, to: &mut To, batch: &Batch, account: Option<&str>) -> Result<String, Stop> {
        let answer = self.ask(to, "sets", &sets_body(batch))?;
        let whose = answer["whose"].as_str().unwrap_or(UNKNOWN).to_string();
        let before = to.link.text();
        if let Some(riot_id) = answer["riotId"].as_str() {
            to.link.riot_id = riot_id.into();
        }
        let taken: &[_] = if account.is_none() || whose == YOURS { batch } else { &[] };
        let said = account.filter(|_| whose != UNKNOWN).map(|account| (account, &*whose));
        if !to.state.put_sent((&before, &to.link.text()), said, Sent::Sets, taken)? {
            return Err(Stop::Replaced);
        }
        if !batch.is_empty() {
            (self.sent_sets, self.main_team.ask, self.choices.ask) = (true, true, true);
            applog::info(&format!("link: {} sets sent", batch.len()));
        }
        Ok(whose)
    }
}

/// Where a call goes to.
pub(crate) struct To<'a> {
    pub state: &'a mut StateDb,
    link: Link,
    key: String,
}

/// One call with the link's key. A key the server does not take is noted.
pub(crate) fn call(server: &impl Server, to: &mut To, path: &str, body: &Value) -> Result<Reply, Stop> {
    let reply = server.ask(path, Some(&to.key), body).map_err(|e| Stop::Failed(format!("{e:?}")))?;
    if reply.status == 401 { Err(refuse(to.state, &to.link)?) } else { Ok(reply) }
}

/// Keeps the link without its key, for About to say so.
fn refuse(state: &mut StateDb, link: &Link) -> Result<Stop, Stop> {
    let refused = Link { riot_id: link.riot_id.clone(), key: None };
    let replaced = !state.set_link(Some(&refused.text()), Some(&link.text()))?;
    applog::info("link: this PC is not linked anymore");
    Ok(if replaced { Stop::Replaced } else { Stop::Refused })
}

/// Until when a game counts as being played, if it does. `over`: it ended, or its set did.
pub(crate) fn playing_until(started_at: i64, over: bool, now: i64) -> Option<i64> {
    let until = started_at + PLAYING_MS;
    (!over && now < until).then_some(until)
}

fn newest_played_until(sets: &[GroupedSet], now: i64) -> Option<i64> {
    let games = sets.iter().flat_map(|set| set.games.iter().map(move |game| (set, game)));
    let (set, game) = games.max_by_key(|(_, game)| game.started_at)?;
    playing_until(game.started_at, set.closed_at.is_some() || game.ended_at.is_some(), now)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wake {
    /// The journal or the link changed.
    Changed,
    /// About opened, which says whether the PC still is linked, or the player is back at the window.
    Looked,
}

/// Sends on a thread of its own. `on_change`: About has something new to say.
/// `on_team`: the main team is the one picked on the web. `on_choices`: a merge or split made on the web is kept here.
pub(crate) fn spawn(
    data: DataDir,
    server: impl Server + Send + 'static,
    on_change: impl Fn() + Send + 'static,
    on_sent: impl Fn() + Send + 'static,
    on_team: impl Fn() + Send + 'static,
    on_choices: impl Fn() + Send + 'static,
) -> Handle<Wake> {
    worker::spawn("link", move |rx| {
        let (mut sending, mut shown, mut looked) = (Sending::new(server), None, false);
        loop {
            let now = SystemClock.now().0;
            let next = turn(&mut sending, &data, now, looked).unwrap_or_else(|e| {
                applog::warn(&format!("link: {e}"));
                Some(now + TRY_AGAIN_MS)
            });
            if std::mem::take(&mut sending.sent_sets) {
                on_sent();
            }
            if std::mem::take(&mut sending.main_team.taken) {
                on_team();
            }
            if std::mem::take(&mut sending.choices.taken) {
                on_choices();
            }
            let says = open_state(&data).ok().map(|state| info(state.as_ref(), true));
            if shown.is_some() && shown != says {
                on_change();
            }
            shown = says;
            let woken = match next {
                Some(at) => rx.recv_timeout(Duration::from_millis((at - now).clamp(SECOND_MS, TRY_AGAIN_MS).unsigned_abs())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            if woken == Err(RecvTimeoutError::Disconnected) {
                return;
            }
            // One look does for all that happened meanwhile.
            looked = woken.into_iter().chain(rx.try_iter()).filter(|wake| *wake == Wake::Looked).count() > 0;
        }
    })
}

/// `None` without a `state.db`: nothing was ever linked, and reading creates none.
pub(crate) fn open_state(data: &DataDir) -> Result<Option<StateDb>, String> {
    let path = data.state_db();
    path.exists().then(|| StateDb::open(&path)).transpose().map_err(|e| store_error_text(&e))
}

pub(crate) fn turn(sending: &mut Sending<impl Server>, data: &DataDir, now: i64, still_linked: bool) -> Result<Option<i64>, String> {
    let Some(mut state) = open_state(data)? else { return Ok(None) };
    if state.link().map_err(|e| store_error_text(&e))?.is_none() {
        return Ok(None);
    }
    let sets = read(data, |reader| reader.grouped_sets());
    // The next turn does not know that the player looked.
    if still_linked && !matches!(sets, Ok(Some(_))) {
        sending.main_team.looked();
        sending.choices.looked();
    }
    let Some(sets) = sets? else { return Ok(Some(now + MINUTE_MS)) };
    let training = |account: &str| read(data, |reader| reader.training_of(account));
    let played = |account: &str, team: &str| {
        read(data, |reader| {
            reader.use_account(account)?;
            reader.has_team(team)
        })
    };
    Ok(sending.look(&mut state, &sets, &training, &played, now, still_linked))
}

/// The reader is gone before anything is sent: while it is open a rebuild can't replace the journal. `None` while one is made.
fn read<T>(data: &DataDir, what: impl Fn(&Reader) -> journal_store::Result<T>) -> Result<Option<T>, String> {
    Reader::open(&data.journal_db()).and_then(|reader| reader.as_ref().map(what).transpose()).map_err(|e| store_error_text(&e))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Text only this Windows user can read back, on this PC.
mod secret {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

    pub fn seal(text: &str) -> Option<String> {
        let sealed = through(text.as_bytes(), |from, to| unsafe {
            CryptProtectData(from, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, to)
        })?;
        Some(super::hex(&sealed))
    }

    pub fn open(sealed: &str) -> Option<String> {
        let bytes: Option<Vec<u8>> =
            (0..sealed.len()).step_by(2).map(|at| u8::from_str_radix(sealed.get(at..at + 2)?, 16).ok()).collect();
        let text = through(&bytes?, |from, to| unsafe {
            CryptUnprotectData(from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, to)
        })?;
        String::from_utf8(text).ok()
    }

    fn through(
        from: &[u8],
        crypt: impl Fn(*const CRYPT_INTEGER_BLOB, *mut CRYPT_INTEGER_BLOB) -> windows::core::Result<()>,
    ) -> Option<Vec<u8>> {
        let from = CRYPT_INTEGER_BLOB { cbData: u32::try_from(from.len()).ok()?, pbData: from.as_ptr().cast_mut() };
        let mut to = CRYPT_INTEGER_BLOB::default();
        crypt(&from, &mut to).ok()?;
        // SAFETY: a call that went well points `to` at `cbData` bytes of its own, freed here once they are copied.
        unsafe {
            let copy = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
            LocalFree(Some(HLOCAL(to.pbData.cast())));
            Some(copy)
        }
    }
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
