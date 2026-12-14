//! Forgetting a player who asked for it, whether or not they ever came here.
//!
//! In the matches others keep, the player's id becomes one that leads nowhere. Only a hash of the real one
//! stays, so that a match fetched later does not bring it back.

use std::collections::BTreeSet;

use journal_core::api::{coded_id, DELETED};
use journal_store::db::Value as Param;
use journal_store::Result;
use serde_json::Value;

use crate::host::{Act, Host, PlayerCall};
use crate::index;
use crate::player::text;

/// The half-hourly step towards every request still open.
pub async fn forget_all(host: &impl Host) -> Result<()> {
    let open = host.index("SELECT puuid FROM forget_requests ORDER BY asked_at", Vec::new()).await?;
    for request in &open {
        if let Err(e) = forget(host, &request.get::<_, String>(0)?).await {
            host.log(&format!("forget: {e}"));
        }
    }
    Ok(())
}

/// Takes `puuid` out of everything. The request is over once a whole run, but not its first, finds nothing left to take
/// out: a match on its way in during one run is found by the next.
async fn forget(host: &impl Host, puuid: &str) -> Result<()> {
    let hash = host.digest(puuid).await?;
    let (player, alias) = (coded_id(puuid), alias(&hash));
    let forgotten = "INSERT OR IGNORE INTO forgotten(id_hash, done_at) VALUES (?1, ?2) RETURNING id_hash";
    let is_first = !host.index(forgotten, vec![text(&hash), Param::Integer(host.now_ms())]).await?.is_empty();
    index::unshare(host, &player).await?;

    let email = host.index("SELECT email FROM players WHERE player = ?1", vec![text(&player)]).await?;
    if let Some(email) = email.first() {
        host.index("DELETE FROM invites WHERE email = ?1", vec![text(&email.get::<_, String>(0)?)]).await?;
        host.player(PlayerCall { player: player.clone(), act: Act::Disconnect }).await?;
    }

    let theirs = "SELECT DISTINCT match_id, player = ?1 FROM match_players WHERE player IN (?1, ?2)";
    let rows = host.index(theirs, vec![text(&player), text(&alias)]).await?;
    let (from, to) = (format!("\"{puuid}\""), format!("\"{alias}\""));
    let mut left = false;
    for row in &rows {
        let id: String = row.get(0)?;
        left |= row.get::<_, bool>(1)?;
        if let Some(json) = host.kept_match(&id).await?.filter(|json| json.contains(&from)) {
            host.keep_match(&id, &json.replace(&from, &to)).await?;
            left = true;
        }
    }
    if !left {
        if is_first {
            // Matches fetched before the hash was there are kept with the real id.
            return Ok(());
        }
        return host.index("DELETE FROM forget_requests WHERE puuid = ?1", vec![text(puuid)]).await.map(drop);
    }
    let mut scrubbed = BTreeSet::new();
    scrub_holders(host, &player, &alias, &mut scrubbed).await?;
    // After the scrubbing: these rows are what a run that stopped halfway finds its work by.
    let renamed = "UPDATE OR REPLACE match_players SET player = ?2 WHERE player = ?1";
    host.index(renamed, vec![text(&player), text(&alias)]).await?;
    // Whoever took hold of a match meanwhile has the real id, and no row says so anymore.
    scrub_holders(host, &player, &alias, &mut scrubbed).await
}

/// Takes `player` out of each journal that holds a match of theirs and is not in `scrubbed` yet.
async fn scrub_holders(host: &impl Host, player: &str, alias: &str, scrubbed: &mut BTreeSet<String>) -> Result<()> {
    let holders = "SELECT DISTINCT player FROM match_players WHERE holds = 1 AND match_id IN \
                   (SELECT match_id FROM match_players WHERE player IN (?1, ?2))";
    for holder in host.index(holders, vec![text(player), text(alias)]).await? {
        let holder: String = holder.get(0)?;
        if scrubbed.insert(holder.clone()) {
            let act = Act::Scrub { player: player.to_string(), alias: alias.to_string() };
            host.player(PlayerCall { player: holder, act }).await?;
        }
    }
    Ok(())
}

fn alias(hash: &str) -> String {
    format!("{DELETED}{}", &hash[..12])
}

/// The hash of everyone forgotten.
pub async fn everyone(host: &impl Host) -> Result<Vec<String>> {
    let rows = host.index("SELECT id_hash FROM forgotten", Vec::new()).await?;
    rows.iter().map(|row| row.get(0)).collect()
}

/// A match as it may be kept: without the id of anyone in `forgotten`.
pub async fn without(host: &impl Host, forgotten: &[String], json: String) -> Result<String> {
    if forgotten.is_empty() {
        return Ok(json);
    }
    let root: Value = serde_json::from_str(&json).unwrap_or_default();
    let mut kept = json;
    for puuid in root.pointer("/metadata/participants").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        let hash = host.digest(puuid).await?;
        if forgotten.contains(&hash) {
            kept = kept.replace(&format!("\"{puuid}\""), &format!("\"{}\"", alias(&hash)));
        }
    }
    Ok(kept)
}
