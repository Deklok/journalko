//! The Worker and its Durable Objects.

mod db;
mod host;

use std::rc::Rc;

use worker::{
    durable_object, event, Context, Date, DurableObject, Env, Headers, Method, Request, Response, ScheduleContext, ScheduledEvent,
    State, Storage,
};

use crate::access::{Access, KeyCache};
use crate::pace::{GateAsk, KeyKind, Pace, Tries, STORED_AS, TRIES_LAST_MS};
use crate::pc;
use crate::player::Player;
use crate::rso::{self, AuthAsk, Page, Rso};
use crate::site::{answer, every_half_hour, Answer, Ask, Doors};
use host::CloudHost;

thread_local! {
    static KEYS: Rc<KeyCache> = Rc::new(KeyCache::new());
}

#[event(fetch)]
async fn fetch(mut req: Request, env: Env, _ctx: Context) -> worker::Result<Response> {
    let path = req.path();
    #[cfg(feature = "selfcheck")]
    if path == "/api/selfcheck" {
        return env.durable_object("JOURNALS")?.get_by_name("selfcheck")?.fetch_with_request(req).await;
    }
    // A shared profile's address: the screens themselves read it. Not `/app/index.html`, which redirects. Players share
    // with players: no search engine lists it.
    if path.starts_with("/u/") {
        let page = env.assets("ASSETS")?.fetch("https://assets/app/", None).await?;
        let headers = Headers::new();
        for (name, value) in page.headers().entries() {
            headers.set(&name, &value)?;
        }
        headers.set("X-Robots-Tag", "noindex")?;
        return Ok(Response::from_body(page.body().clone())?.with_headers(headers).with_status(page.status_code()));
    }
    if path.starts_with("/pc/") {
        return pc(req, path, env).await;
    }
    let on_api = path.starts_with("/api/");
    if !on_api && !path.starts_with("/auth/") {
        return Response::error("Not found", 404);
    }

    let set = |name: &str| env.var(name).ok().map(|value| value.to_string()).filter(|value| !value.is_empty());
    let login = rso::switched(&set("LOGIN").unwrap_or_default(), &set("RIOT_KEY_KIND").unwrap_or_default());
    let rso = Rso {
        client_id: set("RSO_CLIENT_ID"),
        secret: set("RSO_CLIENT_SECRET"),
        assertion: set("RSO_CLIENT_ASSERTION"),
        session_key: set("SESSION_KEY"),
    };
    let headers = req.headers();
    let cookie = headers.get("Cookie")?;
    let own_page = headers.get("x-journalko")?.as_deref() == Some("1");
    let method = req.method().to_string();
    if !on_api {
        let (url, languages) = (req.url()?, headers.get("Accept-Language")?);
        let ask = AuthAsk {
            method: &method,
            path: &path,
            query: url.query().unwrap_or_default(),
            cookie: cookie.as_deref(),
            own_page,
            languages: languages.as_deref(),
        };
        let (page, log) = rso::answer(&CloudHost::new(env), &login, &rso, &ask).await;
        return paged(page, log);
    }

    let access = Access { team: set("ACCESS_TEAM").unwrap_or_default(), audience: set("ACCESS_AUD").unwrap_or_default() };
    let token = headers.get("Cf-Access-Jwt-Assertion")?;
    let from = headers.get("CF-Connecting-IP")?.unwrap_or_default();
    let body = if req.method() == Method::Post { req.text().await? } else { String::new() };
    let keys = KEYS.with(Rc::clone);
    let host = CloudHost::new(env);
    let doors = Doors { login, access, rso };
    let ask = Ask { method: &method, path: &path, token: token.as_deref(), cookie: cookie.as_deref(), from: &from, own_page, body: &body };
    let (answer, log) = answer(&host, &doors, &keys, &ask).await;
    said(answer, log)
}

fn paged(page: Page, log: Option<String>) -> worker::Result<Response> {
    if let Some(log) = log {
        worker::console_error!("{log}");
    }
    let mut response = Response::ok(page.text)?.with_status(page.status);
    let headers = response.headers_mut();
    headers.set("Content-Type", "text/plain; charset=utf-8")?;
    headers.set("Cache-Control", "no-store")?;
    if let Some(location) = &page.location {
        headers.set("Location", location)?;
    }
    for cookie in &page.cookies {
        headers.append("Set-Cookie", cookie)?;
    }
    Ok(response)
}

/// What an installed Windows app asks.
async fn pc(mut req: Request, path: String, env: Env) -> worker::Result<Response> {
    let headers = req.headers();
    let key = headers.get("Authorization")?;
    let from = headers.get("CF-Connecting-IP")?.unwrap_or_default();
    let length = headers.get("Content-Length")?.and_then(|length| length.parse::<usize>().ok());
    let method = req.method().to_string();
    // One that does not say how long it is, is not read either: no login stands before this.
    let body = if length.is_some_and(|length| length <= pc::BODY_MAX) { Some(req.text().await?) } else { None };
    let ask = pc::PcAsk {
        method: &method,
        path: &path,
        key: key.as_deref().and_then(|key| key.strip_prefix("Bearer ")),
        from: &from,
        body: body.as_deref(),
    };
    let (answer, log) = pc::answer(&CloudHost::new(env), &ask).await;
    said(answer, log)
}

fn said(answer: Answer, log: Option<String>) -> worker::Result<Response> {
    if let Some(log) = log {
        worker::console_error!("{log}");
    }
    let mut response = Response::from_json(&answer.body)?.with_status(answer.status);
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(response)
}

#[durable_object]
pub struct PlayerJournal {
    player: Player<CloudHost>,
    #[cfg(feature = "selfcheck")]
    db: Rc<dyn journal_store::db::Db>,
}

impl DurableObject for PlayerJournal {
    fn new(state: State, env: Env) -> Self {
        let db = db::database(&state.storage());
        PlayerJournal {
            player: Player::new(Rc::clone(&db), CloudHost::in_object(env, state.storage())),
            #[cfg(feature = "selfcheck")]
            db,
        }
    }

    async fn fetch(&self, mut req: Request) -> worker::Result<Response> {
        #[cfg(feature = "selfcheck")]
        if req.path() == "/api/selfcheck" {
            let url = req.url()?;
            if url.query() == Some("written") {
                return Response::from_json(&db::written());
            }
            if let Some(name) = url.query().and_then(|q| q.strip_prefix("view=")) {
                return Response::from_json(&db::view_reads(&self.db, name, &req.json().await?).map_err(|e| e.to_string())?);
            }
            return match url.query().and_then(|n| n.strip_prefix("feed=")?.parse().ok()) {
                Some(n) => Response::from_json(&db::feed(&self.db, n).map_err(|e| e.to_string())?),
                None => Response::from_json(&db::selfcheck(&*self.db)),
            };
        }
        match self.player.call(&req.json().await?).await {
            Ok(answer) => Response::from_json(&answer),
            Err(e) => Response::error(e.to_string(), 500),
        }
    }

    async fn alarm(&self) -> worker::Result<Response> {
        self.player.alarm().await;
        Response::empty()
    }
}

/// The one door every call to Riot goes through, and in another object of its own every one to start.gg.
#[durable_object]
pub struct RiotGate {
    storage: Storage,
    env: Env,
}

impl DurableObject for RiotGate {
    fn new(state: State, env: Env) -> Self {
        RiotGate { storage: state.storage(), env }
    }

    async fn fetch(&self, mut req: Request) -> worker::Result<Response> {
        let ask: GateAsk = req.json().await?;
        let key = KeyKind::of(&self.env.var("LOGIN")?.to_string(), &self.env.var("RIOT_KEY_KIND")?.to_string());
        let mut pace: Pace = match self.storage.get::<String>(STORED_AS).await? {
            Some(json) => serde_json::from_str(&json)?,
            None => Pace::default(),
        };
        let answer = pace.ask(Date::now().as_millis() as i64, key, &ask);
        self.storage.put(STORED_AS, serde_json::to_string(&pace)?).await?;
        Response::from_json(&answer)
    }
}

/// How often one address asked one thing. It keeps nothing past the minute that counts.
#[durable_object]
pub struct AddressTries {
    storage: Storage,
}

const TRIES: &str = "tries";

impl DurableObject for AddressTries {
    fn new(state: State, _env: Env) -> Self {
        AddressTries { storage: state.storage() }
    }

    async fn fetch(&self, mut req: Request) -> worker::Result<Response> {
        let most: usize = req.json().await?;
        let mut tries: Tries = match self.storage.get::<String>(TRIES).await? {
            Some(json) => serde_json::from_str(&json)?,
            None => Tries::default(),
        };
        let wait_ms = tries.ask(Date::now().as_millis() as i64, most);
        if wait_ms.is_none() {
            self.storage.put(TRIES, serde_json::to_string(&tries)?).await?;
            self.storage.set_alarm(TRIES_LAST_MS).await?;
        }
        Response::from_json(&wait_ms)
    }

    async fn alarm(&self) -> worker::Result<Response> {
        self.storage.delete_all().await?;
        Response::empty()
    }
}

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    if let Err(e) = every_half_hour(&CloudHost::new(env)).await {
        worker::console_error!("half-hourly: {e}");
    }
}
