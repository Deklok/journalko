//! A new Riot key gives every player a new id. Once the new key is there, what each player keeps moves to their new id, in
//! one run, and their games start again from Riot.

use journal_core::api::coded_id;
use journal_store::db::Value;
use journal_store::feed;
use journal_store::journal::LabRow;
use journal_store::{Result, StoreError};
use serde::{Deserialize, Serialize};

use crate::host::{Act, Host, PlayerCall, RiotKey};
use crate::index;
use crate::marks::APP_HAS_IT;
use crate::pace::{GateAsk, Kind};
use crate::player::{text, Player};
use crate::riot::{self, account_by_id, account_by_riot_id, Account, Said};

/// A claim this old was left by a run that was cut off.
const CLAIM_LASTS_MS: i64 = 600_000;

/// Whether the stored ids are the old key's and the site now holds another: from then until the move is over, nothing is
/// written under a player id. Without `RIOT_KEY_OLD` it asks nothing of the index: every PC call asks this.
pub async fn due(host: &impl Host) -> Result<bool> {
    let Some(old) = host.riot_key(RiotKey::Old) else { return Ok(false) };
    let old = host.digest(&old).await?;
    let current = current_digest(host).await?;
    let marker = marker(host, &old).await?;
    Ok(old == marker && current != marker)
}

/// Writes the marker if none is there yet, while `RIOT_KEY` is still the key the ids are of: a wrong `RIOT_KEY_OLD` given
/// later then never matches it, and nothing moves.
pub async fn mark(host: &impl Host) -> Result<()> {
    let current = current_digest(host).await?;
    let old = match host.riot_key(RiotKey::Old) {
        Some(old) => Some(host.digest(&old).await?),
        None => None,
    };
    let marker = marker(host, old.as_deref().unwrap_or(&current)).await?;
    // Nothing moves then, and Riot is asked with ids this key can't read.
    if old.is_some_and(|old| old != marker) && current != marker {
        host.log("move stopped: neither RIOT_KEY nor RIOT_KEY_OLD is the key the stored ids are of");
    }
    Ok(())
}

async fn current_digest(host: &impl Host) -> Result<String> {
    let current = host.riot_key(RiotKey::Current).ok_or_else(|| StoreError::Other("RIOT_KEY is not set".into()))?;
    host.digest(&current).await
}

/// The digest of the key the stored ids belong to. None written yet: no move ever ran, so they are the old key's when one is
/// given, the current one's otherwise.
async fn marker(host: &impl Host, first: &str) -> Result<String> {
    let read = "SELECT value FROM site WHERE key = 'key'";
    if let Some(row) = host.index(read, Vec::new()).await?.first() {
        return row.get(0);
    }
    let write = "INSERT OR IGNORE INTO site(key, value, at) VALUES ('key', ?1, ?2)";
    host.index(write, vec![text(first), Value::Integer(host.now_ms())]).await?;
    let rows = host.index(read, Vec::new()).await?;
    rows.first().ok_or_else(|| StoreError::Other("the key's marker was not kept".into()))?.get(0)
}

pub(crate) async fn claim(host: &impl Host) -> Result<bool> {
    let now = host.now_ms();
    host.index("INSERT OR IGNORE INTO site(key, value, at) VALUES ('move', 'free', 0)", Vec::new()).await?;
    let take = "UPDATE site SET value = 'running', at = ?1 WHERE key = 'move' AND (value <> 'running' OR at < ?2) RETURNING key";
    Ok(!host.index(take, vec![Value::Integer(now), Value::Integer(now - CLAIM_LASTS_MS)]).await?.is_empty())
}

async fn release(host: &impl Host) -> Result<()> {
    host.index("UPDATE site SET value = 'free' WHERE key = 'move'", Vec::new()).await.map(drop)
}

/// Moves the ids, unless another run is at it. A run that stops for any reason gives the claim back: the next half hour tries
/// again.
pub async fn run(host: &impl Host) -> Result<()> {
    if !claim(host).await? {
        return Ok(());
    }
    let moved = moved(host).await;
    release(host).await?;
    moved
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Moving {
    /// The coded id under the old key.
    old: String,
    /// The exact id under the new key.
    puuid: String,
    name: String,
    tag: String,
}

impl Moving {
    fn new_player(&self) -> String {
        coded_id(&self.puuid)
    }
}

async fn moved(host: &impl Host) -> Result<()> {
    let forget = "SELECT (SELECT count(*) FROM forget_requests) + (SELECT count(*) FROM forgotten)";
    let forget_rows: i64 = host.index(forget, Vec::new()).await?.first().map_or(Ok(0), |row| row.get(0))?;
    if forget_rows > 0 {
        host.log(&format!("move stopped: {forget_rows} rows in forget_requests and forgotten, whose ids can't be matched to new ones"));
        return Ok(());
    }
    let current = current_digest(host).await?;
    let map = match kept_map(host, &current).await? {
        Some(map) => map,
        None => {
            let Some(map) = new_map(host).await? else { return Ok(()) };
            let same = map.iter().filter(|moving| moving.new_player() == moving.old).count();
            // With nobody to map, the copies of games still name the old key's ids: they go below.
            if !map.is_empty() && same == map.len() {
                return settled(host, &current, "move done: every id came back the same, nothing deleted").await;
            }
            if same > 0 {
                host.log(&format!("move stopped: {same} of {} ids came back the same under the new key", map.len()));
                return Ok(());
            }
            let json = serde_json::to_string(&map).map_err(|e| StoreError::Other(e.to_string()))?;
            let kept = vec![text(&map_key(&current)), text(&json), Value::Integer(host.now_ms())];
            host.index("INSERT INTO site(key, value, at) VALUES (?1, ?2, ?3)", kept).await?;
            map
        }
    };
    for moving in &map {
        carry(host, moving).await?;
    }
    // Every journal's games start again from Riot: these name the players by the old key's ids.
    host.drop_every_match().await?;
    host.index("DELETE FROM match_players", Vec::new()).await?;
    host.index("DELETE FROM pc_codes", Vec::new()).await?;
    settled(host, &current, &format!("move done: {} players carried", map.len())).await
}

/// One player's index rows and what their journal keeps move to the new id. Run again after it stopped anywhere, it ends
/// the same: the old journal goes only once the new one holds what moves.
async fn carry(host: &impl Host, moving: &Moving) -> Result<()> {
    let new = moving.new_player();
    let players = "UPDATE players SET player = ?2, puuid = ?3 WHERE player = ?1";
    host.index(players, vec![text(&moving.old), text(&new), text(&moving.puuid)]).await?;
    for table in ["profiles", "pcs", "pc_sets"] {
        host.index(&format!("UPDATE {table} SET player = ?2 WHERE player = ?1"), vec![text(&moving.old), text(&new)]).await?;
    }
    index::named(host, &new, Some((&moving.name, &moving.tag))).await?;
    let journal = |player: &str, act: Act| host.player(PlayerCall { player: player.to_string(), act });
    let carry = serde_json::from_value(journal(&moving.old, Act::MovingOut).await?).map_err(|e| StoreError::Other(e.to_string()))?;
    journal(&new, Act::MovingIn { carry }).await?;
    host.index("INSERT OR IGNORE INTO carried(player, at) VALUES (?1, ?2)", vec![text(&new), Value::Integer(host.now_ms())]).await?;
    journal(&moving.old, Act::MovedOut).await.map(drop)
}

/// The notes of a journal that move with it; the rest of its notes are of its games.
/// `startgg_rule` too: without it the new journal looks at start.gg at once, for a player nothing is collected for yet.
const NOTES_THAT_MOVE: [&str; 6] = ["main_team", "startgg_user", "startgg_player", "startgg_link", APP_HAS_IT, "startgg_rule"];
/// `journal_store::marks::TABLE`'s columns: a column added there and not here would not move.
pub(crate) const TOURNEY_COLUMNS: &str = "bracket_set, removed_at, games, series_key, series_name, tourney, round, url, at, event, event_id, \
  tourney_id, placement, entrants, place_final, icon";

/// `journal_store::merges::TABLE`'s columns, as `TOURNEY_COLUMNS` is the marks'.
pub(crate) const MERGE_COLUMNS: &str = "at, kind, by, groups, sent";

/// What moves of a journal: training, the start.gg marks with those taken off, the merge and split choices, the notes that
/// move, and the edition, which the new journal starts above so that a PC never takes its list for the one it holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Carry {
    lab: Vec<LabRow>,
    /// `web_tourney`, removed marks too, as a JSON array of rows in the order of `TOURNEY_COLUMNS`.
    tourney: String,
    /// `web_merges`, as `tourney`. Missing in a carry kept by a build before it.
    #[serde(default)]
    merges: String,
    notes: Vec<(String, String)>,
    edition: i64,
}

impl<H: Host> Player<H> {
    pub(crate) fn moving_out(&self) -> Result<serde_json::Value> {
        if !self.alive()? {
            return Ok(serde_json::Value::Null);
        }
        let mut notes = Vec::new();
        for key in NOTES_THAT_MOVE {
            if let Some(value) = self.meta(key)? {
                notes.push((key.to_string(), value));
            }
        }
        let carry = Carry {
            lab: self.lab_rows("", Vec::new())?,
            tourney: self.db.query_row(&format!("SELECT json_group_array(json_array({TOURNEY_COLUMNS})) FROM web_tourney"), [], |r| r.get(0))?,
            merges: self.db.query_row(&format!("SELECT json_group_array(json_array({MERGE_COLUMNS})) FROM web_merges"), [], |r| r.get(0))?,
            notes,
            edition: self.number("edition")?.unwrap_or(0),
        };
        serde_json::to_value(carry).map_err(|e| StoreError::Other(e.to_string()))
    }

    /// Kept over whatever is here: a run that stopped after it brings the same again.
    pub(crate) fn moving_in(&self, carry: Option<&Carry>) -> Result<()> {
        let Some(carry) = carry else { return Ok(()) };
        let picked = |columns: &str| (0..columns.split(',').count()).map(|i| format!("value ->> {i}")).collect::<Vec<_>>().join(", ");
        let tourney = format!("INSERT OR REPLACE INTO web_tourney({TOURNEY_COLUMNS}) SELECT {} FROM json_each(?1)", picked(TOURNEY_COLUMNS));
        let merges = format!("INSERT OR IGNORE INTO web_merges({MERGE_COLUMNS}) SELECT {} FROM json_each(?1)", picked(MERGE_COLUMNS));
        self.in_batch(|| {
            for row in &carry.lab {
                self.put_lab_row(row)?;
            }
            self.run(&tourney, vec![text(&carry.tourney)])?;
            if !carry.merges.is_empty() {
                self.run(&merges, vec![text(&carry.merges)])?;
            }
            for (key, value) in &carry.notes {
                self.set(key, value)?;
            }
            self.set("edition", carry.edition + 1)?;
            if let Some(mut journal) = self.journal() {
                feed::put_lab(&mut journal, &self.lab_rows("", Vec::new())?, &[])?;
            }
            self.changed()
        })
    }

    /// Emptied as leaving empties it, without a word to the index: its rows already name the new id.
    pub(crate) async fn moved_out(&self) -> Result<()> {
        self.life.set(self.life.get() + 1);
        self.wipe_journal().await
    }
}

/// The map a run that was cut off kept before it changed anything: an id once moved can't be asked of the old key again.
async fn kept_map(host: &impl Host, current: &str) -> Result<Option<Vec<Moving>>> {
    let kept = host.index("SELECT value FROM site WHERE key = ?1", vec![text(&map_key(current))]).await?.pop();
    let Some(kept) = kept else { return Ok(None) };
    serde_json::from_str(&kept.get::<_, String>(0)?).map(Some).map_err(|e| StoreError::Other(format!("the move's map: {e}")))
}

/// Every connected player's ids under both keys. `None`: a player can't be mapped for sure. A player half gone is left out:
/// their leaving ends under the old id.
async fn new_map(host: &impl Host) -> Result<Option<Vec<Moving>>> {
    let rows = host.index("SELECT player, name || '#' || tag FROM players WHERE leaving = 0 ORDER BY player", Vec::new()).await?;
    let players: Vec<(String, String)> = rows.iter().map(|row| Ok((row.get(0)?, row.get(1)?))).collect::<Result<_>>()?;
    let calls = 2 * players.len();
    if host.gate(GateAsk::Calls { player: String::new(), kind: Kind::Visit, count: calls }).await?.granted < calls {
        host.gate(GateAsk::Leave { player: String::new() }).await?;
        host.log("move stopped: the gate gives too few calls now");
        return Ok(None);
    }
    let mut map = Vec::new();
    for (player, riot_id_on_file) in &players {
        match mapped(host, player).await {
            Ok(moving) => map.push(moving),
            Err(why) => host.log(&format!("move stopped: {riot_id_on_file} not mapped: {why}")),
        }
    }
    Ok(Some(map).filter(|map| map.len() == players.len()))
}

/// The old key names the player; the new key gives that Riot ID's id. `Err`: why not.
async fn mapped(host: &impl Host, player: &str) -> std::result::Result<Moving, String> {
    let account = |said: Said, key: &str| match said {
        Said::Found(body) => serde_json::from_str::<Account>(&body).map_err(|_| format!("the {key} key's answer makes no sense")),
        other => Err(format!("the {key} key: {other:?}")),
    };
    let named = account(riot::ask_with(host, &account_by_id(player), RiotKey::Old).await, "old")?;
    let riot_id = named.riot_id().ok_or("the old key gave no Riot ID")?;
    let path = account_by_riot_id(&riot_id).ok_or("a Riot ID without a tag")?;
    match account(riot::ask_with(host, &path, RiotKey::Current).await, "new")? {
        Account { puuid, game_name: Some(name), tag_line: Some(tag) } => Ok(Moving { old: player.into(), puuid, name, tag }),
        _ => Err("the new key gave no Riot ID".into()),
    }
}

/// A map is kept under the new key's digest: one a later move to another key finds is not its own.
fn map_key(current: &str) -> String {
    format!("map {current}")
}

async fn settled(host: &impl Host, current: &str, done: &str) -> Result<()> {
    host.index("UPDATE site SET value = ?1, at = ?2 WHERE key = 'key'", vec![text(current), Value::Integer(host.now_ms())]).await?;
    host.index("DELETE FROM site WHERE key LIKE 'map %'", Vec::new()).await?;
    host.log(done);
    Ok(())
}
