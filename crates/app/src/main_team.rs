//! One main team for this PC and the web account it is linked to: the last pick that reaches the site holds.
//!
//! What both had at their last contact is kept. A team here that is another one is told; what the site then holds is taken,
//! unless one was picked here while it answered.

use journal_store::state::StateDb;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::applog;
use crate::link::{call, KnownLink, Server, Stop, To, MINUTE_MS, TRY_AGAIN_MS};

/// The setting that holds the main team where no account is known. Every choice made before accounts existed is in it too.
/// In `state.db`, which a rebuild of the journal leaves alone.
pub(crate) const MAIN_TEAM: &str = "main_team";
/// The most calls in one look: one for each pick made while the site answered the one before.
const CALLS: usize = 3;
/// The setting that holds an `Agreed`.
pub(crate) const AGREED: &str = "main_team_agreed";

/// The setting that holds one account's main team. The empty account is a journal that does not know yet whose it is.
pub(crate) fn main_key(account: &str) -> String {
    if account.is_empty() {
        MAIN_TEAM.to_string()
    } else {
        format!("{MAIN_TEAM}:{account}")
    }
}

/// The main team picked for an account: its own, else the one picked before accounts existed, which only counts for an account
/// that has played or trained it.
pub(crate) fn stored(state: &StateDb, account: &str) -> journal_store::Result<Option<String>> {
    match state.setting(&main_key(account))? {
        None => state.setting(MAIN_TEAM),
        own => Ok(own),
    }
}

/// What both had at the last contact.
#[derive(Serialize, Deserialize)]
struct Agreed {
    /// The link it was with, as `state.db` had it: with another one there was no contact yet.
    link: String,
    team: Option<String>,
}

/// Whether an account has played or trained a team. `None` while the journal is being made.
pub(crate) type Played<'a> = &'a dyn Fn(&str, &str) -> Result<Option<bool>, String>;

/// A contact that failed: the team it told, why, and when to try again.
struct Failed {
    told: Option<String>,
    why: String,
    again_at: i64,
}

pub(crate) struct MainTeam {
    /// The site is asked for its team at the next look, also with nothing to tell.
    pub ask: bool,
    /// Until a contact goes well.
    failed: Option<Failed>,
    /// The site's team was taken since this was last asked.
    pub taken: bool,
}

impl MainTeam {
    pub(crate) fn new() -> MainTeam {
        MainTeam { ask: true, failed: None, taken: false }
    }

    /// The player is looking: nothing waits for its next try.
    pub(crate) fn looked(&mut self) {
        self.ask = true;
        if let Some(failed) = &mut self.failed {
            failed.again_at = 0;
        }
    }

    /// Makes both have one team. `account`: the link's. Answers when to look again, if not only at the next change; a failure is
    /// no reason to hold back anything else.
    pub(crate) fn agree(&mut self, server: &impl Server, to: &mut To, account: &str, played: Played, now: i64) -> Result<Option<i64>, Stop> {
        for _ in 0..CALLS {
            // Read before the rest: whatever is picked from here on is a change.
            let before = stored(to.state, account)?;
            let Some(here) = here(to.state, account, played)? else { return Ok(Some(now + MINUTE_MS)) };
            let agreed = agreed(to)?;
            let told = here.clone().filter(|_| agreed.as_ref() != Some(&here));
            if told.is_none() && agreed.is_some() && !self.ask {
                return Ok(None);
            }
            if let Some(failed) = self.failed.as_ref().filter(|failed| failed.told == told && now < failed.again_at) {
                return Ok(Some(failed.again_at));
            }
            let holds = match ask(server, to, told.as_deref()) {
                Err(Stop::Failed(why)) => {
                    if self.failed.as_ref().is_none_or(|failed| failed.why != why) {
                        applog::warn(&format!("link: the main team: {why}"));
                    }
                    self.failed = Some(Failed { told, why, again_at: now + TRY_AGAIN_MS });
                    return Ok(Some(now + TRY_AGAIN_MS));
                }
                holds => holds?,
            };
            (self.ask, self.failed) = (false, None);
            // The ★ writes from another thread.
            let state = &*to.state;
            self.taken |= state
                .alone(|| {
                    // Another link is not known before this thread has spoken with it, so a known one is the one just asked.
                    let Some(link) = KnownLink::of(state)? else { return Ok(None) };
                    state.set_setting(AGREED, &json!(Agreed { link: link.text, team: holds.clone() }).to_string())?;
                    let takes = holds.filter(|team| Some(team) != here.as_ref());
                    let takes = if stored(state, account)? == before { takes } else { None };
                    if let Some(team) = &takes {
                        state.set_setting(&main_key(account), team)?;
                    }
                    Ok(Some(takes.is_some()))
                })?
                .ok_or(Stop::Replaced)?;
        }
        Ok(Some(now + MINUTE_MS))
    }
}

/// The team that counts here. The outer `None`: the journal that could say is being made.
fn here(state: &StateDb, account: &str, played: Played) -> Result<Option<Option<String>>, Stop> {
    let Some(team) = stored(state, account)? else { return Ok(Some(None)) };
    if state.setting(&main_key(account))?.is_some() {
        return Ok(Some(Some(team)));
    }
    Ok(played(account, &team).map_err(Stop::Failed)?.map(|played| played.then_some(team)))
}

/// The outer `None`: there was no contact with this link yet.
fn agreed(to: &To) -> Result<Option<Option<String>>, Stop> {
    let Some(link) = KnownLink::of(to.state)? else { return Ok(None) };
    let agreed = to.state.setting(AGREED)?.and_then(|text| serde_json::from_str::<Agreed>(&text).ok());
    Ok(agreed.filter(|agreed| link.was(&agreed.link)).map(|agreed| agreed.team))
}

/// Tells the site a team, or only asks. Answers the one it then holds.
fn ask(server: &impl Server, to: &mut To, told: Option<&str>) -> Result<Option<String>, Stop> {
    let body = told.map_or_else(|| json!({}), |team| json!({ "team": team }));
    let reply = call(server, to, "main-team", &body)?;
    match (reply.status, reply.body.get("team")) {
        (200, Some(Value::String(team))) => Ok(Some(team.clone())),
        (200, Some(Value::Null)) if told.is_none() => Ok(None),
        // Told again it would be refused again, at every look.
        (400, _) if told.is_some() => {
            applog::warn("link: the site does not take this main team");
            Ok(told.map(str::to_string))
        }
        (status, _) => Err(Stop::Failed(format!("the server said {status}"))),
    }
}

#[cfg(test)]
#[path = "main_team_tests.rs"]
mod tests;
