//! What a player's journal does by itself, one alarm at a time: looks for new games, imports past ones,
//! asks for names.
//!
//! Anything may happen while it waits: another request, a restart, the player leaving. So each step is
//! safe to run twice, and after every wait it makes sure it is still wanted.

use futures_util::stream::{self, StreamExt, TryStreamExt};
use journal_core::api::{coded_id, exact_id, read_match, ApiMatch, DELETED};
use journal_core::ids::LogTime;
use journal_core::sets::SetGame;
use journal_core::summary::NormalizeError;
use journal_store::db::Value as Param;
use journal_store::feed::{self, Fed};
use journal_store::marks::Marks;
use journal_store::{Result, StoreError};
use serde_json::{json, Value};

use crate::forget;
use crate::host::Host;
use crate::index;
use crate::pace::{GateAsk, Kind};
use crate::player::{text, Player};
use crate::riot::{self, Account, Said};
use crate::sets::Told;

pub(crate) const MINUTE: i64 = 60_000;
pub(crate) const HOUR: i64 = 60 * MINUTE;

/// Riot lists this many matches and no more.
const IMPORT_MAX: usize = 1_000;
/// Matches, or names, asked for in one alarm.
const BATCH: usize = 10;
/// Kept matches read at a time: Cloudflare queues a seventh connection.
const READS: usize = 6;
/// A match that could not be fetched is tried again after this long.
const RETRY_MS: i64 = 10 * MINUTE;
/// How long a match may be listed and not given. Then it is given up.
const MISSING_FOR_MS: i64 = 6 * HOUR;
const TRIES: i64 = 5;
/// While games come in, names Riot could not give are asked for again after this long.
const NAMES_RETRY_MS: i64 = 10 * MINUTE;
/// New games are asked for from this long before the newest one's start.
const OVERLAP_MS: i64 = 2 * HOUR;
const NAME_LASTS_MS: i64 = 30 * 24 * HOUR;
/// What an import gets through in a minute.
const PER_MINUTE: i64 = 35;

/// Why an alarm's work stopped before its end.
pub(crate) enum Stop {
    /// It was begun in another life.
    Gone,
    /// No calls to Riot for now.
    Wait(i64),
    /// Riot does not answer, or something else failed: try again, less and less often.
    Trouble(String),
    /// Riot does not accept the key.
    Refused(u16),
}

impl From<StoreError> for Stop {
    fn from(e: StoreError) -> Stop {
        Stop::Trouble(e.to_string())
    }
}

/// An answer that gives nothing to go on with.
impl From<Said> for Stop {
    fn from(said: Said) -> Stop {
        match said {
            Said::Busy => Stop::Wait(MINUTE / 4),
            Said::Refused(status) => Stop::Refused(status),
            Said::Down(why) => Stop::Trouble(why),
            Said::Wrong(status) => Stop::Trouble(format!("Riot answered {status}")),
            Said::Found(_) | Said::Missing => Stop::Trouble("Riot answered something else".into()),
        }
    }
}

pub(crate) type Work<T> = std::result::Result<T, Stop>;

/// Which matches a batch is of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    Import,
    NewGames,
}

impl Of {
    fn kind(self) -> Kind {
        match self {
            Of::Import => Kind::Import,
            Of::NewGames => Kind::Visit,
        }
    }
}

/// A match's JSON, with whether Riot just gave it.
struct Fetched {
    id: String,
    json: String,
    fresh: bool,
}

impl<H: Host> Player<H> {
    /// Never fails: what went wrong is logged, and tried again.
    pub async fn alarm(&self) {
        if let Err(e) = self.one_alarm().await {
            self.host.log(&format!("alarm: {e}"));
            let _ = self.host.wake(self.host.now_ms() + MINUTE).await;
        }
    }

    async fn one_alarm(&self) -> Result<()> {
        if !self.alive()? {
            return Ok(());
        }
        self.add_tables()?;
        let outcome = self.work().await;
        if !self.alive()? {
            return Ok(());
        }
        self.look_if_wanted().await?;
        if !self.alive()? {
            return Ok(());
        }
        let (now, troubled) = (self.host.now_ms(), matches!(outcome, Err(Stop::Trouble(_))));
        let next = match outcome {
            Ok(next) => {
                self.unset("riot_trouble")?;
                next
            }
            Err(Stop::Gone) => None,
            Err(Stop::Wait(ms)) => Some(now + ms),
            Err(Stop::Trouble(why)) => {
                self.host.log(&format!("work: {why}"));
                let troubles = self.number("riot_trouble")?.unwrap_or(0) + 1;
                self.set("riot_trouble", troubles)?;
                // Nobody waits behind an import that is waiting itself.
                self.leave_line(&self.own_id()?).await?;
                Some(now + backoff_ms(troubles))
            }
            Err(Stop::Refused(status)) => {
                self.host.log(&format!("Riot refused the key: {status}"));
                self.set("riot_refused", 1)?;
                None
            }
        };
        // After trouble the look that was due may not have come about, and is still in the past.
        let look_again = self.still_awaited().await?.filter(|at| !troubled || *at > now);
        if !self.alive()? {
            return Ok(());
        }
        self.close_idle()?;
        match next.into_iter().chain(look_again).chain(self.next_look()?).min() {
            Some(at) => self.host.wake(at).await,
            None => Ok(()),
        }
    }

    /// One piece of work. Answers when the next is due.
    async fn work(&self) -> Work<Option<i64>> {
        let now = self.host.now_ms();
        self.check_sets().await?;
        if self.rebuild_due()? {
            self.rebuild_step().await?;
            return Ok(Some(now));
        }
        self.look_if_due(now)?;
        if self.meta("riot_refused")?.is_some() {
            return Ok(None);
        }
        if self.meta("poll_wanted")?.is_some() {
            self.poll().await?;
        }
        let mut waits = None;
        if self.importing("listing")? {
            match self.list().await {
                Err(Stop::Wait(ms)) => waits = Some(now + ms),
                done => done?,
            }
        }
        if waits.is_none() && self.names_come_first(now)? {
            match self.ask_names(Some(Kind::Import)).await {
                Ok(0) => {}
                Ok(_) => return Ok(Some(now)),
                Err(Stop::Wait(ms)) => waits = Some(now + ms),
                // The games don't wait for them.
                Err(Stop::Trouble(why)) => {
                    self.host.log(&format!("names: {why}"));
                    self.set("names_retry_at", now + NAMES_RETRY_MS)?;
                }
                Err(stop) => return Err(stop),
            }
        }
        if waits.is_none() && self.importing("fetching")? {
            match self.fetch(Of::Import, now).await {
                Ok(0) => {}
                Ok(_) => return Ok(Some(now)),
                Err(Stop::Wait(ms)) => waits = Some(now + ms),
                Err(stop) => return Err(stop),
            }
        }
        // Not while an import goes on: its older games would no longer fit in before newer ones.
        let in_line = self.number("ahead")?.unwrap_or(0) > 0;
        if (waits.is_none() || in_line) && (self.fetch(Of::NewGames, now).await? > 0 || self.ask_names(None).await? > 0) {
            return Ok(Some(now));
        }
        if waits.is_some() {
            return Ok(waits);
        }
        self.finish_import().await?;
        let of = if self.importing("fetching")? { "true" } else { self.matches_of(Of::NewGames)? };
        let retry = format!("SELECT min(retry_at) FROM web_matches WHERE state = 'listed' AND {of} AND ord <= ?1");
        Ok(self.db.query_row(&retry, [self.line_ends_at(now)?], |r| r.get(0))?)
    }

    /// Whether the import is at `stage` and not paused.
    pub(crate) fn importing(&self, stage: &str) -> Result<bool> {
        Ok(self.meta("import")?.as_deref() == Some(stage) && self.meta("import_paused")?.is_none())
    }

    /// Whether an import that is not paused still has games to bring.
    pub(crate) fn games_to_come(&self) -> Result<bool> {
        Ok(self.importing("listing")? || (self.importing("fetching")? && self.left_to_import()? > 0))
    }

    /// Whether the names of the import's games so far are asked for before its next games.
    fn names_come_first(&self, now: i64) -> Result<bool> {
        let retry_at = self.number("names_retry_at")?.unwrap_or(0);
        Ok(now >= retry_at && self.importing("fetching")? && self.left_to_import()? > 0)
    }

    /// An import is over once its games are in and their players' names asked for.
    async fn finish_import(&self) -> Work<()> {
        if self.importing("fetching")? && self.left_to_import()? == 0 && self.names_due()? == 0 {
            self.set("import", "done")?;
            self.changed()?;
            Marks(self).look_now(0)?;
        }
        let names_wait = self.names_due()? > BATCH as i64;
        if !self.games_to_come()? && !names_wait {
            self.leave_line(&self.own_id()?).await?;
        }
        Ok(())
    }

    /// Which rows of `web_matches` a batch takes. Once an import is over, what is left of it counts as new.
    fn matches_of(&self, of: Of) -> Result<&'static str> {
        let import = self.meta("import")?;
        let over = import.as_deref().is_none_or(|stage| stage == "done");
        Ok(match of {
            Of::Import => "ord < 0",
            Of::NewGames if over => "true",
            Of::NewGames => "ord > 0",
        })
    }

    // --- Riot -------------------------------------------------------------------------------------------

    /// How many of `count` calls may go out now.
    pub(crate) async fn calls(&self, kind: Kind, count: usize) -> Work<usize> {
        let life = self.life.get();
        let player = self.own_id()?;
        let answer = self.host.gate(GateAsk::Calls { player, kind, count }).await?;
        self.still(life)?;
        if kind != Kind::Visit {
            self.set("ahead", answer.ahead)?;
        }
        if answer.granted == 0 { Err(Stop::Wait(answer.wait_ms)) } else { Ok(answer.granted) }
    }

    pub(crate) async fn leave_line(&self, player: &str) -> Result<()> {
        if self.meta("ahead")?.is_some() {
            self.unset("ahead")?;
            self.host.gate(GateAsk::Leave { player: player.to_string() }).await?;
        }
        Ok(())
    }

    async fn riot(&self, path: &str) -> Work<Said> {
        let life = self.life.get();
        let said = riot::ask(&self.host, path).await;
        self.still(life)?;
        Ok(said)
    }

    /// A list of match ids.
    async fn ids(&self, kind: Kind, start: usize, since_s: Option<i64>) -> Work<Vec<String>> {
        self.calls(kind, 1).await?;
        match self.riot(&riot::match_ids(&self.own_id()?, start, since_s)).await? {
            Said::Found(body) => serde_json::from_str(&body).map_err(|_| Stop::Trouble("a match list that is none".into())),
            Said::Missing => Ok(Vec::new()),
            said => Err(said.into()),
        }
    }

    pub(crate) fn still(&self, life: u32) -> Work<()> {
        if self.life.get() == life && self.alive()? { Ok(()) } else { Err(Stop::Gone) }
    }

    pub(crate) fn own_id(&self) -> Result<String> {
        self.meta("player")?.ok_or_else(|| StoreError::Other("no player".into()))
    }

    // --- match lists ------------------------------------------------------------------------------------

    /// Lists the games since the newest one.
    async fn poll(&self) -> Work<()> {
        let connected = self.number("connected_at")?.unwrap_or(0);
        let newest = "SELECT max(started_ms) FROM web_matches";
        let newest: Option<i64> = self.db.query_row(newest, [], |r| r.get(0))?;
        let since = newest.map_or(connected, |at| connected.max(at - OVERLAP_MS));
        let mut found = Vec::new();
        loop {
            let page = self.ids(Kind::Visit, found.len(), Some(since / 1000)).await?;
            let known = page.iter().map(|id| self.listed(id)).collect::<Result<Vec<_>>>()?;
            let more = page.len() == riot::PAGE && !known.contains(&true);
            found.extend(page);
            if !more {
                break;
            }
        }
        let now = self.host.now_ms();
        self.in_batch(|| {
            let last = self.db.query_row("SELECT max(ord) FROM web_matches", [], |r| r.get::<_, Option<i64>>(0))?;
            let mut ord = last.unwrap_or(0).max(0);
            for id in found.iter().rev() {
                ord += 1;
                self.list_one(id, ord, now)?;
            }
            self.unset("poll_wanted")?;
            self.set("polled_at", now)
        })?;
        Ok(())
    }

    /// Lists every past game, each page kept before the next is asked for.
    async fn list(&self) -> Work<()> {
        loop {
            let start = self.number("import_listed")?.unwrap_or(0) as usize;
            let page = if start < IMPORT_MAX { self.ids(Kind::Import, start, None).await? } else { Vec::new() };
            let now = self.host.now_ms();
            self.in_batch(|| {
                if page.is_empty() {
                    return self.set("import", "fetching");
                }
                for (i, id) in page.iter().enumerate() {
                    self.list_one(id, -((start + i) as i64) - 1, now)?;
                }
                self.set("import_listed", start + page.len())
            })?;
            if page.is_empty() {
                return Ok(());
            }
        }
    }

    fn listed(&self, id: &str) -> Result<bool> {
        self.db.query_row("SELECT count(*) FROM web_matches WHERE match_id = ?1", [id], |r| r.get::<_, i64>(0)).map(|n| n > 0)
    }

    fn list_one(&self, id: &str, ord: i64, now: i64) -> Result<()> {
        let sql = "INSERT OR IGNORE INTO web_matches(match_id, ord, listed_at) VALUES (?1, ?2, ?3)";
        self.run(sql, vec![text(id), Param::Integer(ord), Param::Integer(now)]).map(drop)
    }

    // --- matches ----------------------------------------------------------------------------------------

    /// Fetches the next matches and feeds them to the journal. Answers how many it dealt with.
    /// `alarm_at`: when this alarm's work began.
    async fn fetch(&self, of: Of, alarm_at: i64) -> Work<usize> {
        let (life, now) = (self.life.get(), self.host.now_ms());
        let sql = format!(
            "SELECT match_id FROM web_matches WHERE state = 'listed' AND {} AND retry_at <= ?1 AND ord < ?2 ORDER BY ord LIMIT {BATCH}",
            self.matches_of(of)?
        );
        let ids: Vec<String> = self.db.rows(&sql, vec![Param::Integer(now), Param::Integer(self.line_ends_at(now)?)], |r| r.get(0))?;
        if ids.is_empty() {
            return Ok(0);
        }
        let kept = self.kept_matches(&ids).await?;
        self.still(life)?;
        let missing = kept.iter().filter(|json| json.is_none()).count();
        let mut calls = match missing {
            0 => 0,
            missing => match self.calls(of.kind(), missing).await {
                // What is kept already needs no call.
                Err(Stop::Wait(_)) if kept[0].is_some() => 0,
                calls => calls?,
            },
        };

        let (mut fetched, mut dealt, mut down, mut stop) = (Vec::new(), 0, Vec::new(), None);
        for (id, json) in ids.iter().zip(kept) {
            let (json, fresh) = match json {
                Some(json) => (json, false),
                // In order: one that must wait makes the rest wait.
                None if calls == 0 => break,
                None => {
                    calls -= 1;
                    match self.riot(&riot::one_match(id)).await? {
                        Said::Found(json) => (json, true),
                        Said::Missing if self.not_there_yet(id)? => break,
                        Said::Missing => {
                            self.not_there(id, now)?;
                            dealt += 1;
                            continue;
                        }
                        Said::Wrong(status) => {
                            self.unreadable(id, &format!("Riot answered {status}"), now)?;
                            dealt += 1;
                            continue;
                        }
                        Said::Down(why) => {
                            down.push((id, why));
                            // One match may be at fault; two in a row, and it is Riot.
                            if down.len() > 1 && dealt == 0 && fetched.is_empty() { break } else { continue }
                        }
                        said => {
                            stop = Some(said.into());
                            break;
                        }
                    }
                }
            };
            fetched.push(Fetched { id: id.clone(), json, fresh });
        }
        let mut riot_answers = dealt > 0 || fetched.iter().any(|f| f.fresh);
        dealt += fetched.len();
        self.keep_and_feed(of, fetched, life).await?;
        if !riot_answers && stop.is_none() && !down.is_empty() {
            let polled = self.number("polled_at")?.is_some_and(|at| at >= alarm_at);
            riot_answers = self.riot_gives_matches().await?.unwrap_or(polled);
        }
        for (id, why) in down {
            if riot_answers {
                self.failed(id, now)?;
            } else {
                stop = Some(Stop::Trouble(why));
            }
        }
        match stop {
            Some(stop) => Err(stop),
            None => Ok(dealt),
        }
    }

    /// Whether Riot answers for a match it has given before; `None` when there is none. If it does, one it fails to
    /// give is at fault itself. An answered match list says nothing of that: it can work while no match does.
    async fn riot_gives_matches(&self) -> Work<Option<bool>> {
        let Some(known) = self.last_of("fed")? else { return Ok(None) };
        self.calls(Kind::Visit, 1).await?;
        match self.riot(&riot::one_match(&known.game)).await? {
            Said::Found(_) | Said::Missing => Ok(Some(true)),
            Said::Down(_) | Said::Wrong(_) => Ok(Some(false)),
            said => Err(said.into()),
        }
    }

    /// The copies kept of `ids`, in that order. Only one that names this player: one made while they were forgotten does not.
    pub(crate) async fn kept_matches(&self, ids: &[String]) -> Result<Vec<Option<String>>> {
        let own = &format!("\"{}\"", exact_id(&self.own_id()?));
        let reads = ids.iter().map(|id| async move { Ok(self.host.kept_match(id).await?.filter(|json| json.contains(own))) });
        stream::iter(reads).buffered(READS).try_collect().await
    }

    /// Keeps the matches for everyone in them, then puts them in the journal.
    async fn keep_and_feed(&self, of: Of, fetched: Vec<Fetched>, life: u32) -> Work<()> {
        let own = exact_id(&self.own_id()?);
        let now = self.host.now_ms();
        let mut matches = Vec::new();
        let forgotten = if fetched.is_empty() { Vec::new() } else { forget::everyone(&self.host).await? };
        for Fetched { id, json, fresh } in fetched {
            let json = forget::without(&self.host, &forgotten, json).await?;
            self.still(life)?;
            let m = match read_match(&json, &own, &self.roster) {
                Ok(m) => m,
                Err(NormalizeError::NotAGame) => {
                    self.set_state(&id, "skipped")?;
                    continue;
                }
                Err(e) => {
                    self.unreadable(&id, &e.to_string(), now)?;
                    continue;
                }
            };
            // The index first: a kept match is always one the index can find.
            self.hold(&id, &m.set_game.players).await?;
            if fresh && self.life.get() == life {
                self.host.keep_match(&id, &json).await?;
            }
            if let Err(gone) = self.still(life) {
                // What it just wrote, the player leaving may not have seen.
                index::let_go(&self.host, &coded_id(&own), &id).await?;
                return Err(gone);
            }
            matches.push(m);
        }
        self.feed(of, matches).await
    }

    /// Writes into the index who played in a match, and that this journal holds it.
    async fn hold(&self, id: &str, players: &[String]) -> Result<()> {
        let own = self.own_id()?;
        let rows: Vec<String> = (0..players.len()).map(|i| format!("(?1, ?{}, ?{})", 2 * i + 2, 2 * i + 3)).collect();
        let sql = format!(
            "INSERT INTO match_players(match_id, player, holds) VALUES {} \
             ON CONFLICT(match_id, player) DO UPDATE SET holds = max(holds, excluded.holds)",
            rows.join(", ")
        );
        let mut params = vec![text(id)];
        for player in players {
            params.extend([text(player), Param::Integer(i64::from(*player == own))]);
        }
        self.host.index(&sql, params).await.map(drop)
    }

    async fn feed(&self, of: Of, mut matches: Vec<ApiMatch>) -> Work<()> {
        if matches.is_empty() {
            return Ok(());
        }
        matches.sort_by(|a, b| (a.started_ms, &a.record.game.0).cmp(&(b.started_ms, &b.record.game.0)));
        let own = self.own_id()?;
        let told = self.told_of(&matches).await?;
        let joins: Vec<Option<bool>> = told.iter().map(|told| told.joins).collect();
        // An import's end looks for all of its sets.
        let before = if of == Of::NewGames { Some(self.private_sets()?) } else { None };
        self.in_batch(|| {
            let left_out = if of == Of::Import { self.edge(&matches, &told)? } else { 0 };
            let (edge, whole) = matches.split_at(left_out);
            for m in edge {
                self.put_match(m, "edge")?;
            }
            let Some(mut journal) = self.journal() else {
                return Err(StoreError::Other("no journal to feed".into()));
            };
            let last = self.last_of("fed")?;
            let state = match feed::append(&mut journal, last.as_ref(), whole, &joins[left_out..])? {
                Fed::Done => {
                    if !whole.is_empty() {
                        self.told_end(told[told.len() - 1].end)?;
                    }
                    "fed"
                }
                Fed::Stale => {
                    self.set("rebuild", "wanted")?;
                    if let Some(first) = whole.first().filter(|_| before.is_some()) {
                        Marks(self).look_after(first.started_ms)?;
                    }
                    "stored"
                }
            };
            for m in whole {
                self.put_match(m, state)?;
                for player in m.set_game.players.iter().filter(|p| **p != own && !p.starts_with(DELETED)) {
                    self.run("INSERT OR IGNORE INTO web_names(player) VALUES (?1)", vec![text(player)])?;
                }
            }
            if let Some(before) = before.as_ref().filter(|_| state == "fed") {
                self.sets_changed(before)?;
            }
            self.changed()
        })?;
        Ok(())
    }

    /// How many of the import's oldest matches are of a set whose start the list does not reach.
    fn edge(&self, matches: &[ApiMatch], told: &[Told]) -> Result<usize> {
        if !self.cut_off()? || self.meta("edge_found")?.is_some() {
            return Ok(0);
        }
        let games: Vec<SetGame> = matches.iter().map(|m| m.set_game.clone()).collect();
        let (joins, first): (Vec<_>, Vec<_>) = told.iter().map(|told| (told.joins, told.first)).unzip();
        let left_out = feed::edge_len(self.last_of("edge")?.as_ref(), &games, &joins, &first);
        if left_out < games.len() {
            self.set("edge_found", 1)?;
        }
        Ok(left_out)
    }

    /// The newest match in `state`.
    pub(crate) fn last_of(&self, state: &str) -> Result<Option<SetGame>> {
        let sql = "SELECT set_game FROM web_matches WHERE state = ?1 ORDER BY started_ms DESC, match_id DESC LIMIT 1";
        let json: Vec<String> = self.db.rows(sql, [state], |r| r.get(0))?;
        json.first().map(|json| serde_json::from_str(json).map_err(|e| StoreError::Other(e.to_string()))).transpose()
    }

    pub(crate) fn put_match(&self, m: &ApiMatch, state: &str) -> Result<()> {
        let set_game = serde_json::to_string(&m.set_game).map_err(|e| StoreError::Other(e.to_string()))?;
        let sql = "UPDATE web_matches SET state = ?2, started_ms = ?3, set_game = ?4, retry_at = 0 WHERE match_id = ?1";
        self.run(sql, vec![text(&m.record.game.0), text(state), Param::Integer(m.started_ms), text(&set_game)]).map(drop)
    }

    pub(crate) fn set_state(&self, id: &str, state: &str) -> Result<()> {
        self.run("UPDATE web_matches SET state = ?2 WHERE match_id = ?1", vec![text(id), text(state)]).map(drop)
    }

    /// Riot lists the match and does not have it: not yet, or it never was one.
    fn not_there(&self, id: &str, now: i64) -> Result<()> {
        let sql = "UPDATE web_matches SET retry_at = ?2 + ?3, state = CASE WHEN listed_at < ?2 - ?4 OR EXISTS(\
                   SELECT 1 FROM web_matches later WHERE later.ord > web_matches.ord AND later.started_ms < ?2 - ?4) \
                   THEN 'skipped' ELSE state END WHERE match_id = ?1";
        let times = [now, RETRY_MS, MISSING_FOR_MS].map(Param::Integer);
        self.run(sql, [text(id)].into_iter().chain(times).collect()).map(drop)
    }

    /// A match Riot failed to give while it answered other things.
    fn failed(&self, id: &str, now: i64) -> Result<()> {
        let sql = "UPDATE web_matches SET tries = tries + 1, retry_at = ?2 WHERE match_id = ?1";
        self.run(sql, vec![text(id), Param::Integer(now + RETRY_MS)])?;
        let given_up = "SELECT tries >= ?2 AND listed_at <= ?3 FROM web_matches WHERE match_id = ?1";
        let params = vec![text(id), Param::Integer(TRIES), Param::Integer(now - MISSING_FOR_MS)];
        if self.db.query_row(given_up, params, |r| r.get(0))? { self.unreadable(id, "Riot could not give it", now) } else { Ok(()) }
    }

    pub(crate) fn unreadable(&self, id: &str, why: &str, now: i64) -> Result<()> {
        self.host.log(&format!("match {id}: {why}"));
        self.set_state(id, "unreadable")?;
        match self.journal() {
            Some(mut journal) => feed::unreadable(&mut journal, id, LogTime(now), why),
            None => Ok(()),
        }
    }

    // --- names ------------------------------------------------------------------------------------------

    const NAMES_DUE: &'static str = "FROM web_names WHERE (asked_at IS NULL OR asked_at < ?1)";

    fn names_due(&self) -> Result<i64> {
        let sql = format!("SELECT count(*) {}", Self::NAMES_DUE);
        self.db.query_row(&sql, [self.host.now_ms() - NAME_LASTS_MS], |r| r.get(0))
    }

    /// Asks for the next names, those never asked for first, then whoever was met last. Answers how many. `of`: what
    /// the calls count as; `None`, a visit's when they are few.
    async fn ask_names(&self, of: Option<Kind>) -> Work<usize> {
        let due = self.names_due()? as usize;
        if due == 0 {
            return Ok(0);
        }
        let kind = of.unwrap_or(if due > BATCH { Kind::Names } else { Kind::Visit });
        let calls = self.calls(kind, due.min(BATCH)).await?;
        let sql = format!(
            "WITH met AS MATERIALIZED (SELECT p.value AS player, max(m.started_ms) AS last \
               FROM web_matches m, json_each(m.set_game, '$.players') p GROUP BY p.value) \
             SELECT player FROM (SELECT player, asked_at {}) LEFT JOIN met USING (player) \
             ORDER BY asked_at IS NOT NULL, last DESC LIMIT {calls}",
            Self::NAMES_DUE
        );
        let oldest = self.host.now_ms() - NAME_LASTS_MS;
        let players: Vec<String> = self.db.rows(&sql, [oldest], |r| r.get(0))?;
        let (mut asked, mut down) = (0, Vec::new());
        for player in players {
            match self.ask_name(&player).await {
                Ok(()) => asked += 1,
                Err(Stop::Trouble(why)) => {
                    down.push(why);
                    // One name may be at fault; two before any other, and it is Riot.
                    if down.len() > 1 && asked == 0 { break }
                }
                Err(stop) => return Err(stop),
            }
        }
        match down.pop() {
            Some(why) if asked == 0 => Err(Stop::Trouble(why)),
            _ => Ok(asked),
        }
    }

    /// Asks Riot what a player is called now. The gate has let the call out.
    pub(crate) async fn ask_name(&self, player: &str) -> Work<()> {
        let name = match self.riot(&riot::account_by_id(player)).await? {
            Said::Found(body) => serde_json::from_str::<Account>(&body).ok().and_then(|a| a.riot_id()),
            Said::Missing | Said::Wrong(_) => None,
            said => return Err(said.into()),
        };
        let now = self.host.now_ms();
        match name {
            Some(name) => {
                self.put_name(player, &name, now)?;
                self.changed()?;
            }
            None => drop(self.run("UPDATE web_names SET asked_at = ?2 WHERE player = ?1", vec![text(player), Param::Integer(now)])?),
        }
        Ok(())
    }

    // --- progress ---------------------------------------------------------------------------------------

    /// An import's matches not tried yet.
    pub(crate) fn left_to_import(&self) -> Result<i64> {
        self.db.query_row(
            "SELECT count(*) FROM web_matches WHERE state = 'listed' AND ord < 0 AND retry_at = 0",
            [],
            |r| r.get(0),
        )
    }

    /// Whether Riot had more games than it lists.
    fn cut_off(&self) -> Result<bool> {
        Ok(self.number("import_listed")?.unwrap_or(0) >= IMPORT_MAX as i64)
    }

    /// The journal has every game since then.
    pub(crate) fn games_from(&self) -> Result<LogTime> {
        let connected = self.number("connected_at")?.unwrap_or(0);
        if self.meta("import")?.as_deref() != Some("done") {
            return Ok(LogTime(connected));
        }
        if !self.cut_off()? {
            return Ok(LogTime(0));
        }
        let oldest: Option<i64> = self.db.query_row("SELECT min(started_at) FROM games", [], |r| r.get(0))?;
        Ok(LogTime(oldest.unwrap_or(connected)))
    }

    /// Where the import is; null when none was asked for.
    pub(crate) fn import_progress(&self) -> Result<Value> {
        let Some(stage) = self.meta("import")? else { return Ok(Value::Null) };
        let left = self.left_to_import()?;
        let total = self.number("import_listed")?.unwrap_or(0);
        let ahead = self.number("ahead")?.unwrap_or(0);
        let count = |sql: &str| self.db.query_row(sql, [], |r| r.get::<_, i64>(0));
        let to_name = count("SELECT count(*) FROM web_names, web_meta WHERE key = 'player' AND player <> value")?;
        let names_due = self.names_due()?;
        // The games to come bring new names at the rate of those so far, and no more than one each.
        let names_to_come = (left * to_name).checked_div(total - left).unwrap_or(0).min(left);
        let state = match stage.as_str() {
            "done" => "done",
            _ if self.meta("import_paused")?.is_some() => "paused",
            "fetching" if left == 0 => "names",
            _ if ahead > 0 => "waiting",
            "listing" => "listing",
            _ => "running",
        };
        let span = "SELECT min(started_ms), max(started_ms) FROM web_matches WHERE ord < 0 AND state IN ('fed', 'stored')";
        let (from, up_to): (Option<i64>, Option<i64>) = self.db.query_row(span, [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let trouble = self.meta("riot_trouble")?.is_some() || self.meta("riot_refused")?.is_some();
        Ok(json!({
            "state": state,
            "done": total - left,
            "total": total,
            "cutOff": self.cut_off()?,
            "fromMs": from,
            "upToMs": up_to,
            "minutesLeft": (left + names_due + names_to_come + PER_MINUTE - 1) / PER_MINUTE,
            "ahead": ahead,
            "named": to_name - names_due,
            "toName": to_name,
            "trouble": trouble,
        }))
    }
}

/// 30 s, then twice as long each time, up to 5 minutes.
fn backoff_ms(troubles: i64) -> i64 {
    (30_000i64 << (troubles - 1).clamp(0, 10)).min(5 * MINUTE)
}
