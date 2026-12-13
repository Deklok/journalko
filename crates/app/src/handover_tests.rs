use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use journal_sources::feedback::SendError;
use journal_sources::server::Reply;
use journal_store::state::StateDb;
use serde_json::{json, Value};

use super::*;
use crate::link::{self, info, site_of, Server};

const NOW: i64 = 1_800_000_000_000;
const SITE: &str = "http://127.0.0.1:8787/pc/v1/";

/// One PC: its `state.db`, its clock, a server that answers as `status` says, and what happened.
struct Pc {
    dir: tempfile::TempDir,
    handover: Handover,
    now: AtomicI64,
    status: AtomicUsize,
    opened: Mutex<Vec<String>>,
    calls: Mutex<Vec<Value>>,
    /// What About said at each `tell`.
    told: Mutex<Vec<LinkInfo>>,
    sends: AtomicUsize,
    /// Locked, it holds the server's answer back.
    hold: Mutex<()>,
}

#[derive(Clone)]
struct Fake(Arc<Pc>);

impl Server for &Pc {
    fn ask(&self, _: &str, _: Option<&str>, body: &Value) -> Result<Reply, SendError> {
        self.calls.lock().unwrap().push(body.clone());
        drop(self.hold.lock());
        let status = self.status.load(Ordering::SeqCst) as u16;
        let body = if status == 200 { json!({ "key": "the key", "riotId": "Ana#LAN" }) } else { json!({ "error": "code" }) };
        Ok(Reply { status, body })
    }
}

impl World for Fake {
    fn now_ms(&self) -> i64 {
        self.0.now.load(Ordering::SeqCst)
    }

    fn open(&self, address: &str) -> Result<(), String> {
        self.0.opened.lock().unwrap().push(address.into());
        Err("code 2".into())
    }

    fn link(&self, code: &str, secret: &str) -> Result<(), String> {
        let mut state = StateDb::open(&self.0.dir.path().join("state.db")).map_err(|_| "no state.db")?;
        link::link(&mut state, &&*self.0, code, secret, "ANA-PC")
    }

    fn tell(&self) {
        self.0.told.lock().unwrap().push(self.about());
    }

    fn linked(&self) {
        self.0.sends.fetch_add(1, Ordering::SeqCst);
    }
}

impl Fake {
    fn new() -> Fake {
        Fake(Arc::new(Pc {
            dir: tempfile::tempdir().unwrap(),
            handover: Handover::default(),
            now: AtomicI64::new(NOW),
            status: AtomicUsize::new(200),
            opened: Mutex::default(),
            calls: Mutex::default(),
            told: Mutex::default(),
            sends: AtomicUsize::new(0),
            hold: Mutex::default(),
        }))
    }

    fn about(&self) -> LinkInfo {
        let path = self.0.dir.path().join("state.db");
        let state = path.is_file().then(|| StateDb::open(&path).unwrap());
        self.0.handover.over(info(state.as_ref(), true))
    }

    /// Presses Link: the port, and the proof.
    fn press(&self) -> (u16, String) {
        self.0.handover.start(site_of(SITE), self.clone());
        let address = self.about().address.unwrap();
        (value(&address, "port=").parse().unwrap(), value(&address, "proof=").into())
    }

    fn calls(&self) -> usize {
        self.0.calls.lock().unwrap().len()
    }

    /// Each thing About was told, and no more than that.
    fn told(&self) -> Vec<(LinkState, Option<Failed>)> {
        self.0.told.lock().unwrap().iter().map(|info| (info.state, info.failed)).collect()
    }
}

fn value<'a>(address: &'a str, name: &str) -> &'a str {
    address.split(['?', '&']).find_map(|pair| pair.strip_prefix(name)).unwrap()
}

fn until(what: &str, happens: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !happens() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn connect(port: u16) -> std::io::Result<TcpStream> {
    TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(2))
}

fn read(mut stream: TcpStream) -> String {
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    text
}

/// A whole answer, as a browser asks for it.
fn ask(port: u16, line: &str) -> String {
    let mut stream = connect(port).unwrap();
    stream.write_all(format!("{line} HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: {}\r\n\r\n", "c".repeat(3000)).as_bytes()).unwrap();
    read(stream)
}

fn right(proof: &str) -> String {
    format!("GET /?code=ABCD2345&proof={proof}")
}

#[test]
fn one_open_a_new_secret_each_time_whose_digest_alone_is_in_the_address_of_the_site_that_links() {
    let pc = Fake::new();
    let (port, proof) = pc.press();
    let other = TcpStream::connect_timeout(&(Ipv4Addr::new(127, 0, 0, 2), port).into(), Duration::from_secs(3));
    assert!(other.is_err(), "it listens on 127.0.0.1 only");
    assert!(port >= 1024 && proof.len() == 64 && proof.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    assert_eq!(pc.about().address.unwrap(), format!("http://127.0.0.1:8787/app/?port={port}&proof={proof}&until={}", NOW + WAIT_MS));
    until("the browser opens", || !pc.0.opened.lock().unwrap().is_empty());
    assert_eq!(*pc.0.opened.lock().unwrap(), [pc.about().address.unwrap()], "what About shows is what was opened");

    ask(port, &right(&proof));
    let secret = pc.0.calls.lock().unwrap()[0]["secret"].as_str().unwrap().to_string();
    assert_eq!((secret.len(), words::digest(&secret).unwrap()), (64, proof.clone()));
    assert!(!pc.0.opened.lock().unwrap()[0].contains(&secret), "the secret is never in the address");
    assert_ne!(pc.press().1, proof);
    // The SHA-256 everyone else makes.
    assert_eq!(words::digest("abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(site_of(&link::target(true).unwrap()), "https://journalko.com/");
}

#[test]
fn one_about_hears_at_once_that_it_is_linking_and_linked() {
    let pc = Fake::new();
    let (port, proof) = pc.press();
    assert_eq!((pc.about().state, pc.about().failed), (LinkState::Asking, None));
    let held = pc.0.hold.lock().unwrap();
    let browser = std::thread::spawn(move || ask(port, &right(&proof)));
    until("linking", || pc.calls() == 1);
    assert_eq!(pc.told(), [(LinkState::Linking, None)]);
    assert_eq!((pc.about().state, pc.about().address), (LinkState::Linking, None));
    pc.0.handover.cancel();
    pc.0.handover.start(site_of(SITE), pc.clone());
    assert_eq!(pc.about().state, LinkState::Linking, "neither a Cancel nor a Link that comes now");
    drop(held);
    assert!(browser.join().unwrap().contains("linked=yes"));
    assert_eq!(pc.told(), [(LinkState::Linking, None), (LinkState::Waiting, None)]);
    assert_eq!(pc.about().riot_id.as_deref(), Some("Ana#LAN"));
}

#[test]
fn one_proof_an_answer_without_its_own_proof_trades_nothing_and_it_goes_on_listening() {
    let pc = Fake::new();
    let (port, proof) = pc.press();
    let _spare = connect(port).unwrap();
    let other = words::digest("another").unwrap();
    let short = format!("GET /?code=ABCD2345&proof={}", &proof[1..]);
    let nothing = [right(&other), "GET /?code=ABCD2345".into(), short, format!("GET /?code=&proof={proof}"), "GET /favicon.ico".into()];
    for line in nothing.into_iter().chain([format!("POST /?code=A&proof={proof}"), "G".repeat(9000)]) {
        let said = ask(port, &line);
        assert!(said.is_empty() || said.starts_with("HTTP/1.1 404 "), "{line}: {said}");
        assert_eq!((pc.calls(), pc.about().state), (0, LinkState::Asking), "{line}");
    }
    assert!(ask(port, &right(&proof)).contains("linked=yes"));
    assert_eq!((pc.calls(), pc.told().len()), (1, 2));
}

#[test]
fn one_back_the_browser_goes_back_to_the_site_once_the_key_is_kept_and_then_the_first_send_starts() {
    let pc = Fake::new();
    let (port, proof) = pc.press();
    let said = ask(port, &right(&proof));
    assert!(said.starts_with("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:8787/app/?linked=yes\r\n"), "{said}");
    let calls = pc.0.calls.lock().unwrap().clone();
    assert_eq!((&calls[0]["code"], &calls[0]["pc"], calls.len()), (&json!("ABCD2345"), &json!("ANA-PC"), 1));
    until("the first send", || pc.0.sends.load(Ordering::SeqCst) == 1);
}

#[test]
fn one_cancel_the_port_closes_and_nothing_is_linked() {
    let pc = Fake::new();
    let (port, _) = pc.press();
    pc.0.handover.cancel();
    assert_eq!((pc.about().state, pc.about().failed), (LinkState::None, None));
    until("the port closes", || connect(port).is_err());
    assert_eq!((pc.calls(), pc.told().len()), (0, 0));
}

#[test]
fn one_late_after_ten_minutes_about_says_so_until_the_next_link() {
    let pc = Fake::new();
    let (port, _) = pc.press();
    pc.0.now.store(NOW + WAIT_MS - 1, Ordering::SeqCst);
    std::thread::sleep(LOOK_EVERY * 3);
    assert_eq!(pc.about().state, LinkState::Asking);
    pc.0.now.store(NOW + WAIT_MS, Ordering::SeqCst);
    until("late", || pc.about().failed == Some(Failed::Late));
    until("the port closes", || connect(port).is_err());
    assert_eq!(pc.told(), [(LinkState::None, Some(Failed::Late))]);
    pc.press();
    assert_eq!((pc.about().state, pc.about().failed), (LinkState::Asking, None));
}

#[test]
fn one_fail_a_server_that_refuses_or_a_key_that_is_not_kept_ends_in_no_on_both_sides() {
    for keeps in [true, false] {
        let pc = Fake::new();
        if keeps {
            pc.0.status.store(400, Ordering::SeqCst);
        } else {
            std::fs::create_dir(pc.0.dir.path().join("state.db")).unwrap();
        }
        let (port, proof) = pc.press();
        assert!(ask(port, &right(&proof)).contains("/app/?linked=no\r\n"), "the server said yes: {}", !keeps);
        assert_eq!(pc.told(), [(LinkState::Linking, None), (LinkState::None, Some(Failed::Failed))]);
        assert_eq!((pc.calls(), pc.0.sends.load(Ordering::SeqCst)), (usize::from(keeps), 0));
    }
}

#[test]
fn one_again_the_last_press_counts_and_an_older_answer_changes_nothing() {
    let pc = Fake::new();
    let (first, _) = pc.press();
    pc.press();
    until("the first port closes", || connect(first).is_err());

    let (first, proof) = pc.press();
    let mut older = connect(first).unwrap();
    // Until the first attempt took that connection, and waits for what it says.
    std::thread::sleep(LOOK_EVERY * 3);
    let (second, newer) = pc.press();
    older.write_all(format!("{} HTTP/1.1\r\n\r\n", right(&proof)).as_bytes()).unwrap();
    assert_eq!(read(older), "");
    assert_eq!((pc.calls(), pc.told().len(), pc.about().state), (0, 0, LinkState::Asking));
    assert!(ask(second, &right(&newer)).contains("linked=yes"));
}
