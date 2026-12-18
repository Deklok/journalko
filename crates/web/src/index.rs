//! The index database: invites, connected players, what they share, who played in which match.

use journal_core::api::coded_id;
use journal_store::db::{Row, Value};
use journal_store::views::public::{Choices, PublicNames};
use journal_store::{Result, StoreError};
use serde::Serialize;

use crate::host::Host;
use crate::pc::Report;
use crate::player::text;
use crate::sets::Said;

pub const SCHEMA: &str = include_str!("../index.sql");

/// Someone who may sign in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// `players.email`: the invited email, or `riot:<coded id>` for a Riot sign-in.
    pub email: String,
    /// `Name#TAG`, as invited or as Riot's sign-in gave it.
    pub riot_id: String,
    /// `None` before connecting.
    pub player: Option<Connected>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connected {
    /// The coded id.
    pub player: String,
    pub name: String,
    pub tag: String,
    pub connected_at: i64,
    pub leaving: bool,
    pub shared: bool,
    pub choices: Choices,
}

/// A player who shares a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Public {
    /// The coded id.
    pub player: String,
    /// `Name#TAG`.
    pub riot_id: String,
    pub choices: Choices,
}

/// A Windows app linked to a player's journal, as they see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pc {
    pub id: String,
    pub name: String,
    #[serde(rename = "seenAtMs")]
    pub seen_at: i64,
}

/// Whose PC a key is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linked {
    /// The coded id.
    pub player: String,
    /// `Name#TAG`.
    pub riot_id: String,
    /// The PC has reported a game of this player's before.
    pub known: bool,
    /// The player's ids moved to a new key and they have not signed in with Riot since.
    pub carried: bool,
}

/// Whose games a PC reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Whose {
    Yours,
    NotYours,
    /// Nobody here has any of them.
    Unknown,
}

/// Who shares a profile: they chose to, they are connected and not leaving, they signed in with Riot or are still
/// invited, they signed in with Riot since their ids moved to a new key, and nobody asked that they be forgotten. Whatever
/// shows one player to another starts here.
const PUBLIC: &str = "SELECT f.* FROM profiles f \
    JOIN players p ON p.player = f.player AND p.leaving = 0 \
    WHERE f.shared = 1 AND (p.email LIKE 'riot:%' OR EXISTS(SELECT 1 FROM invites i WHERE i.email = p.email)) \
      AND NOT EXISTS(SELECT 1 FROM forget_requests r WHERE r.puuid = p.puuid) \
      AND NOT EXISTS(SELECT 1 FROM carried c WHERE c.player = p.player)";

/// Whom a PC can be linked to: connected and not leaving, signed in with Riot or still invited, and nobody asked that
/// they be forgotten. A carried player's PC stays linked: it waits for them to sign in.
const LINKABLE: &str = "SELECT p.player, p.name || '#' || p.tag AS riot_id FROM players p \
    WHERE p.leaving = 0 AND (p.email LIKE 'riot:%' OR EXISTS(SELECT 1 FROM invites i WHERE i.email = p.email)) \
      AND NOT EXISTS(SELECT 1 FROM forget_requests r WHERE r.puuid = p.puuid)";

/// PCs one player can link.
const PCS: usize = 5;
/// Players one search finds.
const FOUND: usize = 10;
/// What is typed to search is cut to this many characters.
const TYPED: usize = 60;
/// Fewer characters than this find nobody.
const TYPED_LEAST: usize = 3;

/// `None` for an email that is not invited.
pub async fn person(host: &impl Host, email: &str) -> Result<Option<Person>> {
    let sql = "SELECT i.riot_id, p.player, p.name, p.tag, p.connected_at, p.leaving, coalesce(f.shared, 0), f.choices \
               FROM invites i LEFT JOIN players p ON p.email = i.email LEFT JOIN profiles f ON f.player = p.player \
               WHERE i.email = ?1";
    let rows = host.index(sql, vec![Value::Text(email.to_string())]).await?;
    let Some(row) = rows.first() else { return Ok(None) };
    Ok(Some(Person { email: email.to_string(), riot_id: row.get(0)?, player: connected(row, 1)? }))
}

/// `player` signed in with Riot: a row connected through an invited email signs in with Riot from now on, its email
/// gone.
pub async fn signs_in_with_riot(host: &impl Host, player: &str) -> Result<()> {
    let login = riot_login(player);
    host.index("UPDATE players SET email = ?2 WHERE player = ?1 AND email <> ?2", vec![text(player), text(&login)]).await?;
    Ok(())
}

/// Whether `player`'s ids moved to a new key and they have not signed in with Riot since.
pub async fn is_carried(host: &impl Host, player: &str) -> Result<bool> {
    Ok(!host.index("SELECT 1 FROM carried WHERE player = ?1", vec![text(player)]).await?.is_empty())
}

/// `player` signed in with Riot since their ids moved: their games are collected and shown again.
pub async fn uncarry(host: &impl Host, player: &str) -> Result<()> {
    host.index("DELETE FROM carried WHERE player = ?1", vec![text(player)]).await.map(drop)
}

/// Whoever signed in with Riot as `puuid`, named `riot_id`.
pub async fn person_by_player(host: &impl Host, puuid: &str, riot_id: &str) -> Result<Person> {
    let player = coded_id(puuid);
    let sql = "SELECT p.player, p.name, p.tag, p.connected_at, p.leaving, coalesce(f.shared, 0), f.choices \
               FROM players p LEFT JOIN profiles f ON f.player = p.player WHERE p.player = ?1";
    let rows = host.index(sql, vec![text(&player)]).await?;
    let player = match rows.first() {
        Some(row) => connected(row, 0)?,
        None => None,
    };
    Ok(Person { email: riot_login(&coded_id(puuid)), riot_id: riot_id.to_string(), player })
}

/// `players.email` of whoever signs in with Riot as `player`.
fn riot_login(player: &str) -> String {
    format!("riot:{player}")
}

/// From the columns from `first` on: player, name, tag, connected_at, leaving, shared, choices.
fn connected(row: &Row, first: usize) -> Result<Option<Connected>> {
    let Some(player) = row.get::<_, Option<String>>(first)? else { return Ok(None) };
    Ok(Some(Connected {
        player,
        name: row.get(first + 1)?,
        tag: row.get(first + 2)?,
        connected_at: row.get(first + 3)?,
        leaving: row.get(first + 4)?,
        shared: row.get(first + 5)?,
        choices: match row.get::<_, Option<String>>(first + 6)? {
            Some(choices) => read_choices(&choices)?,
            None => Choices::default(),
        },
    }))
}

fn read_choices(json: &str) -> Result<Choices> {
    serde_json::from_str(json).map_err(|e| StoreError::Other(format!("what a player shares: {e}")))
}

/// Connects a player to a login. Nothing changes when either is connected already.
pub async fn connect(host: &impl Host, email: &str, puuid: &str, name: &str, tag: &str) -> Result<()> {
    // Whoever connects starts with nothing shared, whatever was left behind.
    let unshare = "DELETE FROM profiles WHERE player = ?1 AND NOT EXISTS(SELECT 1 FROM players WHERE player = ?1)";
    host.index(unshare, vec![Value::Text(coded_id(puuid))]).await?;
    let sql = "INSERT OR IGNORE INTO players(player, email, puuid, name, tag, connected_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
    let mut params = [coded_id(puuid).as_str(), email, puuid, name, tag].map(|s| Value::Text(s.to_string())).to_vec();
    params.push(Value::Integer(host.now_ms()));
    host.index(sql, params).await.map(drop)
}

/// The coded id of everyone connected whose games are collected, and whether they are leaving. A carried player's are not,
/// until they sign in with Riot; their leaving still ends.
pub async fn players(host: &impl Host) -> Result<Vec<(String, bool)>> {
    let sql = "SELECT player, leaving FROM players WHERE leaving = 1 OR player NOT IN (SELECT player FROM carried) ORDER BY player";
    let rows = host.index(sql, Vec::new()).await?;
    rows.iter().map(|row| Ok((row.get(0)?, row.get(1)?))).collect()
}

/// Shares a connected player's profile, or stops. Nothing happens for someone not connected, or leaving.
pub async fn share(host: &impl Host, connected: &Connected, on: bool) -> Result<()> {
    let update = "shared = excluded.shared, shared_at = CASE WHEN profiles.shared = 1 THEN profiles.shared_at ELSE excluded.shared_at END";
    put_profile(host, connected, on, update).await
}

/// Changes what a connected player shares, or will when they share it.
pub async fn choose(host: &impl Host, connected: &Connected) -> Result<()> {
    put_profile(host, connected, false, "choices = excluded.choices").await
}

async fn put_profile(host: &impl Host, connected: &Connected, shared: bool, update: &str) -> Result<()> {
    let choices = serde_json::to_string(&connected.choices).map_err(|e| StoreError::Other(e.to_string()))?;
    let address = address(&format!("{}#{}", connected.name, connected.tag));
    let sql = format!(
        "INSERT INTO profiles(player, shared, shared_at, choices, name, tag, address, folded, named_at) \
         SELECT player, ?2, ?3, ?4, name, tag, ?5, ?6, connected_at FROM players WHERE player = ?1 AND leaving = 0 \
         ON CONFLICT(player) DO UPDATE SET {update}"
    );
    let params = vec![
        Value::Text(connected.player.clone()),
        Value::Integer(shared.into()),
        Value::Integer(host.now_ms()),
        Value::Text(choices),
        Value::Text(address.clone()),
        Value::Text(folded(&address)),
    ];
    host.index(&sql, params).await.map(drop)
}

/// A player shares nothing any more.
pub async fn unshare(host: &impl Host, player: &str) -> Result<()> {
    host.index("DELETE FROM profiles WHERE player = ?1", vec![Value::Text(player.to_string())]).await.map(drop)
}

/// The sharing players whose name was last known to be right before `before`, the longest ago first.
pub async fn names_due(host: &impl Host, before: i64, most: usize) -> Result<Vec<String>> {
    let sql = format!("SELECT player FROM ({PUBLIC}) WHERE named_at < ?1 ORDER BY named_at LIMIT {most}");
    host.index(&sql, vec![Value::Integer(before)]).await?.iter().map(|row| row.get(0)).collect()
}

/// A sharing player's name is right as of now: `Some`, the one they have now.
pub async fn named(host: &impl Host, player: &str, name: Option<(&str, &str)>) -> Result<()> {
    if let Some((name, tag)) = name {
        let address = address(&format!("{name}#{tag}"));
        let sql = "UPDATE profiles SET name = ?2, tag = ?3, address = ?4, folded = ?5 WHERE player = ?1";
        host.index(sql, vec![text(player), text(name), text(tag), text(&address), text(&folded(&address))]).await?;
        let sql = "UPDATE players SET name = ?2, tag = ?3 WHERE player = ?1";
        host.index(sql, vec![text(player), text(name), text(tag)]).await?;
    }
    let sql = "UPDATE profiles SET named_at = ?2 WHERE player = ?1";
    host.index(sql, vec![text(player), Value::Integer(host.now_ms())]).await.map(drop)
}

/// Whoever shares the profile at this Riot ID.
pub async fn public_at(host: &impl Host, riot_id: &str) -> Result<Option<Public>> {
    let sql = format!("SELECT player, name, tag, choices FROM ({PUBLIC}) WHERE address = ?1 ORDER BY shared_at DESC LIMIT 1");
    let rows = host.index(&sql, vec![Value::Text(address(riot_id))]).await?;
    rows.first().map(public).transpose()
}

/// The players whose shared Riot ID starts like `typed`.
pub async fn public_like(host: &impl Host, typed: &str) -> Result<Vec<Public>> {
    let typed: String = folded(&address(typed.trim())).chars().take(TYPED).collect();
    if typed.chars().count() < TYPED_LEAST {
        return Ok(Vec::new());
    }
    // Not LIKE: what is typed may hold `%` and `_`, and the database refuses a long pattern.
    let sql = format!(
        "SELECT player, name, tag, choices FROM ({PUBLIC}) f WHERE substr(folded, 1, length(?1)) = ?1 \
           AND NOT EXISTS(SELECT 1 FROM ({PUBLIC}) l WHERE l.address = f.address AND l.shared_at > f.shared_at) \
         ORDER BY folded LIMIT {FOUND}"
    );
    host.index(&sql, vec![Value::Text(typed)]).await?.iter().map(public).collect()
}

/// This player's name, everyone they played with or against who shares too, and who asked to be forgotten.
pub async fn public_names(host: &impl Host, of: &Public) -> Result<PublicNames> {
    let sql = format!(
        "SELECT DISTINCT f.player, f.name || '#' || f.tag FROM match_players mine \
         JOIN match_players met ON met.match_id = mine.match_id JOIN ({PUBLIC}) f ON f.player = met.player WHERE mine.player = ?1"
    );
    let rows = host.index(&sql, vec![Value::Text(of.player.clone())]).await?;
    let sharing = rows.iter().map(|row| Ok((row.get(0)?, row.get(1)?))).collect::<Result<_>>()?;
    let asked = host.index("SELECT puuid FROM forget_requests", Vec::new()).await?;
    let left = asked.iter().map(|row| Ok(coded_id(&row.get::<_, String>(0)?))).collect::<Result<_>>()?;
    Ok(PublicNames { own: of.riot_id.clone(), sharing, left })
}

fn public(row: &Row) -> Result<Public> {
    let (name, tag, choices): (String, String, String) = (row.get(1)?, row.get(2)?, row.get(3)?);
    Ok(Public { player: row.get(0)?, riot_id: format!("{name}#{tag}"), choices: read_choices(&choices)? })
}

fn address(riot_id: &str) -> String {
    riot_id.to_lowercase()
}

fn folded(address: &str) -> String {
    let plain = |c| match c {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        'ñ' => 'n',
        other => other,
    };
    address.chars().map(plain).collect()
}

/// A player's code to link a PC, in place of the one before. Nothing happens for someone leaving.
pub async fn put_code(host: &impl Host, player: &str, code_hash: &str, at: i64) -> Result<()> {
    let sql = "INSERT OR REPLACE INTO pc_codes(code_hash, player, made_at) \
               SELECT ?2, player, ?3 FROM players WHERE player = ?1 AND leaving = 0";
    host.index(sql, vec![text(player), text(code_hash), Value::Integer(at)]).await.map(drop)
}

/// Whose code this is, if it was made after `since`. It is used up.
pub async fn use_code(host: &impl Host, code_hash: &str, since: i64) -> Result<Option<String>> {
    let sql = "DELETE FROM pc_codes WHERE code_hash = ?1 AND made_at > ?2 RETURNING player";
    host.index(sql, vec![text(code_hash), Value::Integer(since)]).await?.first().map(|row| row.get(0)).transpose()
}

/// Links a PC, and answers its player's `Name#TAG`: `None` for who may not have one. One of the same name gives it
/// its place; one too many, the one seen longest ago does.
pub async fn put_pc(host: &impl Host, player: &str, key_hash: &str, pc: &Pc) -> Result<Option<String>> {
    let make_room = format!(
        "DELETE FROM pcs WHERE player = ?1 AND (name = ?2 OR key_hash IN (\
           SELECT key_hash FROM pcs WHERE player = ?1 AND name <> ?2 ORDER BY seen_at DESC LIMIT -1 OFFSET {}))",
        PCS - 1
    );
    host.index(&make_room, vec![text(player), text(&pc.name)]).await?;
    let sql = format!(
        "INSERT INTO pcs(key_hash, id, player, name, made_at, seen_at) \
         SELECT ?2, ?3, player, ?4, ?5, ?5 FROM ({LINKABLE}) WHERE player = ?1 \
         RETURNING (SELECT l.riot_id FROM ({LINKABLE}) l WHERE l.player = pcs.player)"
    );
    let at = Value::Integer(pc.seen_at);
    let rows = host.index(&sql, vec![text(player), text(key_hash), text(&pc.id), text(&pc.name), at]).await?;
    rows.first().map(|row| row.get(0)).transpose()
}

/// The player a PC's key opens, if they may still have one. The PC was seen now.
pub async fn by_key(host: &impl Host, key_hash: &str) -> Result<Option<Linked>> {
    let sql = format!(
        "UPDATE pcs SET seen_at = ?2 WHERE key_hash = ?1 AND player IN (SELECT player FROM ({LINKABLE})) \
         RETURNING player, (SELECT l.riot_id FROM ({LINKABLE}) l WHERE l.player = pcs.player), known, \
           EXISTS(SELECT 1 FROM carried c WHERE c.player = pcs.player)"
    );
    let rows = host.index(&sql, vec![text(key_hash), Value::Integer(host.now_ms())]).await?;
    rows.first().map(|row| Ok(Linked { player: row.get(0)?, riot_id: row.get(1)?, known: row.get(2)?, carried: row.get(3)? })).transpose()
}

/// Whose `games` these are, as far as anyone here has them.
pub async fn whose(host: &impl Host, player: &str, games: &[&str]) -> Result<Whose> {
    let sql = "SELECT count(*), coalesce(sum(player = ?1), 0) FROM match_players WHERE match_id IN (SELECT value FROM json_each(?2))";
    let rows = host.index(sql, vec![text(player), list(games)?]).await?;
    let (known, theirs): (i64, i64) = rows.first().map_or(Ok((0, 0)), |row| Ok::<_, StoreError>((row.get(0)?, row.get(1)?)))?;
    Ok(if theirs > 0 { Whose::Yours } else if known > 0 { Whose::NotYours } else { Whose::Unknown })
}

/// Whether `player` is the one and only player of all of `games`, as far as anyone here has them. One game proves nothing:
/// whoever played against them is in it too. Nor does one with someone deleted: they may be back, under their own id.
pub async fn only_player(host: &impl Host, player: &str, games: &[&str]) -> Result<bool> {
    let sql = "WITH known AS (SELECT match_id, player FROM match_players WHERE match_id IN (SELECT value FROM json_each(?1)) \
                   AND match_id NOT IN (SELECT match_id FROM match_players WHERE player LIKE 'deleted-%' \
                     AND match_id IN (SELECT value FROM json_each(?1)))), \
                 all_of(n) AS (SELECT count(DISTINCT match_id) FROM known) \
               SELECT player FROM known, all_of WHERE n > 1 GROUP BY player HAVING count(*) = n";
    let rows = host.index(sql, vec![list(games)?]).await?;
    let in_all: Vec<String> = rows.iter().map(|row| row.get(0)).collect::<Result<_>>()?;
    Ok(in_all == [player])
}

/// A PC has reported a game of its player's.
pub async fn now_known(host: &impl Host, key_hash: &str) -> Result<()> {
    host.index("UPDATE pcs SET known = 1 WHERE key_hash = ?1", vec![text(key_hash)]).await.map(drop)
}

/// Keeps what a player's PC says of `sets`; one without games is taken back. Games no longer in their set stay
/// marked, for `drop_gone` once everyone has been told: whoever runs this again after a stop finds them still.
pub async fn put_sets(host: &impl Host, player: &str, sets: &[&Report]) -> Result<()> {
    let put = "INSERT INTO pc_sets(match_id, player, set_id, idx, end, ended_ms, at) \
               SELECT g.value, ?1, s.value ->> '$.id', g.key, s.value ->> '$.end', s.value ->> '$.endedMs', ?3 \
               FROM json_each(?2) s, json_each(s.value, '$.games') g \
               WHERE EXISTS(SELECT 1 FROM players p WHERE p.player = ?1 AND p.leaving = 0) \
               ON CONFLICT(match_id, player) DO UPDATE SET set_id = excluded.set_id, idx = excluded.idx, end = excluded.end, \
                 ended_ms = excluded.ended_ms, at = excluded.at, gone = 0 \
               WHERE pc_sets.set_id <> excluded.set_id OR pc_sets.idx <> excluded.idx OR pc_sets.end <> excluded.end \
                 OR pc_sets.ended_ms <> excluded.ended_ms OR pc_sets.gone";
    host.index(put, vec![text(player), list(sets)?, Value::Integer(host.now_ms())]).await?;
    let gone = "UPDATE pc_sets SET gone = 1 WHERE player = ?1 AND EXISTS(SELECT 1 FROM json_each(?2) s \
                  WHERE s.value ->> '$.id' = set_id \
                  AND NOT EXISTS(SELECT 1 FROM json_each(s.value, '$.games') g WHERE g.value = match_id))";
    host.index(gone, vec![text(player), list(sets)?]).await.map(drop)
}

/// All that was said of the sets that hold any of `games`.
pub async fn reports(host: &impl Host, games: &[&str]) -> Result<Vec<Said>> {
    let sql = "SELECT match_id, player, set_id, idx, end, at FROM pc_sets WHERE gone = 0 AND (player, set_id) IN \
               (SELECT player, set_id FROM pc_sets WHERE gone = 0 AND match_id IN (SELECT value FROM json_each(?1)))";
    let rows = host.index(sql, vec![list(games)?]).await?;
    let said = |row: &Row| {
        let end = serde_json::from_value(row.get::<_, String>(4)?.into()).map_err(|e| StoreError::Other(e.to_string()))?;
        Ok(Said { game: row.get(0)?, player: row.get(1)?, set: row.get(2)?, idx: row.get(3)?, end, at: row.get(5)? })
    };
    rows.iter().map(said).collect()
}

/// Everyone else connected and not carried who played in the games `player`'s PCs reported, those just taken back included.
/// `of`: only the games whose `set_id` or `match_id` is one of these.
pub async fn others(host: &impl Host, player: &str, of: Option<(&'static str, &[String])>) -> Result<Vec<String>> {
    let (column, these) = of.unzip();
    let only = column.map_or(String::new(), |column| format!("AND r.{column} IN (SELECT value FROM json_each(?2))"));
    let sql = format!(
        "SELECT DISTINCT m.player FROM pc_sets r JOIN match_players m ON m.match_id = r.match_id AND m.player <> r.player \
         JOIN players p ON p.player = m.player AND p.leaving = 0 \
         WHERE r.player = ?1 AND p.player NOT IN (SELECT player FROM carried) {only} ORDER BY 1"
    );
    let params = [Ok(text(player))].into_iter().chain(these.map(list)).collect::<Result<_>>()?;
    host.index(&sql, params).await?.iter().map(|row| row.get(0)).collect()
}

/// Takes back all that a leaving player's PCs said. It stays marked until `forget_pcs`.
pub async fn take_back(host: &impl Host, player: &str) -> Result<()> {
    host.index("UPDATE pc_sets SET gone = 1 WHERE player = ?1", vec![text(player)]).await.map(drop)
}

/// Deletes a leaving player's keys, code and reports.
pub async fn forget_pcs(host: &impl Host, player: &str) -> Result<()> {
    for table in ["pcs", "pc_codes", "pc_sets"] {
        host.index(&format!("DELETE FROM {table} WHERE player = ?1"), vec![text(player)]).await?;
    }
    Ok(())
}

/// Deletes what is marked in `sets`, now that everyone knows. Someone leaving still has to tell: `forget_pcs` does it then.
pub async fn drop_gone(host: &impl Host, player: &str, sets: &[String]) -> Result<()> {
    let sql = "DELETE FROM pc_sets WHERE player = ?1 AND gone = 1 AND set_id IN (SELECT value FROM json_each(?2)) \
               AND EXISTS(SELECT 1 FROM players p WHERE p.player = ?1 AND p.leaving = 0)";
    host.index(sql, vec![text(player), list(sets)?]).await.map(drop)
}

/// One parameter for many values: a statement takes no more than 100.
fn list(values: &(impl Serialize + ?Sized)) -> Result<Value> {
    serde_json::to_string(values).map(Value::Text).map_err(|e| StoreError::Other(e.to_string()))
}

/// The PCs linked to a player, the last one seen first.
pub async fn pcs(host: &impl Host, player: &str) -> Result<Vec<Pc>> {
    let rows = host.index("SELECT id, name, seen_at FROM pcs WHERE player = ?1 ORDER BY seen_at DESC, id", vec![text(player)]).await?;
    rows.iter().map(|row| Ok(Pc { id: row.get(0)?, name: row.get(1)?, seen_at: row.get(2)? })).collect()
}

/// A PC lets go of its own key. False when the key opened nothing.
pub async fn unlink(host: &impl Host, key_hash: &str) -> Result<bool> {
    Ok(!host.index("DELETE FROM pcs WHERE key_hash = ?1 RETURNING id", vec![text(key_hash)]).await?.is_empty())
}

/// A player lets go of one of their PCs.
pub async fn unlink_own(host: &impl Host, player: &str, id: &str) -> Result<()> {
    host.index("DELETE FROM pcs WHERE player = ?1 AND id = ?2", vec![text(player), text(id)]).await.map(drop)
}

/// A player's journal no longer holds any match. One nobody holds goes, and with it who played in it.
pub async fn let_go_of_all(host: &impl Host, player: &str) -> Result<()> {
    let this = || vec![Value::Text(player.to_string())];
    host.index("UPDATE match_players SET holds = 0 WHERE player = ?1", this()).await?;
    let unheld = "SELECT m.match_id FROM match_players m WHERE m.player = ?1 AND NOT EXISTS(\
                  SELECT 1 FROM match_players h WHERE h.match_id = m.match_id AND h.holds = 1)";
    let rows = host.index(unheld, this()).await?;
    let ids: Vec<String> = rows.iter().map(|row| row.get(0)).collect::<Result<_>>()?;
    host.drop_matches(&ids).await?;
    host.index(&format!("DELETE FROM match_players WHERE match_id IN ({unheld})"), this()).await.map(drop)
}

/// The same for one match.
pub async fn let_go(host: &impl Host, player: &str, match_id: &str) -> Result<()> {
    let this = || Value::Text(match_id.to_string());
    let release = "UPDATE match_players SET holds = 0 WHERE match_id = ?1 AND player = ?2";
    host.index(release, vec![this(), Value::Text(player.to_string())]).await?;
    let held = "SELECT 1 FROM match_players WHERE match_id = ?1 AND holds = 1";
    if host.index(held, vec![this()]).await?.is_empty() {
        host.drop_matches(&[match_id.to_string()]).await?;
        // Someone may have taken hold of it meanwhile.
        host.index(&format!("DELETE FROM match_players WHERE match_id = ?1 AND NOT EXISTS({held})"), vec![this()]).await?;
    }
    Ok(())
}
