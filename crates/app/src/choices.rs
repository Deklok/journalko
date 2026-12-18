//! The player's merges and splits, for this PC and the web account it is linked to: each side keeps every choice the other
//! made, and the latest one per group of games wins (`journal_store::merges`).
//!
//! Choices made here go out at the next contact; at the first contact with a link, all of them do. Choices made from
//! start.gg's reports never go: each side makes its own from the same reports. What the site answers is every choice it
//! keeps; one this PC did not have is kept, and the watcher brings the journal to it.

use journal_store::merges::{self, By, Choice};
use serde_json::json;

use crate::applog;
use crate::link::{call, KnownLink, Server, Stop, To, TRY_AGAIN_MS};

/// The setting that holds the link of the last contact that went well. With another link, every choice goes out again.
pub(crate) const AGREED: &str = "choices_agreed";

/// A contact that failed: why, and when to try again.
struct Failed {
    why: String,
    again_at: i64,
}

pub(crate) struct Choices {
    /// The site is asked for its choices at the next look, also with nothing to tell.
    pub ask: bool,
    /// Until a contact goes well.
    failed: Option<Failed>,
    /// A choice from the site was kept since this was last asked.
    pub taken: bool,
}

impl Choices {
    pub(crate) fn new() -> Choices {
        Choices { ask: true, failed: None, taken: false }
    }

    /// The player is looking: nothing waits for its next try.
    pub(crate) fn looked(&mut self) {
        self.ask = true;
        if let Some(failed) = &mut self.failed {
            failed.again_at = 0;
        }
    }

    /// Makes both have every choice. Answers when to try again, if not only at the next change; a failure (an older site
    /// answers 404) is no reason to hold back anything else, and what was not sent goes at the next try.
    pub(crate) fn agree(&mut self, server: &impl Server, to: &mut To, now: i64) -> Result<Option<i64>, Stop> {
        let link = KnownLink::of(to.state)?.ok_or(Stop::Replaced)?;
        let first = to.state.setting(AGREED)?.is_none_or(|agreed| !link.was(&agreed));
        let told = merges::to_send(to.state.db(), first)?;
        if told.is_empty() && !first && !self.ask {
            return Ok(None);
        }
        if let Some(failed) = self.failed.as_ref().filter(|failed| now < failed.again_at) {
            return Ok(Some(failed.again_at));
        }
        let held = match ask(server, to, &told) {
            Err(Stop::Failed(why)) => {
                if self.failed.as_ref().is_none_or(|failed| failed.why != why) {
                    applog::warn(&format!("link: the merges: {why}"));
                }
                self.failed = Some(Failed { why, again_at: now + TRY_AGAIN_MS });
                return Ok(Some(now + TRY_AGAIN_MS));
            }
            held => held?,
        };
        (self.ask, self.failed) = (false, None);
        let state = &*to.state;
        let new = state
            .alone(|| {
                // Another link is not known before this thread has spoken with it, so a known one is the one just asked.
                let Some(link) = KnownLink::of(state)? else { return Ok(None) };
                merges::mark_sent(state.db(), &told)?;
                let mut new = false;
                for choice in held.iter().filter(|choice| choice.by == By::Hand) {
                    new |= merges::add(state.db(), choice, true)?;
                }
                state.set_setting(AGREED, &link.text)?;
                Ok(Some(new))
            })?
            .ok_or(Stop::Replaced)?;
        self.taken |= new;
        Ok(None)
    }
}

/// Tells the site `told`; answers every choice it keeps.
fn ask(server: &impl Server, to: &mut To, told: &[Choice]) -> Result<Vec<Choice>, Stop> {
    let reply = call(server, to, "choices", &json!({ "choices": told }))?;
    match reply.status {
        200 => serde_json::from_value(reply.body["choices"].clone()).map_err(|e| Stop::Failed(format!("the site's merges: {e}"))),
        status => Err(Stop::Failed(format!("the server said {status}"))),
    }
}

#[cfg(test)]
#[path = "choices_tests.rs"]
mod tests;
