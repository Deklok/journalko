//! Games a PC says are over and Riot has not given yet: looked for at once, then again and again for a few minutes.

use journal_store::db::{OptionalExtension, Value as Param};
use journal_store::{Result, StoreError};
use serde::{Deserialize, Serialize};

use crate::host::Host;
use crate::index;
use crate::pc;
use crate::player::{text, Player};

/// How long after the look before it each one comes. After the last, a game is waited for as any other.
const WAITS_S: [i64; 7] = [0, 5, 10, 20, 40, 80, 300];
/// A game that ended longer ago than this is found by the next visit or half hour.
const RECENT_MS: i64 = 15 * 60_000;

/// Past every place in line. A bigger number would not survive JavaScript, which the real database speaks.
const NO_END: i64 = 1 << 52;

/// Kept as the note `awaited` while there is any.
#[derive(Debug, Serialize, Deserialize)]
struct Awaited {
    /// Each game, and when it was first reported.
    games: Vec<(String, i64)>,
    /// Which of `WAITS_S` comes next, and when.
    step: usize,
    at: i64,
}

impl<H: Host> Player<H> {
    fn awaited(&self) -> Result<Option<Awaited>> {
        let note = self.meta("awaited")?;
        note.map(|json| serde_json::from_str(&json).map_err(|e| StoreError::Other(e.to_string()))).transpose()
    }

    fn await_all(&self, awaited: &Awaited) -> Result<()> {
        if awaited.games.is_empty() {
            return self.unset("awaited");
        }
        self.set("awaited", serde_json::to_string(awaited).map_err(|e| StoreError::Other(e.to_string()))?)
    }

    /// `game` ended at `ended_ms`, a PC says: from now on it is looked for, unless it is here.
    pub(crate) fn await_game(&self, game: &str, ended_ms: i64) -> Result<()> {
        let now = self.host.now_ms();
        if now - ended_ms >= RECENT_MS || self.is_in(game)? {
            return Ok(());
        }
        let mut games = self.awaited()?.map(|awaited| awaited.games).unwrap_or_default();
        if games.iter().any(|(id, _)| id == game) {
            return Ok(());
        }
        games.push((game.to_string(), now));
        self.await_all(&Awaited { games, step: 0, at: now })
    }

    /// Whether a match needs no more looking for.
    fn is_in(&self, game: &str) -> Result<bool> {
        let state = self.db.query_row("SELECT state FROM web_matches WHERE match_id = ?1", [game], |r| r.get::<_, String>(0)).optional()?;
        Ok(state.is_some_and(|state| state != "listed"))
    }

    /// Asks for new games when it is time to, however lately they were asked for.
    pub(crate) fn look_if_due(&self, now: i64) -> Result<()> {
        let Some(mut awaited) = self.awaited()?.filter(|awaited| now >= awaited.at) else { return Ok(()) };
        self.set("poll_wanted", 1)?;
        awaited.step += 1;
        match WAITS_S.get(awaited.step) {
            Some(wait) => {
                awaited.at = now + wait * 1000;
                self.await_all(&awaited)
            }
            None => self.unset("awaited"),
        }
    }

    /// Stops waiting for the games that are in, and tells whoever else is in those this player's own PC reported: their
    /// journals can look for them too. Answers when to look for the others again.
    pub(crate) async fn still_awaited(&self) -> Result<Option<i64>> {
        let Some(mut awaited) = self.awaited()? else { return Ok(None) };
        let (mut left, mut arrived, now) = (Vec::new(), Vec::new(), self.host.now_ms());
        for (game, since) in std::mem::take(&mut awaited.games) {
            if self.is_in(&game)? {
                self.host.log(&format!("a reported game was in after {} s", (now - since) / 1000));
                arrived.push(game);
            } else {
                left.push((game, since));
            }
        }
        awaited.games = left;
        self.await_all(&awaited)?;
        let at = if awaited.games.is_empty() { None } else { Some(awaited.at) };
        for game in arrived {
            let others = index::others(&self.host, &self.own_id()?, Some(("match_id", std::slice::from_ref(&game)))).await?;
            pc::tell(&self.host, others, Some((game, now))).await;
        }
        Ok(at)
    }

    /// Riot lists `id` and does not have it. When it is awaited, it is asked for again at the next look.
    pub(crate) fn not_there_yet(&self, id: &str) -> Result<bool> {
        let Some(awaited) = self.awaited()?.filter(|awaited| awaited.games.iter().any(|(game, _)| game == id)) else {
            return Ok(false);
        };
        self.run("UPDATE web_matches SET retry_at = ?2 WHERE match_id = ?1", vec![text(id), Param::Integer(awaited.at)])?;
        Ok(true)
    }

    /// The place in line of the first awaited game Riot does not have yet. None after it is fetched before it: the
    /// journal takes games in the order they were played.
    pub(crate) fn line_ends_at(&self, now: i64) -> Result<i64> {
        let mut end = NO_END;
        for (game, _) in self.awaited()?.map(|awaited| awaited.games).unwrap_or_default() {
            let waits = "SELECT ord FROM web_matches WHERE match_id = ?1 AND state = 'listed' AND retry_at > ?2";
            let ord: Option<i64> = self.db.query_row(waits, vec![text(&game), Param::Integer(now)], |r| r.get(0)).optional()?;
            end = end.min(ord.unwrap_or(NO_END));
        }
        Ok(end)
    }
}
