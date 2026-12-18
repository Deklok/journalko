//! Which of a journal's games are one set, as PCs saw it. The game itself names its sets; the API does not, so
//! where no PC said anything the time between two games decides.

use std::collections::{BTreeMap, HashMap};

use journal_core::api::ApiMatch;
use journal_core::sets::{continues, same_place, SetGame, SET_GAP_S};
use journal_store::marks::Marks;
use journal_store::Result;

use crate::host::Host;
use crate::index;
use crate::pc::End;
use crate::player::Player;
use crate::work::Work;

/// How long the newest set waits for a next game when a PC said it goes on. Longer than that, and the PC is gone.
const SILENT_MS: i64 = 30 * 60_000;

/// One game of a set, as `player`'s PC reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub game: String,
    pub player: String,
    pub set: String,
    /// The game's place in the set, from 0.
    pub idx: i64,
    pub end: End,
    pub at: i64,
}

/// What is said of one game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Told {
    /// Whether it continues the set of the game before it. `None`: nobody said.
    pub joins: Option<bool>,
    /// It is the first of its set.
    pub first: bool,
    /// How its set ended.
    pub end: Option<End>,
}

/// What `reports` say of each of `held`, `own`'s games in start order: their own PC first, then whoever of the
/// others spoke last. A report that does not fit the games themselves counts for nothing: it can split or join
/// only sets its player played, with everyone else in them the same.
pub fn told(own: &str, held: &[SetGame], reports: &[Said]) -> Vec<Told> {
    let place: HashMap<&str, usize> = held.iter().enumerate().map(|(i, game)| (game.game.as_str(), i)).collect();
    let mut sets: BTreeMap<(&str, &str), Vec<&Said>> = BTreeMap::new();
    for said in reports {
        sets.entry((&said.player, &said.set)).or_default().push(said);
    }
    let mut by_player: BTreeMap<&str, HashMap<usize, &Said>> = BTreeMap::new();
    for ((player, _), mut set) in sets {
        set.sort_by_key(|said| said.idx);
        let here: Vec<(usize, &Said)> = set.into_iter().filter_map(|said| Some((*place.get(said.game.as_str())?, said))).collect();
        let places: Vec<usize> = here.iter().map(|(i, _)| *i).collect();
        if fits(player, held, &places) {
            by_player.entry(player).or_default().extend(here);
        }
    }
    let one = |i: usize| {
        let says = |set: &HashMap<usize, &Said>| {
            let before = i.checked_sub(1).and_then(|before| set.get(&before));
            match (set.get(&i), before) {
                (Some(said), before) => {
                    let joins = Some(before.is_some_and(|before| before.set == said.set));
                    Some((Told { joins, first: said.idx == 0, end: Some(said.end) }, said.at))
                }
                (None, Some(before)) if before.end == End::Over => Some((Told { joins: Some(false), ..Told::default() }, before.at)),
                _ => None,
            }
        };
        let others = by_player.iter().filter(|(player, _)| **player != own).filter_map(|(_, set)| says(set));
        let others = others.max_by_key(|(_, at)| *at);
        by_player.get(own).and_then(says).or(others).map(|(told, _)| told).unwrap_or_default()
    };
    (0..held.len()).map(one).collect()
}

/// Whether the games at `places`, in the order reported, can be one set of `player`'s: none of the games held is
/// skipped or out of order, and all are of the same players in the same place.
fn fits(player: &str, held: &[SetGame], places: &[usize]) -> bool {
    places.windows(2).all(|two| two[1] == two[0] + 1 && same_place(&held[two[0]], &held[two[1]]))
        && places.iter().all(|i| held[*i].players.iter().any(|p| p == player))
}

/// The player's own merges and splits say more than any PC and than the gap: whether the first game of each lobby after the
/// first of a choice joins the game before it.
fn chosen_over(told: &mut [Told], held: &[SetGame], chosen: &HashMap<String, bool>) {
    for (told, game) in told.iter_mut().zip(held) {
        if let Some(joins) = chosen.get(&game.game) {
            told.joins = Some(*joins);
        }
    }
}

impl<H: Host> Player<H> {
    /// Per game, what the player's choices say of it (`merges::joins`).
    fn chosen(&self) -> Result<HashMap<String, bool>> {
        Ok(journal_store::merges::joins(&journal_store::merges::all(&*self.db)?))
    }

    /// What PCs say of the sets `games` are in.
    async fn reports(&self, games: &[&str]) -> Work<Vec<Said>> {
        let life = self.life.get();
        let reports = index::reports(&self.host, games).await?;
        self.still(life)?;
        Ok(reports)
    }

    /// What is said of matches about to go into the journal, in start order.
    pub(crate) async fn told_of(&self, matches: &[ApiMatch]) -> Work<Vec<Told>> {
        if matches.is_empty() {
            return Ok(Vec::new());
        }
        let before = [self.last_of("fed")?, self.last_of("edge")?];
        let coming = matches.iter().map(|m| &m.set_game);
        let games: Vec<&str> = before.iter().flatten().chain(coming.clone()).map(|game| game.game.as_str()).collect();
        let reports = self.reports(&games).await?;
        let chosen = self.chosen()?;
        if reports.is_empty() && chosen.is_empty() {
            return Ok(vec![Told::default(); matches.len()]);
        }
        let in_order = |game: SetGame| ((game.started_ms, game.game.clone()), game);
        let mut held: BTreeMap<(i64, String), SetGame> = self.held()?.into_iter().map(|(game, _)| in_order(game)).collect();
        held.extend(coming.cloned().map(in_order));
        let held: Vec<SetGame> = held.into_values().collect();
        let mut told = told(&self.own_id()?, &held, &reports);
        chosen_over(&mut told, &held, &chosen);
        let told: HashMap<&str, Told> = held.iter().map(|game| game.game.as_str()).zip(told).collect();
        Ok(matches.iter().map(|m| told[m.set_game.game.as_str()]).collect())
    }

    /// Every game here that has been read, with its state, in start order.
    fn held(&self) -> Result<Vec<(SetGame, String)>> {
        let sql = "SELECT set_game, state FROM web_matches WHERE state IN ('fed', 'stored', 'edge') ORDER BY started_ms, match_id";
        let rows: Vec<(String, String)> = self.db.rows(sql, [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let read = |(game, state): (String, String)| match serde_json::from_str(&game) {
            Ok(game) => Ok((game, state)),
            Err(e) => Err(journal_store::StoreError::Other(e.to_string())),
        };
        rows.into_iter().map(read).collect()
    }

    /// Compares the sets in the journal with what PCs say of them now. Where they differ, the journal is made again.
    pub(crate) async fn check_sets(&self) -> Work<()> {
        let Some(asked) = self.meta("check_sets")? else { return Ok(()) };
        let (held, states): (Vec<SetGame>, Vec<String>) = self.held()?.into_iter().unzip();
        let reports = self.reports(&held.iter().map(|game| game.game.as_str()).collect::<Vec<_>>()).await?;
        // Without a journal this version can read, it is about to be made again anyway.
        if self.journal().is_some() {
            let mut told = told(&self.own_id()?, &held, &reports);
            chosen_over(&mut told, &held, &self.chosen()?);
            let grouped: HashMap<String, String> =
                self.db.rows("SELECT game_id, series_id FROM games", [], |r| Ok((r.get(0)?, r.get(1)?)))?.into_iter().collect();
            let set_of = |i: usize| grouped.get(&held[i].game);
            let differs = (1..held.len()).filter(|i| states[*i] == "fed" && states[i - 1] == "fed").find(|i| {
                let one = told[*i].joins.unwrap_or_else(|| continues(&held[i - 1], &held[*i], SET_GAP_S));
                one != (set_of(*i) == set_of(i - 1))
            });
            // Left out as part of a set cut off, and now known to be the start of one.
            let whole_from = (0..held.len()).find(|i| states[*i] == "edge" && told[*i].first);
            self.in_batch(|| {
                if let Some(from) = whole_from {
                    for (game, _) in held.iter().zip(&states).skip(from).filter(|(_, state)| *state == "edge") {
                        self.set_state(&game.game, "stored")?;
                    }
                    self.set("edge_found", 1)?;
                }
                if let Some(first) = differs.into_iter().chain(whole_from).min() {
                    // One under way goes on from the start, and the half made so far stays unseen.
                    if self.rebuilding()? { self.begin_rebuild()? } else { self.set("rebuild", "wanted")? }
                    Marks(self).look_now(held[first].started_ms - crate::lab::DAY_MS)?;
                }
                self.told_end(states.iter().rposition(|state| state == "fed").and_then(|last| told[last].end))
            })?;
        }
        // Another report may have come in meanwhile.
        if self.meta("check_sets")?.as_ref() == Some(&asked) {
            self.unset("check_sets")?;
        }
        Ok(())
    }

    /// Keeps how the newest set in the journal ended, for `idle_wait_ms`.
    pub(crate) fn told_end(&self, end: Option<End>) -> Result<()> {
        self.set("told_end", serde_json::json!(end))
    }

    /// How long the newest set waits for a next game before it closes.
    pub(crate) fn idle_wait_ms(&self) -> Result<i64> {
        let end = self.meta("told_end")?.and_then(|end| serde_json::from_str::<Option<End>>(&end).ok()).flatten();
        Ok(match end {
            Some(End::Over) if self.meta("awaited")?.is_none() => 0,
            Some(End::Over | End::Open) => SILENT_MS,
            Some(End::Cut) | None => SET_GAP_S * 1000,
        })
    }
}
