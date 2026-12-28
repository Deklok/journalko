//! Which of the player's private sets were bracket sets on start.gg: when to look, what a look finds, and what the player
//! takes off.
//!
//! It calls nobody. `step` says what to ask start.gg next, and the answer comes back through a `took_` or `put_off`: what
//! comes for a look that is no longer under way is thrown away.
//!
//! `web_tourney` is the truth, one row per bracket set with the games it was; the journal's `set_tourney` is filled from
//! it. One the player took off keeps its number and nothing else.

use std::collections::{BTreeMap, BTreeSet};

use journal_core::api::DELETED;
use journal_core::tourney::{folded, matched, BracketSet, Found, Yours, A_DAY_S};
use serde::{Deserialize, Serialize};

use crate::db::{params, Db};
use crate::journal::{Journal, TourneyRow};
use crate::{feed, merges};
use crate::Result;

/// The bracket sets marked on the journal's sets, and those the player took off.
pub const TABLE: &str = "CREATE TABLE IF NOT EXISTS web_tourney(bracket_set INTEGER PRIMARY KEY, removed_at INTEGER, \
  games TEXT, series_key TEXT, series_name TEXT, tourney TEXT, round TEXT, url TEXT, at INTEGER, event TEXT, event_id INTEGER, \
  tourney_id INTEGER, placement INTEGER, entrants INTEGER, place_final INTEGER, icon TEXT);";
/// Whether `web_tourney` has the columns of a step, and what adds them. A table made before a step gets it at open, with no
/// version change: an older build names its columns in every statement, so it still opens the table after a roll-back.
pub const COLUMN_STEPS: [(&str, &str); 2] = [
    (
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('web_tourney') WHERE name = 'event_id')",
        "ALTER TABLE web_tourney ADD COLUMN event TEXT; ALTER TABLE web_tourney ADD COLUMN event_id INTEGER;",
    ),
    (
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('web_tourney') WHERE name = 'icon')",
        "ALTER TABLE web_tourney ADD COLUMN tourney_id INTEGER; ALTER TABLE web_tourney ADD COLUMN placement INTEGER; \
         ALTER TABLE web_tourney ADD COLUMN entrants INTEGER; ALTER TABLE web_tourney ADD COLUMN place_final INTEGER; \
         ALTER TABLE web_tourney ADD COLUMN icon TEXT;",
    ),
];

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = A_DAY_S * 1000;
/// The first look after a set closes, the wait between looks while it has no mark, how close looks are to be one, and when a
/// score that comes late is in at start.gg.
const SOON: i64 = 5 * MINUTE;
/// A set with no mark is looked for again until this long after its last game.
const AGAIN_UNTIL: i64 = 15 * MINUTE;
/// A set the game never closed (it crashed) is over this long after its last game.
pub const UNCLOSED_MS: i64 = 15 * MINUTE;
/// How long after the player's last set in an event it is still asked for a final placement, and for how long every hour, not
/// every day.
pub(crate) const OPEN_FOR: i64 = 14 * DAY;
const OPEN_HOURLY: i64 = 6 * HOUR;
/// The sets this long before the ones looked at are compared too, and keep the marks they have: a bracket set can be theirs.
const AROUND: i64 = 6 * HOUR;
/// Pages asked for before a minute's rest: what the site lets one app ask in a minute (`STARTGG_TRIES`), and within the 50
/// outside calls an alarm of the site may make, which Riot's share.
const PAGES: i64 = 20;

/// What a version of the journal gives this: where things are kept, and what it knows of the sets.
pub trait Place {
    fn now_ms(&self) -> i64;
    /// Where `TABLE` is.
    fn db(&self) -> &dyn Db;
    fn note(&self, key: &str) -> Result<Option<String>>;
    fn set_note(&self, key: &str, value: &str) -> Result<()>;
    fn unset_note(&self, key: &str) -> Result<()>;
    /// The private sets that are over and started at `from` (ms) or later, in the order they started.
    fn over_since(&self, from: i64) -> Result<Vec<Over>>;
    /// Makes `marks` the journal's, now or soon. Answers those found homeless, as `put_in` does.
    fn put(&self, marks: &[TourneyRow]) -> Result<Vec<Homeless>>;
}

/// A mark no set holds exactly the games of, and when the first of those games started.
pub type Homeless = (i64, i64);

/// A private set that is over, as the rule takes it, and what the rule does not need of it.
pub struct Over {
    pub set: Yours,
    pub games: BTreeSet<String>,
    /// The same, in the order they were played: what a merge choice names.
    pub played: Vec<String>,
    /// Whose it is, and whether it is a merged set (`set_parts`): start.gg merges neither a merged set nor two accounts' sets.
    pub account: String,
    pub merged: bool,
    /// Its opponents: player id and when they were last asked for their name.
    pub opponents: Vec<(String, i64)>,
}

/// The sets that are private, or can turn out to be, by id.
pub type Sets = BTreeMap<String, Seen>;

/// What of a set says whether it has to be looked for again. Its mode and its score can come long after it is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub start: i64,
    /// When its last game was over.
    pub end: i64,
    pub games: i64,
    pub over: bool,
    pub private: bool,
    pub won: i64,
    pub lost: i64,
}

/// What to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Nothing until then. `None`: until something changes.
    Wait(Option<i64>),
    /// Whose profile this code is.
    Profile { code: String },
    /// A page of `player`'s bracket sets reported since `since_s`.
    Page { began: i64, player: i64, since_s: i64, page: i64 },
    /// These players' sets fit but for the name: they may be called something else now. Then `decide`, whoever answered.
    Names { began: i64, players: Vec<String> },
}

/// What the player is shown of their profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub profile: String,
    pub sets: i64,
    pub tourneys: i64,
    pub looking: bool,
    pub trouble: bool,
    /// Not connected: start.gg knows no such profile.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unknown: bool,
}

/// `startgg_trouble` when start.gg knows no profile with the code that was given.
const UNKNOWN: &str = "unknown";
/// When it is out of reach.
const DOWN: &str = "1";
/// Raised when reading start.gg finds sets an older reading missed, or says more of them: a journal noted with another
/// looks at its whole history once.
pub const RULE: &str = "5";

/// A look still due. `from`: the start of the oldest set it is for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Look {
    /// How long after a set closed it comes.
    after: i64,
    at: i64,
    from: i64,
    /// When the first set it is for wanted it.
    first: i64,
}

/// The look under way: kept until all its pages are in.
#[derive(Debug, Serialize, Deserialize)]
struct Page {
    began: i64,
    /// When it goes on.
    at: i64,
    from: i64,
    next: i64,
    pages: i64,
    found: Vec<BracketSet>,
}

/// The marks of one journal.
pub struct Marks<'p, P>(pub &'p P);

impl<P: Place> Marks<'_, P> {
    // --- what the player asks ---------------------------------------------------------------------------

    pub fn connect(&self, user: &str, player: i64) -> Result<()> {
        self.batch(|| {
            self.forget()?;
            self.0.set_note("startgg_user", user)?;
            self.0.set_note("startgg_player", &player.to_string())?;
            self.look_now(0)
        })
    }

    /// The profile of `code`, whose player start.gg has yet to say.
    pub fn connect_later(&self, code: &str) -> Result<()> {
        self.batch(|| {
            self.forget()?;
            self.0.set_note("startgg_link", code)?;
            self.ask_profile_in(0)
        })
    }

    /// Whose profile `code` is; `None`: nobody's. Nothing once another was connected, or none.
    pub fn took_profile(&self, code: &str, player: Option<i64>) -> Result<()> {
        self.batch(|| match player {
            _ if !self.waits_for(code)? => Ok(()),
            Some(player) => self.connect(code, player),
            None => {
                self.forget()?;
                self.0.set_note("startgg_trouble", UNKNOWN)
            }
        })
    }

    /// Whether this is the profile whose player is still to be asked for.
    pub fn waits_for(&self, code: &str) -> Result<bool> {
        Ok(self.0.note("startgg_link")?.as_deref() == Some(code))
    }

    fn ask_profile_in(&self, wait_ms: i64) -> Result<()> {
        let now = self.0.now_ms();
        self.0.set_note("startgg_looks", &serde_json::to_string(&[Look { after: 0, at: now + wait_ms, from: 0, first: now }])?)
    }

    pub fn leave(&self) -> Result<()> {
        self.batch(|| self.forget())
    }

    /// This bracket set is not theirs, now or later.
    pub fn remove(&self, bracket_set: i64) -> Result<()> {
        self.batch(|| {
            if self.connected()? {
                // Its number is kept without a mark too: it never gets one.
                let sql = "INSERT INTO web_tourney(bracket_set, removed_at) VALUES (?1, ?2) \
                           ON CONFLICT(bracket_set) DO UPDATE SET removed_at = coalesce(removed_at, excluded.removed_at)";
                self.0.db().execute(sql, params![bracket_set, self.0.now_ms()])?;
            }
            self.put_back()
        })
    }

    pub fn undo(&self, bracket_set: i64) -> Result<()> {
        self.batch(|| {
            let db = self.0.db();
            db.execute("UPDATE web_tourney SET removed_at = NULL WHERE bracket_set = ?1 AND games IS NOT NULL", [bracket_set])?;
            if db.execute("DELETE FROM web_tourney WHERE bracket_set = ?1 AND games IS NULL", [bracket_set])? > 0 {
                self.look_now(0)?;
            }
            self.put_back()
        })
    }

    /// The bracket sets that are not theirs.
    pub fn removed(&self) -> Result<Vec<i64>> {
        self.0.db().rows("SELECT bracket_set FROM web_tourney WHERE removed_at IS NOT NULL ORDER BY bracket_set", [], |r| r.get(0))
    }

    /// `remove` and `undo` for those that are not so yet.
    pub fn remove_and_undo(&self, remove: &[i64], undo: &[i64]) -> Result<()> {
        let removed = self.removed()?;
        for bracket_set in remove.iter().filter(|id| !removed.contains(id)) {
            self.remove(*bracket_set)?;
        }
        for bracket_set in undo.iter().filter(|id| removed.contains(id)) {
            self.undo(*bracket_set)?;
        }
        Ok(())
    }

    fn forget(&self) -> Result<()> {
        for note in ["startgg_link", "startgg_user", "startgg_player", "startgg_looks", "startgg_page", "startgg_trouble", "startgg_rule"] {
            self.0.unset_note(note)?;
        }
        self.0.db().execute("DELETE FROM web_tourney", params![])?;
        self.put_back()
    }

    /// `None` when not connected.
    pub fn shown(&self) -> Result<Option<Shown>> {
        let trouble = self.0.note("startgg_trouble")?;
        let unknown = trouble.as_deref() == Some(UNKNOWN);
        let asking = self.0.note("startgg_link")?;
        let user = self.0.note("startgg_user")?.or_else(|| asking.clone()).or(unknown.then(String::new));
        let Some(user) = user else { return Ok(None) };
        let marked = "SELECT count(DISTINCT games), count(DISTINCT coalesce(tourney_id, tourney)) FROM web_tourney WHERE removed_at IS NULL";
        let (sets, tourneys) = self.0.db().query_row(marked, [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let trouble = trouble.is_some() && !unknown;
        let now = self.0.now_ms();
        let looking = asking.is_some() || self.under_way()?.is_some() || self.looks()?.iter().any(|look| look.at <= now);
        Ok(Some(Shown { profile: format!("start.gg/user/{user}"), sets, tourneys, looking: looking && !trouble, trouble, unknown }))
    }

    // --- when to look -----------------------------------------------------------------------------------

    /// The profile's code, and its player's number. `None` also while that is still asked for.
    pub fn profile(&self) -> Result<Option<(String, i64)>> {
        Ok(self.0.note("startgg_user")?.zip(self.player()?))
    }

    /// Whether whose profile it is, is still asked for.
    pub fn waiting(&self) -> Result<bool> {
        Ok(self.0.note("startgg_link")?.is_some())
    }

    pub fn connected(&self) -> Result<bool> {
        Ok(self.player()?.is_some())
    }

    fn player(&self) -> Result<Option<i64>> {
        Ok(self.0.note("startgg_player")?.and_then(|player| player.parse().ok()))
    }

    fn looks(&self) -> Result<Vec<Look>> {
        Ok(self.0.note("startgg_looks")?.map(|json| serde_json::from_str(&json)).transpose()?.unwrap_or_default())
    }

    /// Looks for the sets that started at `from` or later, `after` from now. One look is enough for sets that close
    /// within `SOON`.
    fn add_look(&self, after: i64, from: i64) -> Result<()> {
        if !self.connected()? {
            return Ok(());
        }
        let (mut looks, now) = (self.looks()?, self.0.now_ms());
        match looks.iter_mut().find(|look| look.after == after && now - look.first < SOON) {
            Some(look) => (look.at, look.from) = (now + after, look.from.min(from)),
            None => looks.push(Look { after, at: now + after, from, first: now }),
        }
        self.0.set_note("startgg_looks", &serde_json::to_string(&looks)?)
    }

    pub fn look_now(&self, from: i64) -> Result<()> {
        self.add_look(0, from)
    }

    /// Looks soon, and again once nothing is likely to be missing any more.
    pub fn look_after(&self, from: i64) -> Result<()> {
        self.add_look(SOON, from)?;
        self.add_look(SOON + DAY, from)
    }

    /// When the next look is due. Writes: queues the whole-history look once per `RULE`.
    pub fn next_look(&self) -> Result<Option<i64>> {
        let connected = self.connected()?;
        if !connected && self.0.note("startgg_link")?.is_none() {
            return Ok(None);
        }
        if connected && self.0.note("startgg_rule")?.as_deref() != Some(RULE) {
            self.look_now(0)?;
            self.0.set_note("startgg_rule", RULE)?;
        }
        match self.under_way()? {
            Some(page) => Ok(Some(page.at)),
            None => Ok(self.looks()?.iter().map(|look| look.at).min()),
        }
    }

    /// Looks for the sets that are over since `before`, and takes the mark off one that is no longer the same games.
    /// `marked`: the sets the journal has a mark of.
    pub fn sets_changed(&self, before: &Sets, after: &Sets, marked: &[String]) -> Result<()> {
        if marked.iter().any(|id| before.get(id).map(|was| was.games) != after.get(id).map(|set| set.games)) {
            self.put_back()?;
        }
        let changed = after.iter().filter(|(id, set)| set.over && set.private && before.get(*id) != Some(*set));
        // One that only lacked its mode or its score, and whose report is in by now.
        let in_by_now = self.0.now_ms() - SOON;
        let (late, over): (Vec<_>, Vec<_>) =
            changed.partition(|(id, set)| set.end <= in_by_now && before.get(*id).is_some_and(|was| was.over && was.games == set.games));
        if let Some(from) = late.iter().map(|(_, set)| set.start).min() {
            self.look_now(from)?;
        }
        match over.iter().map(|(_, set)| set.start).min() {
            Some(from) => self.look_after(from),
            None => Ok(()),
        }
    }

    // --- the marks --------------------------------------------------------------------------------------

    /// The bracket sets that are some set's.
    pub fn rows(&self) -> Result<Vec<TourneyRow>> {
        let sql = format!("SELECT bracket_set, games, {} FROM web_tourney WHERE removed_at IS NULL ORDER BY bracket_set", TourneyRow::COLUMNS);
        self.0.db().rows(&sql, [], TourneyRow::read)
    }

    /// Fills the journal's copy. A mark whose games are no longer one set goes, and its set is looked for again.
    pub fn put_back(&self) -> Result<()> {
        for (homeless, start) in self.0.put(&self.rows()?)? {
            self.0.db().execute("DELETE FROM web_tourney WHERE bracket_set = ?1", [homeless])?;
            self.look_now(start)?;
        }
        Ok(())
    }

    // --- a look -----------------------------------------------------------------------------------------

    fn under_way(&self) -> Result<Option<Page>> {
        Ok(self.0.note("startgg_page")?.map(|json| serde_json::from_str(&json)).transpose()?)
    }

    fn keep(&self, page: &Page) -> Result<()> {
        self.0.set_note("startgg_page", &serde_json::to_string(page)?)
    }

    /// Goes on with the look that is due. One with nothing left to ask is decided here.
    pub fn step(&self) -> Result<Step> {
        let (now, due) = (self.0.now_ms(), self.next_look()?);
        if due.is_none_or(|at| at > now) {
            return Ok(Step::Wait(due));
        }
        if let Some(code) = self.0.note("startgg_link")? {
            return Ok(Step::Profile { code });
        }
        let Some(player) = self.player()? else { return Ok(Step::Wait(None)) };
        let page = match self.under_way()? {
            Some(page) => page,
            None => {
                let due = self.looks()?.into_iter().filter(|look| look.at <= now).map(|look| look.from).min().unwrap_or(0);
                let oldest = self.0.over_since(due)?.first().map(|over| over.set.start * 1000);
                let page = Page { began: now, at: now, from: oldest.unwrap_or(0), next: 1, pages: 1, found: Vec::new() };
                if oldest.is_none() {
                    self.batch(|| self.end_look(&page))?;
                    return Ok(Step::Wait(self.next_look()?));
                }
                self.keep(&page)?;
                page
            }
        };
        if page.next <= page.pages {
            // Every set of the span was reported after this.
            return Ok(Step::Page { began: page.began, player, since_s: (page.from - HOUR) / 1000, page: page.next });
        }
        let players = self.new_names(&page)?;
        if !players.is_empty() {
            return Ok(Step::Names { began: page.began, players });
        }
        self.decide(page.began)?;
        Ok(Step::Wait(self.next_look()?))
    }

    /// Whether the look that began then still goes on: the answer to what it asked may come after its end.
    pub fn goes_on(&self, began: i64) -> Result<bool> {
        Ok(self.under_way()?.is_some_and(|page| page.began == began))
    }

    /// The page asked for last, and how many there are.
    pub fn took_page(&self, began: i64, sets: Vec<BracketSet>, pages: i64) -> Result<()> {
        let Some(mut page) = self.under_way()?.filter(|page| page.began == began) else { return Ok(()) };
        // A set reported meanwhile moves the others on by one.
        let known: BTreeSet<i64> = page.found.iter().map(|b| b.set.id).collect();
        page.found.extend(sets.into_iter().filter(|b| !known.contains(&b.set.id)));
        (page.next, page.pages) = (page.next + 1, pages);
        if page.next <= pages && (page.next - 1) % PAGES == 0 {
            page.at = self.0.now_ms() + MINUTE;
        }
        self.keep(&page)
    }

    /// No answer: what is under way goes on in `wait_ms`, from where it is. `trouble`: and the player is told. False when
    /// nothing is.
    pub fn put_off(&self, wait_ms: i64, trouble: bool) -> Result<bool> {
        if self.0.note("startgg_link")?.is_some() {
            self.ask_profile_in(wait_ms)?;
        } else if let Some(mut page) = self.under_way()? {
            page.at = self.0.now_ms() + wait_ms;
            self.keep(&page)?;
        } else {
            return Ok(false);
        }
        if trouble {
            self.0.set_note("startgg_trouble", DOWN)?;
        }
        Ok(true)
    }

    /// The sets looked at and the ones `AROUND` them, and where the first begin.
    fn over_around(&self, page: &Page) -> Result<(Vec<Over>, usize)> {
        let over = self.0.over_since(page.from - AROUND)?;
        let first = over.partition_point(|set| set.set.start < page.from / 1000);
        Ok((over, first))
    }

    /// What the rule says of `over` and the bracket sets found that are up for it: not one taken off, nor one that is
    /// an older set's.
    fn found<'a>(&self, over: &[Over], page: &'a Page) -> Result<(Found, Vec<&'a BracketSet>)> {
        let mut not = self.0.db().rows("SELECT bracket_set FROM web_tourney WHERE removed_at IS NOT NULL", [], |r| r.get(0))?;
        not.extend(self.rows()?.iter().filter(|mark| !of_any(mark, over)).map(|mark| mark.bracket_set));
        let open: Vec<&BracketSet> = page.found.iter().filter(|b| !not.contains(&b.set.id)).collect();
        let yours: Vec<Yours> = over.iter().map(|o| o.set.clone()).collect();
        let theirs: Vec<_> = open.iter().map(|b| b.set.clone()).collect();
        // Every mark's bracket set this look still has, also those of older sets: the tournaments the player is known in.
        let marked: BTreeSet<i64> = self.rows()?.iter().map(|mark| mark.bracket_set).collect();
        let marked: Vec<_> = page.found.iter().filter(|b| marked.contains(&b.set.id)).map(|b| b.set.clone()).collect();
        Ok((matched(&yours, &theirs, &marked, self.0.now_ms() / 1000), open))
    }

    /// Those whose sets fit but for the name, unless they were asked since they played.
    fn new_names(&self, page: &Page) -> Result<Vec<String>> {
        let (over, first) = self.over_around(page)?;
        let (found, _) = self.found(&over, page)?;
        let mut players = Vec::new();
        for (k, _) in found.other_name.into_iter().filter(|(k, _)| *k >= first) {
            for (player, asked_at) in over[k].opponents.iter().filter(|(player, _)| !player.starts_with(DELETED)) {
                if asked_at / 1000 < over[k].set.end && !players.contains(player) {
                    players.push(player.clone());
                }
            }
        }
        Ok(players)
    }

    /// Everything is in: what the rule says replaces the marks of the sets looked at.
    pub fn decide(&self, began: i64) -> Result<()> {
        self.batch(|| {
            let Some(page) = self.under_way()?.filter(|page| page.began == began) else { return Ok(()) };
            let (over, first) = self.over_around(&page)?;
            let (found, open) = self.found(&over, &page)?;
            let stored = self.rows()?;
            let (mut before, others): (Vec<TourneyRow>, _) = stored.iter().cloned().partition(|mark| of_any(mark, &over[first..]));
            // The name fitted when the mark was made, and no longer does: they changed it, or were forgotten.
            let renamed = |mark: &&TourneyRow| {
                let k = over.iter().position(|set| set.games.iter().eq(&mark.games));
                let x = open.iter().position(|bracket| bracket.set.id == mark.bracket_set);
                k.zip(x).is_some_and(|(k, x)| {
                    let unpaired = found.pairs.iter().all(|(set, bracket)| *set != k && *bracket != x);
                    unpaired && over[k].set.opponents.is_disjoint(&open[x].set.opponents)
                })
            };
            let mut fresh = Vec::new();
            for &(k, x) in found.pairs.iter().filter(|(k, _)| *k >= first) {
                match found.merges.iter().find(|(earlier, later)| [*earlier, *later].contains(&k)) {
                    // The later half's mark is the earlier half's.
                    Some(&(earlier, _)) if earlier != k => {}
                    Some(&(_, later)) => fresh.extend(self.merged(open[x], &over[k], &over[later])?),
                    None => fresh.push(row(open[x], &over[k].games)),
                }
            }
            fresh.extend(before.iter().filter(renamed).cloned());
            // What is said of an event is said of every mark of it, also those of sets this look is not for.
            let removed = self.removed()?;
            let said: Vec<&BracketSet> = page.found.iter().filter(|bracket| !removed.contains(&bracket.set.id)).collect();
            let of_event = |mark: &TourneyRow| said.iter().any(|bracket| same_event(mark, bracket));
            for mark in others.into_iter().filter(of_event) {
                if fresh.iter().all(|new| new.bracket_set != mark.bracket_set) {
                    fresh.push(mark.clone());
                }
                before.push(mark);
            }
            let mut fresh: Vec<TourneyRow> = fresh.into_iter().map(|mark| stamped(mark, &said, &stored)).collect();
            fresh.sort_by_key(|mark| mark.bracket_set);
            before.sort_by_key(|mark| mark.bracket_set);
            let emptied = "UPDATE web_tourney SET games = NULL, series_key = NULL, series_name = NULL, tourney = NULL, round = NULL, \
                           url = NULL, at = NULL, event = NULL, event_id = NULL, tourney_id = NULL, placement = NULL, \
                           entrants = NULL, place_final = NULL, icon = NULL WHERE removed_at IS NOT NULL AND games IS NOT NULL";
            self.0.db().execute(emptied, params![])?;
            if fresh != before {
                self.replace(&before, &fresh)?;
            }
            self.end_look(&page)?;
            // A report can take some minutes.
            let marks = self.rows()?;
            let recent = self.0.now_ms() - AGAIN_UNTIL;
            let unmarked = over[first..].iter().filter(|o| o.set.end * 1000 > recent && !marks.iter().any(|mark| of_any(mark, std::slice::from_ref(o))));
            if let Some(start) = unmarked.map(|o| o.set.start * 1000).min() {
                self.add_look(SOON, start)?;
            }
            // A set this new may still be reported, and no other look may be due for it.
            let day_ago = self.0.now_ms() - DAY;
            let newest = over[first..].iter().filter(|o| o.set.end * 1000 > day_ago).map(|o| o.set.start * 1000).min();
            let looks = self.looks()?;
            if let Some(start) = newest.filter(|start| !looks.iter().any(|look| look.after == SOON + DAY && look.from <= start + 999)) {
                self.add_look(SOON + DAY, start)?;
            }
            self.ask_again(&marks)
        })
    }

    /// Looks again for the events of `marks` whose placement is not final yet.
    fn ask_again(&self, marks: &[TourneyRow]) -> Result<()> {
        let mut events: BTreeMap<_, Vec<&TourneyRow>> = BTreeMap::new();
        for mark in marks {
            events.entry(mark.bracket()).or_default().push(mark);
        }
        // As its newest mark says: an older one of an event with no number keeps what was said then.
        let is_open = |event: &Vec<&TourneyRow>| {
            let newest = event.iter().max_by_key(|mark| (mark.at, mark.bracket_set));
            newest.is_some_and(|mark| mark.placement.is_none() || mark.place_final != Some(true))
        };
        events.retain(|_, event| is_open(event));
        if events.is_empty() {
            return Ok(());
        }
        let now = self.0.now_ms();
        let over = self.0.over_since(now - OPEN_FOR)?;
        let last_of = |event: &Vec<&TourneyRow>| {
            let of_event = over.iter().filter(|set| event.iter().any(|mark| of_any(mark, std::slice::from_ref(set))));
            of_event.map(|set| (set.set.end * 1000, set.set.start * 1000)).max().filter(|(end, _)| *end > now - OPEN_FOR)
        };
        let last: Vec<(i64, i64)> = events.values().filter_map(last_of).collect();
        let Some(from) = last.iter().map(|(_, start)| *start).min() else { return Ok(()) };
        let after = if last.iter().any(|(end, _)| *end > now - OPEN_HOURLY) { HOUR } else { DAY };
        if self.looks()?.iter().any(|look| look.at <= now + after && look.from <= from + 999) {
            return Ok(());
        }
        self.add_look(after, from)
    }

    /// One bracket set over two sets of the player's: its mark over both, and the merge choice written first, in the same
    /// batch, so the journal is one set of those games when the mark is put in. Nothing while a Split holds those games:
    /// the player said they are two. Nor for a merged set (its lobbies would be lost) or two accounts' sets (never one set).
    fn merged(&self, bracket: &BracketSet, earlier: &Over, later: &Over) -> Result<Option<TourneyRow>> {
        let db = self.0.db();
        let groups = vec![earlier.played.clone(), later.played.clone()];
        if earlier.merged || later.merged || earlier.account != later.account || merges::split_holds(&merges::all(db)?, &groups) {
            return Ok(None);
        }
        // Once the journal follows it, a look finds one set there and writes nothing.
        let at = merges::press_at(db, self.0.now_ms())?;
        merges::add(db, &merges::Choice { at, kind: merges::Kind::Merge, by: merges::By::Startgg, groups }, false)?;
        Ok(Some(row(bracket, &earlier.games.union(&later.games).cloned().collect())))
    }

    fn replace(&self, before: &[TourneyRow], fresh: &[TourneyRow]) -> Result<()> {
        for mark in before {
            self.0.db().execute("DELETE FROM web_tourney WHERE bracket_set = ?1", [mark.bracket_set])?;
        }
        for mark in fresh {
            let sql = format!(
                "INSERT OR REPLACE INTO web_tourney(bracket_set, games, {}) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                TourneyRow::COLUMNS
            );
            let mut row = params![mark.bracket_set, serde_json::to_string(&mark.games)?];
            row.extend(mark.told());
            self.0.db().execute(&sql, row)?;
        }
        self.put_back()
    }

    fn end_look(&self, page: &Page) -> Result<()> {
        let left: Vec<Look> = self.looks()?.into_iter().filter(|look| look.at > page.began).collect();
        self.0.set_note("startgg_looks", &serde_json::to_string(&left)?)?;
        self.0.unset_note("startgg_page")?;
        self.0.unset_note("startgg_trouble")
    }

    fn batch(&self, mut work: impl FnMut() -> Result<()>) -> Result<()> {
        self.0.db().batch(&mut work)
    }
}

/// Whether the mark is of one of these sets.
fn of_any(mark: &TourneyRow, over: &[Over]) -> bool {
    over.iter().any(|set| mark.games.iter().any(|game| set.games.contains(game)))
}

/// Whether a mark is of the event `bracket` was played in. One with no event yet is only of its own bracket set.
fn same_event(mark: &TourneyRow, bracket: &BracketSet) -> bool {
    match mark.event_id {
        Some(event) => bracket.event_id == Some(event),
        None => bracket.set.id == mark.bracket_set,
    }
}

/// `mark` with the event its own bracket set names now, and what that event's newest set says of it; what that one lacks is
/// the newest `stored`.
fn stamped(mut mark: TourneyRow, said: &[&BracketSet], stored: &[TourneyRow]) -> TourneyRow {
    if let Some(own) = said.iter().find(|bracket| bracket.set.id == mark.bracket_set) {
        (mark.event, mark.event_id) = (own.event.clone(), own.event_id);
    }
    let of_event = said.iter().filter(|bracket| same_event(&mark, bracket));
    let Some(newest) = of_event.max_by_key(|bracket| (bracket.set.reported, bracket.set.id)) else { return mark };
    let mut kept: Vec<&TourneyRow> = stored.iter().filter(|kept| same_event(kept, newest)).collect();
    kept.sort_by_key(|kept| std::cmp::Reverse((kept.at, kept.bracket_set)));
    TourneyRow {
        event: newest.event.clone(),
        tourney_id: Some(newest.set.tourney),
        placement: newest.placement.or_else(|| kept.iter().find_map(|kept| kept.placement)),
        entrants: newest.entrants.or_else(|| kept.iter().find_map(|kept| kept.entrants)),
        place_final: newest.place_final.or_else(|| kept.iter().find_map(|kept| kept.place_final)),
        icon: newest.icon.clone().or_else(|| kept.iter().find_map(|kept| kept.icon.clone())),
        ..mark
    }
}

/// `stamped` says the rest of it.
fn row(bracket: &BracketSet, games: &BTreeSet<String>) -> TourneyRow {
    TourneyRow {
        bracket_set: bracket.set.id,
        games: games.iter().cloned().collect(),
        series_key: bracket.series.key.clone(),
        series_name: bracket.series.name.clone(),
        tourney: bracket.tourney.clone(),
        round: bracket.round.clone(),
        url: bracket.url.clone(),
        at: bracket.set.reported * 1000,
        event: bracket.event.clone(),
        event_id: bracket.event_id,
        ..TourneyRow::default()
    }
}

/// Adds the columns a `web_tourney` was made before. A web journal is one writer: no lock is needed.
pub fn add_columns(db: &dyn Db) -> Result<()> {
    for (exist, add) in COLUMN_STEPS {
        if !db.query_row(exist, [], |r| r.get::<_, bool>(0))? {
            db.batch(&mut || db.run_script(add))?;
        }
    }
    Ok(())
}

// --- what a `Place` reads of a journal ----------------------------------------------------------------------

/// Whether a set is over: the game said so, or `quiet_at` is given and its last game was over by then.
const IS_OVER: &str = "(s.closed_at IS NOT NULL OR max(coalesce(g.ended_at, g.started_at)) <= ?1)";

/// The sets of the journal in `db` that `sets_changed` compares. `quiet_at`: when a set the game never closed had to have its
/// last game to be over now; 0 where every set is closed.
pub fn seen(db: &dyn Db, quiet_at: i64) -> Result<Sets> {
    let sql = format!(
        "SELECT s.series_id, s.started_at, max(coalesce(g.ended_at, g.started_at)), count(g.game_id), \
           {IS_OVER}, s.lobby IS NOT NULL, coalesce(s.wins, 0), coalesce(s.losses, 0) \
         FROM sets s JOIN games g ON g.series_id = s.series_id WHERE s.lobby = 'private' OR s.lobby IS NULL GROUP BY s.series_id"
    );
    let rows = db.rows(&sql, [quiet_at], |r| {
        let seen = Seen {
            start: r.get(1)?,
            end: r.get(2)?,
            games: r.get(3)?,
            over: r.get(4)?,
            private: r.get(5)?,
            won: r.get(6)?,
            lost: r.get(7)?,
        };
        Ok((r.get(0)?, seen))
    })?;
    Ok(rows.into_iter().collect())
}

/// The sets the journal in `db` has a mark of.
pub fn marked(db: &dyn Db) -> Result<Vec<String>> {
    db.rows("SELECT DISTINCT series_id FROM set_tourney", [], |r| r.get(0))
}

/// `Place::over_since` in the journal in `db`. `names`: a table of player, name and asked_at. `quiet_at`: as in `seen`.
pub fn over_since(db: &dyn Db, names: &str, from: i64, quiet_at: i64) -> Result<Vec<Over>> {
    let sql = format!(
        "SELECT s.started_at, max(coalesce(g.ended_at, g.started_at)), coalesce(s.wins, 0), coalesce(s.losses, 0), \
           json_group_array(g.game_id), \
           (SELECT json_group_array(json_array(t.value, coalesce(w.name, ''), coalesce(w.asked_at, 0))) FROM set_tags t \
              LEFT JOIN {names} w ON w.player = t.value WHERE t.series_id = s.series_id AND t.kind = 'opp'), \
           (SELECT json_group_array(game_id) FROM (SELECT game_id FROM games WHERE series_id = s.series_id ORDER BY started_at, game_id)), \
           s.account, EXISTS(SELECT 1 FROM set_parts p WHERE p.series_id = s.series_id) \
         FROM sets s JOIN games g ON g.series_id = s.series_id \
         WHERE s.lobby = 'private' AND s.started_at >= ?2 \
         GROUP BY s.series_id HAVING {IS_OVER} ORDER BY s.started_at, s.series_id"
    );
    db.rows(&sql, [quiet_at, from], |r| {
        let opponents: Vec<(String, String, i64)> = serde_json::from_str(&r.get::<_, String>(5)?)?;
        let set = Yours {
            start: r.get::<_, i64>(0)? / 1000,
            end: r.get::<_, i64>(1)? / 1000,
            won: r.get(2)?,
            lost: r.get(3)?,
            opponents: opponents.iter().map(|(_, name, _)| folded(name)).filter(|name| !name.is_empty()).collect(),
        };
        let opponents = opponents.into_iter().map(|(player, _, asked_at)| (player, asked_at)).collect();
        let played = serde_json::from_str(&r.get::<_, String>(6)?)?;
        let (account, merged) = (r.get(7)?, r.get(8)?);
        Ok(Over { set, games: serde_json::from_str(&r.get::<_, String>(4)?)?, played, account, merged, opponents })
    })
}

/// `Place::put` on a journal that can be written. The choices first: a start.gg merge is written in the same batch as its
/// mark, and the mark would find no set of its games before the merge.
pub fn put_in(journal: &mut Journal, marks: &[TourneyRow], choices: &[merges::Choice]) -> Result<Vec<Homeless>> {
    merges::bring(journal, choices)?;
    let mut homeless = Vec::new();
    for bracket_set in feed::put_tourneys(journal, marks)? {
        let games = marks.iter().find(|mark| mark.bracket_set == bracket_set).map(|mark| serde_json::to_string(&mark.games)).transpose()?;
        let start = "SELECT min(started_at) FROM games WHERE game_id IN (SELECT value FROM json_each(?1))";
        let start: Option<i64> = journal.connection().query_row(start, [games.unwrap_or_default()], |r| r.get(0))?;
        homeless.push((bracket_set, start.unwrap_or(0)));
    }
    Ok(homeless)
}
