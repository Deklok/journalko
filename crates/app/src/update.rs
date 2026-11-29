//! Update machine: tracks whether a newer version is known and whether it is being installed.
//! `step` is pure: it returns the next state and the effects the caller must run; there is no IO.
//! `send` below it is the IO half: it runs `step`, shows the state in the tray and runs the effects.
//! A failed check or install is logged and offered again; it never touches the watcher or its status.

use std::sync::{mpsc, Mutex, PoisonError};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

use journal_store::views::words::{word, Word};

use crate::lang::Lang;
use crate::{applog, tray};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    /// A newer version is known and waiting for the user to install it.
    Available { version: String },
    Installing { version: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    CheckAsked,
    Found { version: String },
    NothingFound,
    CheckFailed,
    InstallAsked,
    InstallFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    StartCheck,
    StartInstall,
}

/// Next state and the effects to run. An event that does not fit the state changes nothing, so a
/// repeated click can never start a second check or a second install.
pub fn step(state: State, event: Event) -> (State, Vec<Effect>) {
    match (state, event) {
        (State::Idle, Event::CheckAsked) => (State::Checking, vec![Effect::StartCheck]),
        (State::Checking, Event::Found { version }) => (State::Available { version }, vec![]),
        (State::Checking, Event::NothingFound | Event::CheckFailed) => (State::Idle, vec![]),
        (State::Available { version }, Event::InstallAsked) => {
            (State::Installing { version }, vec![Effect::StartInstall])
        }
        // A failed install leaves the version on offer so the user can try again.
        (State::Installing { version }, Event::InstallFailed) => (State::Available { version }, vec![]),
        (state, _) => (state, vec![]),
    }
}

/// The event a click on the tray item means in this state; `None` when the item is not clickable.
pub fn click(state: &State) -> Option<Event> {
    match state {
        State::Idle => Some(Event::CheckAsked),
        State::Available { .. } => Some(Event::InstallAsked),
        State::Checking | State::Installing { .. } => None,
    }
}

/// The tray item's text and whether it can be clicked.
pub fn item(state: &State, lang: Lang) -> (String, bool) {
    let text = match state {
        State::Idle => word(Word::CheckForUpdates, lang).to_string(),
        State::Checking => word(Word::CheckingForUpdates, lang).to_string(),
        State::Available { version } => format!("{} {version}", word(Word::InstallUpdate, lang)),
        State::Installing { version } => format!("{} {version}...", word(Word::UpdatingTo, lang)),
    };
    (text, click(state).is_some())
}

/// The update state of a copy that can update itself; managed only for such a copy.
#[derive(Default)]
pub struct Updates {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    state: State,
    /// The update the last check found, kept for the install.
    found: Option<Update>,
    /// The before-exit hook removed the tray icon; cleared once the icon is back.
    tray_removed: bool,
}

impl Updates {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn state(&self) -> State {
        self.lock().state.clone()
    }
}

/// Runs `event` through the machine, shows the new state in the tray and starts its effects.
/// Safe from any thread. Does nothing for a copy without `Updates`.
pub fn send(app: &AppHandle, event: Event) {
    let Some(updates) = app.try_state::<Updates>() else { return };
    let (shown, effects) = {
        let mut inner = updates.lock();
        let (next, effects) = step(inner.state.clone(), event);
        inner.state = next;
        (inner.state.clone(), effects)
    };
    tray::set_update(app, shown);
    for effect in effects {
        match effect {
            Effect::StartCheck => start_check(app),
            Effect::StartInstall => start_install(app),
        }
    }
}

/// How long the install waits for the main thread to remove the tray icon before it goes on.
const CLEANUP_WAIT: Duration = Duration::from_secs(2);

/// On Windows the install step ends the process as soon as the installer starts, so the normal
/// exit never runs. The hook does the app's own exit cleanup first (it removes the tray icon), on
/// the main thread where the icon lives, and waits for it a short while.
fn updater(app: &AppHandle) -> tauri_plugin_updater::Result<Updater> {
    let handle = app.clone();
    app.updater_builder()
        .on_before_exit(move || {
            applog::exit();
            let (done, wait) = mpsc::channel();
            let main = handle.clone();
            let queued = handle.run_on_main_thread(move || {
                main.cleanup_before_exit();
                if let Some(updates) = main.try_state::<Updates>() {
                    updates.lock().tray_removed = true;
                }
                let _ = done.send(());
            });
            if queued.is_err() || wait.recv_timeout(CLEANUP_WAIT).is_err() {
                applog::warn("update: the tray icon was not removed before the install");
            }
        })
        .build()
}

fn start_check(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let checked = match updater(&app) {
            Ok(updater) => updater.check().await,
            Err(e) => Err(e),
        };
        let event = match checked {
            Ok(Some(update)) => {
                applog::info(&format!("update: found {}", update.version));
                let version = update.version.clone();
                if let Some(updates) = app.try_state::<Updates>() {
                    updates.lock().found = Some(update);
                }
                Event::Found { version }
            }
            Ok(None) => {
                applog::info("update: nothing newer");
                Event::NothingFound
            }
            Err(e) => {
                applog::warn(&format!("update: check failed: {e}"));
                Event::CheckFailed
            }
        };
        send(&app, event);
    });
}

/// Puts the tray icon back when the exit hook removed it and the installer did not start. The
/// check runs on the main thread, after any queued hook work: the icon is shown when the flag is
/// set or the icon is missing, so a hook that finished late (after its wait timed out) cannot
/// leave the tray empty.
fn restore_tray(app: &AppHandle) {
    let main = app.clone();
    let queued = app.run_on_main_thread(move || {
        let flagged = main.try_state::<Updates>().is_some_and(|updates| std::mem::take(&mut updates.lock().tray_removed));
        if !flagged && main.tray_by_id("main").is_some() {
            return;
        }
        match tray::show(&main) {
            Ok(()) => applog::warn("update: the installer did not start; the tray icon is back"),
            Err(e) => applog::error(&format!("update: the tray icon did not come back: {e}")),
        }
    });
    if queued.is_err() {
        applog::error("update: the tray icon did not come back");
    }
}

fn start_install(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let found = app.try_state::<Updates>().and_then(|updates| updates.lock().found.clone());
        let Some(update) = found else {
            applog::error("update: install failed: no update was found");
            send(&app, Event::InstallFailed);
            return;
        };
        applog::info(&format!("update: installing {}", update.version));
        // On Windows a successful install ends the process here.
        if let Err(e) = update.download_and_install(|_, _| {}, || {}).await {
            applog::error(&format!("update: install failed: {e}"));
            // The exit line was written before the installer was started; the app is still here.
            applog::exit_did_not_happen();
            restore_tray(&app);
            send(&app, Event::InstallFailed);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avail() -> State { State::Available { version: "0.8.1".into() } }
    fn installing() -> State { State::Installing { version: "0.8.1".into() } }

    const SKELETON_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEUyOUY3RTVFRTVFMjhCMDkKUldRSmkrTGxYbjZmNGx1bU5xbWZ6KytsejhTWmt2THU4T3c0WGpNT3RkVXZOZUxhSzhPUDh2KzAK";

    fn configured_pubkey() -> String {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("tauri.conf.json")).unwrap()).unwrap();
        conf["plugins"]["updater"]["pubkey"].as_str().unwrap().to_string()
    }

    fn b64_decode(s: &str) -> String {
        let val = |c: u8| match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("not base64"),
        };
        let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
        for c in s.bytes().filter(|c| *c != b'=') {
            acc = (acc << 6) | val(c) as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn the_updater_key_is_not_the_skeletons() {
        assert_ne!(configured_pubkey(), SKELETON_PUBKEY, "the throwaway key from the release skeleton must never ship");
    }

    #[test]
    fn the_updater_key_is_a_minisign_public_key() {
        let text = b64_decode(&configured_pubkey());
        assert!(text.starts_with("untrusted comment: minisign public key: "), "got: {text}");
    }

    #[test]
    fn a_check_that_finds_a_version_offers_it() {
        let (s, fx) = step(State::Idle, Event::CheckAsked);
        assert_eq!((s.clone(), fx), (State::Checking, vec![Effect::StartCheck]));
        assert_eq!(step(s, Event::Found { version: "0.8.1".into() }), (avail(), vec![]));
    }

    #[test]
    fn a_check_that_finds_nothing_or_fails_goes_back_to_idle() {
        assert_eq!(step(State::Checking, Event::NothingFound), (State::Idle, vec![]));
        assert_eq!(step(State::Checking, Event::CheckFailed), (State::Idle, vec![]));
    }

    #[test]
    fn one_install_starts_however_often_it_is_asked() {
        assert_eq!(step(avail(), Event::InstallAsked), (installing(), vec![Effect::StartInstall]));
        assert_eq!(step(installing(), Event::InstallAsked), (installing(), vec![]));
        assert_eq!(step(installing(), Event::CheckAsked), (installing(), vec![]));
    }

    #[test]
    fn a_failed_install_can_be_tried_again() {
        assert_eq!(step(installing(), Event::InstallFailed), (avail(), vec![]));
    }

    #[test]
    fn an_event_that_does_not_fit_the_state_changes_nothing() {
        for (s, e) in [
            (State::Idle, Event::InstallAsked), (State::Idle, Event::NothingFound), (State::Idle, Event::InstallFailed),
            (State::Checking, Event::CheckAsked), (State::Checking, Event::InstallAsked),
            (avail(), Event::CheckAsked), (avail(), Event::CheckFailed), (avail(), Event::NothingFound),
        ] {
            assert_eq!(step(s.clone(), e), (s, vec![]));
        }
    }

    #[test]
    fn the_shipped_feed_is_the_public_release_address_and_nothing_else() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("tauri.conf.json")).unwrap()).unwrap();
        let up = &conf["plugins"]["updater"];
        assert_eq!(
            up["endpoints"],
            serde_json::json!(["https://github.com/Deklok/journalko/releases/latest/download/latest.json"])
        );
        assert!(up.get("dangerousInsecureTransportProtocol").is_none());
        assert_eq!(up["windows"]["installMode"], "passive");
        assert!(up["pubkey"].as_str().is_some_and(|k| k.len() > 40));
        assert_eq!(conf["bundle"]["createUpdaterArtifacts"], true);
    }

    #[test]
    fn the_test_feed_override_changes_the_feed_and_nothing_else() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let over: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("tauri.test-feed.conf.json")).unwrap()).unwrap();
        assert_eq!(
            over,
            serde_json::json!({"plugins": {"updater": {
                "endpoints": ["http://127.0.0.1:8765/latest.json"],
                "dangerousInsecureTransportProtocol": true
            }}})
        );
    }

    #[test]
    fn the_window_cannot_reach_the_updater() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let caps = std::fs::read_to_string(dir.join("capabilities/default.json")).unwrap();
        assert!(!caps.contains("updater:"));
    }

    #[test]
    fn the_tray_item_follows_the_state() {
        assert_eq!(item(&State::Idle, Lang::En), ("Check for updates".into(), true));
        assert_eq!(item(&State::Checking, Lang::En), ("Checking for updates...".into(), false));
        assert_eq!(item(&avail(), Lang::En), ("Install update 0.8.1".into(), true));
        assert_eq!(item(&installing(), Lang::En), ("Updating to 0.8.1...".into(), false));
        assert_eq!(item(&State::Idle, Lang::Es), ("Buscar actualizaciones".into(), true));
        assert_eq!(item(&State::Checking, Lang::Es), ("Buscando actualizaciones...".into(), false));
        assert_eq!(item(&avail(), Lang::Es), ("Instalar actualización 0.8.1".into(), true));
        assert_eq!(item(&installing(), Lang::Es), ("Actualizando a 0.8.1...".into(), false));
        assert_eq!(click(&State::Idle), Some(Event::CheckAsked));
        assert_eq!(click(&avail()), Some(Event::InstallAsked));
        assert_eq!(click(&State::Checking), None);
        assert_eq!(click(&installing()), None);
    }
}
