//! Linking this PC through the browser: the app listens on this PC only, opens the site's question there, and the browser
//! brings the answer back as a code.
//!
//! A code that passed through a browser may stay in an address or a history, so it works only with the attempt's secret,
//! which goes to the server and nowhere else. The browser gets its digest, the proof. Nothing logged here may hold the
//! secret, the proof, the code or the address.
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};


use crate::applog;
use crate::link::{Failed, LinkInfo, LinkState};

/// How long a question waits for its answer: as long as the server keeps a code.
const WAIT_MS: i64 = 10 * 60 * 1000;
/// How soon a Cancel or the end is noticed.
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// What a connection gets to say what it wants. Browsers open spare ones and say nothing on them.
const LINE_TIME: Duration = Duration::from_secs(2);
const LINE_BYTES: usize = 8 * 1024;

enum Standing {
    Asking { address: String },
    Linking,
    Over(Failed),
}

#[derive(Default)]
struct Newest {
    /// Goes up with every press of Link and every Cancel: an attempt with an older number changes nothing and tells nothing.
    number: u64,
    standing: Option<Standing>,
}

/// What an attempt needs from outside, so tests need no browser and no server.
pub(crate) trait World: Send + 'static {
    fn now_ms(&self) -> i64;
    fn open(&self, address: &str) -> Result<(), String>;
    /// Trades the code for the key and keeps it.
    fn link(&self, code: &str, secret: &str) -> Result<(), String>;
    /// About has something new to say.
    fn tell(&self);
    /// The browser has its answer too: the first send may start.
    fn linked(&self);
}

/// The newest attempt. It lives as long as the app and is never stored.
#[derive(Clone, Default)]
pub(crate) struct Handover(Arc<Mutex<Newest>>);

impl Handover {
    fn newest(&self) -> MutexGuard<'_, Newest> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What About says: the stored link, with the attempt over it.
    pub(crate) fn over(&self, stored: LinkInfo) -> LinkInfo {
        match &self.newest().standing {
            None => stored,
            Some(Standing::Asking { address }) => LinkInfo { state: LinkState::Asking, address: Some(address.clone()), ..stored },
            Some(Standing::Linking) => LinkInfo { state: LinkState::Linking, ..stored },
            Some(Standing::Over(failed)) => LinkInfo { failed: Some(*failed), ..stored },
        }
    }

    /// Takes the place of the attempt before, unless that one is linking already. `site` ends in a slash.
    pub(crate) fn start(&self, site: &str, world: impl World) {
        let number = {
            let mut newest = self.newest();
            if matches!(newest.standing, Some(Standing::Linking)) {
                return;
            }
            newest.number += 1;
            newest.number
        };
        if let Err(e) = self.listen(number, site, world) {
            applog::error(&format!("link: not listening: {e}"));
            self.step(number, Some(Standing::Over(Failed::Failed)));
        }
    }

    /// An attempt that is linking goes on: the server may have given the key already.
    pub(crate) fn cancel(&self) {
        let mut newest = self.newest();
        if matches!(newest.standing, Some(Standing::Asking { .. })) {
            newest.number += 1;
            newest.standing = None;
        }
    }

    /// False when another attempt or a Cancel came meanwhile: then nothing changes.
    fn step(&self, number: u64, to: Option<Standing>) -> bool {
        let mut newest = self.newest();
        if newest.number != number {
            return false;
        }
        newest.standing = to;
        true
    }

    fn listen(&self, number: u64, site: &str, world: impl World) -> Result<(), String> {
        let secret = words::random()?;
        let proof = words::digest(&secret)?;
        let said = |e: std::io::Error| format!("{:?}", e.kind());
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(said)?;
        listener.set_nonblocking(true).map_err(said)?;
        let port = listener.local_addr().map_err(said)?.port();
        let until = world.now_ms() + WAIT_MS;
        let address = format!("{site}app/?port={port}&proof={proof}&until={until}");
        self.step(number, Some(Standing::Asking { address: address.clone() }));
        let (this, question) = (self.clone(), Question { number, until, secret, proof, site: site.into() });
        let wait = move || {
            if let Err(e) = world.open(&address) {
                applog::warn(&format!("link: the browser did not open ({e})"));
            }
            if let Some((stream, code)) = this.answered(&question, listener, &world) {
                this.trade(&question, stream, &code, &world);
            }
        };
        std::thread::Builder::new().name("link-answer".into()).spawn(wait).map(drop).map_err(said)
    }

    /// The browser that brought the answer, and its code. `None` when the attempt ended without one.
    fn answered(&self, question: &Question, listener: TcpListener, world: &impl World) -> Option<(TcpStream, String)> {
        while self.newest().number == question.number {
            if world.now_ms() >= question.until {
                if self.step(question.number, Some(Standing::Over(Failed::Late))) {
                    applog::info("link: nobody answered");
                    world.tell();
                }
                break;
            }
            // Also any failure to accept: the next look tries again.
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(LOOK_EVERY);
                continue;
            };
            match first_line(&mut stream).as_deref().and_then(|line| code_of(line, &question.proof)) {
                Some(code) => return Some((stream, code)),
                None => answer(stream, "404 Not Found", ""),
            }
        }
        None
    }

    fn trade(&self, question: &Question, stream: TcpStream, code: &str, world: &impl World) {
        if !self.step(question.number, Some(Standing::Linking)) {
            return;
        }
        world.tell();
        let failed = world.link(code, &question.secret).err();
        applog::info(&failed.as_ref().map_or("link: linked".into(), |e| format!("link: not linked ({e})")));
        self.step(question.number, failed.is_some().then_some(Standing::Over(Failed::Failed)));
        world.tell();
        let word = if failed.is_none() { "yes" } else { "no" };
        answer(stream, "302 Found", &format!("Location: {}app/?linked={word}\r\n", question.site));
        if failed.is_none() {
            world.linked();
        }
    }
}

struct Question {
    number: u64,
    until: i64,
    secret: String,
    proof: String,
    site: String,
}

/// `None` when it does not come whole in time.
fn first_line(stream: &mut TcpStream) -> Option<String> {
    // On Windows it takes after the listener, which never blocks.
    stream.set_nonblocking(false).ok()?;
    let end = Instant::now() + LINE_TIME;
    let (mut got, mut part) = (Vec::new(), [0; 1024]);
    while got.len() < LINE_BYTES {
        let left = end.checked_duration_since(Instant::now()).filter(|left| !left.is_zero())?;
        stream.set_read_timeout(Some(left)).ok()?;
        let bytes = stream.read(&mut part).ok().filter(|bytes| *bytes > 0)?;
        got.extend_from_slice(&part[..bytes]);
        if let Some(end) = got.windows(2).position(|two| two == b"\r\n") {
            got.truncate(end);
            return String::from_utf8(got).ok();
        }
    }
    None
}

/// The code of an answer to this attempt's question. Any page can make a browser call here: only one that was given the
/// proof counts.
fn code_of(line: &str, proof: &str) -> Option<String> {
    let query = line.strip_prefix("GET /?")?.split(' ').next()?;
    let value = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)).filter(|value| !value.is_empty());
    value("proof=").filter(|said| *said == proof).and_then(|_| value("code=")).map(str::to_string)
}

/// Best effort: a browser that left gets nothing, and the attempt does not depend on it.
fn answer(mut stream: TcpStream, status: &str, header: &str) {
    let text = format!("HTTP/1.1 {status}\r\n{header}Cache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let _ = stream.write_all(text.as_bytes());
    let _ = stream.shutdown(Shutdown::Write);
    // Closing with something still unread resets the connection, and the browser would lose the answer.
    let _ = stream.set_read_timeout(Some(LOOK_EVERY));
    let end = Instant::now() + LINE_TIME;
    while Instant::now() < end && stream.read(&mut [0; 1024]).is_ok_and(|bytes| bytes > 0) {}
}

pub(crate) fn open_browser(address: &str) -> Result<(), String> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    // SAFETY: both texts end in a zero and outlive the call. COM, which the shell may need, is left at once: a thread
    // that stays in it has to answer window messages.
    let said = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let said = ShellExecuteW(None, w!("open"), &HSTRING::from(address), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        if com.is_ok() {
            CoUninitialize();
        }
        said.0 as usize
    };
    // Up to 32 is an error.
    if said > 32 { Ok(()) } else { Err(format!("code {said}")) }
}

/// 64 hex letters each.
mod words {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCryptHash, BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG};

    use crate::link::hex;

    pub fn random() -> Result<String, String> {
        let mut bytes = [0; 32];
        // SAFETY: the system fills the array it is given.
        unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|e| format!("no random ({:?})", e.code()))?;
        Ok(hex(&bytes))
    }

    /// The SHA-256 of `text`. The server makes the same one to check a code.
    pub fn digest(text: &str) -> Result<String, String> {
        let mut bytes = [0; 32];
        // SAFETY: both slices outlive the call, and 32 bytes are what a SHA-256 has.
        unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, text.as_bytes(), &mut bytes) }.ok().map_err(|e| format!("no digest ({:?})", e.code()))?;
        Ok(hex(&bytes))
    }
}

#[cfg(test)]
#[path = "handover_tests.rs"]
mod tests;
