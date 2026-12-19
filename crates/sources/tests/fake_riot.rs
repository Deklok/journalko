use journal_core::ids::GameId;
use journal_core::machine::fetch::Outcome;
use journal_core::region::RegionKey;
use journal_sources::riot::{download_allowed, Riot, RiotHttp};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOKEN: &str = "TOKEN-CANARY-1";
const ENT: &str = "ENT-CANARY-2";
const PLAYER: &str = "00000000-0000-5000-8000-000000000001";
const GAME: &str = "aaaaaaaa-0000-4000-8000-000000000001";

#[derive(Clone)]
struct Scenario {
    token_status: u16,
    region: String,
    /// The status of the Riot Client's region answer.
    region_status: u16,
    lookup_status: u16,
    /// None: a lookup body that points at the fake download.
    lookup_body: Option<String>,
    lookup_delay: Duration,
    lookup_location: Option<String>,
    download_status: u16,
    download_body: Vec<u8>,
    download_gzip_header: bool,
}

impl Default for Scenario {
    fn default() -> Self {
        Scenario {
            token_status: 200,
            region: "NA".into(),
            region_status: 200,
            lookup_status: 200,
            lookup_body: None,
            lookup_delay: Duration::ZERO,
            lookup_location: None,
            download_status: 200,
            download_body: vec![0x1f, 0x8b, 8, 0, 1, 2, 3, 4, 5],
            download_gzip_header: false,
        }
    }
}

#[derive(Clone, Debug)]
struct Seen {
    url: String,
    basic: bool,
    bearer: bool,
    entitlements: bool,
    user_agent: Option<String>,
}

struct Fake {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    server: Arc<tiny_http::Server>,
    _dir: tempfile::TempDir,
    lockfile: std::path::PathBuf,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

impl Fake {
    fn start(s: Scenario) -> Fake {
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
        let port = server.server_addr().to_ip().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (srv, log) = (server.clone(), seen.clone());
        std::thread::spawn(move || {
            for req in srv.incoming_requests() {
                let (s, log) = (s.clone(), log.clone());
                std::thread::spawn(move || handle(req, &s, &log, port));
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let lockfile = dir.path().join("lockfile");
        std::fs::write(&lockfile, format!("Riot Client:4242:{port}:fake-password:https")).unwrap();
        Fake { port, seen, server, _dir: dir, lockfile }
    }

    fn client(&self, allow: fn(&str) -> bool) -> RiotHttp {
        let base = format!("http://127.0.0.1:{}", self.port);
        // Each region's server is the same fake under its own path, so a test can tell them apart.
        let servers = ["am", "eu", "apac"].iter().map(|k| (k.to_string(), format!("{base}/sgp-{k}"))).collect();
        RiotHttp::with_bases(self.lockfile.clone(), base, servers, allow)
    }

    /// Requests whose address holds `part`.
    fn count(&self, part: &str) -> usize {
        self.seen.lock().unwrap().iter().filter(|s| s.url.contains(part)).count()
    }

    fn first(&self, part: &str) -> Seen {
        self.seen.lock().unwrap().iter().find(|s| s.url.contains(part)).cloned().unwrap()
    }
}

fn header(req: &tiny_http::Request, name: &str) -> Option<String> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_string())
}

fn handle(req: tiny_http::Request, s: &Scenario, log: &Mutex<Vec<Seen>>, port: u16) {
    let url = req.url().to_string();
    let auth = header(&req, "authorization");
    log.lock().unwrap().push(Seen {
        url: url.clone(),
        basic: auth.as_deref().is_some_and(|a| a.starts_with("Basic ")),
        bearer: auth.as_deref() == Some(&format!("Bearer {TOKEN}")),
        entitlements: header(&req, "x-riot-entitlements-jwt").as_deref() == Some(ENT),
        user_agent: header(&req, "user-agent"),
    });
    let json = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
    if url.starts_with("/entitlements/v1/token") {
        let body = format!(r#"{{"accessToken":"{TOKEN}","token":"{ENT}","subject":"{PLAYER}","extra":1}}"#);
        let _ = req.respond(tiny_http::Response::from_string(body).with_status_code(s.token_status).with_header(json));
    } else if url.starts_with("/riotclient/region-locale") {
        let body = format!(r#"{{"locale":"en_GB","region":"{}","webLanguage":"en","webRegion":"na"}}"#, s.region);
        let _ = req.respond(tiny_http::Response::from_string(body).with_status_code(s.region_status).with_header(json));
    } else if url.contains("/match-history-query/") {
        std::thread::sleep(s.lookup_delay);
        let body = s.lookup_body.clone().unwrap_or_else(|| {
            format!(r#"{{"matchFileURLs":["http://127.0.0.1:{port}/bucket/summary.bin?X-Amz-Signature=1"]}}"#)
        });
        let mut resp = tiny_http::Response::from_string(body).with_status_code(s.lookup_status).with_header(json);
        if let Some(loc) = &s.lookup_location {
            resp.add_header(tiny_http::Header::from_bytes("Location", loc.as_str()).unwrap());
        }
        let _ = req.respond(resp);
    } else if url.starts_with("/bucket/") {
        let mut resp = tiny_http::Response::from_data(s.download_body.clone()).with_status_code(s.download_status);
        if s.download_gzip_header {
            resp.add_header(tiny_http::Header::from_bytes("Content-Encoding", "gzip").unwrap());
        }
        let _ = req.respond(resp);
    } else {
        let _ = req.respond(tiny_http::Response::empty(404));
    }
}

fn accept_all(_: &str) -> bool {
    true
}

fn game() -> GameId {
    GameId(GAME.to_string())
}

fn run(s: Scenario) -> (journal_sources::riot::FetchResult, Fake) {
    let fake = Fake::start(s);
    let r = fake.client(accept_all).fetch_summary(&game(), None, false);
    (r, fake)
}

#[test]
fn a_published_summary_comes_back_byte_for_byte() {
    let gz = vec![0x1f, 0x8b, 8, 0, 9, 9, 9, 9, 0, 3, 1, 2, 3];
    let (r, fake) = run(Scenario { download_body: gz.clone(), download_gzip_header: true, ..Scenario::default() });
    assert_eq!(r.outcome, Outcome::Saved);
    assert_eq!(r.body, Some(gz));
    assert_eq!(r.self_puuid.as_deref(), Some(PLAYER));
    assert_eq!(r.download_host.as_deref(), Some("127.0.0.1"));
    let lookup = fake.first("/match-history-query/");
    assert!(lookup.url.ends_with(&format!("?id={GAME}")));
    assert!(lookup.bearer && lookup.entitlements);
    let dl = fake.first("/bucket/");
    assert!(!dl.basic && !dl.bearer && !dl.entitlements);
    assert!(fake.first("/entitlements/").basic);
    let ua = format!("journalko/{}", env!("CARGO_PKG_VERSION"));
    for s in fake.seen.lock().unwrap().iter() {
        assert_eq!(s.user_agent.as_deref(), Some(ua.as_str()));
    }
}

#[test]
fn outcomes_follow_the_table() {
    let cases: Vec<(&str, Scenario, Outcome)> = vec![
        ("token 500", Scenario { token_status: 500, ..Scenario::default() }, Outcome::NoClient),
        ("region EUW", Scenario { region: "EUW".into(), ..Scenario::default() }, Outcome::UnsupportedRegion),
        ("lookup 401", Scenario { lookup_status: 401, ..Scenario::default() }, Outcome::Unauthorized),
        ("lookup 403", Scenario { lookup_status: 403, ..Scenario::default() }, Outcome::Unauthorized),
        ("lookup 503", Scenario { lookup_status: 503, ..Scenario::default() }, Outcome::ServerError),
        ("lookup 404", Scenario { lookup_status: 404, ..Scenario::default() }, Outcome::NotPublished),
        ("lookup 410", Scenario { lookup_status: 410, ..Scenario::default() }, Outcome::Rejected(410)),
        (
            "lookup empty list",
            Scenario { lookup_body: Some(r#"{"matchFileURLs":[]}"#.into()), ..Scenario::default() },
            Outcome::NotPublished,
        ),
        (
            "lookup html",
            Scenario { lookup_body: Some("<html>".into()), ..Scenario::default() },
            Outcome::NotPublished,
        ),
        ("download 403", Scenario { download_status: 403, ..Scenario::default() }, Outcome::Unauthorized),
        ("download 500", Scenario { download_status: 500, ..Scenario::default() }, Outcome::ServerError),
        ("download 404", Scenario { download_status: 404, ..Scenario::default() }, Outcome::Rejected(404)),
        (
            "download empty",
            Scenario { download_body: vec![], ..Scenario::default() },
            Outcome::NotPublished,
        ),
    ];
    for (name, s, want) in cases {
        let (r, _fake) = run(s);
        assert_eq!(r.outcome, want, "{name}");
        assert!(r.body.is_none(), "{name}: body only with Saved");
    }
    // no lockfile
    let fake = Fake::start(Scenario::default());
    std::fs::remove_file(&fake.lockfile).unwrap();
    assert_eq!(fake.client(accept_all).fetch_summary(&game(), None, false).outcome, Outcome::NoClient);
    // malformed lockfile
    std::fs::write(&fake.lockfile, "not a lockfile").unwrap();
    assert_eq!(fake.client(accept_all).fetch_summary(&game(), None, false).outcome, Outcome::NoClient);
}

#[test]
fn no_request_reaches_riot_without_a_client() {
    let fake = Fake::start(Scenario::default());
    std::fs::remove_file(&fake.lockfile).unwrap();
    let c = fake.client(accept_all);
    assert!(!c.client_present());
    let r = c.fetch_summary(&game(), None, false);
    assert_eq!(r.outcome, Outcome::NoClient);
    assert_eq!(fake.count("/match-history-query/"), 0);
    assert_eq!(fake.count("/bucket/"), 0);
}

#[test]
fn a_download_address_off_the_allowlist_is_refused_unfetched() {
    let fake = Fake::start(Scenario::default());
    let r = fake.client(download_allowed).fetch_summary(&game(), None, false);
    assert_eq!(r.outcome, Outcome::Rejected(0));
    assert!(r.body.is_none());
    assert_eq!(fake.count("/match-history-query/"), 1);
    assert_eq!(fake.count("/bucket/"), 0);
}

#[test]
fn a_server_that_never_answers_times_out_as_unreachable() {
    let fake = Fake::start(Scenario { lookup_delay: Duration::from_millis(2500), ..Scenario::default() });
    let mut c = fake.client(accept_all);
    c.lookup_timeout = Duration::from_secs(1);
    let started = std::time::Instant::now();
    let r = c.fetch_summary(&game(), None, false);
    assert_eq!(r.outcome, Outcome::Unreachable);
    assert!(started.elapsed() < Duration::from_millis(2400));
}

#[test]
fn the_token_never_appears_in_what_comes_back() {
    let (saved, _a) = run(Scenario::default());
    assert_eq!(saved.outcome, Outcome::Saved);
    let (denied, _b) = run(Scenario { lookup_status: 401, ..Scenario::default() });
    assert_eq!(denied.outcome, Outcome::Unauthorized);
    for r in [saved, denied] {
        let text = format!("{r:?}");
        assert!(!text.contains(TOKEN) && !text.contains(ENT));
    }
}

#[test]
fn the_debug_text_of_a_result_has_no_body_bytes_and_no_player_id() {
    let (saved, _fake) = run(Scenario::default());
    assert_eq!(saved.outcome, Outcome::Saved);
    let body = saved.body.clone().unwrap();
    assert!(!body.is_empty());
    let text = format!("{saved:?}");
    assert!(!text.contains(PLAYER), "{text}");
    assert!(text.contains("Saved") && text.contains(&format!("{}", body.len())) && text.contains("127.0.0.1"), "{text}");
    // No byte of the body, however a derived Debug would have printed it.
    assert!(!text.contains("[31") && !text.contains("139") && !text.contains("0x1f"), "{text}");
}

#[test]
fn download_allowed_accepts_only_regional_s3_hosts() {
    assert!(download_allowed("https://s3.us-west-2.amazonaws.com/bucket/a/b?X-Amz-Signature=1"));
    assert!(download_allowed("https://some-bucket.s3.eu-central-1.amazonaws.com/a"));
    assert!(download_allowed("https://S3.US-WEST-2.AMAZONAWS.COM/a"));
    assert!(!download_allowed("http://s3.us-west-2.amazonaws.com/a"));
    assert!(!download_allowed("https://ec2.us-west-2.amazonaws.com/a"));
    assert!(!download_allowed("https://evil.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.us-west-2.amazonaws.com.example.org/a"));
    assert!(!download_allowed("https://x.s3.us-west-2.amazonaws.com@example.org/a"));
    assert!(!download_allowed("https://s3..amazonaws.com/a"));
    // the region rule, from both sides of each bound
    assert!(download_allowed("https://s3.abcd1.amazonaws.com/a"));
    assert!(download_allowed("https://s3.abcdefghijklmnopqrs1.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.abc1.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.abcdefghijklmnopqrst1.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.us-west.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.1us-west-2.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.us--west-2.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.a-2.amazonaws.com/a"));
    assert!(!download_allowed("https://.s3.us-west-2.amazonaws.com/a"));
    assert!(!download_allowed("https://s3.s3.us-west-2.amazonaws.com/a"));
}

#[test]
fn the_allowlist_cannot_be_fooled_by_odd_authorities() {
    // accepted: a numeric port; uppercase hosts are lowercased first, then judged
    assert!(download_allowed("https://b.s3.us-west-2.amazonaws.com:443/x"));
    assert!(download_allowed("https://B.S3.US-WEST-2.AMAZONAWS.COM/x"));
    for bad in [
        "https://evil.example:443.amazonaws.com/x",
        "https://b.amazonaws.com@evil.example/x",
        "https://evil.example/x#.amazonaws.com",
        "https://b.amazonaws.com./x",
        "https://203.0.113.1/x",
        "https://b.amazonaws.com\\@evil.example/x",
        "https:///x",
        "https://.amazonaws.com/x",
        "https://b.amazonaws.com:44x/x",
        "https://[::1].amazonaws.com/x",
        "https://b%2eamazonaws.com/x",
        "https://b amazonaws.com/x",
    ] {
        assert!(!download_allowed(bad), "{bad}");
    }
}

#[test]
fn a_game_id_that_is_not_a_lowercase_uuid_is_refused_before_anything_happens() {
    let fake = Fake::start(Scenario::default());
    let c = fake.client(accept_all);
    for bad in ["x&id=y", "", "AAAAAAAA-0000-4000-8000-000000000001", "aaaaaaaa-0000-4000-8000-00000000000"] {
        let r = c.fetch_summary(&GameId(bad.to_string()), None, false);
        assert_eq!(r.outcome, Outcome::Rejected(0), "{bad}");
        assert!(r.self_puuid.is_none() && r.body.is_none());
    }
    assert!(fake.seen.lock().unwrap().is_empty());
}

#[test]
fn a_redirect_on_the_lookup_is_not_followed() {
    let s = Scenario {
        lookup_status: 302,
        lookup_location: Some("/bucket/elsewhere.bin".into()),
        ..Scenario::default()
    };
    let (r, fake) = run(s);
    assert_eq!(r.outcome, Outcome::Rejected(302));
    assert!(r.body.is_none());
    assert_eq!(fake.count("/match-history-query/"), 1);
    assert_eq!(fake.count("/bucket/"), 0);
}

#[test]
fn real_only_fills_in_fields() {
    let c = RiotHttp::real(std::path::Path::new("made-up-dir"));
    assert_eq!(c.lockfile, std::path::Path::new("made-up-dir").join("lockfile"));
    assert_eq!(c.local_base, None);
    let servers: Vec<(&str, &str)> = c.servers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(servers, journal_sources::riot::SGP_SERVERS);
    assert_eq!(c.local_timeout, Duration::from_secs(5));
    assert_eq!(c.lookup_timeout, Duration::from_secs(20));
    assert_eq!(c.download_timeout, Duration::from_secs(30));
    assert!((c.allow_download)("https://b.s3.us-west-2.amazonaws.com/x"));
    assert!(!(c.allow_download)("http://127.0.0.1/x"));
}

#[test]
fn the_three_servers_are_the_ones_the_game_prints() {
    assert_eq!(
        journal_sources::riot::SGP_SERVERS,
        [
            ("am", "https://usw2-red.pp.sgp.pvp.net"),
            ("apac", "https://apse1-red.pp.sgp.pvp.net"),
            ("eu", "https://euc1-red.pp.sgp.pvp.net"),
        ]
    );
}

fn key(s: &str) -> RegionKey {
    RegionKey::parse(s).unwrap()
}

fn lookups(fake: &Fake) -> (usize, usize, usize) {
    (fake.count("/sgp-am/match-history-query/"), fake.count("/sgp-eu/match-history-query/"), fake.count("/sgp-apac/match-history-query/"))
}

fn run_in(region: Option<&str>, s: Scenario) -> (journal_sources::riot::FetchResult, Fake) {
    attempt_in(region, s, false)
}

fn attempt_in(region: Option<&str>, s: Scenario, retry: bool) -> (journal_sources::riot::FetchResult, Fake) {
    let fake = Fake::start(s);
    let region = region.map(key);
    let r = fake.client(accept_all).fetch_summary(&game(), region.as_ref(), retry);
    (r, fake)
}

#[test]
fn route_euw1_no_run_region_and_euw1_is_looked_up_on_the_europe_server() {
    let (r, fake) = run_in(None, Scenario { region: "EUW1".into(), ..Scenario::default() });
    assert_eq!(r.outcome, Outcome::Saved, "ROUTE-euw1");
    assert_eq!(lookups(&fake), (0, 1, 0), "ROUTE-euw1");
}

#[test]
fn retry_account_a_retry_for_another_server_sends_nothing() {
    let (r, fake) = attempt_in(Some("am"), Scenario { region: "EUW1".into(), ..Scenario::default() }, true);
    assert_eq!(r.outcome, Outcome::NoClient, "RETRY-account");
    assert_eq!((lookups(&fake), fake.count("/bucket/")), ((0, 0, 0), 0), "RETRY-account");
    // The same retry with the client on that server goes out, and a live attempt is not held back.
    let (r, fake) = attempt_in(Some("am"), Scenario::default(), true);
    assert_eq!((r.outcome, lookups(&fake)), (Outcome::Saved, (1, 0, 0)));
    let (r, fake) = attempt_in(Some("am"), Scenario { region: "EUW1".into(), ..Scenario::default() }, false);
    assert_eq!((r.outcome, lookups(&fake)), (Outcome::Saved, (1, 0, 0)));
}

#[test]
fn with_no_run_region_and_na_the_lookup_goes_to_the_americas_server() {
    let (r, fake) = run_in(None, Scenario::default());
    assert_eq!(r.outcome, Outcome::Saved);
    assert_eq!(lookups(&fake), (1, 0, 0));
    assert_eq!((r.lookup_host.as_deref(), r.client_region.as_deref()), (Some("127.0.0.1"), Some("NA")));
}

#[test]
fn a_europe_run_is_looked_up_on_the_europe_server_only() {
    let (r, fake) = run_in(Some("eu"), Scenario::default());
    assert_eq!(r.outcome, Outcome::Saved);
    assert_eq!(lookups(&fake), (0, 1, 0));
    let lookup = fake.first("/match-history-query/");
    assert!(lookup.url.ends_with(&format!("?id={GAME}")));
    assert!(lookup.bearer && lookup.entitlements);
    assert_eq!((r.lookup_host.as_deref(), r.client_region.as_deref()), (Some("127.0.0.1"), Some("NA")));
}

#[test]
fn an_asia_pacific_run_is_looked_up_on_its_server_only() {
    let (r, fake) = run_in(Some("apac"), Scenario::default());
    assert_eq!(r.outcome, Outcome::Saved);
    assert_eq!(lookups(&fake), (0, 0, 1));
}

#[test]
fn a_run_region_outranks_the_riot_client() {
    let (r, fake) = run_in(Some("am"), Scenario { region: "EU".into(), ..Scenario::default() });
    assert_eq!(r.outcome, Outcome::Saved);
    assert_eq!(lookups(&fake), (1, 0, 0));
    assert_eq!(r.client_region.as_deref(), Some("EU"));
}

#[test]
fn a_run_region_the_app_does_not_know_counts_as_no_region() {
    // The Riot Client decides, exactly as for a run with no region line: anything but NA sends nothing.
    let (r, fake) = run_in(Some("kr"), Scenario { region: "KR".into(), ..Scenario::default() });
    assert_eq!(r.outcome, Outcome::UnsupportedRegion);
    assert_eq!(lookups(&fake), (0, 0, 0));
    assert_eq!(fake.count("/bucket/"), 0);
    assert_eq!(r.lookup_host, None);
    assert_eq!(r.self_puuid.as_deref(), Some(PLAYER));
    // NA goes to the Americas server, whatever the log says: a renamed key in a
    // game patch must not cost every NA player their results.
    let (r, fake) = run_in(Some("amer"), Scenario::default());
    assert_eq!(r.outcome, Outcome::Saved);
    assert_eq!(lookups(&fake), (1, 0, 0));
    // And no answer from the Riot Client is no client.
    let (r, fake) = run_in(Some("kr"), Scenario { region_status: 500, ..Scenario::default() });
    assert_eq!(r.outcome, Outcome::NoClient);
    assert_eq!(lookups(&fake), (0, 0, 0));
}

#[test]
fn no_run_region_and_another_client_answer_sends_no_lookup() {
    let (r, fake) = run_in(None, Scenario { region: "EU".into(), ..Scenario::default() });
    assert_eq!(r.outcome, Outcome::UnsupportedRegion);
    assert_eq!(lookups(&fake), (0, 0, 0));
    assert_eq!((r.lookup_host.as_deref(), r.client_region.as_deref()), (None, Some("EU")));
}

#[test]
fn a_silent_region_call_does_not_stop_a_run_with_a_region() {
    let silent = || Scenario { region_status: 500, ..Scenario::default() };
    let (r, fake) = run_in(Some("eu"), silent());
    assert_eq!(r.outcome, Outcome::Saved);
    assert_eq!(lookups(&fake), (0, 1, 0));
    assert_eq!(r.client_region, None);
    // With no region on the job the same silence is no client, nothing sent.
    let (r, fake) = run_in(None, silent());
    assert_eq!(r.outcome, Outcome::NoClient);
    assert_eq!(lookups(&fake), (0, 0, 0));
}

#[test]
fn a_strange_client_answer_is_not_passed_on() {
    let strange = || Scenario { region: "N A <b>".into(), ..Scenario::default() };
    // The text itself never comes back; a fixed word says "it answered, and not plainly", which is
    // not the same as no answer.
    let (r, fake) = run_in(None, strange());
    assert_eq!(r.outcome, Outcome::UnsupportedRegion);
    assert_eq!(lookups(&fake), (0, 0, 0));
    assert_eq!(r.client_region.as_deref(), Some("unreadable"));
    let (r, _fake) = run_in(Some("eu"), strange());
    assert_eq!(r.outcome, Outcome::Saved);
    assert_eq!(r.client_region.as_deref(), Some("unreadable"));
}

#[test]
fn the_result_prints_no_id_and_no_token() {
    let (r, _fake) = run_in(Some("eu"), Scenario::default());
    assert_eq!(r.outcome, Outcome::Saved);
    let text = format!("{r:?}");
    assert!(!text.contains(PLAYER) && !text.contains(TOKEN) && !text.contains(ENT), "{text}");
    assert!(text.contains("lookup_host") && text.contains("client_region"), "{text}");
}
