//! What a player's own PCs get of the games here: the sets that are over, who played in them, and the saved games.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use journal_core::api::DELETED;
use journal_store::db::Value as Param;
use journal_store::Result;
use serde::Serialize;
use serde_json::{json, Value};

use crate::host::{Host, PastAsk};
use crate::player::{text, Player};

/// A page of the list ends at whichever comes first.
const PAGE_SETS: usize = 100;
const PAGE_BYTES: usize = 200 * 1024;

#[derive(Serialize)]
struct Listed {
    id: String,
    #[serde(skip)]
    started_at: i64,
    games: Vec<Game>,
}

#[derive(Serialize)]
struct Game {
    id: String,
    /// The own side first: a PC pairs the ids it knows with these by their place.
    players: Vec<String>,
}

impl<H: Host> Player<H> {
    /// Null without a journal.
    pub(crate) async fn past_games(&self, ask: &PastAsk) -> Result<Value> {
        if !self.alive()? {
            return Ok(Value::Null);
        }
        if self.rebuild_due()? {
            return Ok(later());
        }
        match ask {
            PastAsk::Games(ids) => self.saved_games(ids).await,
            _ if self.games_to_come()? && self.meta("riot_refused")?.is_none() => Ok(later()),
            PastAsk::List { has } => {
                self.close_idle()?;
                let same = *has == Some((self.edition()?, self.rev()?));
                if same { Ok(json!({ "same": true })) } else { self.past_sets(0, "") }
            }
            // A set that is over by now waits for the next list: closed here, it would move the number on between two pages.
            PastAsk::After { start, set } => self.past_sets(*start, set),
        }
    }

    /// A PC that has copies of another edition throws them away.
    fn edition(&self) -> Result<String> {
        Ok(format!("{}.{}", self.number("connected_at")?.unwrap_or(0), self.number("edition")?.unwrap_or(0)))
    }

    /// The page after the set with this start and id.
    fn past_sets(&self, start: i64, set: &str) -> Result<Value> {
        let sql = format!(
            "SELECT s.series_id, s.started_at, g.game_id, m.set_game ->> '$.players' FROM \
               (SELECT series_id, started_at FROM sets WHERE closed_at IS NOT NULL AND (started_at, series_id) > (?1, ?2) \
                ORDER BY started_at, series_id LIMIT {}) s \
             JOIN games g ON g.series_id = s.series_id JOIN web_matches m ON m.match_id = g.game_id \
             ORDER BY s.started_at, s.series_id, g.idx",
            PAGE_SETS + 1
        );
        let rows: Vec<(String, i64, String, String)> =
            self.db.rows(&sql, vec![Param::Integer(start), text(set)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        let mut sets: Vec<Listed> = Vec::new();
        for (id, started_at, game, players) in rows {
            let game = Game { id: game, players: serde_json::from_str(&players)? };
            match sets.last_mut().filter(|set| set.id == id) {
                Some(set) => set.games.push(game),
                None => sets.push(Listed { id, started_at, games: vec![game] }),
            }
        }
        let (mut fit, mut bytes) = (0, 0);
        for set in sets.iter().take(PAGE_SETS) {
            bytes += serde_json::to_string(set)?.len();
            if fit > 0 && bytes > PAGE_BYTES {
                break;
            }
            fit += 1;
        }
        let more = sets.len() > fit;
        sets.truncate(fit);
        let mut page = json!({
            "edition": self.edition()?,
            "rev": self.rev()?,
            "you": self.own_id()?,
            "import": self.meta("import")?.map_or("none", |stage| if stage == "done" { "done" } else { "part" }),
            "names": self.names_in(&sets)?,
            "sets": sets,
        });
        if let Some(last) = sets.last().filter(|_| more) {
            page["next"] = json!(format!("{}.{}", last.started_at, last.id));
        }
        Ok(page)
    }

    /// `gone`: not in this journal, or no copy of it here that names the player. Which of the two is not told.
    async fn saved_games(&self, ids: &[String]) -> Result<Value> {
        // Taken first: copies read before someone was forgotten never go out under the new edition.
        let edition = self.edition()?;
        let held = "SELECT match_id FROM web_matches WHERE state = 'fed' AND match_id IN (SELECT value FROM json_each(?1))";
        let held: Vec<String> = self.db.rows(held, vec![text(&serde_json::to_string(ids)?)], |r| r.get(0))?;
        let kept = self.kept_matches(&held).await?;
        if !self.alive()? {
            return Ok(Value::Null);
        }
        if self.edition()? != edition {
            return Ok(later());
        }
        let kept: HashMap<String, Option<String>> = held.into_iter().zip(kept).collect();
        let (mut games, mut gone) = (Vec::new(), Vec::new());
        for id in ids {
            match kept.get(id).and_then(Option::as_ref) {
                Some(json) => games.push(json!({ "id": id, "match": serde_json::from_str::<Value>(json)? })),
                None => gone.push(id),
            }
        }
        Ok(json!({ "edition": edition, "games": games, "gone": gone }))
    }

    /// The name of each player in `sets` who has one. Never of someone forgotten: they asked for it to go.
    fn names_in(&self, sets: &[Listed]) -> Result<BTreeMap<String, String>> {
        let players = sets.iter().flat_map(|set| &set.games).flat_map(|game| &game.players);
        let players: BTreeSet<&String> = players.filter(|player| !player.starts_with(DELETED)).collect();
        let named = "SELECT player, name FROM web_names WHERE name IS NOT NULL AND player IN (SELECT value FROM json_each(?1))";
        let names = self.db.rows(named, vec![text(&serde_json::to_string(&players)?)], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(names.into_iter().collect())
    }
}

/// Its games are about to change, or can't be read now: the PC asks again in a while.
pub(crate) fn later() -> Value {
    json!({ "later": true })
}
