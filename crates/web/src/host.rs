//! What the code needs from where it runs.

use journal_store::db::{Row, Value};
use journal_store::views::public::{Choices, PublicNames};
use journal_store::Result;
use serde::{Deserialize, Serialize};

use crate::pace::{GateAnswer, GateAsk};

/// One of the login's public keys, as it publishes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigningKey {
    pub kid: String,
    pub n: String,
    pub e: String,
}

/// One call to a player's journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerCall {
    /// The player's coded id.
    pub player: String,
    pub act: Act,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Act {
    Me,
    View { name: String, args: serde_json::Value, lang: Option<String> },
    MainTeam { team: String },
    /// A linked app tells the main team picked there, or with none only asks. Answers `{"team"}` as it is here now, and
    /// nothing when there is no journal.
    AppMainTeam { team: Option<String> },
    /// What this player, who shares a profile, shows to another. `forgotten`: the hash of everyone forgotten.
    Public { what: Shows, choices: Choices, who: PublicNames, forgotten: Vec<String>, lang: Option<String> },
    Import,
    Pause,
    Continue,
    /// Look for new games.
    Poll,
    /// A PC said how games this player may hold group into sets. `last`: the last game of the newest set it named,
    /// and when it ended.
    Reported { last: Option<(String, i64)> },
    /// A PC proven to be this player's sends training games, and the ids of those it takes back. Answers whether there
    /// is a journal that keeps them.
    Lab { games: Vec<serde_json::Value>, gone: Vec<String> },
    Startgg(Startgg),
    /// Merge pressed on a set with the one before or after it (`with`), or Split on a merged set (`with` is `None`).
    Merge { series: String, with: Option<String> },
    /// A linked app tells the merges and splits made there, those the site does not have. Answers every one made by hand
    /// that is kept here, and nothing when there is no journal.
    AppChoices { choices: Vec<journal_store::merges::Choice> },
    /// A linked app says what was done there about start.gg. Answers what holds now: nothing when there is no journal, and
    /// `"waiting"` while whose profile it is, is still asked for.
    Share(Share),
    /// A linked app asks for the games here. Answers nothing when there is no journal.
    PastGames(PastAsk),
    Disconnect,
    /// The ids move to a new key's: what moves of this journal, nothing when there is none.
    MovingOut,
    /// What moves from the journal of the player's id under the old key; none when it had no journal.
    MovingIn { carry: Option<crate::move_key::Carry> },
    /// Deletes everything this journal stores, now that what moves of it is in the new one.
    MovedOut,
    /// The player of this coded id asked to be forgotten; their matches now name them `alias`.
    Scrub { player: String, alias: String },
}

/// What a player asks of their start.gg profile and the sets marked from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Startgg {
    Connect { user: String, player: i64 },
    /// start.gg gave no answer yet: whose profile it is, is asked again in `wait_ms`. `trouble`: the player is told.
    ConnectLater { user: String, wait_ms: i64, trouble: bool },
    Leave,
    /// This bracket set is not theirs, now or later.
    Remove { bracket_set: i64 },
    Undo { bracket_set: i64 },
}

/// What a linked app says of start.gg. `first`: it has not shared its connection with this account yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub first: bool,
    pub app: AppProfile,
    pub removed: Vec<i64>,
    pub undone: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppProfile {
    /// Nobody connected or disconnected one there.
    Same,
    None,
    Is { user: String, player: i64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PastAsk {
    /// The first page of the list. `has`: the edition and the number of the list the app has, whole.
    List { has: Option<(String, i64)> },
    /// The page after the set with this start and id.
    After { start: i64, set: String },
    Games(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shows {
    /// The main team's faces.
    Faces,
    Page { before: Option<i64> },
    Set { id: String },
}

/// Which of the site's Riot keys: `RIOT_KEY`, or `RIOT_KEY_OLD`, set only while the ids move to the new key's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiotKey {
    Current,
    Old,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiotAnswer {
    pub status: u16,
    pub retry_after_s: Option<i64>,
    pub body: String,
}

#[allow(async_fn_in_trait)]
pub trait Host {
    fn now_ms(&self) -> i64;
    /// `line` never holds a player's id, name or email.
    fn log(&self, line: &str);
    async fn signing_keys(&self) -> Result<Vec<SigningKey>>;
    /// Whether `signature` is `key`'s RS256 signature of `signed`.
    async fn rs256(&self, key: &SigningKey, signed: &[u8], signature: &[u8]) -> Result<bool>;
    /// One statement on the index database.
    async fn index(&self, sql: &str, params: Vec<Value>) -> Result<Vec<Row>>;
    /// Asks a player's journal.
    async fn player(&self, call: PlayerCall) -> Result<serde_json::Value>;
    /// Asks whether calls may go out to Riot, or to start.gg.
    async fn gate(&self, ask: GateAsk) -> Result<GateAnswer>;
    /// `None` when it is not set.
    fn riot_key(&self, which: RiotKey) -> Option<String>;
    /// One call to the Riot API; only after the gate let it out.
    async fn riot(&self, path: &str, key: RiotKey) -> Result<RiotAnswer>;
    /// One form POST: the answer's status and body.
    async fn post_form(&self, url: &str, form: &[(&str, &str)], authorization: Option<&str>) -> Result<(u16, String)>;
    /// One GET with a bearer token: the answer's status and body.
    async fn get_bearer(&self, url: &str, token: &str) -> Result<(u16, String)>;
    /// The HMAC-SHA256 of `text` under `key`.
    async fn hmac(&self, key: &[u8], text: &[u8]) -> Result<Vec<u8>>;
    /// Whether there is a key to ask start.gg with.
    fn has_startgg(&self) -> bool;
    /// One question to start.gg, only after the gate let it out: the answer's status and body.
    async fn startgg(&self, query: &str, variables: serde_json::Value) -> Result<(u16, String)>;
    async fn kept_match(&self, id: &str) -> Result<Option<String>>;
    async fn keep_match(&self, id: &str, json: &str) -> Result<()>;
    async fn drop_matches(&self, ids: &[String]) -> Result<()>;
    /// Deletes every kept match, those no index row names too.
    async fn drop_every_match(&self) -> Result<()>;
    /// `n` bytes nobody can guess.
    fn random(&self, n: usize) -> Vec<u8>;
    /// `None` when `address` asked for `what` fewer than `most` times in the last minute. Else how long until it may again.
    async fn few(&self, what: &str, address: &str, most: usize) -> Result<Option<i64>>;
    /// The SHA-256 of `text`, in hex.
    async fn digest(&self, text: &str) -> Result<String>;
    /// Deletes everything this player's journal stores.
    async fn wipe(&self) -> Result<()>;
    /// Wakes this player's journal at `at_ms`, or earlier when something else does.
    async fn wake(&self, at_ms: i64) -> Result<()>;
}
