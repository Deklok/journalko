//! The games of the linked web account: `raw/past/` holds them as the site gave them, and a journal that is being made takes
//! them in after everything this PC recorded. They never go into a journal that is in use.
//!
//! `raw/past/<folder>/<game>.json.gz` is one copy. `raw/past/sets.json` is the list they belong to: it is written after its
//! copies, so it only ever describes a whole download. A copy it does not name is passed over.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use journal_core::api::{exact_id, read_match, ApiMatch, DELETED};
use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::roster::Roster;
use journal_core::summary::GameRecord;
use serde::{Deserialize, Serialize};

use crate::db::{params, Db, OptionalExtension};
use crate::feed;
use crate::journal::Journal;
use crate::paths::DataDir;
use crate::rawfiles::{replace, write_if_absent};
use crate::state::StateDb;
use crate::Result;

const LIST: &str = "sets.json";

/// The site's list of the account's finished sets, and whose it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Past {
    /// Where its copies are, as `folder_of` names it.
    pub folder: String,
    /// The player, as this PC knows them and as the site does.
    pub account: String,
    pub you: String,
    /// Copies of another edition are thrown away.
    pub edition: String,
    pub rev: i64,
    /// The site has the player's whole import.
    pub imported: bool,
    /// The oldest first.
    pub sets: Vec<PastSet>,
    pub names: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastSet {
    pub id: String,
    /// In the order they were played.
    pub games: Vec<PastGame>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastGame {
    pub id: String,
    /// The own side first, as `SetGame::players` has them.
    pub players: Vec<String>,
}

/// The same for the same text in every build, so it can name a folder.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// What the name of every folder of the link with this sealed key starts with.
fn of_key(link_key: &str) -> String {
    format!("{:016x}-", hash(link_key))
}

pub fn folder_of(link_key: &str, you: &str, edition: &str) -> String {
    format!("{}{:016x}", of_key(link_key), hash(&format!("{you}\n{edition}")))
}

impl Past {
    /// What the journal notes of the list it was made with.
    pub fn stamp(&self) -> String {
        format!("{}:{}", self.folder, self.rev)
    }

    pub fn games(&self) -> impl Iterator<Item = &PastGame> {
        self.sets.iter().flat_map(|set| &set.games)
    }
}

// --- the folder -----------------------------------------------------------------------------------------

/// Keeps one copy, as the site sent it.
pub fn keep_copy(data: &DataDir, folder: &str, game: &str, json: &str) -> io::Result<()> {
    let mut packed = GzEncoder::new(Vec::new(), Compression::default());
    packed.write_all(json.as_bytes())?;
    write_if_absent(&data.past().join(folder).join(format!("{game}.json.gz")), &packed.finish()?).map(drop)
}

/// The games a folder has a copy of.
pub fn copies(data: &DataDir, folder: &str) -> io::Result<HashSet<String>> {
    let entries = match fs::read_dir(data.past().join(folder)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(HashSet::new()),
        Err(e) => return Err(e),
    };
    let mut games = HashSet::new();
    for entry in entries {
        games.extend(entry?.file_name().to_string_lossy().strip_suffix(".json.gz").map(str::to_string));
    }
    Ok(games)
}

/// Puts the list in place of the one before, once every copy it asks for is here.
pub fn keep_list(data: &DataDir, past: &Past) -> Result<()> {
    Ok(replace(&data.past().join(LIST), serde_json::to_string(past)?.as_bytes())?)
}

/// `None` also for one that is no list: it is asked for again.
fn list(data: &DataDir) -> io::Result<Option<Past>> {
    match fs::read(data.past().join(LIST)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// What the journal has to be made with, and how many files of another link, or of none, could not be removed.
pub struct Found {
    pub past: Option<Past>,
    pub left: u32,
}

/// The list of the link there is in `state`. Whatever came with another link, or is there without one, goes. `None`: what is
/// there can't be read now. Then the journal goes on as it is, for that must not stop the tracking.
pub fn of_link(data: &DataDir, state: &StateDb) -> Result<Option<Found>> {
    let key = state.link_key()?;
    let entries = match fs::read_dir(data.past()) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Some(Found { past: None, left: 0 })),
        Err(_) => return Ok(key.is_none().then_some(Found { past: None, left: 1 })),
    };
    let past = match &key {
        Some(key) => {
            let Ok(list) = list(data) else { return Ok(None) };
            list.filter(|past| past.folder == folder_of(key, &past.you, &past.edition))
        }
        None => None,
    };
    let mut left = 0;
    for entry in entries {
        let Ok(entry) = entry else {
            left += 1;
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let stays = key.as_ref().is_some_and(|key| name.starts_with(&of_key(key)) || (name.starts_with(LIST) && past.is_some()));
        if !stays {
            let path = entry.path();
            let gone = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
            left += u32::from(gone.is_err_and(|e| e.kind() != io::ErrorKind::NotFound));
        }
    }
    Ok(Some(Found { past, left }))
}

/// The listed games neither the journal nor the folder has the stats of, the newest first.
pub fn missing(journal: &dyn Db, data: &DataDir, past: &Past) -> Result<Vec<String>> {
    let copies = copies(data, &past.folder)?;
    let mut missing = Vec::new();
    for game in past.games().filter(|game| !copies.contains(&game.id)) {
        let own = "SELECT EXISTS(SELECT 1 FROM games WHERE game_id = ?1 AND self_id IS NOT NULL)";
        if !journal.query_row(own, [&game.id], |r| r.get::<_, bool>(0))? {
            missing.push(game.id.clone());
        }
    }
    missing.reverse();
    Ok(missing)
}

/// `Past::stamp` of the list a journal was made with.
pub fn stamp_of(journal: &dyn Db) -> Result<Option<String>> {
    journal.query_row("SELECT value FROM meta WHERE key = 'past'", [], |r| r.get(0)).optional()
}

/// The folders of other lists than the one with this folder. Only whoever writes there may remove them: one could be half a
/// download.
pub fn other_folders(data: &DataDir, than: &str) -> io::Result<Vec<PathBuf>> {
    let entries = fs::read_dir(data.past())?.map(|entry| entry.map(|entry| entry.path())).collect::<io::Result<Vec<_>>>()?;
    Ok(entries.into_iter().filter(|path| path.is_dir() && !path.ends_with(than)).collect())
}

// --- what goes in ---------------------------------------------------------------------------------------

/// A game of the list that has to go in.
struct Going<'a> {
    set: &'a PastSet,
    game: &'a PastGame,
    /// Its players, as this PC knows them.
    players: Vec<String>,
    to: To,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum To {
    /// The log showed it, in this set: it only lacks its stats.
    Fill(String),
    /// The log never showed it. The PC's sets that hold a game of the same listed set, none for one of its own.
    Join(Vec<String>),
}

/// What this PC recorded of a listed game.
struct Own {
    series: String,
    account: String,
    /// From a summary of its own.
    recorded: bool,
}

struct Plan<'a> {
    going: Vec<Going<'a>>,
    pairs: HashMap<String, String>,
    /// Players two games disagree on.
    clashes: usize,
    /// Listed games of a set that turned out to be training.
    dropped: HashSet<String>,
    /// A listed game there is a copy of was left alone because this PC still asks for its own summary.
    waits: bool,
}

impl Plan<'_> {
    fn print(&self) -> String {
        let one = |g: &Going| format!("{} {} {:?} {}\n", g.set.id, g.game.id, g.to, g.players.join(" "));
        if self.going.is_empty() { String::new() } else { format!("{:016x}", hash(&self.going.iter().map(one).collect::<String>())) }
    }

    fn id_here<'b>(&'b self, player: &'b str) -> &'b str {
        self.pairs.get(player).map_or(player, String::as_str)
    }
}

/// Reads the same from a journal without the past games and from one that has them: what they brought is passed over.
/// `dropped`: the games of the sets the log's own rules took out.
fn plan<'a>(j: &Journal, data: &DataDir, past: &'a Past, dropped: &HashSet<String>, state: &StateDb) -> Result<Plan<'a>> {
    let open: HashSet<String> = state.open_jobs()?.into_iter().map(|job| job.game.0).collect();
    // None to read, none to put in, as for a folder that does not read in `of_link`.
    let copies = copies(data, &past.folder).unwrap_or_default();
    let mut own: HashMap<&str, Own> = HashMap::new();
    for game in past.games() {
        let row = "SELECT series_id, account, self_id IS NOT NULL FROM games WHERE game_id = ?1 AND past = 0";
        let row = j.connection().query_row(row, [&game.id], |r| Ok(Own { series: r.get(0)?, account: r.get(1)?, recorded: r.get(2)? }));
        own.extend(row.optional()?.map(|row| (&*game.id, row)));
    }
    let (pairs, clashes) = pairs(j, past, &own)?;
    let mut plan = Plan { going: Vec::new(), pairs, clashes, dropped: HashSet::new(), waits: false };
    for set in &past.sets {
        let mut theirs: Vec<String> = Vec::new();
        for row in set.games.iter().filter_map(|game| own.get(&*game.id)).filter(|row| row.account == past.account) {
            if !theirs.contains(&row.series) {
                theirs.push(row.series.clone());
            }
        }
        for game in &set.games {
            let to = match own.get(&*game.id) {
                Some(row) if row.recorded || row.account != past.account => continue,
                Some(_) if open.contains(&game.id) => {
                    plan.waits |= copies.contains(&game.id);
                    continue;
                }
                Some(row) => To::Fill(row.series.clone()),
                None if dropped.contains(&game.id) => {
                    plan.dropped.insert(game.id.clone());
                    continue;
                }
                None if is_training(j, &game.id)? => continue,
                None => To::Join(theirs.clone()),
            };
            if copies.contains(&game.id) {
                let players = game.players.iter().map(|player| plan.id_here(player).to_string()).collect();
                plan.going.push(Going { set, game, players, to });
            }
        }
    }
    Ok(plan)
}

fn is_training(j: &Journal, game: &str) -> Result<bool> {
    j.connection().query_row("SELECT EXISTS(SELECT 1 FROM lab_games WHERE game_id = ?1)", [game], |r| r.get(0))
}

/// The ids of one player on the site and here, and how many ids were left out because two games disagree on them.
fn pairs(j: &Journal, past: &Past, own: &HashMap<&str, Own>) -> Result<(HashMap<String, String>, usize)> {
    let mut seen: BTreeSet<(String, String)> = BTreeSet::from([(past.you.clone(), past.account.clone())]);
    for game in past.games() {
        // A game this PC played on another account has that account's player first.
        if !own.get(&*game.id).is_some_and(|row| row.recorded && row.account == past.account) {
            continue;
        }
        let Some(record) = j.stored_record(&GameId(game.id.clone()))? else { continue };
        let here: Vec<String> = players_of(&record).map(|player| player.to_lowercase()).collect();
        if here.len() == game.players.len() {
            let both = game.players.iter().cloned().zip(here);
            seen.extend(both.filter(|(there, _)| !there.starts_with(DELETED)));
        }
    }
    let (mut partners_there, mut partners_here) = (HashMap::new(), HashMap::new());
    for (there, here) in &seen {
        *partners_there.entry(there.clone()).or_insert(0) += 1;
        *partners_here.entry(here.clone()).or_insert(0) += 1;
    }
    let all = partners_there.len();
    let mut pairs: HashMap<String, String> =
        seen.into_iter().filter(|(there, here)| partners_there[there] == 1 && partners_here[here] == 1).collect();
    pairs.insert(past.you.clone(), past.account.clone());
    let clashes = all - pairs.len();
    Ok((pairs, clashes))
}

/// In the order the site lists them.
fn players_of(record: &GameRecord) -> impl Iterator<Item = &str> {
    record.me.players.iter().chain(&record.them.players).map(|player| player.puuid.as_str())
}

/// A copy as a game of this PC's journal, with its players by the ids of `going`. The error names no player.
fn read_copy(data: &DataDir, past: &Past, going: &Going, roster: &Roster) -> std::result::Result<ApiMatch, String> {
    let path = data.past().join(&past.folder).join(format!("{}.json.gz", going.game.id));
    let mut json = String::new();
    let file = fs::File::open(path).map_err(|e| format!("the copy could not be read: {}", e.kind()))?;
    GzDecoder::new(file).read_to_string(&mut json).map_err(|e| format!("the copy does not unpack: {}", e.kind()))?;
    let mut read = read_match(&json, &exact_id(&past.you), roster).map_err(|e| e.to_string())?;
    if read.record.game.0 != going.game.id {
        return Err("the copy names another game".into());
    }
    // By their place in the list: a copy can have the id of someone the list calls forgotten.
    let record = &mut read.record;
    let players: Vec<_> = record.me.players.iter_mut().chain(&mut record.them.players).collect();
    if players.len() != going.players.len() {
        return Err("the copy has another number of players than the list".into());
    }
    for (player, id) in players.into_iter().zip(&going.players) {
        if player.is_self != (*id == past.account) {
            return Err("the copy has the player in another place than the list".into());
        }
        player.puuid.clone_from(id);
    }
    Ok(read)
}

/// What a journal notes of the list it was made with, beside its stamp.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Made {
    print: String,
    dropped: HashSet<String>,
    /// As in `Plan`: the same list can bring more once that is over.
    waits: bool,
    went: Went,
}

/// How many games of the list went in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Went {
    /// Games this PC never saw.
    pub new: usize,
    /// Games that got their stats.
    pub filled: usize,
    /// Players two games disagree on, left as the site has them.
    pub clashes: usize,
}

/// Puts the games of the list in a journal that has everything this PC recorded. `dropped`: as in `plan`.
pub(crate) fn put_in(j: &mut Journal, data: &DataDir, past: &Past, dropped: HashSet<String>, state: &StateDb, roster: &Roster) -> Result<()> {
    let mut plan = plan(j, data, past, &dropped, state)?;
    // The runs of a log without a clue would take their account from the past games.
    if !j.has_account(&past.account)? {
        plan.going.clear();
    }
    let mut went = Went { clashes: plan.clashes, ..Went::default() };
    for of_set in plan.going.chunk_by(|a, b| a.set.id == b.set.id) {
        // When the last game of a set of its own was over.
        let mut over: Option<LogTime> = None;
        for going in of_set {
            let copy = match read_copy(data, past, going, roster) {
                Ok(copy) => copy,
                Err(why) => {
                    feed::unreadable(j, &going.game.id, LogTime(0), &why)?;
                    continue;
                }
            };
            let series = match &going.to {
                To::Fill(series) => {
                    went.filled += 1;
                    SeriesId(series.clone())
                }
                To::Join(sets) => {
                    if went.new == 0 {
                        feed::begin(j, &past.account, LogTime(0))?;
                    }
                    went.new += 1;
                    let joined = j.closest_set(sets, copy.started_ms, copy.ended_ms)?;
                    if joined.is_none() {
                        over = Some(LogTime(copy.ended_ms));
                    }
                    let series = joined.unwrap_or_else(|| SeriesId(going.set.id.clone()));
                    feed::tell(j, &copy, &series)?;
                    j.mark_past(&copy.record.game, &series)?;
                    series
                }
            };
            feed::record(j, copy.record, &series, &past.account)?;
            // Nor does a copy say whose a run of the log is.
            j.connection().execute("UPDATE games SET self_id = NULL WHERE game_id = ?1", [&going.game.id])?;
        }
        if let Some(at) = over {
            feed::close_set(j, SeriesId(of_set[0].set.id.clone()), at)?;
        }
    }
    // Last, and dated before everything: a name this PC reads later wins.
    let known = j.names()?;
    for (player, name) in &past.names {
        let player = plan.id_here(player);
        if !known.contains_key(player) {
            j.put_name(player, name, LogTime(0))?;
        }
    }
    let made = Made { print: plan.print(), dropped: plan.dropped, waits: plan.waits, went };
    j.note_past(&past.stamp(), &made)
}

/// What to do about a list that is not the one the journal was made with.
pub struct Settled {
    /// The journal has to be made again.
    pub remake: bool,
    /// As in `Found`.
    pub left: u32,
}

/// Compares the link, the folder and the journal. A newer list that changes nothing in the journal is only noted.
pub fn settle(j: &mut Journal, data: &DataDir, state: &StateDb) -> Result<Settled> {
    let Some(Found { past, left }) = of_link(data, state)? else { return Ok(Settled { remake: false, left: 1 }) };
    let noted = j.noted_past()?;
    let remake = match (&past, noted) {
        (None, noted) => noted.is_some(),
        (Some(past), Some((stamp, made))) if stamp == past.stamp() && !made.waits => false,
        (Some(past), noted) => {
            let mut made = noted.map(|(_, made)| made).unwrap_or_default();
            let plan = plan(j, data, past, &made.dropped, state)?;
            let known = j.names()?;
            // A name of the date 0 is the site's.
            let is_new = |(player, name): (&String, &String)| known.get(plan.id_here(player)).is_none_or(|(at, known)| *at == 0 && known != name);
            let same = plan.print() == made.print && !past.names.iter().any(is_new);
            if same {
                made.waits = plan.waits;
                j.note_past(&past.stamp(), &made)?;
            }
            !same
        }
    };
    Ok(Settled { remake, left })
}

impl Journal {
    fn has_account(&self, account: &str) -> Result<bool> {
        self.connection().query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE account = ?1)", [account], |r| r.get(0))
    }

    /// Of `sets`, the one with the recorded game closest in time.
    fn closest_set(&self, sets: &[String], started_ms: i64, ended_ms: i64) -> Result<Option<SeriesId>> {
        let closest = "SELECT series_id FROM games WHERE past = 0 AND series_id IN (SELECT value FROM json_each(?1)) \
                       ORDER BY max(0, started_at - ?3, ?2 - coalesce(ended_at, started_at)), started_at LIMIT 1";
        let sets = serde_json::to_string(sets)?;
        self.connection().query_row(closest, params![sets, started_ms, ended_ms], |r| r.get(0).map(SeriesId)).optional()
    }

    /// Marks a game of `series` as past and gives it its place in the set.
    fn mark_past(&mut self, game: &GameId, series: &SeriesId) -> Result<()> {
        let conn = self.connection();
        conn.execute("UPDATE games SET past = 1 WHERE game_id = ?1", [&game.0])?;
        conn.execute(
            "UPDATE games SET idx = place.n FROM (SELECT game_id AS id, row_number() OVER (ORDER BY started_at, game_id) AS n \
               FROM games WHERE series_id = ?1) AS place WHERE game_id = place.id",
            [&series.0],
        )?;
        let first = "UPDATE sets SET started_at = (SELECT min(started_at) FROM games WHERE series_id = ?1) WHERE series_id = ?1";
        conn.execute(first, [&series.0])?;
        Ok(())
    }

    /// The name of each player, and when it was read.
    fn names(&self) -> Result<HashMap<String, (i64, String)>> {
        let names = self.connection().rows("SELECT puuid, at, name FROM names", [], |r| {
            Ok((r.get::<_, String>(0)?.to_lowercase(), (r.get(1)?, r.get(2)?)))
        })?;
        Ok(names.into_iter().collect())
    }

    fn note_past(&mut self, stamp: &str, made: &Made) -> Result<()> {
        let note = "INSERT OR REPLACE INTO meta(key, value) VALUES ('past', ?1), ('past_made', ?2)";
        self.connection().execute(note, params![stamp, serde_json::to_string(made)?]).map(drop)
    }

    fn noted_past(&self) -> Result<Option<(String, Made)>> {
        let note = "SELECT a.value, b.value FROM meta a JOIN meta b ON b.key = 'past_made' WHERE a.key = 'past'";
        let note = self.connection().query_row(note, [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional()?;
        note.map(|(stamp, made)| Ok((stamp, serde_json::from_str(&made)?))).transpose()
    }

    /// What went in when this journal was made.
    pub fn past_went(&self) -> Result<Went> {
        Ok(self.noted_past()?.map(|(_, made)| made.went).unwrap_or_default())
    }
}

#[cfg(test)]
#[path = "past_tests.rs"]
mod tests;
