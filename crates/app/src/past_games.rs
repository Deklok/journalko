//! Gets the games the linked web account holds and this PC does not, so that both show the same.
//!
//! They wait on the disk (`journal_store::past`), so an app that quits goes on where it was. Only the watcher writes the
//! journal: it is told once all of a list are there, and when the link they came with is gone.

use std::collections::BTreeMap;
use std::rc::Rc;

use journal_core::ids::Guid;
use journal_sources::server::Reply;
use journal_store::db::Db;
use journal_store::past::{self, Past, PastSet};
use journal_store::paths::DataDir;
use journal_store::state::StateDb;
use journal_store::views::Reader;
use journal_store::StoreError;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::applog;
use crate::link::{open_state, KnownLink, Server, MINUTE_MS, TRY_AGAIN_MS};
use crate::runtime::{Clock, SystemClock};
use crate::startgg::newest_played_until;
use crate::watcher::store_error_text;
use crate::worker::{self, Handle};

pub(crate) const PATH: &str = "games";
/// The most games the site answers in one call.
const A_CALL: usize = 10;
/// How often a list is begun again because it changed while it was read.
const BEGIN_AGAIN: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub have: usize,
    pub of: usize,
}

/// What About says of a link's past games.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    /// While they are fetched.
    pub getting: Option<Progress>,
    /// The player could import older ones on the site.
    pub import_more: bool,
}

/// What the thread changes elsewhere, so tests need no app.
pub(crate) trait World {
    /// The watcher compares the journal with the link's games.
    fn settle(&self);
    fn say(&self, said: Said);
    /// The site does not take the link anymore, which is noted.
    fn refused(&self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wake {
    /// The journal changed.
    Changed,
    /// There may be another link, or none.
    Linked,
    /// The player opened the window.
    Looked,
    /// Sets went out to the account.
    Sent,
}

/// A page of the site's list.
#[derive(Deserialize)]
struct Page {
    edition: String,
    rev: i64,
    you: String,
    import: String,
    sets: Vec<PastSet>,
    names: BTreeMap<String, String>,
    /// Where the next page begins; none on the last.
    next: Option<Value>,
}

#[derive(Deserialize)]
struct Copies {
    edition: String,
    /// Those the site has no copy of are in `gone`; they are asked for again with the next list.
    games: Vec<Copy>,
}

#[derive(Deserialize)]
struct Copy {
    id: String,
    #[serde(rename = "match")]
    told: serde_json::Map<String, Value>,
}

/// Why a download ended before all of it was there. What it has stays.
enum Stop {
    /// The site has work of its own to finish first.
    Later,
    /// The list is another one now.
    Moved,
    /// A game is being played, or the journal made, until then.
    Busy(i64),
    /// Another link, or none, took this one's place meanwhile.
    Replaced,
    Refused,
    Failed(String),
}

impl From<StoreError> for Stop {
    fn from(e: StoreError) -> Stop {
        Stop::Failed(store_error_text(&e))
    }
}

impl From<std::io::Error> for Stop {
    fn from(e: std::io::Error) -> Stop {
        StoreError::from(e).into()
    }
}

/// When it asks is only remembered here: a start asks anyway.
pub(crate) struct Getting<S, W> {
    data: DataDir,
    server: S,
    world: W,
    /// The sealed key of the link the rest is about.
    sealed: Option<String>,
    asked_at: i64,
    ask_at: Option<i64>,
    /// Once the site has put the sets in that went out last.
    ask_after_sets_at: Option<i64>,
    /// The failure logged last, so an evening without internet is one line.
    failed: Option<String>,
    said: Said,
}

impl<S: Server, W: World> Getting<S, W> {
    pub(crate) fn new(data: DataDir, server: S, world: W) -> Getting<S, W> {
        Getting { data, server, world, sealed: None, asked_at: 0, ask_at: None, ask_after_sets_at: None, failed: None, said: Said::default() }
    }

    /// Asks if it is time to. Answers when to come back, if not only when woken.
    pub(crate) fn turn(&mut self, now: i64, wakes: &[Wake]) -> Result<Option<i64>, String> {
        let Some(state) = open_state(&self.data)? else { return Ok(None) };
        let Some(link) = KnownLink::of(&state).map_err(|e| store_error_text(&e))? else {
            self.sealed = None;
            if std::fs::read_dir(self.data.past()).is_ok_and(|mut left| left.next().is_some()) {
                self.world.settle();
            }
            return Ok(None);
        };
        if self.sealed.as_ref() != Some(&link.sealed) {
            if self.sealed.replace(link.sealed.clone()).is_some() {
                self.world.settle();
            }
            (self.ask_at, self.ask_after_sets_at) = (Some(now), None);
            self.say(Said::default());
        }
        if wakes.contains(&Wake::Looked) {
            let soonest = now.max(self.asked_at + TRY_AGAIN_MS);
            self.ask_at = Some(self.ask_at.map_or(soonest, |at| at.min(soonest)));
        }
        if wakes.contains(&Wake::Sent) {
            self.ask_after_sets_at = Some(now + TRY_AGAIN_MS);
        }
        let due = self.ask_at.into_iter().chain(self.ask_after_sets_at).min();
        if due.is_none_or(|at| now < at) {
            return Ok(due);
        }
        let got = self.get(&state, &link, now);
        self.say(Said { getting: None, ..self.said });
        let next = match got {
            Err(Stop::Busy(until)) => return Ok(Some(until)),
            // The next turn sees what took its place.
            Err(Stop::Replaced) => return Ok(Some(now)),
            Err(Stop::Refused) => {
                link.refuse(&self.data)?;
                self.world.refused();
                self.world.settle();
                return Ok(None);
            }
            Ok(tidy) => {
                self.failed = None;
                (!tidy).then_some(now + TRY_AGAIN_MS)
            }
            Err(Stop::Later) => Some(now + TRY_AGAIN_MS),
            Err(Stop::Moved) => self.failure("the list changed each time it was read".into(), now),
            Err(Stop::Failed(why)) => self.failure(why, now),
        };
        self.ask_after_sets_at = self.ask_after_sets_at.filter(|at| *at > now);
        (self.asked_at, self.ask_at) = (now, next);
        Ok(next.into_iter().chain(self.ask_after_sets_at).min())
    }

    fn failure(&mut self, why: String, now: i64) -> Option<i64> {
        if self.failed.as_ref() != Some(&why) {
            applog::warn(&format!("past games: not fetched: {why}"));
            self.failed = Some(why);
        }
        Some(now + TRY_AGAIN_MS)
    }

    fn say(&mut self, said: Said) {
        if self.said != said {
            self.said = said;
            self.world.say(said);
        }
    }

    /// Answers whether the copies of older editions are gone. They are there until the journal was made with the new ones.
    fn get(&mut self, state: &StateDb, link: &KnownLink, now: i64) -> Result<bool, Stop> {
        self.quiet(now)?;
        // The thread that sends finds out about a key that does not open.
        let Some(key) = link.key() else { return Ok(true) };
        let held = past::of_link(&self.data, state)?.and_then(|found| found.past);
        let mut begun = 0;
        loop {
            begun += 1;
            match self.get_one(state, link, &key, held.as_ref(), now) {
                Err(Stop::Moved) if begun < BEGIN_AGAIN => {}
                done => return done,
            }
        }
    }

    /// Gets one list and its copies. `held`: the one there is.
    fn get_one(&mut self, state: &StateDb, link: &KnownLink, key: &str, held: Option<&Past>, now: i64) -> Result<bool, Stop> {
        let begin = held.map_or_else(|| json!({}), |held| json!({ "edition": held.edition, "rev": held.rev }));
        let answer = self.ask(key, &begin)?;
        if let Some(held) = held.filter(|_| answer["same"] == true) {
            self.say(Said { getting: None, import_more: !held.imported });
            return self.tidy(held);
        }
        let mut page: Page = shape(answer)?;
        let mut past = Past {
            folder: past::folder_of(&link.sealed, &page.you, &page.edition),
            account: link.account.clone(),
            you: page.you,
            edition: page.edition,
            rev: page.rev,
            imported: page.import == "done",
            sets: page.sets,
            names: page.names,
        };
        while let Some(from) = page.next {
            page = shape(self.ask(key, &json!({ "from": from }))?)?;
            if (&page.edition, page.rev) != (&past.edition, past.rev) {
                return Err(Stop::Moved);
            }
            past.sets.append(&mut page.sets);
            past.names.append(&mut page.names);
        }
        // Each names a file here.
        if past.games().any(|game| Guid::parse(&game.id).is_none()) {
            return Err(Stop::Failed("a game with no id".into()));
        }
        self.say(Said { getting: None, import_more: !past.imported });
        self.get_copies(state, link, key, &past, now)?;
        self.still(state, link)?;
        std::fs::create_dir_all(self.data.past())?;
        past::keep_list(&self.data, &past)?;
        self.world.settle();
        self.tidy(&past)
    }

    fn get_copies(&mut self, state: &StateDb, link: &KnownLink, key: &str, past: &Past, now: i64) -> Result<(), Stop> {
        let missing = past::missing(&*self.journal(now)?, &self.data, past)?;
        let of = past.games().count();
        let mut asked = 0;
        for games in missing.chunks(A_CALL) {
            self.say(Said { getting: Some(Progress { have: of - missing.len() + asked, of }), ..self.said });
            self.quiet(now)?;
            let copies: Copies = shape(self.ask(key, &json!({ "games": games }))?)?;
            if copies.edition != past.edition {
                return Err(Stop::Moved);
            }
            for copy in copies.games.iter().filter(|copy| games.contains(&copy.id)) {
                self.still(state, link)?;
                std::fs::create_dir_all(self.data.past().join(&past.folder))?;
                past::keep_copy(&self.data, &past.folder, &copy.id, &serde_json::to_string(&copy.told).map_err(StoreError::from)?)?;
            }
            asked += games.len();
        }
        if asked > 0 {
            applog::info(&format!("past games: {asked} asked for, {of} in the account"));
        }
        Ok(())
    }

    /// One call. An answer that is not there at all reads as `Null`, which no shape is.
    fn ask(&self, key: &str, body: &Value) -> Result<Value, Stop> {
        match self.server.ask(PATH, Some(key), body).map_err(|e| Stop::Failed(format!("{e:?}")))? {
            Reply { status: 200, body } if body["later"] == true => Err(Stop::Later),
            Reply { status: 200, body } => Ok(body),
            Reply { status: 401, .. } => Err(Stop::Refused),
            Reply { status, .. } => Err(Stop::Failed(format!("the site said {status}"))),
        }
    }

    /// Read anew each time: while it is open a rebuild can't replace it.
    fn journal(&self, now: i64) -> Result<Rc<dyn Db>, Stop> {
        Reader::open_whole(&self.data.journal_db())?.ok_or(Stop::Busy(now + MINUTE_MS))
    }

    /// Nothing is fetched while a game is played.
    fn quiet(&self, now: i64) -> Result<(), Stop> {
        newest_played_until(&*self.journal(now)?, now)?.map_or(Ok(()), |until| Err(Stop::Busy(until)))
    }

    /// Before each write: what came with a link that is gone must not come back.
    fn still(&self, state: &StateDb, link: &KnownLink) -> Result<(), Stop> {
        if state.link()?.is_some_and(|text| link.was(&text)) { Ok(()) } else { Err(Stop::Replaced) }
    }

    fn tidy(&self, held: &Past) -> Result<bool, Stop> {
        let older = past::other_folders(&self.data, &held.folder)?;
        if older.is_empty() {
            return Ok(true);
        }
        let Some(journal) = Reader::open_whole(&self.data.journal_db())? else { return Ok(false) };
        if past::stamp_of(&*journal)? != Some(held.stamp()) {
            return Ok(false);
        }
        // While it is open a rebuild can't replace it, and this can take a while.
        drop(journal);
        for folder in older {
            std::fs::remove_dir_all(folder)?;
        }
        Ok(true)
    }
}

fn shape<T: DeserializeOwned>(answer: Value) -> Result<T, Stop> {
    serde_json::from_value(answer).map_err(|_| Stop::Failed("an answer that is none".into()))
}

/// Fetches on a thread of its own.
pub(crate) fn spawn(data: DataDir, server: impl Server + Send + 'static, world: impl World + Send + 'static) -> Handle<Wake> {
    worker::spawn("past games", move |rx| {
        let (mut getting, mut wakes) = (Getting::new(data, server, world), Vec::new());
        loop {
            let now = SystemClock.now().0;
            let next = getting.turn(now, &wakes).unwrap_or_else(|e| {
                applog::warn(&format!("past games: {e}"));
                Some(now + TRY_AGAIN_MS)
            });
            wakes = match worker::sleep(&rx, now, next, TRY_AGAIN_MS, &Wake::Changed) {
                Some(wakes) => wakes,
                None => return,
            };
        }
    })
}

#[cfg(test)]
#[path = "past_games_tests.rs"]
mod tests;
