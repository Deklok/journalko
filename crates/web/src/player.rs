//! One player's journal: what its Durable Object does when asked. `work` is what it does by itself.

use std::cell::Cell;
use std::rc::Rc;

use journal_core::api::exact_id;
use journal_core::ids::LogTime;
use journal_core::roster::Roster;
use journal_store::db::{Db, OptionalExtension, Value as Param};
use journal_store::feed;
use journal_store::journal::Journal;
use journal_store::marks::{self, Marks};
use journal_store::views::public::{Choices, PublicNames};
use journal_store::views::words::Lang;
use journal_store::views::{dispatch, Reader, ViewCtx};
use journal_store::{Result, StoreError};
use serde_json::{json, Value};

use crate::host::{Act, Host, PlayerCall, Shows};

/// Sets on one page of the history.
const PAGE_SIZE: u32 = 100;
/// New games are looked for at most this often.
const POLL_EVERY_MS: i64 = 60_000;

/// The player's own tables, beside the journal's. They and the kept matches are the truth: the journal's
/// tables are made from them.
///
/// `web_matches.ord`: the order matches are fetched in, an import's below 0. `state`: `listed`, not
/// fetched; `stored`, fetched but not in the journal, which needs rebuilding; `fed`, in the journal;
/// `skipped`, not a game; `unreadable`; `edge`, of the oldest set of a list that was cut off.
///
/// `web_lab`: training games, from the player's PCs.
const TABLES: &str = "
CREATE TABLE IF NOT EXISTS web_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS web_matches(match_id TEXT PRIMARY KEY, ord INTEGER NOT NULL, state TEXT NOT NULL DEFAULT 'listed',
  started_ms INTEGER, listed_at INTEGER NOT NULL, tries INTEGER NOT NULL DEFAULT 0, retry_at INTEGER NOT NULL DEFAULT 0,
  set_game TEXT) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS web_names(player TEXT PRIMARY KEY, name TEXT, at INTEGER, asked_at INTEGER) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS web_lab(game_id TEXT PRIMARY KEY, series_id TEXT NOT NULL, started_at INTEGER NOT NULL,
  ended_at INTEGER NOT NULL, active_ms INTEGER NOT NULL, point TEXT, assist TEXT, fuse TEXT) WITHOUT ROWID;
";

pub struct Player<H> {
    pub(crate) db: Rc<dyn Db>,
    pub(crate) host: H,
    pub(crate) roster: Roster,
    /// Moves on when whatever is under way must stop: it was begun in another life.
    pub(crate) life: Cell<u32>,
    /// `TABLES` ran on this journal since the object was loaded.
    has_tables: Cell<bool>,
}

impl<H: Host> Player<H> {
    pub fn new(db: Rc<dyn Db>, host: H) -> Player<H> {
        Player { db, host, roster: Roster::bundled(), life: Cell::new(0), has_tables: Cell::new(false) }
    }

    pub async fn call(&self, call: &PlayerCall) -> Result<Value> {
        self.add_tables()?;
        let answer = self.act(call).await?;
        if let Some(at) = self.next_look()? {
            self.host.wake(at).await?;
        }
        Ok(answer)
    }

    async fn act(&self, call: &PlayerCall) -> Result<Value> {
        match &call.act {
            Act::Me => {
                self.connect(&call.player).await?;
                self.look_for_games().await?;
                self.me()
            }
            Act::Poll => {
                self.connect(&call.player).await?;
                self.unset("riot_refused")?;
                self.look_for_games().await?;
                Ok(Value::Null)
            }
            Act::View { name, args, lang } => self.view(name, args, lang.as_deref()),
            Act::MainTeam { team } => self.set_main_team(team),
            Act::AppMainTeam { team } => self.main_team_of_app(team.as_deref()),
            Act::Public { what, choices, who, forgotten, lang } => {
                let who = self.without_forgotten(what, choices, who, forgotten).await?;
                self.public(what, choices, &who, lang.as_deref())
            }
            Act::Import => {
                if self.meta("import")?.is_none() {
                    self.set("import", "listing")?;
                }
                self.go_on().await
            }
            Act::Continue => self.go_on().await,
            Act::Pause => {
                self.set("import_paused", 1)?;
                self.leave_line(&call.player).await?;
                self.host.wake(self.host.now_ms()).await?;
                self.me()
            }
            Act::Reported { last } => {
                if self.alive()? {
                    self.reported(last.as_ref()).await?;
                }
                Ok(Value::Null)
            }
            Act::Lab { games, gone } => self.keep_lab(games, gone).map(Value::Bool),
            Act::Startgg(ask) => {
                self.startgg(ask)?;
                self.me()
            }
            Act::Merge { series, with } => {
                self.merge(series, with.as_deref())?;
                self.me()
            }
            Act::AppChoices { choices } => self.choices_of_app(choices),
            Act::Share(share) => self.share(share),
            Act::PastGames(ask) => self.past_games(ask).await,
            Act::Disconnect => self.leave(&call.player).await.map(|()| Value::Null),
            Act::Scrub { player, alias } => self.scrub(player, alias).await.map(|()| Value::Null),
            Act::MovingOut => self.moving_out(),
            Act::MovingIn { carry } => {
                self.connect(&call.player).await?;
                self.moving_in(carry.as_ref()).map(|()| Value::Null)
            }
            Act::MovedOut => self.moved_out().await.map(|()| Value::Null),
        }
    }

    async fn go_on(&self) -> Result<Value> {
        self.unset("import_paused")?;
        self.host.wake(self.host.now_ms()).await?;
        self.me()
    }

    /// Compares the sets here with what PCs say of them in the next piece of work, and looks for the game that just ended.
    async fn reported(&self, last: Option<&(String, i64)>) -> Result<()> {
        if let Some((game, ended_ms)) = last {
            self.await_game(game, *ended_ms)?;
        }
        // A number that moves on: work that read it before this call must not take the mark away.
        self.count_up("check_sets")?;
        self.host.wake(self.host.now_ms()).await
    }

    /// Whether a connected player's journal is here.
    pub(crate) fn alive(&self) -> Result<bool> {
        let made = "SELECT 1 FROM sqlite_master WHERE name = 'web_meta'";
        if self.db.query_row(made, [], |_| Ok(())).optional()?.is_none() {
            return Ok(false);
        }
        Ok(self.meta("player")?.is_some() && self.meta("leaving")?.is_none())
    }

    /// A journal made before one of `TABLES` was thought of gets it. Where there is no journal none is begun: `alive` takes
    /// `web_meta` for one.
    pub(crate) fn add_tables(&self) -> Result<()> {
        if !self.has_tables.get() && self.alive()? {
            self.make_tables()?;
            self.has_tables.set(true);
        }
        Ok(())
    }

    fn make_tables(&self) -> Result<()> {
        self.db.run_script(TABLES)?;
        self.db.run_script(marks::TABLE)?;
        self.db.run_script(journal_store::merges::TABLE)?;
        marks::add_event_columns(&*self.db)
    }

    /// Makes an empty journal for a player the index says is connected. Fails for any other.
    pub(crate) async fn connect(&self, player: &str) -> Result<()> {
        if self.alive()? {
            return Ok(());
        }
        let life = self.life.get();
        let sql = "SELECT name, tag, connected_at FROM players WHERE player = ?1 AND leaving = 0";
        let rows = self.host.index(sql, vec![Param::Text(player.to_string())]).await?;
        let row = rows.first().filter(|_| self.life.get() == life);
        let row = row.ok_or_else(|| StoreError::Other("not connected".into()))?;
        if self.alive()? {
            return Ok(());
        }
        let (name, tag): (String, String) = (row.get(0)?, row.get(1)?);
        let now = self.host.now_ms();
        self.in_batch(|| {
            self.make_tables()?;
            self.set("player", player)?;
            self.set("connected_at", row.get::<_, i64>(2)?)?;
            self.begin_journal(player)?;
            self.put_name(player, &format!("{name}#{tag}"), now)
        })
    }

    pub(crate) fn begin_journal(&self, player: &str) -> Result<()> {
        let mut journal = Journal::create_over(Rc::clone(&self.db))?;
        feed::begin(&mut journal, player, LogTime(self.number("connected_at")?.unwrap_or(0)))
    }

    /// Marks that new games are wanted, and wakes the work that gets them.
    async fn look_for_games(&self) -> Result<()> {
        let now = self.host.now_ms();
        let due = self.number("poll_asked_at")?.is_none_or(|at| now - at >= POLL_EVERY_MS);
        if due {
            self.set("poll_asked_at", now)?;
            self.set("poll_wanted", 1)?;
        }
        if due || self.rebuilding()? {
            self.host.wake(now).await?;
        }
        Ok(())
    }

    pub(crate) fn me(&self) -> Result<Value> {
        let shell = self.reader()?.map(|r| r.shell_facts()).transpose()?;
        let mut me = json!({
            "shell": shell,
            "rebuilding": self.rebuilding()?,
            "import": self.import_progress()?,
            "training": self.has_lab()?,
            "checkedAtMs": self.number("polled_at")?,
            "rev": self.rev()?,
        });
        if self.host.has_startgg() && self.alive()? {
            me["startgg"] = json!(Marks(self).shown()?);
            if me["startgg"].is_object() && self.meta(crate::marks::APP_HAS_IT)?.is_some() {
                me["startgg"]["shared"] = json!(true);
            }
        }
        Ok(me)
    }

    /// One read view, by name, worded in the language asked for.
    fn view(&self, name: &str, args: &Value, lang: Option<&str>) -> Result<Value> {
        let mut reader = if self.alive()? { self.reader_in(lang)? } else { None };
        if let Some(reader) = &mut reader {
            reader.wait_for_names(self.db.rows("SELECT player FROM web_names WHERE asked_at IS NULL", [], |r| r.get(0))?);
        }
        let main = if reader.is_some() { self.meta("main_team")? } else { None };
        // Only this view asks, and finding it takes a few reads.
        let games_from = if reader.is_some() && name == "training_view" { self.games_from()? } else { LogTime(0) };
        let main_team = |_account: &str| main.clone();
        let ctx = ViewCtx { now: LogTime(self.host.now_ms()), page_size: PAGE_SIZE, main_team: &main_team, games_from };
        dispatch(&ctx, reader.as_ref(), name, args)
    }

    /// `who`, with everyone in the sets about to be shown whose hash is in `forgotten` among those who left: this
    /// journal may still know their name.
    async fn without_forgotten(&self, what: &Shows, choices: &Choices, who: &PublicNames, forgotten: &[String]) -> Result<PublicNames> {
        let mut who = who.clone();
        if forgotten.is_empty() || !self.alive()? {
            return Ok(who);
        }
        let Some(reader) = self.reader()? else { return Ok(who) };
        let shown = match what {
            Shows::Faces => return Ok(who),
            Shows::Page { before } => reader.public_players(choices, *before, None)?,
            Shows::Set { id } => reader.public_players(choices, None, Some(id))?,
        };
        for player in shown {
            if forgotten.contains(&self.host.digest(&exact_id(&player)).await?) {
                who.left.insert(player);
            }
        }
        Ok(who)
    }

    /// `null` when the player is leaving or gone.
    fn public(&self, what: &Shows, choices: &Choices, who: &PublicNames, lang: Option<&str>) -> Result<Value> {
        if !self.alive()? {
            return Ok(Value::Null);
        }
        let Some(reader) = self.reader_in(lang)? else { return Ok(json!({ "updating": true })) };
        let main_team = self.meta("main_team")?;
        let main_team = main_team.as_deref();
        let shown = match what {
            Shows::Faces => serde_json::to_value(reader.public_faces(main_team)?),
            Shows::Page { before } => serde_json::to_value(reader.public_page(choices, who, main_team, *before)?),
            Shows::Set { id } => serde_json::to_value(reader.public_set(choices, who, id)?),
        };
        shown.map_err(|e| StoreError::Other(e.to_string()))
    }

    /// Only a team with games can be the main one.
    fn set_main_team(&self, team: &str) -> Result<Value> {
        let known = match self.reader()? {
            Some(reader) => reader.has_team(team)?,
            None => false,
        };
        if !known {
            return Err(StoreError::Other("that team has no games yet".into()));
        }
        self.set("main_team", team)?;
        self.changed()?;
        Ok(Value::Null)
    }

    /// Kept also for a team with no games here, and while the journal is being rebuilt: the app may have more games.
    fn main_team_of_app(&self, told: Option<&str>) -> Result<Value> {
        if !self.alive()? {
            return Ok(Value::Null);
        }
        let holds = self.meta("main_team")?;
        if let Some(team) = told.filter(|team| holds.as_deref() != Some(*team)) {
            self.in_batch(|| {
                self.set("main_team", team)?;
                self.changed()
            })?;
        }
        Ok(json!({ "team": told.or(holds.as_deref()) }))
    }

    /// What reads the journal; `None` while it is being rebuilt. A set that is over is closed first.
    fn reader(&self) -> Result<Option<Reader>> {
        if self.rebuilding()? {
            return Ok(None);
        }
        self.close_idle()?;
        Ok(Reader::over(Rc::clone(&self.db)))
    }

    /// The same, worded in the language asked for.
    fn reader_in(&self, lang: Option<&str>) -> Result<Option<Reader>> {
        let mut reader = self.reader()?;
        if let Some(reader) = &mut reader {
            reader.use_lang(lang.and_then(Lang::parse).unwrap_or_default());
        }
        Ok(reader)
    }

    pub(crate) fn close_idle(&self) -> Result<()> {
        let closed = match self.journal() {
            Some(mut journal) => feed::close_idle(&mut journal, LogTime(self.host.now_ms()), self.idle_wait_ms()?)?,
            None => false,
        };
        if closed {
            self.newest_closed()?;
            self.changed()?;
        }
        Ok(())
    }

    pub(crate) fn journal(&self) -> Option<Journal> {
        Journal::over(Rc::clone(&self.db))
    }

    /// Whether the journal is not whole: it is being made again, or this version cannot read it.
    pub(crate) fn rebuilding(&self) -> Result<bool> {
        Ok(self.meta("rebuild")?.as_deref() == Some("running") || self.journal().is_none())
    }

    pub(crate) fn rev(&self) -> Result<i64> {
        Ok(self.number("rev")?.unwrap_or(0))
    }

    /// The page asks for its views again when this moves on, and a linked PC for the list of games.
    pub(crate) fn changed(&self) -> Result<()> {
        self.count_up("rev")
    }

    pub(crate) fn count_up(&self, key: &str) -> Result<()> {
        self.set(key, self.number(key)?.unwrap_or(0) + 1)
    }

    pub(crate) fn put_name(&self, player: &str, name: &str, at: i64) -> Result<()> {
        let sql = "INSERT OR REPLACE INTO web_names(player, name, at, asked_at) VALUES (?1, ?2, ?3, ?3)";
        self.run(sql, vec![text(player), text(name), Param::Integer(at)])?;
        match self.journal() {
            Some(mut journal) => journal.put_name(player, name, LogTime(at)),
            None => Ok(()),
        }
    }

    pub(crate) fn in_batch(&self, mut work: impl FnMut() -> Result<()>) -> Result<()> {
        self.db.batch(&mut work)
    }

    pub(crate) fn run(&self, sql: &str, params: Vec<Param>) -> Result<usize> {
        self.db.execute(sql, params)
    }

    pub(crate) fn meta(&self, key: &str) -> Result<Option<String>> {
        self.db.query_row("SELECT value FROM web_meta WHERE key = ?1", [key], |r| r.get(0)).optional()
    }

    pub(crate) fn number(&self, key: &str) -> Result<Option<i64>> {
        Ok(self.meta(key)?.and_then(|value| value.parse().ok()))
    }

    pub(crate) fn set(&self, key: &str, value: impl ToString) -> Result<()> {
        let sql = "INSERT OR REPLACE INTO web_meta(key, value) VALUES (?1, ?2)";
        self.run(sql, vec![text(key), text(&value.to_string())]).map(drop)
    }

    pub(crate) fn unset(&self, key: &str) -> Result<()> {
        self.run("DELETE FROM web_meta WHERE key = ?1", vec![text(key)]).map(drop)
    }
}

pub(crate) fn text(text: &str) -> Param {
    Param::Text(text.to_string())
}
