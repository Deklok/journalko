//! The routes under `/api/`.

use journal_core::tourney::{profile_code, NOT_A_PROFILE};
use journal_store::views::public::{Choices, PublicNames};
use journal_store::StoreError;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::access::{signed_in, Access, Denied, KeyCache};
use crate::forget::{self, forget_all};
use crate::host::{Act, Host, PlayerCall, Shows, Startgg};
use crate::index::{self, person, Connected, Pc, Person, Public};
use crate::move_key;
use crate::pace::{GateAsk, Kind};
use crate::pc;
use crate::player::text;
use crate::riot::{self, account_by_id, account_by_riot_id, Account, Said};
use crate::rso::{self, Login, Rso, Session};
use crate::startgg;
use crate::work::HOUR;

/// Under Riot sign-in, how many searches, and how many profiles and sets, one address may ask for in a minute.
const FINDS: usize = 30;
const LOOKS: usize = 120;
/// A sharing player's name is asked for again after this long, for this many players in one half hour.
const NAME_LASTS_MS: i64 = 24 * 3_600_000;
const NAMES_AT_ONCE: usize = 10;

/// The views the web shows.
pub const VIEWS: [&str; 12] = [
    "history_page",
    "set_detail",
    "home_view",
    "team_list",
    "characters_view",
    "character_detail",
    "training_view",
    "lab_sessions_page",
    "rivals_view",
    "rival_detail",
    "tournaments_view",
    "tournament_detail",
];

/// How people sign in, as the Worker was set up.
pub struct Doors {
    /// `Err`: the switches are not a pair, and the line for the log.
    pub login: std::result::Result<Login, String>,
    pub access: Access,
    pub rso: Rso,
}

pub struct Ask<'a> {
    pub method: &'a str,
    pub path: &'a str,
    /// Cloudflare Access's token.
    pub token: Option<&'a str>,
    /// The `Cookie` header.
    pub cookie: Option<&'a str>,
    /// The address asking.
    pub from: &'a str,
    /// Whether the request carries the header only this site's own pages send.
    pub own_page: bool,
    pub body: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub body: Value,
}

impl Answer {
    pub(crate) fn ok(body: Value) -> Answer {
        Answer { status: 200, body }
    }
    pub(crate) fn error(status: u16, what: &str) -> Answer {
        Answer { status, body: json!({ "error": what }) }
    }
}

/// Answers one request. 403 is only ever the login's: the page shows it as "signed out".
/// The second part, when there is one, is for the log.
pub async fn answer(host: &impl Host, doors: &Doors, keys: &KeyCache, ask: &Ask<'_>) -> (Answer, Option<String>) {
    let login = match &doors.login {
        Ok(login) => *login,
        Err(why) => return (Answer::error(503, "switches"), Some(why.clone())),
    };
    let who = match login {
        Login::Access => match signed_in(host, &doors.access, keys, ask.token).await {
            Ok(email) => Who::Email(email),
            Err(Denied::Token(why)) => return (Answer::error(403, "login"), Some(format!("login refused: {why}"))),
            Err(Denied::Unavailable(why)) => return (Answer::error(503, "login check"), Some(why)),
        },
        Login::Riot => match looked_up(host, ask).await {
            Some(answered) => return answered,
            None => match rso::session(host, doors.rso.session_key.as_deref(), ask.cookie).await {
                // Nothing is written under an id that is about to change.
                Ok(Some(session)) => match move_key::due(host).await {
                    Ok(false) => Who::Riot(session),
                    Ok(true) => return (Answer::error(503, "later"), None),
                    Err(e) => return (Answer::error(503, "login check"), Some(e.to_string())),
                },
                Ok(None) => return (Answer::error(403, "login"), None),
                Err(e) => return (Answer::error(503, "login check"), Some(e.to_string())),
            },
        },
    };
    match routed(host, &who, ask).await {
        Ok(answer) => (answer, None),
        Err(e) => (Answer::error(500, "failed"), Some(format!("{}: {e}", ask.path))),
    }
}

/// Under Riot sign-in anyone may search and open shared profiles, signed in or not, a few times a minute from one
/// address. Nothing of who asked is kept past that minute. `None`: not a look-up.
async fn looked_up(host: &impl Host, ask: &Ask<'_>) -> Option<(Answer, Option<String>)> {
    let route = ask.path.strip_prefix("/api/")?;
    let (what, most) = match route {
        "find" => ("find", FINDS),
        "public" | "public-set" => ("look", LOOKS),
        _ => return None,
    };
    let answered = async {
        if ask.method != "POST" {
            return Ok(Answer::error(405, "method"));
        }
        if !ask.own_page {
            return Ok(Answer::error(400, "not from this site"));
        }
        if let Some(busy) = pc::too_often(host, what, ask.from, most).await? {
            return Ok(busy);
        }
        look_up(host, route, &serde_json::from_str(ask.body).unwrap_or_default()).await
    };
    Some(match answered.await {
        Ok(answer) => (answer, None),
        Err(e) => (Answer::error(500, "failed"), Some(format!("{}: {e}", ask.path))),
    })
}

/// Whoever signed in.
enum Who {
    Email(String),
    Riot(Session),
}

impl Who {
    /// The email, only to the person it is: a Riot sign-in has none.
    fn email(&self) -> Option<&str> {
        match self {
            Who::Email(email) => Some(email),
            Who::Riot(_) => None,
        }
    }

    async fn person(&self, host: &impl Host) -> journal_store::Result<Option<Person>> {
        match self {
            Who::Email(email) => person(host, email).await,
            Who::Riot(session) => {
                let riot_id = format!("{}#{}", session.name, session.tag);
                index::person_by_player(host, &session.puuid, &riot_id).await.map(Some)
            }
        }
    }
}

async fn routed(host: &impl Host, who: &Who, ask: &Ask<'_>) -> journal_store::Result<Answer> {
    let route = ask.path.strip_prefix("/api/").unwrap_or_default();
    match (ask.method, route) {
        ("GET", "me") => {}
        ("POST", _) if !ask.own_page => return Ok(Answer::error(400, "not from this site")),
        ("POST", _) => {}
        _ => return Ok(Answer::error(405, "method")),
    }
    let body: Value = serde_json::from_str(ask.body).unwrap_or_default();
    let Some(mut person) = who.person(host).await? else {
        return Ok(Answer::ok(json!({ "state": "invite", "email": who.email() })));
    };
    let gone = person.player.as_ref().filter(|player| player.leaving || route == "disconnect").map(|p| p.player.clone());
    if let Some(player) = gone {
        host.player(PlayerCall { player, act: Act::Disconnect }).await?;
        person.player = None;
    }
    if route == "connect" && person.player.is_none() {
        if let Err(refused) = connect(host, who, &mut person).await? {
            return Ok(refused);
        }
    }
    if let Some(connected) = &mut person.player {
        match route {
            // Also when an earlier press connected them and its answer never reached the page.
            "connect" => {
                if let Some(on) = body["share"].as_bool() {
                    index::share(host, connected, on).await?;
                }
            }
            "share" => match body["on"].as_bool() {
                Some(on) => index::share(host, connected, on).await?,
                None => return Ok(Answer::error(400, "on or off")),
            },
            "choices" => match Choices::deserialize(&body["choices"]) {
                Ok(choices) if !choices.show_nothing() => {
                    connected.choices = choices;
                    index::choose(host, connected).await?;
                }
                _ => return Ok(Answer::error(400, "which choices")),
            },
            _ => {}
        }
        if matches!(route, "connect" | "share" | "choices") {
            person.player = who.person(host).await?.and_then(|person| person.player);
        }
    }
    let Some(connected) = &person.player else {
        return Ok(match route {
            "me" | "disconnect" => Answer::ok(with_email(json!({ "state": "connect", "riotId": person.riot_id }), who)),
            _ => Answer::error(409, "not connected"),
        });
    };

    // The player is the one the login names. Nothing in the request can say another.
    let call = |act: Act| host.player(PlayerCall { player: connected.player.clone(), act });
    let said = |key: &str| body[key].as_str().map(str::to_string);
    let act = match route {
        "me" | "connect" | "share" | "choices" => Act::Me,
        "pc-code" => {
            let Some(proof) = body["proof"].as_str().filter(|proof| pc::is_proof(proof)) else {
                return Ok(Answer::error(400, "proof"));
            };
            return Ok(Answer::ok(json!({ "code": pc::new_code(host, &connected.player, proof).await? })));
        }
        "pc-unlink" => {
            index::unlink_own(host, &connected.player, &said("id").unwrap_or_default()).await?;
            Act::Me
        }
        "startgg" => match asked_of_startgg(host, &body).await {
            Ok(ask) => Act::Startgg(ask),
            Err(refused) => return Ok(refused),
        },
        "merge" => match said("series") {
            Some(series) => Act::Merge { series, with: said("with") },
            None => return Ok(Answer::error(400, "which set")),
        },
        "import" => Act::Import,
        "pause" => Act::Pause,
        "continue" => Act::Continue,
        "main-team" => match said("team") {
            Some(team) => return Ok(Answer::ok(call(Act::MainTeam { team }).await?)),
            None => return Ok(Answer::error(400, "which team")),
        },
        "find" | "public" | "public-set" => return look_up(host, route, &body).await,
        _ => match route.strip_prefix("view/").filter(|name| VIEWS.contains(name)) {
            Some(name) => {
                let view = Act::View { name: name.into(), args: body["args"].clone(), lang: said("lang") };
                return Ok(Answer::ok(call(view).await?));
            }
            None => return Ok(Answer::error(404, "not found")),
        },
    };
    let journal = call(act).await?;
    let pcs = index::pcs(host, &connected.player).await?;
    Ok(Answer::ok(with_email(me(connected, &pcs, journal), who)))
}

async fn asked_of_startgg(host: &impl Host, body: &Value) -> Result<Startgg, Answer> {
    if !host.has_startgg() {
        return Err(Answer::error(424, "no start.gg here"));
    }
    if let Some(link) = body["link"].as_str() {
        let not_one = || Answer::error(400, NOT_A_PROFILE);
        let user = profile_code(link).ok_or_else(not_one)?;
        return match startgg::player_of(host, Kind::Visit, &user).await {
            Ok(player) => player.map(|player| Startgg::Connect { user, player }).ok_or_else(not_one),
            Err(startgg::Said::Busy(wait_ms)) => Ok(Startgg::ConnectLater { user, wait_ms, trouble: false }),
            Err(startgg::Said::Down(why)) => {
                host.log(&format!("start.gg: {why}"));
                Ok(Startgg::ConnectLater { user, wait_ms: HOUR, trouble: true })
            }
        };
    }
    let asked = (body["leave"].as_bool(), body["remove"].as_i64(), body["undo"].as_i64());
    match asked {
        (Some(true), ..) => Ok(Startgg::Leave),
        (_, Some(bracket_set), _) => Ok(Startgg::Remove { bracket_set }),
        (.., Some(bracket_set)) => Ok(Startgg::Undo { bracket_set }),
        _ => Err(Answer::error(400, "what of start.gg")),
    }
}

/// Connects the player who signed in with Riot, or of the Riot ID someone was invited with: from here on, their new
/// games are kept.
async fn connect(host: &impl Host, who: &Who, person: &mut Person) -> journal_store::Result<Result<(), Answer>> {
    let (puuid, name, tag) = match who {
        Who::Riot(session) => (session.puuid.clone(), session.name.clone(), session.tag.clone()),
        Who::Email(_) => {
            let path = account_by_riot_id(&person.riot_id).ok_or_else(|| StoreError::Other("an invite without a tag".into()))?;
            let calls = GateAsk::Calls { player: String::new(), kind: Kind::Visit, count: 1 };
            if host.gate(calls).await?.granted == 0 {
                return Ok(Err(Answer::error(503, "busy")));
            }
            let account = match riot::ask(host, &path).await {
                Said::Found(body) => serde_json::from_str::<Account>(&body).ok(),
                Said::Missing => return Ok(Err(Answer::error(404, "no such player"))),
                _ => None,
            };
            let Some(Account { puuid, game_name: Some(name), tag_line: Some(tag) }) = account else {
                return Ok(Err(Answer::error(503, "no answer from Riot")));
            };
            (puuid, name, tag)
        }
    };
    // Someone forgotten who comes back on purpose is known again.
    host.index("DELETE FROM forgotten WHERE id_hash = ?1", vec![text(&host.digest(&puuid).await?)]).await?;
    index::connect(host, &person.email, &puuid, &name, &tag).await?;
    person.player = who.person(host).await?.and_then(|found| found.player);
    Ok(if person.player.is_some() { Ok(()) } else { Err(Answer::error(409, "someone else connected this player")) })
}

async fn look_up(host: &impl Host, route: &str, body: &Value) -> journal_store::Result<Answer> {
    match route {
        "find" => find(host, body["text"].as_str().unwrap_or_default()).await,
        "public" => shown(host, body, Shows::Page { before: body["before"].as_i64() }).await,
        _ => shown(host, body, Shows::Set { id: body["set"].as_str().unwrap_or_default().to_string() }).await,
    }
}

/// The players who share a profile and whose Riot ID starts like `typed`. Nobody found reads the same whoever was meant.
async fn find(host: &impl Host, typed: &str) -> journal_store::Result<Answer> {
    let mut players = Vec::new();
    for found in index::public_like(host, typed).await? {
        let faces = if found.choices.main_team {
            // One journal that can't be read doesn't end the search.
            of_public(host, &found, PublicNames::default(), Vec::new(), Shows::Faces, None).await.unwrap_or_else(|e| {
                host.log(&format!("find: {e}"));
                Value::Null
            })
        } else {
            Value::Null
        };
        players.push(json!({ "riotId": found.riot_id, "faces": faces.as_array().cloned().unwrap_or_default() }));
    }
    Ok(Answer::ok(json!({ "players": players })))
}

/// The page, or a set, of the player whose Riot ID `body` names: `null` unless they share it.
async fn shown(host: &impl Host, body: &Value, what: Shows) -> journal_store::Result<Answer> {
    let found = match body["riotId"].as_str() {
        Some(riot_id) => index::public_at(host, riot_id).await?,
        None => None,
    };
    let Some(found) = found else { return Ok(Answer::ok(Value::Null)) };
    let who = index::public_names(host, &found).await?;
    let forgotten = forget::everyone(host).await?;
    Ok(Answer::ok(of_public(host, &found, who, forgotten, what, body["lang"].as_str()).await?))
}

async fn of_public(
    host: &impl Host,
    found: &Public,
    who: PublicNames,
    forgotten: Vec<String>,
    what: Shows,
    lang: Option<&str>,
) -> journal_store::Result<Value> {
    let act = Act::Public { what, choices: found.choices.clone(), who, forgotten, lang: lang.map(str::to_string) };
    host.player(PlayerCall { player: found.player.clone(), act }).await
}

/// Everyone's new games, whoever is half gone, and whoever asked to be forgotten.
pub async fn every_half_hour(host: &impl Host) -> journal_store::Result<()> {
    // Nobody's games are asked for under ids that are about to change.
    move_key::mark(host).await?;
    if move_key::due(host).await? {
        return move_key::run(host).await;
    }
    for (player, leaving) in index::players(host).await? {
        let act = if leaving { Act::Disconnect } else { Act::Poll };
        if let Err(e) = host.player(PlayerCall { player, act }).await {
            host.log(&format!("{}: {e}", if leaving { "disconnect" } else { "poll" }));
        }
    }
    if let Err(e) = refresh_names(host).await {
        host.log(&format!("names: {e}"));
    }
    forget_all(host).await
}

/// A profile's address is its player's Riot ID, which they can change. The one on file stays while Riot gives no other.
pub(crate) async fn refresh_names(host: &impl Host) -> journal_store::Result<()> {
    let due = index::names_due(host, host.now_ms() - NAME_LASTS_MS, NAMES_AT_ONCE).await?;
    if due.is_empty() {
        return Ok(());
    }
    let calls = GateAsk::Calls { player: String::new(), kind: Kind::Visit, count: due.len() };
    let granted = host.gate(calls).await?.granted;
    // The rest wait for the next half hour, not in everyone's way.
    host.gate(GateAsk::Leave { player: String::new() }).await?;
    for player in due.iter().take(granted) {
        let account = match riot::ask(host, &account_by_id(player)).await {
            Said::Found(body) => serde_json::from_str::<Account>(&body).ok(),
            Said::Missing | Said::Wrong(_) => None,
            // The next half hour asks again.
            Said::Busy | Said::Refused(_) | Said::Down(_) => return Ok(()),
        };
        let name = account.as_ref().and_then(|account| Some((account.game_name.as_deref()?, account.tag_line.as_deref()?)));
        index::named(host, player, name).await?;
    }
    Ok(())
}

fn with_email(mut answer: Value, who: &Who) -> Value {
    if let (Some(answer), Some(email)) = (answer.as_object_mut(), who.email()) {
        answer.insert("email".into(), email.into());
    }
    answer
}

/// What the page shows around the views. `journal` is what the player's own journal says of itself.
fn me(connected: &Connected, pcs: &[Pc], journal: Value) -> Value {
    let mut me = json!({
        "state": "ready",
        "riotId": format!("{}#{}", connected.name, connected.tag),
        "connectedAtMs": connected.connected_at,
        "profile": { "shared": connected.shared, "choices": connected.choices },
        "pcs": pcs,
    });
    if let (Some(me), Value::Object(journal)) = (me.as_object_mut(), journal) {
        me.extend(journal);
    }
    me
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testworld::{block_on, doors, riot_doors, token, World};

    struct Get<'a>(&'a str);
    struct Post<'a>(&'a str, Value);

    trait Request {
        fn ask(&self, world: &World, token: &str, own_page: bool) -> Answer;
    }

    fn sent(world: &World, token: &str, own_page: bool, method: &str, path: &str, body: &str) -> Answer {
        let ask = Ask { method, path, token: Some(token), cookie: None, from: "", own_page, body };
        block_on(answer(world, &doors(), &KeyCache::new(), &ask)).0
    }

    impl Request for Get<'_> {
        fn ask(&self, world: &World, token: &str, own_page: bool) -> Answer {
            sent(world, token, own_page, "GET", self.0, "")
        }
    }

    impl Request for Post<'_> {
        fn ask(&self, world: &World, token: &str, own_page: bool) -> Answer {
            sent(world, token, own_page, "POST", self.0, &self.1.to_string())
        }
    }

    fn of(email: &str) -> String {
        token(json!({ "email": email }))
    }

    fn two_players() -> World {
        let world = World::new();
        world.connected("ana@example.com", "player-a");
        world.connected("bo@example.com", "player-b");
        world
    }

    fn riot_asks(world: &World, doors: &Doors, method: &str, path: &str, cookie: Option<&str>, body: Value) -> Answer {
        let body = body.to_string();
        let ask = Ask { method, path, token: None, cookie, from: "203.0.113.9", own_page: true, body: &body };
        block_on(answer(world, doors, &KeyCache::new(), &ask)).0
    }

    fn login_of(world: &World, player: &str) -> String {
        world.index.query_row("SELECT email FROM players WHERE player = ?1", [player], |r| r.get(0)).unwrap()
    }

    #[test]
    fn rso_off_each_login_reads_only_its_own_proof() {
        let world = two_players();
        let cookie = crate::rso::cookie_of(&world, "PUUID-A", "Ana#LAN");
        let access_with_a_key = Doors { login: Ok(Login::Access), ..riot_doors() };
        assert_eq!(riot_asks(&world, &access_with_a_key, "GET", "/api/me", Some(&cookie), json!({})).status, 403, "RSO-off");
        let ask = Ask { method: "GET", path: "/api/me", token: Some(&of("ana@example.com")), cookie: None, from: "", own_page: true, body: "" };
        assert_eq!(block_on(answer(&world, &riot_doors(), &KeyCache::new(), &ask)).0.status, 403, "RSO-off: no Access under riot");
        assert_eq!(Get("/api/me").ask(&world, &of("ana@example.com"), true).body["state"], "ready", "RSO-off: access as today");
    }

    #[test]
    fn rso_connect_a_riot_sign_in_connects_its_own_player() {
        let world = World::new();
        let cookie = crate::rso::cookie_of(&world, "PUUID-A", "Ana#LAN");
        let me = riot_asks(&world, &riot_doors(), "GET", "/api/me", Some(&cookie), json!({}));
        assert_eq!(me.body, json!({ "state": "connect", "riotId": "Ana#LAN" }), "RSO-connect: no email");
        let ready = riot_asks(&world, &riot_doors(), "POST", "/api/connect", Some(&cookie), json!({ "share": true }));
        assert_eq!((ready.status, &ready.body["state"], &ready.body["riotId"]), (200, &json!("ready"), &json!("Ana#LAN")), "RSO-connect");
        assert!(ready.body.get("email").is_none(), "RSO-connect: no email");
        let player = journal_core::api::coded_id("PUUID-A");
        assert_eq!(login_of(&world, &player), format!("riot:{player}"), "RSO-login");
        assert!(world.riot.borrow().asked.is_empty(), "RSO-connect: the session names the player");
        assert_eq!(block_on(index::public_at(&world, "ana#lan")).unwrap().map(|p| p.player), Some(player), "RSO-login: shared");

        world.riot_knows("bo@example.com", "Ana#LAN", "PUUID-A");
        let taken = Post("/api/connect", json!({})).ask(&world, &of("bo@example.com"), true);
        assert_eq!(taken.status, 409, "RSO-login: a second account can't take the same player");
    }

    /// Riot sign-in, and Ana connected and sharing.
    fn ana_shares_under_riot() -> World {
        let world = World::new();
        let cookie = crate::rso::cookie_of(&world, "PUUID-A", "Ana#LAN");
        riot_asks(&world, &riot_doors(), "POST", "/api/connect", Some(&cookie), json!({ "share": true }));
        world
    }

    fn look(world: &World, doors: &Doors, from: &str, path: &str, body: Value) -> Answer {
        let body = body.to_string();
        let ask = Ask { method: "POST", path, token: None, cookie: None, from, own_page: true, body: &body };
        block_on(answer(world, doors, &KeyCache::new(), &ask)).0
    }

    #[test]
    fn look_open_anyone_searches_and_opens_shared_profiles() {
        let world = ana_shares_under_riot();
        let before = world.everything();
        let found = look(&world, &riot_doors(), "203.0.113.9", "/api/find", json!({ "text": "ana" }));
        assert_eq!((found.status, &found.body["players"][0]["riotId"]), (200, &json!("Ana#LAN")), "LOOK-open");
        let page = look(&world, &riot_doors(), "203.0.113.9", "/api/public", json!({ "riotId": "Ana#LAN" }));
        assert_eq!((page.status, page.body.is_object()), (200, true), "LOOK-open: {page:?}");
        let set = look(&world, &riot_doors(), "203.0.113.9", "/api/public-set", json!({ "riotId": "Ana#LAN", "set": "none" }));
        assert_eq!(set.status, 200, "LOOK-open");
        assert_eq!(world.everything(), before, "LOOK-open: nothing about who asked is kept");
        assert_eq!(riot_asks(&world, &riot_doors(), "GET", "/api/find", None, json!({})).status, 405);
        let ask = Ask { method: "POST", path: "/api/find", token: None, cookie: None, from: "", own_page: false, body: "{}" };
        assert_eq!(block_on(answer(&world, &riot_doors(), &KeyCache::new(), &ask)).0.status, 400);
        assert_eq!(riot_asks(&world, &riot_doors(), "POST", "/api/view/home_view", None, json!({})).status, 403, "the rest still asks");
    }

    #[test]
    fn look_limit_one_address_asks_a_few_times_a_minute() {
        let world = ana_shares_under_riot();
        let find = |from| look(&world, &riot_doors(), from, "/api/find", json!({ "text": "ana" }));
        for i in 0..30 {
            assert_eq!(find(if i % 2 == 0 { "2001:db8::1" } else { "2001:db8::2" }).status, 200, "{i}");
        }
        assert_eq!(find("2001:db8::2"), Answer { status: 429, body: json!({ "error": "busy", "wait": 60 }) }, "LOOK-limit: one /64");
        assert_eq!(find("2001:db8:0:1::1").status, 200, "LOOK-limit: another /64");
        let open = |from| look(&world, &riot_doors(), from, "/api/public", json!({ "riotId": "Ana#LAN" })).status;
        for _ in 0..120 {
            assert_eq!(open("203.0.113.9"), 200);
        }
        assert_eq!(open("203.0.113.9"), 429, "LOOK-limit: views");
        world.now_ms.set(world.now_ms.get() + 60_000);
        assert_eq!(find("2001:db8::1").status, 200, "a minute later");
    }

    #[test]
    fn look_off_under_access_only_testers_look() {
        let world = two_players();
        world.invited("cy@example.com", "Cy#LAN");
        assert_eq!(look(&world, &doors(), "203.0.113.9", "/api/find", json!({ "text": "ana" })).status, 403, "LOOK-off");
        assert_eq!(Post("/api/find", json!({ "text": "ana" })).ask(&world, &of("cy@example.com"), true).status, 409, "LOOK-off");
    }

    #[test]
    fn web_gate_another_applications_token_reaches_no_journal() {
        let world = two_players();
        let answer = Get("/api/me").ask(&world, &token(json!({ "email": "ana@example.com", "aud": "that-app" })), true);
        assert_eq!(answer.status, 403);
        assert!(world.calls.borrow().is_empty());
    }

    #[test]
    fn web_gate_no_one_is_signed_out_by_a_login_that_is_down() {
        let world = two_players();
        world.login_down.set(true);
        assert_eq!(Get("/api/me").ask(&world, &of("ana@example.com"), true).status, 503);
    }

    #[test]
    fn web_allow_only_the_invited_get_in() {
        let world = two_players();
        world.invited("cy@example.com", "Cy#LAN");
        let state = |email| Get("/api/me").ask(&world, &of(email), true).body["state"].clone();
        assert_eq!(state("who@example.com"), "invite");
        assert_eq!(state("cy@example.com"), "connect");
        assert_eq!(state("ana@example.com"), "ready");
        let view = Post("/api/view/home_view", json!({})).ask(&world, &of("who@example.com"), true);
        assert_eq!((view.status, &view.body["state"]), (200, &json!("invite")));
        assert_eq!(Post("/api/view/home_view", json!({})).ask(&world, &of("cy@example.com"), true).status, 409);
    }

    #[test]
    fn web_allow_the_player_is_the_logins_whatever_the_request_says() {
        let world = two_players();
        let body = json!({ "player": "player-b", "email": "bo@example.com", "team": "a b", "args": { "player": "player-b" }, "lang": "en" });
        for path in ["/api/view/home_view", "/api/main-team"] {
            Post(path, body.clone()).ask(&world, &of("ana@example.com"), true);
        }
        let asked: Vec<String> = world.calls.borrow().iter().map(|c| c.player.clone()).collect();
        assert_eq!(asked, ["player-a", "player-a"]);
    }

    #[test]
    fn web_allow_unknown_views_are_not_there() {
        let world = two_players();
        for name in ["shell", ""] {
            let path = format!("/api/view/{name}");
            assert_eq!(Post(&path, json!({})).ask(&world, &of("ana@example.com"), true).status, 404, "{name}");
        }
        assert!(world.calls.borrow().is_empty());
        for name in VIEWS {
            let path = format!("/api/view/{name}");
            Post(&path, json!({})).ask(&world, &of("ana@example.com"), true);
        }
        let asked: Vec<Act> = world.calls.borrow().iter().map(|c| c.act.clone()).collect();
        assert_eq!(asked, VIEWS.map(|name| Act::View { name: name.into(), args: Value::Null, lang: None }));
        let words = json!({ "args": { "seriesId": "none" }, "lang": "es" });
        assert_eq!(Post("/api/view/set_detail", words).ask(&world, &of("ana@example.com"), true), Answer::ok(Value::Null));
    }

    #[test]
    fn demo_views_every_view_the_web_shows_is_in_the_demos_file() {
        let demo = include_str!("../../store/tests/common/demo.rs");
        let missing: Vec<&str> = VIEWS.into_iter().filter(|name| !demo.contains(&format!("\"{name}\": "))).collect();
        assert!(missing.is_empty(), "not in the demo's file: {missing:?}");
    }

    #[test]
    fn web_allow_a_main_team_is_named_or_refused_at_the_door() {
        let world = two_players();
        for body in [json!({}), json!({ "team": 3 })] {
            assert_eq!(Post("/api/main-team", body).ask(&world, &of("ana@example.com"), true).status, 400);
        }
        assert!(world.calls.borrow().is_empty());
    }

    #[test]
    fn web_csrf_only_this_sites_pages_can_ask_for_anything() {
        let world = two_players();
        let ana = of("ana@example.com");
        assert_eq!(Post("/api/main-team", json!({})).ask(&world, &ana, false).status, 400);
        assert_eq!(Get("/api/main-team").ask(&world, &ana, true).status, 405);
        assert_eq!(Get("/api/view/home_view").ask(&world, &ana, true).status, 405);
        assert!(world.calls.borrow().is_empty());
    }
}
