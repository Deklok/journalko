//! Marking the player's sets that were bracket sets on start.gg: what `journal_store::marks` needs of a journal here, and
//! the calls it asks for.

use journal_store::db::{Db, OptionalExtension};
use journal_store::journal::TourneyRow;
use journal_store::marks::{self, Homeless, Marks, Over, Place, Sets, Step};
use journal_store::merges;
use journal_store::{Result, StoreError};
use serde_json::{json, Value};

use crate::host::{AppProfile, Host, Share, Startgg};
use crate::lab::DAY_MS;
use crate::pace::Kind;
use crate::player::Player;
use crate::startgg::{self, Said};
use crate::work::{Stop, Work, HOUR};

/// `marks::seen`: `close_idle` closes the ones that end here.
const EVERY_SET_CLOSES: i64 = 0;
/// Noted once a linked app took the profile there is here.
pub(crate) const APP_HAS_IT: &str = "startgg_app_has_it";

impl<H: Host> Place for Player<H> {
    fn now_ms(&self) -> i64 {
        self.host.now_ms()
    }

    fn db(&self) -> &dyn Db {
        &*self.db
    }

    fn note(&self, key: &str) -> Result<Option<String>> {
        self.meta(key)
    }

    fn set_note(&self, key: &str, value: &str) -> Result<()> {
        self.set(key, value)
    }

    fn unset_note(&self, key: &str) -> Result<()> {
        self.unset(key)
    }

    fn over_since(&self, from: i64) -> Result<Vec<Over>> {
        marks::over_since(&*self.db, "web_names", from, EVERY_SET_CLOSES)
    }

    /// While the journal is made again, the end of that does it.
    fn put(&self, marks: &[TourneyRow]) -> Result<Vec<Homeless>> {
        if self.rebuilding()? {
            self.changed()?;
            return Ok(Vec::new());
        }
        let Some(mut journal) = self.journal() else { return Ok(Vec::new()) };
        self.changed()?;
        marks::put_in(&mut journal, marks, &merges::all(&*self.db)?)
    }
}

impl<H: Host> Player<H> {
    pub(crate) fn startgg(&self, ask: &Startgg) -> Result<()> {
        if !self.alive()? {
            return Ok(());
        }
        let marks = Marks(self);
        if !matches!(ask, Startgg::Remove { .. } | Startgg::Undo { .. }) {
            self.unset(APP_HAS_IT)?;
        }
        match ask {
            Startgg::Connect { user, player } => marks.connect(user, *player),
            Startgg::ConnectLater { user, wait_ms, trouble } => {
                marks.connect_later(user)?;
                marks.put_off(*wait_ms, *trouble).map(drop)
            }
            Startgg::Leave => marks.leave(),
            Startgg::Remove { bracket_set } => marks.remove(*bracket_set),
            Startgg::Undo { bracket_set } => marks.undo(*bracket_set),
        }
    }

    /// Keeps the choice a Merge or Split press makes and brings the journal to it, with the marks put back after it. Nothing
    /// is kept when the sets can't be merged or split any more (the journal moved since the page was drawn).
    pub(crate) fn merge(&self, series: &str, with: Option<&str>) -> Result<()> {
        if !self.alive()? {
            return Ok(());
        }
        let now = merges::press_at(&*self.db, self.host.now_ms())?;
        let choice = match with {
            Some(with) => merges::to_merge(&*self.db, series, with, now),
            None => merges::to_split(&*self.db, series, now),
        }?;
        let Some(choice) = choice else { return Ok(()) };
        merges::add(&*self.db, &choice, false)?;
        Marks(self).put_back()
    }

    /// Keeps what a linked app chose by hand and brings the journal to it. Answers every choice made by hand kept here.
    pub(crate) fn choices_of_app(&self, told: &[merges::Choice]) -> Result<Value> {
        if !self.alive()? {
            return Ok(Value::Null);
        }
        let mut new = false;
        for choice in told.iter().filter(|choice| choice.by == merges::By::Hand) {
            new |= merges::add(&*self.db, choice, true)?;
        }
        if new {
            Marks(self).put_back()?;
        }
        Ok(json!({ "choices": merges::to_send(&*self.db, true)? }))
    }

    /// At the first contact the profile here stays, if there is one. Later, what was done in the app counts.
    pub(crate) fn share(&self, share: &Share) -> Result<Value> {
        if !self.alive()? {
            return Ok(Value::Null);
        }
        let marks = Marks(self);
        let has_one = marks.profile()?.is_some() || marks.waiting()?;
        match &share.app {
            AppProfile::None if has_one && !share.first => marks.leave()?,
            AppProfile::Is { user, player } if !(share.first && has_one) && !self.is_profile(*player)? => marks.connect(user, *player)?,
            _ => {}
        }
        // The app's numbers are of its own profile.
        let of_this_one = match &share.app {
            AppProfile::Same => true,
            AppProfile::None => false,
            AppProfile::Is { player, .. } => self.is_profile(*player)?,
        };
        if of_this_one {
            marks.remove_and_undo(&share.removed, &share.undone)?;
        }
        if marks.waiting()? {
            return Ok(json!("waiting"));
        }
        self.set(APP_HAS_IT, 1)?;
        let profile = marks.profile()?.map(|(user, player)| json!({ "user": user, "player": player }));
        Ok(json!({ "startgg": profile, "removed": marks.removed()? }))
    }

    fn is_profile(&self, player: i64) -> Result<bool> {
        Ok(Marks(self).profile()?.is_some_and(|(_, here)| here == player))
    }

    /// When the next look is due.
    pub(crate) fn next_look(&self) -> Result<Option<i64>> {
        if !self.alive()? || self.rebuilding()? { Ok(None) } else { Marks(self).next_look() }
    }

    /// The newest set closed by itself. An old one did so because the journal was made again or imported.
    pub(crate) fn newest_closed(&self) -> Result<()> {
        let newest = "SELECT started_at, lobby FROM sets ORDER BY started_at DESC LIMIT 1";
        let newest: Option<(i64, Option<String>)> = self.db.query_row(newest, [], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        match newest {
            Some((start, Some(lobby))) if lobby == "private" && start > self.host.now_ms() - DAY_MS => Marks(self).look_after(start),
            _ => Ok(()),
        }
    }

    /// The private sets, for `sets_changed`. None while start.gg is not connected.
    pub(crate) fn private_sets(&self) -> Result<Sets> {
        if Marks(self).connected()? { marks::seen(&*self.db, EVERY_SET_CLOSES) } else { Ok(Sets::new()) }
    }

    pub(crate) fn sets_changed(&self, before: &Sets) -> Result<()> {
        self.close_idle()?;
        Marks(self).sets_changed(before, &self.private_sets()?, &marks::marked(&*self.db)?)
    }

    /// Looks if it is time to. Whatever goes wrong stays here: it is logged, and tried again.
    pub(crate) async fn look_if_wanted(&self) -> Result<()> {
        let (why, wait) = match self.look().await {
            Ok(()) | Err(Stop::Gone) => return Ok(()),
            Err(Stop::Wait(ms)) => (None, ms),
            Err(Stop::Trouble(why)) => (Some(why), HOUR),
            Err(Stop::Refused(status)) => (Some(format!("Riot refused the key: {status}")), HOUR),
        };
        if !Marks(self).put_off(wait, why.is_some())? {
            return Err(StoreError::Other(why.unwrap_or_default()));
        }
        if let Some(why) = why {
            self.host.log(&format!("start.gg: {why}"));
        }
        Ok(())
    }

    async fn look(&self) -> Work<()> {
        if self.next_look()?.is_none_or(|at| at > self.host.now_ms()) {
            return Ok(());
        }
        self.close_idle()?;
        let marks = Marks(self);
        loop {
            match marks.step()? {
                Step::Wait(_) => return Ok(()),
                Step::Profile { code } => {
                    let life = self.life.get();
                    let said = startgg::player_of(&self.host, Kind::Visit, &code).await;
                    self.still(life)?;
                    if !marks.waits_for(&code)? {
                        return Err(Stop::Gone);
                    }
                    marks.took_profile(&code, said.map_err(Stop::from)?)?;
                }
                Step::Page { began, player, since_s, page } => {
                    let life = self.life.get();
                    let said = startgg::sets_since(&self.host, Kind::Visit, player, since_s, page).await;
                    self.still_looking(life, began)?;
                    let (sets, pages) = said.map_err(Stop::from)?;
                    marks.took_page(began, sets, pages)?;
                }
                Step::Names { began, players } => {
                    self.ask_new_names(began, &players).await?;
                    return Ok(marks.decide(began)?);
                }
            }
        }
    }

    fn still_looking(&self, life: u32, began: i64) -> Work<()> {
        self.still(life)?;
        if Marks(self).goes_on(began)? { Ok(()) } else { Err(Stop::Gone) }
    }

    async fn ask_new_names(&self, began: i64, players: &[String]) -> Work<()> {
        for player in players {
            let life = self.life.get();
            let said = match self.calls(Kind::Visit, 1).await {
                Ok(_) => self.ask_name(player).await,
                Err(stop) => Err(stop),
            };
            self.still_looking(life, began)?;
            match said {
                Ok(()) => {}
                Err(Stop::Wait(ms)) => return Err(Stop::Wait(ms)),
                // The others don't wait for Riot.
                Err(_) => {
                    self.host.log("start.gg: Riot gave no name");
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

impl From<Said> for Stop {
    fn from(said: Said) -> Stop {
        match said {
            Said::Busy(ms) => Stop::Wait(ms),
            Said::Down(why) => Stop::Trouble(why),
        }
    }
}
