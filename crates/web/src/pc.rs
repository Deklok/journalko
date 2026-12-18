//! The routes under `/pc/v1/`: what the Windows app says here for the player it is linked to.
//!
//! Installed apps keep calling them, so a field here is only ever added, and one that is not known is
//! passed over. No login stands before them: a PC is known by its key alone, and `index::by_key` is the only
//! way from a key to a player.

use std::net::Ipv6Addr;

use journal_core::tourney::{profile_code, A_DAY_S, LAST_PAGE, NOT_A_PROFILE};
use journal_store::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::host::{Act, AppProfile, Host, PastAsk, PlayerCall, Share};
use crate::index::{self, Linked, Whose};
use crate::move_key;
use crate::pace::Kind;
use crate::site::Answer;
use crate::startgg::{self, Said};

/// A longer body is refused.
pub const BODY_MAX: usize = 64 * 1024;

/// The most sets in one call, and the most games in one set.
const MOST: usize = 200;

/// The most games in the proof of one call.
const PROOF: usize = 50;

/// The most saved games in one answer.
const SAVED: usize = 10;

/// How often a minute one address may ask to link, and ask of start.gg.
const LINK_TRIES: usize = 10;
const STARTGG_TRIES: usize = 20;

/// How long a PC waits while whose profile the player's is, is still asked for.
const PROFILE_WAIT_MS: i64 = 60_000;

/// How long a code can be used.
pub const CODE_LASTS_MS: i64 = 10 * 60_000;
const CODE_LENGTH: usize = 8;
const CODE_LETTERS: &[u8; 30] = b"23456789ABCDEFGHJKMNPQRSTVWXYZ";
/// A PC's name is cut to this many characters.
const NAME: usize = 60;
/// A team is no longer than this many characters.
const TEAM: usize = 120;

pub struct PcAsk<'a> {
    pub method: &'a str,
    pub path: &'a str,
    /// What came after `Authorization: Bearer`.
    pub key: Option<&'a str>,
    /// The address it came from.
    pub from: &'a str,
    /// `None`: longer than `BODY_MAX`, and not read.
    pub body: Option<&'a str>,
}

/// A set as a PC saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    /// In the order they were played. None: the PC takes back what it said of this set.
    pub games: Vec<String>,
    /// When the last of them ended.
    #[serde(default)]
    pub ended_ms: i64,
    #[serde(default)]
    pub end: End,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    Open,
    Over,
    /// The PC missed how it ended: there may be more games.
    #[default]
    Cut,
}

/// Training as a PC sends it. `proof`: a game of each of several sets of its player's, so that it shows whose they are.
#[derive(Deserialize)]
struct Lab {
    proof: Vec<String>,
    /// Not read here: one that makes no sense is passed over, not the rest of the call.
    #[serde(default)]
    games: Vec<Value>,
    #[serde(default)]
    gone: Vec<String>,
}

/// Answers one request. The second part, when there is one, is for the log.
pub async fn answer(host: &impl Host, ask: &PcAsk<'_>) -> (Answer, Option<String>) {
    match routed(host, ask).await {
        Ok(answer) => (answer, None),
        Err(e) => (Answer::error(500, "failed"), Some(format!("{}: {e}", ask.path))),
    }
}

async fn routed(host: &impl Host, ask: &PcAsk<'_>) -> Result<Answer> {
    if ask.method != "POST" {
        return Ok(Answer::error(405, "method"));
    }
    let Some(body) = ask.body.filter(|body| body.len() <= BODY_MAX) else {
        return Ok(Answer::error(413, "too big"));
    };
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    let names_a_player = match ask.path {
        "/pc/v1/startgg" => ask.key.is_some(),
        path => matches!(path, "/pc/v1/link" | "/pc/v1/sets" | "/pc/v1/lab" | "/pc/v1/main-team" | "/pc/v1/games" | "/pc/v1/choices"),
    };
    if names_a_player && move_key::due(host).await? {
        return Ok(later_for(ask.path));
    }
    match ask.path {
        "/pc/v1/link" => link(host, ask.from, &body).await,
        "/pc/v1/startgg" if ask.key.is_none() => startgg(host, ask.from, &body).await,
        path @ ("/pc/v1/sets" | "/pc/v1/lab" | "/pc/v1/startgg" | "/pc/v1/main-team" | "/pc/v1/games" | "/pc/v1/choices") => {
            let key = host.digest(ask.key.unwrap_or_default()).await?;
            let Some(linked) = index::by_key(host, &key).await? else { return Ok(not_linked()) };
            // Nothing of a carried player's is collected until they sign in with Riot.
            if linked.carried {
                return Ok(later_for(path));
            }
            match path {
                "/pc/v1/lab" => lab(host, &linked, body).await,
                "/pc/v1/startgg" => share(host, &linked, &body).await,
                "/pc/v1/main-team" => main_team(host, &linked, &body).await,
                "/pc/v1/games" => past_games(host, &linked, &body).await,
                "/pc/v1/choices" => match serde_json::from_value(body["choices"].clone()) {
                    Ok(choices) => of_the_journal(host, &linked, Act::AppChoices { choices }).await,
                    Err(_) => Ok(Answer::error(400, "choices")),
                },
                _ => sets(host, &key, &linked, &body).await,
            }
        }
        "/pc/v1/unlink" => {
            let key = host.digest(ask.key.unwrap_or_default()).await?;
            Ok(if index::unlink(host, &key).await? { Answer::ok(json!({})) } else { not_linked() })
        }
        _ => Ok(Answer::error(404, "not found")),
    }
}

/// `Some`: this address has asked for `what` often enough for now.
pub(crate) async fn too_often(host: &impl Host, what: &str, from: &str, most: usize) -> Result<Option<Answer>> {
    // One line gets a whole /64 of IPv6.
    let address = from.parse::<Ipv6Addr>().map_or(from.to_string(), |ip| format!("{:x}", ip.to_bits() >> 64));
    Ok(host.few(what, &address, most).await?.map(busy))
}

fn busy(wait_ms: i64) -> Answer {
    Answer { status: 429, body: json!({ "error": "busy", "wait": (wait_ms + 999) / 1_000 }) }
}

/// What start.gg says of a profile, or of a player since a day: it is public, and the key to ask it with stays here.
async fn startgg(host: &impl Host, from: &str, body: &Value) -> Result<Answer> {
    if let Some(busy) = too_often(host, "startgg", from, STARTGG_TRIES).await? {
        return Ok(busy);
    }
    let number = |what: &str, most: i64| body[what].as_i64().filter(|n| (1..=most).contains(n));
    let code = body["profile"].as_str().filter(|code| profile_code(code).as_deref() == Some(code));
    let since_s = number("since", host.now_ms() / 1_000).filter(|since| since % A_DAY_S == 0);
    let said = match (code, number("player", i64::MAX), since_s, number("page", LAST_PAGE)) {
        (Some(code), ..) => startgg::player_of(host, Kind::App, code).await.map(|player| match player {
            Some(player) => Answer::ok(json!({ "player": player })),
            None => Answer::error(404, NOT_A_PROFILE),
        }),
        (None, Some(player), Some(since_s), Some(page)) => startgg::sets_since(host, Kind::App, player, since_s, page)
            .await
            .map(|(sets, pages)| Answer::ok(json!({ "sets": sets, "pages": pages }))),
        _ => return Ok(Answer::error(400, "what of start.gg")),
    };
    Ok(said.unwrap_or_else(|said| match said {
        Said::Busy(wait_ms) => busy(wait_ms),
        Said::Down(why) => {
            host.log(&format!("start.gg: {why}"));
            Answer::error(424, "no answer from start.gg")
        }
    }))
}

/// The player's start.gg connection, which their apps and the site have together.
async fn share(host: &impl Host, linked: &Linked, body: &Value) -> Result<Answer> {
    let Some(share) = read_share(body) else { return Ok(Answer::error(400, "what of start.gg")) };
    if !host.has_startgg() {
        return Ok(Answer::error(424, "no answer from start.gg"));
    }
    let answer = of_the_journal(host, linked, Act::Share(share)).await?;
    Ok(if answer.body.is_string() { busy(PROFILE_WAIT_MS) } else { answer })
}

/// What the player's journal answers, for a PC that has shown whose games it sees: until then it could be someone else's.
async fn of_the_journal(host: &impl Host, linked: &Linked, act: Act) -> Result<Answer> {
    let holds = if linked.known { host.player(PlayerCall { player: linked.player.clone(), act }).await? } else { Value::Null };
    Ok(if holds.is_null() { Answer::error(409, "not known") } else { Answer::ok(holds) })
}

/// The games the site has of the player's, for the PC to keep beside its own.
async fn past_games(host: &impl Host, linked: &Linked, body: &Value) -> Result<Answer> {
    match read_past_ask(body) {
        Ok(ask) => of_the_journal(host, linked, Act::PastGames(ask)).await,
        Err(what) => Ok(Answer::error(400, what)),
    }
}

/// `Err`: what of it makes no sense.
fn read_past_ask(body: &Value) -> std::result::Result<PastAsk, &'static str> {
    // On the way to the journal a number goes through JavaScript, which holds no larger one.
    let holds = |n: &i64| (0..1 << 53).contains(n);
    if let Some(games) = body.get("games") {
        let games = Vec::<String>::deserialize(games).ok().filter(|games| (1..=SAVED).contains(&games.len()));
        return games.map(PastAsk::Games).ok_or("games");
    }
    if let Some(from) = body.get("from") {
        let place = from.as_str().and_then(|from| from.split_once('.'));
        let after = place.and_then(|(start, set)| Some(PastAsk::After { start: start.parse().ok().filter(holds)?, set: set.to_string() }));
        return after.ok_or("from");
    }
    Ok(PastAsk::List { has: body["edition"].as_str().map(str::to_string).zip(body["rev"].as_i64().filter(holds)) })
}

fn read_share(body: &Value) -> Option<Share> {
    let numbers = |what: &str| body.get(what).map_or(Some(Vec::new()), |said| Vec::<i64>::deserialize(said).ok());
    let app = match body.get("mine") {
        None => AppProfile::Same,
        Some(Value::Null) => AppProfile::None,
        Some(mine) => AppProfile::Is {
            user: mine["user"].as_str().filter(|user| profile_code(user).as_deref() == Some(user))?.to_string(),
            player: mine["player"].as_i64().filter(|player| *player > 0)?,
        },
    };
    Some(Share { first: body["first"] == true, app, removed: numbers("removed")?, undone: numbers("undone")? })
}

/// The player's main team, which their apps and the site have together: the last one told holds.
async fn main_team(host: &impl Host, linked: &Linked, body: &Value) -> Result<Answer> {
    let team = body.get("team").map(|team| team.as_str().filter(|team| is_team(team)).map(str::to_string));
    if team == Some(None) {
        return Ok(Answer::error(400, "team"));
    }
    of_the_journal(host, linked, Act::AppMainTeam { team: team.flatten() }).await
}

/// One champion's key, or two joined by `+`. Not looked up: a newer app may know a champion this site does not.
fn is_team(text: &str) -> bool {
    let key = |key: &str| !key.is_empty() && !key.contains(|c: char| c.is_whitespace() || c.is_control());
    text.chars().count() <= TEAM && text.split('+').count() <= 2 && text.split('+').all(key)
}

/// While its player's ids can't be written to. The app keeps its link and asks again: only a 401 ends it.
fn later_for(path: &str) -> Answer {
    if path == "/pc/v1/games" { Answer::ok(crate::past::later()) } else { Answer::error(503, "later") }
}

fn not_linked() -> Answer {
    Answer::error(401, "not linked")
}

/// A key for the app whose proof the code was made with, which only its secret shows: a code passes through a browser and can
/// be read there. Any code that can't be used reads the same, and a wrong secret uses none up.
async fn link(host: &impl Host, from: &str, body: &Value) -> Result<Answer> {
    if let Some(busy) = too_often(host, "link", from, LINK_TRIES).await? {
        return Ok(busy);
    }
    let said = |what: &str| body[what].as_str().unwrap_or_default();
    let code = kept_as(host, said("code"), &host.digest(said("secret")).await?).await?;
    let since = host.now_ms() - CODE_LASTS_MS;
    let Some(player) = index::use_code(host, &code, since).await? else {
        return Ok(Answer::error(400, "code"));
    };
    let key = hex(&host.random(32));
    let name: String = said("pc").trim().chars().filter(|c| !c.is_control()).take(NAME).collect();
    let pc = index::Pc { id: hex(&host.random(8)), name, seen_at: host.now_ms() };
    Ok(match index::put_pc(host, &player, &host.digest(&key).await?, &pc).await? {
        Some(riot_id) => Answer::ok(json!({ "key": key, "riotId": riot_id })),
        None => Answer::error(400, "code"),
    })
}

/// Keeps how the player's games group into sets, and wakes their journal. Nothing here lists or fetches a game.
async fn sets(host: &impl Host, key_hash: &str, linked: &Linked, body: &Value) -> Result<Answer> {
    let reports = match Vec::<Report>::deserialize(&body["sets"]) {
        Ok(reports) if reports.len() <= MOST && reports.iter().all(|set| set.games.len() <= MOST) => reports,
        _ => return Ok(Answer::error(400, "sets")),
    };
    let games: Vec<&str> = reports.iter().flat_map(|set| &set.games).map(String::as_str).collect();
    let mut whose = index::whose(host, &linked.player, &games).await?;
    match whose {
        Whose::Yours if !linked.known => index::now_known(host, key_hash).await?,
        // Past games not imported, or the first of a new set.
        Whose::Unknown if linked.known && !games.is_empty() => whose = Whose::Yours,
        _ => {}
    }
    let answer = Answer::ok(json!({ "whose": whose, "riotId": linked.riot_id }));
    // What a PC takes back is its player's, whoever the rest is of.
    let kept: Vec<&Report> = reports.iter().filter(|set| whose == Whose::Yours || set.games.is_empty()).collect();
    if reports.is_empty() || (kept.is_empty() && whose == Whose::NotYours) {
        return Ok(answer);
    }
    index::put_sets(host, &linked.player, &kept).await?;
    let newest = reports.iter().filter(|set| !set.games.is_empty()).max_by_key(|set| set.ended_ms);
    let last = newest.and_then(|set| Some((set.games.last()?.clone(), set.ended_ms)));
    host.player(PlayerCall { player: linked.player.clone(), act: Act::Reported { last: last.clone() } }).await?;
    let ids = |sets: &[&Report]| sets.iter().map(|set| set.id.clone()).collect::<Vec<_>>();
    let these = ids(&kept);
    let all = index::others(host, &linked.player, Some(("set_id", &these))).await?;
    let of_newest = index::others(host, &linked.player, Some(("set_id", &ids(newest.as_slice())))).await?;
    let (now, later): (Vec<_>, Vec<_>) = all.into_iter().partition(|player| of_newest.contains(player));
    tell(host, now, last).await;
    tell(host, later, None).await;
    index::drop_gone(host, &linked.player, &these).await?;
    Ok(answer)
}

/// Keeps training for the key's player, once the sets that came with it show that it is theirs: the index knows nobody's
/// training, so nothing else could tell.
async fn lab(host: &impl Host, linked: &Linked, body: Value) -> Result<Answer> {
    let Some(Lab { proof, games, gone }) = Lab::deserialize(body).ok().filter(|lab| lab.proof.len() <= PROOF) else {
        return Ok(Answer::error(400, "lab"));
    };
    let proof: Vec<&str> = proof.iter().map(String::as_str).collect();
    let mut sure = index::only_player(host, &linked.player, &proof).await?;
    if sure && !(games.is_empty() && gone.is_empty()) {
        // Not kept is not sure: the PC sends it again.
        sure = host.player(PlayerCall { player: linked.player.clone(), act: Act::Lab { games, gone } }).await? == json!(true);
    }
    Ok(Answer::ok(json!({ "sure": sure })))
}

/// Tells other players' journals that something was said of their games: they look at their sets again, and for `last`.
pub(crate) async fn tell(host: &impl Host, players: Vec<String>, last: Option<(String, i64)>) {
    for player in players {
        // One journal that can't answer stops neither the others nor the PC. Its next feed asks what was said anyway.
        if let Err(e) = host.player(PlayerCall { player, act: Act::Reported { last: last.clone() } }).await {
            host.log(&format!("tell: {e}"));
        }
    }
}

/// Whether it can be what `Host::digest` makes of an app's secret.
pub fn is_proof(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// A new code for a connected player, in place of the one before, for the app that gave `proof`.
pub async fn new_code(host: &impl Host, player: &str, proof: &str) -> Result<String> {
    let mut code = String::new();
    while code.len() < CODE_LENGTH {
        // The bytes past the last whole round of letters are passed over, or some letters would come more often.
        let letters = host.random(CODE_LENGTH).into_iter().filter(|byte| *byte < 240);
        code.extend(letters.map(|byte| CODE_LETTERS[usize::from(byte) % CODE_LETTERS.len()] as char).take(CODE_LENGTH - code.len()));
    }
    index::put_code(host, player, &kept_as(host, &code, proof).await?, host.now_ms()).await?;
    Ok(code)
}

async fn kept_as(host: &impl Host, code: &str, proof: &str) -> Result<String> {
    host.digest(&format!("{code}{proof}")).await
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
