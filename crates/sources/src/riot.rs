//! The Riot client: one attempt to fetch one game's result file.
//!
//! Talks to the local Riot Client API (token, region), to the match-history lookup on the server of
//! the game's region (one of the three fixed in `SGP_SERVERS`), and to the download address the
//! lookup returns. Nothing here retries, schedules or stores. No token, URL
//! query or response body is ever logged or put in an error or in the result.

use base64::Engine;
use journal_core::ids::GameId;
use journal_core::machine::fetch::Outcome;
use journal_core::region::RegionKey;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The lookup server of each region, by the region key the game's log writes. These three are the
/// only addresses a lookup is ever sent to: no address read from a log, a file or a reply is used.
pub const SGP_SERVERS: [(&str, &str); 3] = [
    ("am", "https://usw2-red.pp.sgp.pvp.net"),
    ("apac", "https://apse1-red.pp.sgp.pvp.net"),
    ("eu", "https://euc1-red.pp.sgp.pvp.net"),
];
/// `SGP_SERVERS` as the owned table `route` takes.
pub fn sgp_servers() -> Vec<(String, String)> {
    SGP_SERVERS.iter().map(|(key, base)| (key.to_string(), base.to_string())).collect()
}

/// The Riot Client region answers that send a game with no region somewhere, with the key of the row
/// they go to. Compared exactly: any other answer sends a game with no region nowhere.
const CLIENT_ROUTES: [(&str, &str); 2] = [("NA", "am"), ("EUW1", "eu")];
/// Reported in place of a Riot Client region answer that is not plain text: it answered, but what
/// it said is not written anywhere.
pub const CLIENT_UNREADABLE: &str = "unreadable";

/// Where one lookup goes.
#[derive(Debug, PartialEq, Eq)]
pub enum Route<'a> {
    Server(&'a str),
    /// No server for this game: nothing is sent.
    Unsupported,
    /// The game has no region and the Riot Client gave no answer.
    NoClient,
}

/// Decides the server of a lookup. `run` is the region stored with the game's fetch job (the region
/// of the run it was played in). `client` is the Riot Client's `region` text as it answered, `None`
/// when it gave none.
///
/// A game whose region has a row in the table goes to that region's server; the Riot Client's
/// answer decides nothing. Every other game (no region, or a key the table does not hold) follows
/// the client's answer through `CLIENT_ROUTES` (`NA` → Americas, `EUW1` → Europe); anything else
/// sends nothing. So an unknown key never sends more than the client's answer allows, and a key the
/// game renames does not cost a player their results.
pub fn route<'a>(servers: &'a [(String, String)], run: Option<&RegionKey>, client: Option<&str>) -> Route<'a> {
    let server = |key: &str| servers.iter().find(|(k, _)| k == key).map(|(_, base)| base.as_str());
    let client_row = |answer: &str| CLIENT_ROUTES.iter().find(|(a, _)| *a == answer).map(|(_, key)| *key);
    match (run.and_then(|key| server(key.as_str())), client) {
        (Some(base), _) => Route::Server(base),
        (None, Some(answer)) => client_row(answer).and_then(server).map_or(Route::Unsupported, Route::Server),
        (None, None) => Route::NoClient,
    }
}

/// A retry of an old game goes out only where the signed-in account's own lookups go: a job with a
/// region whose server is not the one the client's answer routes to waits (`NoClient`), since the
/// client may be signed in on another account. A job with no region follows the client as any lookup does.
pub fn retry_routes_here(servers: &[(String, String)], run: Option<&RegionKey>, client: Option<&str>) -> bool {
    run.is_none() || route(servers, run, client) == route(servers, None, client)
}

/// The Riot Client's region answer when it is safe to write in a log line: 1 to 12 ASCII letters,
/// digits, `-` or `_`, unchanged. Anything else is `None`.
pub fn plain_region(s: &str) -> Option<String> {
    let plain = (1..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    plain.then(|| s.to_string())
}

const LOCAL_TIMEOUT: Duration = Duration::from_secs(5);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30);
const SMALL_BODY_LIMIT: u64 = 1024 * 1024;
const DOWNLOAD_LIMIT: u64 = 64 * 1024 * 1024;

/// A token. No `Debug`, `Display`, `Serialize` or `Clone`.
pub struct Secret(String);

impl Secret {
    pub fn new(s: String) -> Secret {
        Secret(s)
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

pub struct FetchResult {
    pub outcome: Outcome,
    /// Some only with `Outcome::Saved`: the bytes exactly as served.
    pub body: Option<Vec<u8>>,
    /// Some whenever the local token call answered.
    pub self_puuid: Option<String>,
    /// The host of the server the lookup was sent to. `None` when no lookup was sent.
    pub lookup_host: Option<String>,
    /// The Riot Client's region answer when `plain_region` accepts it, `CLIENT_UNREADABLE` when it
    /// answered something else, `None` when it gave no answer.
    pub client_region: Option<String>,
    /// Host only, never the URL.
    pub download_host: Option<String>,
}

/// Prints the outcome, the body's length, whether a player id is present, the lookup host, the
/// Riot Client's region answer and the download host: never the bytes and never the id.
impl std::fmt::Debug for FetchResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchResult")
            .field("outcome", &self.outcome)
            .field("body_len", &self.body.as_ref().map(Vec::len))
            .field("has_player_id", &self.self_puuid.is_some())
            .field("lookup_host", &self.lookup_host)
            .field("client_region", &self.client_region)
            .field("download_host", &self.download_host)
            .finish()
    }
}

impl FetchResult {
    pub fn of(outcome: Outcome) -> FetchResult {
        FetchResult { outcome, body: None, self_puuid: None, lookup_host: None, client_region: None, download_host: None }
    }
}

pub trait Riot: Send + Sync {
    fn client_present(&self) -> bool;
    /// One whole attempt, blocking, never panics. `region` is the region stored with the game's
    /// fetch job: the region of the run it was played in, `None` when that run had none. `retry`: a
    /// last try for a game that was given up; it sends nothing unless `retry_routes_here`.
    fn fetch_summary(&self, game: &GameId, region: Option<&RegionKey>, retry: bool) -> FetchResult;
}

/// https, and a regional S3 host: `s3.<region>.amazonaws.com`, or a bucket name in front of it
/// (`<bucket>.s3.<region>.amazonaws.com`). Any other amazonaws.com service is refused.
pub fn download_allowed(url: &str) -> bool {
    let Some(host) = host_of(url, true) else { return false };
    let Some(front) = host.strip_suffix(".amazonaws.com") else { return false };
    let region = if let Some(r) = front.strip_prefix("s3.") {
        r
    } else if let Some((bucket, r)) = front.split_once(".s3.") {
        if bucket.is_empty() {
            return false;
        }
        r
    } else {
        return false;
    };
    is_region(region)
}

/// Letters, digits and single dashes, 5 to 20 characters, starting with a letter and ending with
/// a digit (`us-west-2`, `eu-central-1`).
fn is_region(r: &str) -> bool {
    let b = r.as_bytes();
    (5..=20).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[b.len() - 1].is_ascii_digit()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !r.contains("--")
}

/// Lowercase host of `url`. `https_only` refuses any other scheme. `None` for userinfo, an empty
/// host, or a host with any character outside `[a-z0-9.-]` (after a numeric port is stripped).
fn host_of(url: &str, https_only: bool) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if https_only && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains(['@', '\\']) {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((h, port)) if port.bytes().all(|b| b.is_ascii_digit()) => h,
        _ => authority,
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-') {
        return None;
    }
    Some(host)
}

pub struct RiotHttp {
    pub lockfile: PathBuf,
    /// None: `https://127.0.0.1:<port from the lockfile>`. Tests point it at the fake server.
    pub local_base: Option<String>,
    /// Region key and lookup server base, one row per region.
    pub servers: Vec<(String, String)>,
    pub allow_download: fn(&str) -> bool,
    pub local_timeout: Duration,
    pub lookup_timeout: Duration,
    pub download_timeout: Duration,
}

impl RiotHttp {
    /// For tests: explicit lockfile and bases, default timeouts. Only fills in fields.
    pub fn with_bases(
        lockfile: PathBuf,
        local_base: String,
        servers: Vec<(String, String)>,
        allow_download: fn(&str) -> bool,
    ) -> RiotHttp {
        RiotHttp {
            lockfile,
            local_base: Some(local_base),
            servers,
            allow_download,
            local_timeout: LOCAL_TIMEOUT,
            lookup_timeout: LOOKUP_TIMEOUT,
            download_timeout: DOWNLOAD_TIMEOUT,
        }
    }

    /// `riot_dir` = `...\Riot Games\Riot Client\Config`. Only fills in fields.
    pub fn real(riot_dir: &Path) -> RiotHttp {
        RiotHttp {
            lockfile: riot_dir.join("lockfile"),
            local_base: None,
            servers: sgp_servers(),
            allow_download: download_allowed,
            local_timeout: LOCAL_TIMEOUT,
            lookup_timeout: LOOKUP_TIMEOUT,
            download_timeout: DOWNLOAD_TIMEOUT,
        }
    }
}

struct Lock {
    port: u16,
    password: Secret,
}

fn read_lock(path: &Path) -> Option<Lock> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut parts = text.trim().split(':');
    let (_name, _pid, port, password) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let _protocol = parts.next()?;
    if password.is_empty() {
        return None;
    }
    Some(Lock { port: port.parse().ok().filter(|p| *p != 0)?, password: Secret::new(password.to_string()) })
}

pub(crate) fn agent(local: bool) -> ureq::Agent {
    let mut tls = ureq::tls::TlsConfig::builder();
    if local {
        tls = tls.disable_verification(true);
    }
    // No proxy, no redirects (a redirect must not carry our headers anywhere), and the status
    // code is read by us. `gzip` is not compiled in, so bodies are never decompressed.
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .proxy(None)
        .user_agent(format!("journalko/{}", env!("CARGO_PKG_VERSION")))
        .tls_config(tls.build())
        .build();
    ureq::Agent::new_with_config(config)
}

/// A complete response: status and (size-limited) body. Any transport failure is `Err(())`.
struct Reply {
    status: u16,
    body: Vec<u8>,
}

fn get(agent: &ureq::Agent, url: &str, headers: &[(&str, &str)], timeout: Duration, limit: u64) -> Result<Reply, ()> {
    let mut req = agent.get(url);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut resp = req.config().timeout_global(Some(timeout)).build().call().map_err(|_| ())?;
    let status = resp.status().as_u16();
    let body = resp.body_mut().with_config().limit(limit).read_to_vec().map_err(|_| ())?;
    Ok(Reply { status, body })
}

fn is_game_uuid(s: &str) -> bool {
    let groups: Vec<&str> = s.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(g, n)| {
            g.len() == n && g.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

fn json_str(v: &serde_json::Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_string)
}

impl Riot for RiotHttp {
    fn client_present(&self) -> bool {
        self.lockfile.is_file()
    }

    fn fetch_summary(&self, game: &GameId, region: Option<&RegionKey>, retry: bool) -> FetchResult {
        // A game id goes into a URL: only a lowercase dashed uuid is allowed to.
        if !is_game_uuid(&game.0) {
            return FetchResult::of(Outcome::Rejected(0));
        }
        // Step 1: the lockfile.
        let Some(lock) = read_lock(&self.lockfile) else { return FetchResult::of(Outcome::NoClient) };
        let local = self.local_base.clone().unwrap_or_else(|| format!("https://127.0.0.1:{}", lock.port));
        let basic = Secret::new(format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("riot:{}", lock.password.expose()))
        ));
        let local_agent = agent(true);
        let local_get = |path: &str| {
            let url = format!("{local}{path}");
            get(&local_agent, &url, &[("Authorization", basic.expose())], self.local_timeout, SMALL_BODY_LIMIT)
        };

        // Step 2: the tokens.
        let token_json = match local_get("/entitlements/v1/token") {
            Ok(r) if r.status == 200 => serde_json::from_slice::<serde_json::Value>(&r.body).ok(),
            _ => None,
        };
        let Some(token_json) = token_json else { return FetchResult::of(Outcome::NoClient) };
        let (Some(access), Some(entitlement), Some(subject)) = (
            json_str(&token_json, "accessToken").map(Secret::new),
            json_str(&token_json, "token").map(Secret::new),
            json_str(&token_json, "subject"),
        ) else {
            return FetchResult::of(Outcome::NoClient);
        };
        // Step 3: the Riot Client's region. It is always asked, so the log can say what it answers,
        // but it decides only for a game that has no region of its own.
        let client_answer = match local_get("/riotclient/region-locale") {
            Ok(r) if r.status == 200 => serde_json::from_slice::<serde_json::Value>(&r.body).ok(),
            _ => None,
        }
        .and_then(|v| json_str(&v, "region"));
        let client_region =
            client_answer.as_deref().map(|a| plain_region(a).unwrap_or_else(|| CLIENT_UNREADABLE.to_string()));
        let routed = if retry && !retry_routes_here(&self.servers, region, client_answer.as_deref()) {
            Route::NoClient
        } else {
            route(&self.servers, region, client_answer.as_deref())
        };
        let lookup_host = match routed {
            Route::Server(base) => host_of(base, false),
            Route::Unsupported | Route::NoClient => None,
        };
        let done = |outcome: Outcome, body: Option<Vec<u8>>, host: Option<String>| FetchResult {
            outcome,
            body,
            self_puuid: Some(subject.clone()),
            lookup_host: lookup_host.clone(),
            client_region: client_region.clone(),
            download_host: host,
        };
        let base = match routed {
            Route::Server(base) => base,
            Route::Unsupported => return done(Outcome::UnsupportedRegion, None, None),
            Route::NoClient => return done(Outcome::NoClient, None, None),
        };

        // Step 4: the lookup, on the server of the game's region.
        let remote = agent(false);
        let lookup_url = format!("{base}/match-history-query/v3/product/lion/infoType/SUMMARY?id={}", game.0);
        let bearer = Secret::new(format!("Bearer {}", access.expose()));
        let reply = get(
            &remote,
            &lookup_url,
            &[("Authorization", bearer.expose()), ("X-Riot-Entitlements-JWT", entitlement.expose())],
            self.lookup_timeout,
            SMALL_BODY_LIMIT,
        );
        let reply = match reply {
            Ok(r) => r,
            Err(()) => return done(Outcome::Unreachable, None, None),
        };
        match reply.status {
            200 => {}
            // The lookup answers 404 while a game's file is not published yet.
            404 => return done(Outcome::NotPublished, None, None),
            401 | 403 => return done(Outcome::Unauthorized, None, None),
            500..=599 => return done(Outcome::ServerError, None, None),
            other => return done(Outcome::Rejected(other), None, None),
        }
        let address = serde_json::from_slice::<serde_json::Value>(&reply.body)
            .ok()
            .and_then(|v| v.get("matchFileURLs")?.as_array()?.first()?.as_str().map(str::to_string));
        let Some(address) = address else { return done(Outcome::NotPublished, None, None) };
        let host = host_of(&address, false);

        // Step 5: our own allowlist.
        if !(self.allow_download)(&address) {
            return done(Outcome::Rejected(0), None, host);
        }

        // Step 6: the download, no auth headers.
        let reply = match get(&remote, &address, &[], self.download_timeout, DOWNLOAD_LIMIT) {
            Ok(r) => r,
            Err(()) => return done(Outcome::Unreachable, None, host),
        };
        match reply.status {
            200 if reply.body.is_empty() => done(Outcome::NotPublished, None, host),
            200 => done(Outcome::Saved, Some(reply.body), host),
            403 => done(Outcome::Unauthorized, None, host),
            500..=599 => done(Outcome::ServerError, None, host),
            other => done(Outcome::Rejected(other), None, host),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn servers() -> Vec<(String, String)> {
        sgp_servers()
    }
    fn k(s: &str) -> RegionKey {
        RegionKey::parse(s).unwrap()
    }

    #[test]
    fn the_route_of_a_lookup() {
        let s = servers();
        assert_eq!(route(&s, Some(&k("eu")), Some("NA")), Route::Server("https://euc1-red.pp.sgp.pvp.net"));
        assert_eq!(route(&s, Some(&k("am")), None), Route::Server("https://usw2-red.pp.sgp.pvp.net"));
        assert_eq!(route(&s, Some(&k("apac")), Some("EU")), Route::Server("https://apse1-red.pp.sgp.pvp.net"));
        // A key the table does not hold counts as no region: the Riot Client decides.
        assert_eq!(route(&s, Some(&k("kr")), Some("NA")), Route::Server("https://usw2-red.pp.sgp.pvp.net"));
        assert_eq!(route(&s, Some(&k("kr")), Some("KR")), Route::Unsupported);
        assert_eq!(route(&s, Some(&k("kr")), None), Route::NoClient);
        assert_eq!(route(&s, None, Some("NA")), Route::Server("https://usw2-red.pp.sgp.pvp.net"));
        assert_eq!(route(&s, None, Some("EU")), Route::Unsupported);
        assert_eq!(route(&s, None, Some("na")), Route::Unsupported); // exact, case-sensitive comparison
        assert_eq!(route(&s, None, None), Route::NoClient);
    }

    #[test]
    fn route_euw1_a_game_with_no_region_follows_an_euw1_client_to_europe() {
        let s = servers();
        assert_eq!(route(&s, None, Some("EUW1")), Route::Server("https://euc1-red.pp.sgp.pvp.net"), "ROUTE-euw1");
        assert_eq!(route(&s, Some(&k("kr")), Some("EUW1")), Route::Server("https://euc1-red.pp.sgp.pvp.net"), "ROUTE-euw1");
        for other in ["EUW2", "euw1", "EUNE1", "EUW"] {
            assert_eq!(route(&s, None, Some(other)), Route::Unsupported, "ROUTE-euw1: {other}");
        }
    }

    #[test]
    fn retry_account_a_retry_with_a_region_goes_only_where_the_client_routes() {
        let s = servers();
        assert!(retry_routes_here(&s, Some(&k("am")), Some("NA")));
        assert!(retry_routes_here(&s, Some(&k("eu")), Some("EUW1")));
        assert!(retry_routes_here(&s, None, Some("EUW1")));
        assert!(retry_routes_here(&s, Some(&k("kr")), Some("NA")), "a key with no row follows the client anyway");
        assert!(!retry_routes_here(&s, Some(&k("am")), Some("EUW1")), "RETRY-account");
        assert!(!retry_routes_here(&s, Some(&k("eu")), Some("NA")), "RETRY-account");
        assert!(!retry_routes_here(&s, Some(&k("am")), None), "RETRY-account: no answer");
    }

    #[test]
    fn a_table_without_the_americas_row_sends_nothing_for_na() {
        let s: Vec<(String, String)> = servers().into_iter().filter(|(key, _)| key != "am").collect();
        assert_eq!(route(&s, None, Some("NA")), Route::Unsupported);
    }

    #[test]
    fn only_a_plain_region_answer_is_passed_on() {
        for ok in ["NA", "EUW", "EU", "eu-west_1"] {
            assert_eq!(plain_region(ok).as_deref(), Some(ok));
        }
        for bad in ["", "N A", "NA\n", "thirteen-char", "<b>", "\u{e9}"] {
            assert_eq!(plain_region(bad), None, "{bad:?}");
        }
    }
}
