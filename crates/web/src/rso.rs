//! Riot sign-in: the routes under `/auth/`, and the cookie that says who signed in. No Riot token is kept: it is used once
//! to ask who signed in.

use journal_store::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::access::{base64url, to_base64, to_base64url};
use crate::host::{Act, Host, PlayerCall};
use crate::index;
use crate::move_key;
use crate::pace::{GateAsk, Kind};
use crate::riot::{self, account_by_riot_id, escaped, Account, Said};

pub const SESSION_COOKIE: &str = "__Host-journalko";
const STATE_COOKIE: &str = "__Host-journalko-state";
const SESSION_S: i64 = 2_592_000;
const STATE_S: i64 = 600;
const AUTHORIZE: &str = "https://auth.riotgames.com/authorize";
pub(crate) const TOKEN: &str = "https://auth.riotgames.com/token";
pub(crate) const ME: &str = "https://americas.api.riotgames.com/riot/account/v1/accounts/me";
/// Registered with Riot's client: any other is refused there.
const RETURN: &str = "https://journalko.com/auth/riot";
const ASSERTION_TYPE: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
const HOME: &str = "/app/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    /// Cloudflare Access stands before `/app`, `/api` and `/u`, and names an invited email.
    Access,
    Riot,
}

/// `LOGIN` and `RIOT_KEY_KIND` go in pairs: Riot sign-in only with the Production key, the email login only with the
/// Personal one. `Err`: the line for the log.
pub fn switched(login: &str, key_kind: &str) -> std::result::Result<Login, String> {
    match (login, key_kind) {
        ("access", "personal") => Ok(Login::Access),
        ("riot", "production") => Ok(Login::Riot),
        _ => Err(format!("LOGIN {login:?} and RIOT_KEY_KIND {key_kind:?} are not a pair")),
    }
}

/// What the site was given for Riot sign-in; `None` when not set.
#[derive(Debug, Clone, Default)]
pub struct Rso {
    pub client_id: Option<String>,
    pub secret: Option<String>,
    pub assertion: Option<String>,
    /// Signs the session cookie: a new one signs everyone out.
    pub session_key: Option<String>,
}

impl Rso {
    fn ready(&self) -> bool {
        self.client_id.is_some() && self.session_key.is_some() && (self.secret.is_some() || self.assertion.is_some())
    }
}

/// Who a session cookie says signed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// The exact player id, as the app key gives it.
    #[serde(rename = "p")]
    pub puuid: String,
    #[serde(rename = "n")]
    pub name: String,
    #[serde(rename = "t")]
    pub tag: String,
    #[serde(rename = "exp")]
    pub expires_at_ms: i64,
}

pub struct AuthAsk<'a> {
    pub method: &'a str,
    pub path: &'a str,
    /// What follows `?`, as sent.
    pub query: &'a str,
    /// The `Cookie` header.
    pub cookie: Option<&'a str>,
    pub own_page: bool,
    /// The `Accept-Language` header.
    pub languages: Option<&'a str>,
}

/// An answer that is a redirect or a line of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub status: u16,
    pub location: Option<String>,
    /// Each a whole `Set-Cookie` value.
    pub cookies: Vec<String>,
    pub text: String,
}

impl Page {
    fn text(status: u16, text: &str) -> Page {
        Page { status, location: None, cookies: Vec::new(), text: text.into() }
    }

    fn to(location: String, cookies: Vec<String>) -> Page {
        Page { status: 302, location: Some(location), cookies, text: String::new() }
    }
}

/// The lines a person can read, in English and Spanish.
struct Line(&'static str, &'static str);

const RIOT_DOWN: Line = Line("Riot didn't answer. Try again.", "Riot no respondió. Intenta de nuevo.");
const NOT_SET_UP: Line = Line("Riot sign-in isn't set up yet.", "La entrada con Riot aún no está lista.");
const EXPIRED: Line = Line("This sign-in expired. Try again.", "Esta entrada expiró. Intenta de nuevo.");
const MOVING: Line = Line("JournalKO is being updated. Try again in a minute.", "JournalKO se está actualizando. Intenta de nuevo en un minuto.");
const NOT_CONFIRMED: Line =
    Line("Riot couldn't confirm this account. Try again later.", "Riot no pudo confirmar esta cuenta. Intenta más tarde.");

fn in_language(languages: Option<&str>, said: &Line) -> &'static str {
    let first = languages.unwrap_or_default().split(',').next().unwrap_or_default().trim().to_ascii_lowercase();
    if first.starts_with("es") { said.1 } else { said.0 }
}

/// Answers one request under `/auth/`. The second part, when there is one, is for the log.
pub async fn answer(
    host: &impl Host,
    login: &std::result::Result<Login, String>,
    rso: &Rso,
    ask: &AuthAsk<'_>,
) -> (Page, Option<String>) {
    let said = |status, line: &Line| Page::text(status, in_language(ask.languages, line));
    match login {
        Err(why) => return (said(503, &NOT_SET_UP), Some(why.clone())),
        Ok(Login::Access) => return (Page::text(404, "Not found"), None),
        Ok(Login::Riot) => {}
    }
    if !rso.ready() {
        return (said(503, &NOT_SET_UP), Some("sign-in: the Riot client is not set up".into()));
    }
    match (ask.method, ask.path) {
        ("GET", "/auth/riot/start") => (start(host, rso, ask), None),
        ("GET", "/auth/riot") => match back(host, rso, ask).await {
            Ok(Ok(page)) => (page, None),
            Ok(Err((status, line, log))) => (said(status, line), Some(log)),
            Err(e) => (said(503, &RIOT_DOWN), Some(format!("sign-in: {e}"))),
        },
        ("POST", "/auth/out") if ask.own_page => {
            let mut page = Page::text(200, "");
            page.cookies.push(cookie(SESSION_COOKIE, "", 0));
            (page, None)
        }
        ("POST", "/auth/out") => (Page::text(400, "Not from this site"), None),
        _ => (Page::text(404, "Not found"), None),
    }
}

fn start(host: &impl Host, rso: &Rso, ask: &AuthAsk<'_>) -> Page {
    let back = query(ask.query, "back").filter(|back| same_site(back)).unwrap_or_else(|| HOME.into());
    let state = to_base64url(&host.random(16));
    let location = format!(
        "{AUTHORIZE}?client_id={}&redirect_uri={}&response_type=code&scope=openid&state={state}",
        escaped(rso.client_id.as_deref().unwrap_or_default()),
        escaped(RETURN),
    );
    let held = format!("{state}.{}", to_base64url(back.as_bytes()));
    Page::to(location, vec![cookie(STATE_COOKIE, &held, STATE_S)])
}

/// Refused: the status, the line shown and the line logged.
type Refused = (u16, &'static Line, String);

async fn back(host: &impl Host, rso: &Rso, ask: &AuthAsk<'_>) -> Result<std::result::Result<Page, Refused>> {
    // The code is not traded: whoever signs in now would be written under an id that is about to change.
    if move_key::due(host).await? {
        return Ok(Err((503, &MOVING, "sign-in: the ids are moving".into())));
    }
    let held = cookie_value(ask.cookie, STATE_COOKIE).and_then(|held| held.split_once('.'));
    let given = query(ask.query, "state");
    let Some((_, back)) = held.filter(|(state, _)| !state.is_empty() && given.as_deref() == Some(*state)) else {
        return Ok(Err((400, &EXPIRED, "sign-in: the state is not the one given".into())));
    };
    let back = base64url(back).and_then(|back| String::from_utf8(back).ok()).filter(|back| same_site(back));
    let Some(code) = query(ask.query, "code") else {
        return Ok(Err((503, &RIOT_DOWN, "sign-in: Riot gave no code".into())));
    };
    let client_id = rso.client_id.as_deref().unwrap_or_default();
    let mut form = vec![("grant_type", "authorization_code"), ("code", code.as_str()), ("redirect_uri", RETURN)];
    let authorization = match (&rso.secret, &rso.assertion) {
        (Some(secret), _) => Some(format!("Basic {}", to_base64(format!("{}:{}", escaped(client_id), escaped(secret)).as_bytes()))),
        (None, assertion) => {
            form.extend([("client_assertion_type", ASSERTION_TYPE), ("client_assertion", assertion.as_deref().unwrap_or_default())]);
            None
        }
    };
    let token = match host.post_form(TOKEN, &form, authorization.as_deref()).await? {
        (200, body) => serde_json::from_str::<Value>(&body).ok().and_then(|body| Some(body["access_token"].as_str()?.to_string())),
        _ => None,
    };
    let Some(token) = token else { return Ok(Err((503, &RIOT_DOWN, "sign-in: no token from Riot".into()))) };
    let account = match host.get_bearer(ME, &token).await? {
        (200, body) => serde_json::from_str::<Account>(&body).ok(),
        _ => None,
    };
    let Some(Account { puuid, game_name: Some(name), tag_line: Some(tag) }) = account else {
        return Ok(Err((503, &RIOT_DOWN, "sign-in: Riot did not say who signed in".into())));
    };
    // Games are collected under the id the app key gives: one that differs would collect someone else's.
    let calls = GateAsk::Calls { player: String::new(), kind: Kind::Visit, count: 1 };
    if host.gate(calls).await?.granted == 0 {
        return Ok(Err((503, &RIOT_DOWN, "sign-in: the gate is busy".into())));
    }
    let path = account_by_riot_id(&format!("{name}#{tag}")).unwrap_or_default();
    match riot::ask(host, &path).await {
        Said::Found(body) if serde_json::from_str::<Account>(&body).is_ok_and(|found| found.puuid == puuid) => {}
        Said::Found(_) | Said::Missing => {
            return Ok(Err((403, &NOT_CONFIRMED, "sign-in refused: the app key gives another player id".into())));
        }
        _ => return Ok(Err((503, &RIOT_DOWN, "sign-in: no answer for the app key".into()))),
    }
    let player = journal_core::api::coded_id(&puuid);
    index::named(host, &player, Some((&name, &tag))).await?;
    index::signs_in_with_riot(host, &player).await?;
    // Riot's sign-in is the yes of a player whose ids moved: the import brings back the games the move deleted. Before the
    // row goes, so that a sign-in cut off between the two starts it again.
    if index::is_carried(host, &player).await? {
        host.player(PlayerCall { player: player.clone(), act: Act::Import }).await?;
        index::uncarry(host, &player).await?;
    }
    let session = Session { puuid, name, tag, expires_at_ms: host.now_ms() + SESSION_S * 1000 };
    let sealed = seal(host, rso.session_key.as_deref().unwrap_or_default(), &session).await?;
    let cookies = vec![cookie(SESSION_COOKIE, &sealed, SESSION_S), cookie(STATE_COOKIE, "", 0)];
    Ok(Ok(Page::to(back.unwrap_or_else(|| HOME.into()), cookies)))
}

async fn seal(host: &impl Host, key: &str, session: &Session) -> Result<String> {
    let payload = to_base64url(serde_json::to_string(session).unwrap_or_default().as_bytes());
    let signature = host.hmac(key.as_bytes(), payload.as_bytes()).await?;
    Ok(format!("{payload}.{}", to_base64url(&signature)))
}

/// The `Cookie` header of someone signed in as `puuid`, named `riot_id`, under `riot_doors`' key.
#[cfg(test)]
pub fn cookie_of(host: &impl Host, puuid: &str, riot_id: &str) -> String {
    let (name, tag) = riot_id.split_once('#').unwrap();
    let session = Session { puuid: puuid.into(), name: name.into(), tag: tag.into(), expires_at_ms: host.now_ms() + 60_000 };
    format!("{SESSION_COOKIE}={}", crate::testworld::block_on(seal(host, "session-key-1", &session)).unwrap())
}

/// Who the session cookie in `cookies` names, when it is signed with `key` and not expired.
pub async fn session(host: &impl Host, key: Option<&str>, cookies: Option<&str>) -> Result<Option<Session>> {
    let (Some(key), Some(sealed)) = (key, cookie_value(cookies, SESSION_COOKIE)) else { return Ok(None) };
    let Some((payload, signature)) = sealed.split_once('.') else { return Ok(None) };
    let expected = host.hmac(key.as_bytes(), payload.as_bytes()).await?;
    if !base64url(signature).is_some_and(|signature| same_bytes(&signature, &expected)) {
        return Ok(None);
    }
    let session = base64url(payload).and_then(|json| serde_json::from_slice::<Session>(&json).ok());
    Ok(session.filter(|session| session.expires_at_ms > host.now_ms()))
}

/// In a time that does not say where they differ.
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |differ, (a, b)| differ | (a ^ b)) == 0
}

fn cookie(name: &str, value: &str, max_age_s: i64) -> String {
    format!("{name}={value}; Max-Age={max_age_s}; Path=/; Secure; HttpOnly; SameSite=Lax")
}

fn cookie_value<'a>(cookies: Option<&'a str>, name: &str) -> Option<&'a str> {
    cookies?.split(';').find_map(|pair| pair.trim().strip_prefix(name)?.strip_prefix('='))
}

/// A path on this site: not `//` or `/\`, which a browser reads as another site, and nothing a header can't hold.
fn same_site(back: &str) -> bool {
    back.starts_with('/') && !back.starts_with("//") && !back.starts_with("/\\") && back.bytes().all(|b| b.is_ascii_graphic())
}

/// One value of a query, decoded.
fn query(query: &str, key: &str) -> Option<String> {
    let raw = query.split('&').find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))?;
    let mut bytes = Vec::with_capacity(raw.len());
    let mut rest = raw.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let hex = after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok()).and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (first, hex) {
            (b'%', Some(byte)) => (bytes.push(byte), rest = &after[2..]),
            (b'+', _) => (bytes.push(b' '), rest = after),
            _ => (bytes.push(first), rest = after),
        };
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::KeyCache;
    use crate::site::{self, Ask, Doors};
    use crate::testworld::{block_on, riot_doors, World};

    fn auth_with(world: &World, doors: &Doors, method: &str, at: &str, cookie: Option<&str>, languages: Option<&str>) -> (Page, Option<String>) {
        let (path, query) = at.split_once('?').unwrap_or((at, ""));
        let ask = AuthAsk { method, path, query, cookie, own_page: true, languages };
        block_on(answer(world, &doors.login, &doors.rso, &ask))
    }

    fn auth(world: &World, at: &str, cookie: Option<&str>) -> Page {
        auth_with(world, &riot_doors(), "GET", at, cookie, None).0
    }

    /// What a browser sends back after `page`.
    fn jar(page: &Page) -> String {
        let kept = page.cookies.iter().filter(|cookie| !cookie.contains("Max-Age=0"));
        kept.map(|cookie| cookie.split(';').next().unwrap()).collect::<Vec<_>>().join("; ")
    }

    /// Starts a sign-in, and answers Riot's return with `code` and the state the start gave.
    fn signed_in(world: &World, code: &str) -> Page {
        let start = auth(world, "/auth/riot/start?back=%2Fu%2Fana-lan", None);
        let state = start.location.as_deref().unwrap().split("state=").nth(1).unwrap().to_string();
        auth(world, &format!("/auth/riot?code={code}&state={state}"), Some(&jar(&start)))
    }

    #[test]
    fn rso_pair_mixed_switches_answer_503_everywhere() {
        let world = World::new();
        for (login, key) in [("access", "production"), ("riot", "personal"), ("", "personal")] {
            let doors = Doors { login: switched(login, key), ..riot_doors() };
            let (page, log) = auth_with(&world, &doors, "GET", "/auth/riot/start", None, None);
            assert_eq!(page.status, 503, "RSO-pair: {login} {key}");
            assert!(log.unwrap().contains("not a pair"), "RSO-pair");
            let ask = Ask { method: "GET", path: "/api/me", token: None, cookie: None, from: "", own_page: true, body: "" };
            let (answer, log) = block_on(site::answer(&world, &doors, &KeyCache::new(), &ask));
            assert_eq!((answer.status, log.is_some()), (503, true), "RSO-pair: /api/ {login} {key}");
        }
        assert_eq!(switched("access", "personal"), Ok(Login::Access));
        assert_eq!(switched("riot", "production"), Ok(Login::Riot));
    }

    #[test]
    fn rso_start_sends_to_riot_with_a_state_and_keeps_it() {
        let world = World::new();
        let page = auth(&world, "/auth/riot/start?back=%2Fu%2Fana-lan", None);
        let location = page.location.clone().unwrap();
        let (address, state) = location.split_once("&state=").expect("RSO-start: a state");
        assert_eq!(
            address,
            "https://auth.riotgames.com/authorize?client_id=client-1&redirect_uri=https%3A%2F%2Fjournalko.com%2Fauth%2Friot\
             &response_type=code&scope=openid",
            "RSO-start"
        );
        assert_eq!(page.status, 302);
        let held = format!("__Host-journalko-state={state}.{}; Max-Age=600; Path=/; Secure; HttpOnly; SameSite=Lax", to_base64url(b"/u/ana-lan"));
        assert_eq!(page.cookies, [held], "RSO-start");
        for bad in ["%2F%2Fevil.example", "%2F%5Cevil.example", "https%3A%2F%2Fevil.example", "%2Fa%0D%0Ab", ""] {
            let page = auth(&world, &format!("/auth/riot/start?back={bad}"), None);
            assert!(page.cookies[0].contains(&format!(".{};", to_base64url(b"/app/"))), "RSO-start: {bad}");
        }
        let unset = Doors { rso: Rso { secret: None, ..riot_doors().rso }, ..riot_doors() };
        assert_eq!(auth_with(&world, &unset, "GET", "/auth/riot/start", None, None).0.status, 503, "not set up");
    }

    #[test]
    fn rso_state_a_return_that_is_not_the_one_sent_asks_nothing() {
        let world = World::new();
        world.signs_in("c1", "Ana#LAN", "PUUID-A");
        let held = format!("__Host-journalko-state=abc.{}", to_base64url(b"/app/"));
        let page = auth(&world, "/auth/riot?code=c1&state=abd", Some(&held));
        assert_eq!((page.status, page.cookies.len()), (400, 0), "RSO-state");
        assert_eq!(auth(&world, "/auth/riot?code=c1&state=abc", None).status, 400, "RSO-state: no cookie");
        assert_eq!(auth(&world, "/auth/riot?code=c1", Some(&held)).status, 400, "RSO-state: no state");
        assert!(world.sign_in.borrow().posted.is_empty(), "RSO-state: the token address was never asked");
    }

    #[test]
    fn rso_back_trades_the_code_with_basic_and_signs_in() {
        let world = World::new();
        world.signs_in("c1", "Ana#LAN", "PUUID-A");
        let page = signed_in(&world, "c1");
        assert_eq!((page.status, page.location.as_deref()), (302, Some("/u/ana-lan")), "RSO-back");
        assert!(page.cookies[0].starts_with("__Host-journalko="), "RSO-back");
        assert!(page.cookies[0].ends_with("; Max-Age=2592000; Path=/; Secure; HttpOnly; SameSite=Lax"));
        assert!(page.cookies[1].starts_with("__Host-journalko-state=; Max-Age=0;"), "the state goes");
        let (address, form, authorization) = world.sign_in.borrow().posted[0].clone();
        assert_eq!(address, TOKEN);
        let form: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(form, [("grant_type", "authorization_code"), ("code", "c1"), ("redirect_uri", RETURN)], "RSO-back");
        assert_eq!(authorization, Some(format!("Basic {}", to_base64(b"client-1:secret-1"))), "RSO-back: Basic");
    }

    #[test]
    fn rso_email_gone_an_invited_player_signs_in_with_riot_from_then_on() {
        let world = World::new();
        let player = journal_core::api::coded_id("PUUID-A");
        world.invited("ana@example.com", "Ana#LAN");
        let sql = "INSERT INTO players(player, email, puuid, name, tag, connected_at) VALUES (?1, 'ana@example.com', 'PUUID-A', 'Ana', 'LAN', 1)";
        world.index.execute(sql, [&player]).unwrap();
        world.signs_in("c1", "Ana#LAN", "PUUID-A");
        assert_eq!(signed_in(&world, "c1").status, 302);
        let login: String = world.index.query_row("SELECT email FROM players WHERE player = ?1", [&player], |r| r.get(0)).unwrap();
        assert_eq!(login, format!("riot:{player}"), "RSO-email-gone");
    }

    #[test]
    fn rso_back_with_an_assertion_and_when_riot_is_down() {
        let world = World::new();
        world.signs_in("c1", "Ana#LAN", "PUUID-A");
        let mut doors = riot_doors();
        doors.rso.secret = None;
        doors.rso.assertion = Some("signed-jwt".into());
        let start = auth_with(&world, &doors, "GET", "/auth/riot/start", None, None).0;
        let state = start.location.as_deref().unwrap().split("state=").nth(1).unwrap().to_string();
        let back = format!("/auth/riot?code=c1&state={state}");
        assert_eq!(auth_with(&world, &doors, "GET", &back, Some(&jar(&start)), None).0.status, 302);
        let (_, form, authorization) = world.sign_in.borrow().posted[0].clone();
        assert_eq!(authorization, None, "RSO-back");
        assert!(form.contains(&("client_assertion_type".into(), ASSERTION_TYPE.into())), "RSO-back");
        assert!(form.contains(&("client_assertion".into(), "signed-jwt".into())), "RSO-back");

        world.sign_in.borrow_mut().down = true;
        for (languages, line) in [(None, "Riot didn't answer. Try again."), (Some("es-MX,es;q=0.9"), "Riot no respondió. Intenta de nuevo.")] {
            let (page, log) = auth_with(&world, &doors, "GET", &back, Some(&jar(&start)), languages);
            assert_eq!((page.status, page.text.as_str(), page.cookies.len()), (503, line, 0), "RSO-back: down");
            assert!(log.is_some());
        }
    }

    #[test]
    fn rso_same_another_id_for_the_app_key_is_refused() {
        let world = World::new();
        world.signs_in("c1", "Ana#LAN", "PUUID-A");
        world.riot.borrow_mut().accounts.insert("Ana#LAN".into(), "PUUID-OTHER".into());
        let start = auth(&world, "/auth/riot/start", None);
        let state = start.location.as_deref().unwrap().split("state=").nth(1).unwrap().to_string();
        let (page, log) = auth_with(&world, &riot_doors(), "GET", &format!("/auth/riot?code=c1&state={state}"), Some(&jar(&start)), None);
        assert_eq!((page.status, page.cookies.len()), (403, 0), "RSO-same");
        let log = log.unwrap();
        assert!(log.contains("another player id") && !log.contains("PUUID") && !log.contains("Ana"), "RSO-same: {log}");
    }

    #[test]
    fn rso_session_holds_only_signed_and_in_time() {
        let world = World::new();
        world.signs_in("c1", "Ana#LAN", "PUUID-A");
        let cookies = jar(&signed_in(&world, "c1"));
        let read = |key: &str, cookies: &str| block_on(session(&world, Some(key), Some(cookies))).unwrap();
        let ana = read("session-key-1", &cookies).expect("RSO-session");
        assert_eq!((ana.puuid.as_str(), ana.name.as_str(), ana.tag.as_str()), ("PUUID-A", "Ana", "LAN"));
        assert_eq!(read("session-key-2", &cookies), None, "RSO-session: another key");
        let (payload, signature) = cookies.trim_start_matches("__Host-journalko=").split_once('.').unwrap();
        let mut bo = ana.clone();
        bo.puuid = "PUUID-B".into();
        let forged = format!("__Host-journalko={}.{signature}", to_base64url(serde_json::to_string(&bo).unwrap().as_bytes()));
        assert_ne!(payload, forged);
        assert_eq!(read("session-key-1", &forged), None, "RSO-session: a bad signature");
        world.now_ms.set(ana.expires_at_ms);
        assert_eq!(read("session-key-1", &cookies), None, "RSO-session: expired");
    }

    #[test]
    fn rso_out_clears_the_cookie() {
        let world = World::new();
        let (page, _) = auth_with(&world, &riot_doors(), "POST", "/auth/out", None, None);
        assert_eq!(page.status, 200);
        assert_eq!(page.cookies, ["__Host-journalko=; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=Lax"], "RSO-out");
        let ask = AuthAsk { method: "POST", path: "/auth/out", query: "", cookie: None, own_page: false, languages: None };
        assert_eq!(block_on(answer(&world, &Ok(Login::Riot), &riot_doors().rso, &ask)).0.status, 400);
    }
}
