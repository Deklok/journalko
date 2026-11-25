//! The Riot client: one attempt to fetch one game's result file.
//!
//! Talks to the local Riot Client API (token, region), to the match-history lookup, and to the
//! download address the lookup returns. Nothing here retries, schedules or stores. No token, URL
//! query or response body is ever logged or put in an error or in the result.

use base64::Engine;
use journal_core::ids::GameId;
use journal_core::machine::fetch::Outcome;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SGP_NA: &str = "https://usw2-red.pp.sgp.pvp.net";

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
    /// Host only, never the URL.
    pub download_host: Option<String>,
}

/// Prints the outcome, the body's length, whether a player id is present and the download host:
/// never the bytes and never the id.
impl std::fmt::Debug for FetchResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchResult")
            .field("outcome", &self.outcome)
            .field("body_len", &self.body.as_ref().map(Vec::len))
            .field("has_player_id", &self.self_puuid.is_some())
            .field("download_host", &self.download_host)
            .finish()
    }
}

impl FetchResult {
    fn of(outcome: Outcome) -> FetchResult {
        FetchResult { outcome, body: None, self_puuid: None, download_host: None }
    }
}

pub trait Riot: Send + Sync {
    /// The lockfile exists.
    fn client_present(&self) -> bool;
    /// One whole attempt, blocking, never panics.
    fn fetch_summary(&self, game: &GameId) -> FetchResult;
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
    pub sgp_base: String,
    pub allow_download: fn(&str) -> bool,
    pub local_timeout: Duration,
    pub lookup_timeout: Duration,
    pub download_timeout: Duration,
}

impl RiotHttp {
    /// For tests: explicit lockfile and bases, default timeouts. Only fills in fields.
    pub fn with_bases(lockfile: PathBuf, local_base: String, sgp_base: String, allow_download: fn(&str) -> bool) -> RiotHttp {
        RiotHttp {
            lockfile,
            local_base: Some(local_base),
            sgp_base,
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
            sgp_base: SGP_NA.to_string(),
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

fn agent(local: bool) -> ureq::Agent {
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

    fn fetch_summary(&self, game: &GameId) -> FetchResult {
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
        let done = |outcome: Outcome, body: Option<Vec<u8>>, host: Option<String>| FetchResult {
            outcome,
            body,
            self_puuid: Some(subject.clone()),
            download_host: host,
        };

        // Step 3: the region.
        let region = match local_get("/riotclient/region-locale") {
            Ok(r) if r.status == 200 => serde_json::from_slice::<serde_json::Value>(&r.body).ok(),
            _ => None,
        };
        let Some(region) = region.and_then(|v| json_str(&v, "region")) else {
            return done(Outcome::NoClient, None, None);
        };
        if region != "NA" {
            return done(Outcome::UnsupportedRegion, None, None);
        }

        // Step 4: the lookup.
        let remote = agent(false);
        let lookup_url = format!("{}/match-history-query/v3/product/lion/infoType/SUMMARY?id={}", self.sgp_base, game.0);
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
