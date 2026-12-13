//! Report a bug: the bundle a report carries and the one address it may go to.
//!
//! The bundle holds the message, the app and Windows versions, the diagnostic report and the app's
//! own log, scrubbed of user folders and web addresses. It never holds the journal, `state.db`,
//! `raw/` or any player name.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use journal_sources::feedback::SendError;
use journal_store::paths::DataDir;
use serde::Serialize;
use serde_json::{json, Value};

use crate::report::report_text;

/// The feedback server. Only a placed copy sends here.
pub(crate) const FEEDBACK_URL: &str = "https://journalko-feedback.deklok.workers.dev/";
/// Points a debug or test build at a local server. A release build never reads it.
const TEST_URL_VAR: &str = "JOURNALKO_FEEDBACK_URL";
const MESSAGE_MAX_CHARS: usize = 4_000;
/// How much of the rotated log goes along: its newest part.
const OLD_LOG_BYTES: usize = 256 * 1024;

/// Set by the tray's Report a bug; taken by the window when it opens the dialog. A flag, not only
/// an event, so a window the click itself creates still opens on the dialog.
static REQUESTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn mark_requested() {
    REQUESTED.store(true, Ordering::SeqCst);
}

pub(crate) fn take_request() -> bool {
    REQUESTED.swap(false, Ordering::SeqCst)
}

/// Where this copy sends a report, if anywhere.
pub(crate) fn target(placed: bool) -> Option<String> {
    target_of(FEEDBACK_URL, TEST_URL_VAR, placed)
}

/// Where this copy may send what is meant for `url`. A release build never reads the test variable.
pub(crate) fn target_of(url: &str, test_var: &str, placed: bool) -> Option<String> {
    let test_url = if cfg!(debug_assertions) && !placed { std::env::var(test_var).ok() } else { None };
    allowed_target(url, placed, test_url)
}

/// Whether this copy has somewhere to send a report: what shows Report a bug in the tray and the top bar.
pub(crate) fn can_send(placed: bool) -> bool {
    target(placed).is_some()
}

/// The real address for a placed copy; else, in a debug or test build only, the test address; else
/// nowhere.
pub(crate) fn allowed_target(url: &str, placed: bool, test_url: Option<String>) -> Option<String> {
    if placed {
        return Some(url.to_string());
    }
    if cfg!(debug_assertions) {
        test_url
    } else {
        None
    }
}

/// Why a report did not go out, as a kind the window words; `detail` carries the server's code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedbackError {
    pub kind: FeedbackKind,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FeedbackKind {
    NoConnection,
    Timeout,
    TooMany,
    Server,
    Empty,
    TooLong,
    NoTarget,
}

impl FeedbackError {
    pub fn of(kind: FeedbackKind) -> FeedbackError {
        FeedbackError { kind, detail: None }
    }
}

impl From<SendError> for FeedbackError {
    fn from(e: SendError) -> FeedbackError {
        match e {
            SendError::NoConnection => FeedbackError::of(FeedbackKind::NoConnection),
            SendError::Timeout => FeedbackError::of(FeedbackKind::Timeout),
            SendError::TooMany => FeedbackError::of(FeedbackKind::TooMany),
            SendError::Server(code) => FeedbackError { kind: FeedbackKind::Server, detail: Some(code.to_string()) },
        }
    }
}

/// The report body. `data` is the tracked data folder, or why this copy is not tracking.
pub(crate) fn bundle(message: &str, data: Result<&DataDir, &str>, windows: &str) -> Result<Value, FeedbackError> {
    let message = message.trim();
    if message.is_empty() {
        return Err(FeedbackError::of(FeedbackKind::Empty));
    }
    if message.chars().count() > MESSAGE_MAX_CHARS {
        return Err(FeedbackError::of(FeedbackKind::TooLong));
    }
    let (report, log, log_old) = match data {
        Ok(data) => {
            let dir = data.diagnostics();
            // app.log first: a rotation between the two reads repeats lines instead of losing them.
            let log = read_lossy(&dir.join("app.log"));
            let log_old = newest_part(&read_lossy(&dir.join("app.log.1")), OLD_LOG_BYTES).to_string();
            (report_text(data, true), log, log_old)
        }
        Err(reason) => (format!("not tracking: {reason}\n"), String::new(), String::new()),
    };
    Ok(json!({
        "v": 1,
        "message": message,
        "app": env!("CARGO_PKG_VERSION"),
        "windows": windows,
        "report": scrub(&report),
        "log": scrub(&log),
        "log_old": scrub(&log_old),
    }))
}

/// A missing or unreadable log is sent as empty: the report still goes out without it.
fn read_lossy(path: &Path) -> String {
    std::fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
}

fn newest_part(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let tail = &text[start..];
    tail.find('\n').map_or(tail, |i| &tail[i + 1..])
}

/// Replaces the user name in `<drive>:\Users\<name>` (either slash, any case) with `<user>` and
/// every `http://` or `https://` address with `<url>`. A user name may hold spaces, so it runs to
/// the next slash, double quote or line end.
pub(crate) fn scrub(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((at, mark)) = next_mark(rest) {
        out.push_str(&rest[..at]);
        let from = &rest[at..];
        let end = match mark {
            Mark::Url => {
                out.push_str("<url>");
                from.find(char::is_whitespace).unwrap_or(from.len())
            }
            Mark::UserDir { name_at } => {
                out.push_str(&from[..name_at]);
                let name = &from[name_at..];
                let name_len = if name.starts_with(char::is_whitespace) {
                    0
                } else {
                    // Not `'`: a Windows user name may hold one (O'Brien).
                    name.find(['\\', '/', '"', '\n', '\r']).unwrap_or(name.len())
                };
                if name_len > 0 {
                    out.push_str("<user>");
                }
                name_at + name_len
            }
        };
        rest = &from[end..];
    }
    out.push_str(rest);
    out
}

enum Mark {
    Url,
    /// `name_at`: the offset of the user name from the mark, past `X:\Users\` and any repeated slashes.
    UserDir { name_at: usize },
}

/// The next web address or `<drive>:\Users\` in `text`: its byte offset and kind.
fn next_mark(text: &str) -> Option<(usize, Mark)> {
    let bytes = text.as_bytes();
    let starts = |at: usize, word: &[u8]| bytes.get(at..at + word.len()).is_some_and(|b| b.eq_ignore_ascii_case(word));
    let slashes = |at: usize| bytes[at..].iter().take_while(|b| matches!(b, b'\\' | b'/')).count();
    (0..bytes.len()).find_map(|i| match bytes[i] {
        b'h' | b'H' if starts(i, b"http://") || starts(i, b"https://") => Some((i, Mark::Url)),
        b if b.is_ascii_alphabetic() && bytes.get(i + 1) == Some(&b':') => {
            let users = i + 2 + slashes(i + 2);
            let after = users + 5;
            let ok = users > i + 2 && starts(users, b"users") && after < bytes.len() && slashes(after) > 0;
            ok.then(|| (i, Mark::UserDir { name_at: after + slashes(after) - i }))
        }
        _ => None,
    })
}

/// "23H2 (build 22631)" from the registry, or "unknown".
pub(crate) fn windows_version() -> String {
    let key = windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let read = |name: &str| key.as_ref().ok().and_then(|k| k.get_string(name).ok());
    match (read("DisplayVersion"), read("CurrentBuild")) {
        (Some(display), Some(build)) => format!("{display} (build {build})"),
        (None, Some(build)) => format!("build {build}"),
        _ => "unknown".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data folder whose names, journal and log hold a player name, a user folder and an address.
    fn seeded() -> (tempfile::TempDir, DataDir) {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        data.create().unwrap();
        std::fs::write(data.names_dir().join("g1.json"), r#"{"names":["Shadowfang"]}"#).unwrap();
        std::fs::write(data.journal_db(), "players: Shadowfang").unwrap();
        std::fs::write(data.state_db(), "Shadowfang").unwrap();
        let diag = data.diagnostics();
        std::fs::create_dir_all(&diag).unwrap();
        std::fs::write(
            diag.join("app.log"),
            "INFO JournalKO 0.9.2\nWARN open failed: C:\\Users\\testuser\\AppData\\Temp\\x\nINFO update from https://example.com/feed.json?k=1 done\n",
        )
        .unwrap();
        std::fs::write(diag.join("app.log.1"), "INFO older line\n").unwrap();
        (tmp, data)
    }

    #[test]
    fn fb_bundle_holds_the_message_versions_report_and_logs() {
        let (_tmp, data) = seeded();
        let b = bundle("  it crashed  ", Ok(&data), "23H2 (build 22631)").unwrap();
        assert_eq!(b["v"], 1);
        assert_eq!(b["message"], "it crashed");
        assert_eq!(b["app"], env!("CARGO_PKG_VERSION"));
        assert_eq!(b["windows"], "23H2 (build 22631)");
        assert_eq!(b["report"], "journal is being rebuilt\n");
        assert!(b["log"].as_str().unwrap().starts_with("INFO JournalKO 0.9.2\n"));
        assert_eq!(b["log_old"], "INFO older line\n");
    }

    #[test]
    fn fb_bundle_has_no_player_name_in_the_bundle() {
        let (_tmp, data) = seeded();
        let text = bundle("hello", Ok(&data), "unknown").unwrap().to_string();
        assert!(!text.contains("Shadowfang"), "no player name in the bundle: {text}");
    }

    #[test]
    fn fb_bundle_has_no_user_path_or_url() {
        let (_tmp, data) = seeded();
        let text = bundle("hello", Ok(&data), "unknown").unwrap()["log"].as_str().unwrap().to_string();
        assert!(!text.contains("testuser") && !text.contains("example.com"), "no user path or URL: {text}");
        assert!(text.contains(r"C:\Users\<user>\AppData") && text.contains("update from <url> done"), "{text}");
    }

    #[test]
    fn fb_bundle_scrubs_every_spelling_of_a_user_folder() {
        assert_eq!(scrub(r"d:/users/Ana Lu/x"), "d:/users/<user>/x");
        assert_eq!(scrub(r"C:\Users\O'Brien\AppData"), r"C:\Users\<user>\AppData");
        assert_eq!(scrub(r#"path "C:\\Users\\bob\\a""#), r#"path "C:\\Users\\<user>\\a""#);
        assert_eq!(scrub("HTTPS://X.y/z, then C:\\USERS\\eve"), "<url> then C:\\USERS\\<user>");
        assert_eq!(scrub(r"C:\Users\ alone, users\x, C:\Program Files"), r"C:\Users\ alone, users\x, C:\Program Files");
    }

    #[test]
    fn fb_bundle_sends_only_the_newest_256_kib_of_the_old_log() {
        let (_tmp, data) = seeded();
        let old: String = (0..20_000).map(|i| format!("INFO line {i:05}\n")).collect();
        std::fs::write(data.diagnostics().join("app.log.1"), &old).unwrap();
        let b = bundle("hello", Ok(&data), "unknown").unwrap();
        let sent = b["log_old"].as_str().unwrap();
        assert!(sent.len() <= OLD_LOG_BYTES && sent.len() > OLD_LOG_BYTES - 20);
        assert!(sent.starts_with("INFO line ") && sent.ends_with("INFO line 19999\n"));
    }

    #[test]
    fn fb_bundle_without_a_data_folder_says_why_and_sends_no_log() {
        let b = bundle("hello", Err("no Riot Client log folder"), "unknown").unwrap();
        assert_eq!(b["report"], "not tracking: no Riot Client log folder\n");
        assert_eq!((b["log"].as_str(), b["log_old"].as_str()), (Some(""), Some("")));
    }

    #[test]
    fn fb_bundle_message_is_1_to_4000_characters() {
        assert_eq!(bundle("   ", Err("x"), "unknown").unwrap_err(), FeedbackError::of(FeedbackKind::Empty));
        assert!(bundle(&"é".repeat(4_000), Err("x"), "unknown").is_ok());
        assert_eq!(bundle(&"é".repeat(4_001), Err("x"), "unknown").unwrap_err(), FeedbackError::of(FeedbackKind::TooLong));
    }

    #[test]
    fn fb_entry_a_tray_request_reaches_a_window_built_afterwards() {
        mark_requested();
        assert!(take_request(), "a tray request reaches a window built afterwards");
        assert!(!take_request(), "and opens the dialog once");
    }

    #[test]
    fn fb_nosend_only_a_placed_copy_or_a_test_build_has_a_target() {
        let feedback_target = |placed, test_url| allowed_target(FEEDBACK_URL, placed, test_url);
        assert_eq!(feedback_target(true, None).as_deref(), Some(FEEDBACK_URL));
        assert_eq!(feedback_target(true, Some("http://127.0.0.1:1/".into())).as_deref(), Some(FEEDBACK_URL));
        assert!(FEEDBACK_URL.starts_with("https://"));
        assert_eq!(feedback_target(false, None), None, "an unplaced copy has no target");
        assert_eq!(feedback_target(false, Some("http://127.0.0.1:1/".into())).as_deref(), Some("http://127.0.0.1:1/"));
    }

    #[test]
    fn i18n_kinds_report_a_bug_errors_travel_as_kinds() {
        // I18N-kinds: the window words these, so each must arrive as its kind, never as a sentence.
        let json = |e: SendError| serde_json::to_value(FeedbackError::from(e)).unwrap();
        assert_eq!(json(SendError::NoConnection), json!({ "kind": "noConnection", "detail": null }), "Report a bug errors read Spanish");
        assert_eq!(json(SendError::Timeout), json!({ "kind": "timeout", "detail": null }), "Report a bug errors read Spanish");
        assert_eq!(json(SendError::TooMany), json!({ "kind": "tooMany", "detail": null }), "Report a bug errors read Spanish");
        assert_eq!(json(SendError::Server(503)), json!({ "kind": "server", "detail": "503" }), "Report a bug errors read Spanish");
        assert_eq!(serde_json::to_value(FeedbackError::of(FeedbackKind::NoTarget)).unwrap()["kind"], "noTarget");
        assert_eq!(serde_json::to_value(FeedbackError::of(FeedbackKind::TooLong)).unwrap()["kind"], "tooLong");
        assert_eq!(serde_json::to_value(FeedbackError::of(FeedbackKind::Empty)).unwrap()["kind"], "empty");
    }
}
