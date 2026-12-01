//! Update machine: tracks whether a newer version is known and whether it is being installed.
//! `step` is pure: it returns the next state and the effects the caller must run; there is no IO.
//! `send` below it is the IO half: it runs `step`, shows the state in the tray and runs the effects.
//! A failed check or install is logged and offered again; it never touches the watcher or its status.

use std::sync::{mpsc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

use journal_store::paths::DataDir;
use journal_store::views::words::{word, Word};

use crate::lang::Lang;
use crate::{applog, settings, tray, window};

/// `state.db` setting: `"1"` turns the automatic checks off; anything else, or none, leaves them on.
pub const CHECK_OFF_KEY: &str = "update_check_off";
/// `state.db` setting: `"1"` from the moment an install the window started hands over to the
/// installer, so the copy it starts opens the window. Cleared at every start.
const REOPEN_KEY: &str = "open_window_after_update";
/// How often the checker wakes to see whether the daily check is due.
const CHECKER_WAKE: Duration = Duration::from_secs(60 * 60);

/// What's new in a version, one line per language, as the feed gives it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notes {
    pub en: Option<String>,
    pub es: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    /// A newer version is known and waiting for the user to install it. `refreshing`: a check is
    /// out to see whether a still newer one replaced it; the offer stays on screen meanwhile.
    Available { version: String, notes: Notes, refreshing: bool },
    Installing { version: String, notes: Notes },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    CheckAsked,
    Found { version: String, notes: Notes },
    NothingFound,
    CheckFailed,
    InstallAsked,
    InstallFailed,
}

/// A found version is not a result: it is the `Available` state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LastResult {
    #[default]
    None,
    Newest,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    StartCheck,
    StartInstall,
}

/// Next state and the effects to run. An event that does not fit the state changes nothing, so a
/// repeated click can never start a second check or a second install, and one check is out at a time.
pub fn step(state: State, event: Event) -> (State, Vec<Effect>) {
    match (state, event) {
        (State::Idle, Event::CheckAsked) => (State::Checking, vec![Effect::StartCheck]),
        (State::Checking | State::Available { .. }, Event::Found { version, notes }) => {
            (State::Available { version, notes, refreshing: false }, vec![])
        }
        (State::Checking, Event::NothingFound | Event::CheckFailed) => (State::Idle, vec![]),
        // A refresh keeps the offer on screen; its answer moves it, takes it away or leaves it.
        (State::Available { version, notes, refreshing: false }, Event::CheckAsked) => {
            (State::Available { version, notes, refreshing: true }, vec![Effect::StartCheck])
        }
        (State::Available { .. }, Event::NothingFound) => (State::Idle, vec![]),
        (State::Available { version, notes, .. }, Event::CheckFailed) => {
            (State::Available { version, notes, refreshing: false }, vec![])
        }
        (State::Available { version, notes, .. }, Event::InstallAsked) => {
            (State::Installing { version, notes }, vec![Effect::StartInstall])
        }
        // A failed install asks again at once: the feed may hold a newer version by now.
        (State::Installing { .. }, Event::InstallFailed) => (State::Checking, vec![Effect::StartCheck]),
        (state, _) => (state, vec![]),
    }
}

/// A check that starts clears the result; only an answer to a check that is out sets it.
pub fn advance(state: State, last: LastResult, event: Event) -> (State, LastResult, Vec<Effect>) {
    let checking = matches!(state, State::Checking | State::Available { refreshing: true, .. });
    let last = match &event {
        Event::NothingFound if checking => LastResult::Newest,
        Event::CheckFailed if checking => LastResult::Failed,
        Event::Found { .. } if checking => LastResult::None,
        _ => last,
    };
    let (next, effects) = step(state, event);
    let last = if effects.contains(&Effect::StartCheck) { LastResult::None } else { last };
    (next, last, effects)
}

pub fn window_check(can_update: bool) -> Result<Event, String> {
    if can_update {
        Ok(Event::CheckAsked)
    } else {
        Err("this copy does not update itself".to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AboutInfo {
    pub version: String,
    pub can_update: bool,
    /// Includes a refresh while an offer waits.
    pub checking: bool,
    pub last_result: LastResult,
    pub found: Option<String>,
}

/// `updates`: `None` for a copy that does not update itself.
pub fn about_view(version: &str, updates: Option<(&State, LastResult)>) -> AboutInfo {
    let Some((state, last_result)) = updates else {
        return AboutInfo { version: version.into(), can_update: false, checking: false, last_result: LastResult::None, found: None };
    };
    let (checking, found) = match state {
        State::Idle => (false, None),
        State::Checking => (true, None),
        State::Available { version, refreshing, .. } => (*refreshing, Some(version.clone())),
        State::Installing { version, .. } => (false, Some(version.clone())),
    };
    AboutInfo { version: version.into(), can_update: true, checking, last_result, found }
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// True when a day has passed since `then`. A clock set back before `then` counts as a day passed,
/// so it can never hold a check or an offer back for good.
fn a_day_since(then: SystemTime, now: SystemTime) -> bool {
    now.duration_since(then).map_or(true, |gap| gap >= DAY)
}

/// A daily check is due: the switch is on and no check was answered (found or nothing) in the last
/// day. A failed check is not an answer, so it is tried again at the next wake.
pub fn due(now: SystemTime, last_answered: Option<SystemTime>, on: bool) -> bool {
    on && last_answered.is_none_or(|then| a_day_since(then, now))
}

/// A check answered: it found a version or found nothing. A failed check did not.
fn answered(event: &Event) -> bool {
    matches!(event, Event::Found { .. } | Event::NothingFound)
}

/// The window shows the offer unless its × was clicked less than a day ago.
pub fn offer_shown(dismissed_at: Option<SystemTime>, now: SystemTime) -> bool {
    dismissed_at.is_none_or(|then| a_day_since(then, now))
}

/// The notes line in `lang`: Spanish falls back to English; none when the feed has neither.
pub fn pick_notes(notes: &Notes, lang: Lang) -> Option<&str> {
    match lang {
        Lang::Es => notes.es.as_deref().or(notes.en.as_deref()),
        Lang::En => notes.en.as_deref(),
    }
}

/// The offer as the window's strip shows it, its notes in the app's language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOffer {
    pub version: String,
    pub notes: Option<String>,
    pub installing: bool,
}

/// The window's offer: a version on offer or being installed, unless a game is active or the × hid
/// it less than a day ago.
pub fn offer_view(state: &State, dismissed_at: Option<SystemTime>, now: SystemTime, game_active: bool, lang: Lang) -> Option<UpdateOffer> {
    if game_active || !offer_shown(dismissed_at, now) {
        return None;
    }
    let (version, notes, installing) = match state {
        State::Available { version, notes, .. } => (version, notes, false),
        State::Installing { version, notes } => (version, notes, true),
        State::Idle | State::Checking => return None,
    };
    Some(UpdateOffer { version: version.clone(), notes: pick_notes(notes, lang).map(String::from), installing })
}

/// The notes of a found update: the feed's `notes` (the updater's `body`) and its `notes_es`.
/// An empty line counts as none.
pub fn notes_of(body: Option<&str>, raw: &serde_json::Value) -> Notes {
    let line = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    Notes { en: line(body), es: line(raw.get("notes_es").and_then(serde_json::Value::as_str)) }
}

/// The event a click on the tray item means in this state; `None` when the item is not clickable.
pub fn click(state: &State) -> Option<Event> {
    match state {
        State::Idle => Some(Event::CheckAsked),
        State::Available { .. } => Some(Event::InstallAsked),
        State::Checking | State::Installing { .. } => None,
    }
}

/// The daily switch as stored: off only for `"1"`. One that cannot be read counts as on (the
/// caller logs it): a missed check costs more than an extra one.
pub fn checks_on(stored: &Result<Option<String>, String>) -> bool {
    match stored {
        Ok(value) => value.as_deref() != Some("1"),
        Err(_) => true,
    }
}

fn switch_value(on: bool) -> &'static str {
    if on { "0" } else { "1" }
}

pub fn at_start(checks_on: bool) -> Option<Event> {
    checks_on.then_some(Event::CheckAsked)
}

/// Stores the reopen flag for an install the window started; one from the tray stores nothing.
fn mark_reopen(data: &DataDir, from_window: bool) -> Result<(), String> {
    if !from_window {
        return Ok(());
    }
    settings::write(data, REOPEN_KEY, "1")
}

/// True when the install that ended the last run was started from the window, so this start opens
/// it. Clears the flag, so it is used once; an unreadable flag counts as not set (logged).
pub fn take_reopen(data: &DataDir) -> bool {
    match settings::read(data, REOPEN_KEY) {
        Ok(Some(value)) if value == "1" => {
            if let Err(e) = settings::write(data, REOPEN_KEY, "0") {
                applog::warn(&format!("update: {REOPEN_KEY} cannot be cleared ({e})"));
            }
            true
        }
        Ok(_) => false,
        Err(e) => {
            applog::warn(&format!("update: {REOPEN_KEY} cannot be read ({e})"));
            false
        }
    }
}

pub fn item(state: &State, lang: Lang) -> (String, bool) {
    let text = match state {
        State::Idle => word(Word::CheckForUpdates, lang).to_string(),
        State::Checking => word(Word::CheckingForUpdates, lang).to_string(),
        State::Available { version, .. } => format!("{} {version}", word(Word::InstallUpdate, lang)),
        State::Installing { version, .. } => format!("{} {version}...", word(Word::UpdatingTo, lang)),
    };
    (text, click(state).is_some())
}

/// The update state of a copy that can update itself; managed only for such a copy.
pub struct Updates {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    state: State,
    last_result: LastResult,
    found: Option<Update>,
    /// The before-exit hook removed the tray icon; cleared once the icon is back.
    tray_removed: bool,
    /// When a check last answered (found or nothing); a failed one leaves it.
    last_answered: Option<SystemTime>,
    /// The daily switch. Kept here, so a switch that could not be stored still holds for this run.
    checks_on: bool,
    /// The running install was asked from the window, so the window comes back after it.
    from_window: bool,
    dismissed_at: Option<SystemTime>,
}

impl Updates {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn new(checks_on: bool) -> Updates {
        Updates { inner: Mutex::new(Inner { checks_on, ..Inner::default() }) }
    }

    pub fn state(&self) -> State {
        self.lock().state.clone()
    }

    pub fn about(&self) -> AboutInfo {
        let inner = self.lock();
        about_view(env!("CARGO_PKG_VERSION"), Some((&inner.state, inner.last_result)))
    }

    pub fn offer(&self, game_active: bool, lang: Lang) -> Option<UpdateOffer> {
        let inner = self.lock();
        offer_view(&inner.state, inner.dismissed_at, SystemTime::now(), game_active, lang)
    }

    /// The window's ×: the offer stays away for a day from now.
    pub fn dismiss(&self) {
        self.lock().dismissed_at = Some(SystemTime::now());
    }

    fn due_at(&self, now: SystemTime) -> bool {
        let inner = self.lock();
        due(now, inner.last_answered, inner.checks_on)
    }
}

/// Runs `event` through the machine, shows the new state in the tray and starts its effects.
/// Safe from any thread. Does nothing for a copy without `Updates`.
pub fn send(app: &AppHandle, event: Event) {
    apply(app, event, false);
}

/// The window's `Install and restart`: an install it starts brings the window back after it.
pub fn install_from_window(app: &AppHandle) {
    apply(app, Event::InstallAsked, true);
}

/// `from_window` is kept only when this event starts the install, so a click while one runs
/// cannot change who asked for it.
fn apply(app: &AppHandle, event: Event, from_window: bool) {
    let Some(updates) = app.try_state::<Updates>() else { return };
    let (shown, changed, effects) = {
        let mut inner = updates.lock();
        if answered(&event) {
            inner.last_answered = Some(SystemTime::now());
        }
        let (next, last_result, effects) = advance(inner.state.clone(), inner.last_result, event);
        if effects.contains(&Effect::StartInstall) {
            inner.from_window = from_window;
        }
        let changed = next != inner.state || last_result != inner.last_result;
        inner.state = next;
        inner.last_result = last_result;
        (inner.state.clone(), changed, effects)
    };
    tray::set_update(app, shown);
    // An open window reads its offer again (an ignored event changes nothing, so it says nothing);
    // with none open nothing listens, and that is fine.
    if changed && app.emit("update-changed", ()).is_err() {
        applog::error("update event failed");
    }
    for effect in effects {
        match effect {
            Effect::StartCheck => start_check(app),
            Effect::StartInstall => start_install(app),
        }
    }
}

/// Starts the thread that asks for the daily check: it wakes every hour and sends `CheckAsked` when
/// the check is due. It holds no lock while it sleeps or checks, and exit does not wait for it.
pub fn spawn_checker(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("update-check".into()).spawn(move || loop {
        std::thread::sleep(CHECKER_WAKE);
        let Some(updates) = app.try_state::<Updates>() else { return };
        if updates.due_at(SystemTime::now()) {
            send(&app, Event::CheckAsked);
        }
    });
    if spawned.is_err() {
        applog::error("the update checker did not start");
    }
}

/// The tray switch was flipped to `on`: it holds at once, and is stored off the main thread. A store
/// that fails keeps the choice for this run.
pub fn switch_checks(app: &AppHandle, on: bool) {
    let Some(updates) = app.try_state::<Updates>() else { return };
    updates.lock().checks_on = on;
    applog::info(&format!("update: daily checks {}", if on { "on" } else { "off" }));
    let Some(data) = app.try_state::<DataDir>().map(|data| data.inner().clone()) else { return };
    let spawned = std::thread::Builder::new().name("update-switch".into()).spawn(move || {
        if let Err(e) = settings::write(&data, CHECK_OFF_KEY, switch_value(on)) {
            applog::warn(&format!("update: the daily switch was not stored ({e}); kept for this run"));
        }
    });
    if spawned.is_err() {
        applog::error("the update switch thread did not start");
    }
}

/// How long the install waits for the main thread to remove the tray icon before it goes on.
const CLEANUP_WAIT: Duration = Duration::from_secs(2);

/// How long one updater request (the check or the download) may take: a hung download ends as a
/// failed install instead of leaving the machine in `Installing`. The installer is a few MB.
const UPDATE_TIMEOUT: Duration = Duration::from_secs(300);

/// On Windows the install step ends the process as soon as the installer starts, so the normal
/// exit never runs. The hook does the app's own exit cleanup first (it removes the tray icon), on
/// the main thread where the icon lives, and waits for it a short while.
fn updater(app: &AppHandle) -> tauri_plugin_updater::Result<Updater> {
    let handle = app.clone();
    app.updater_builder()
        .timeout(UPDATE_TIMEOUT)
        .on_before_exit(move || {
            // Here the download is verified and the installer is about to start.
            if let (Some(updates), Some(data)) = (handle.try_state::<Updates>(), handle.try_state::<DataDir>()) {
                let from_window = updates.lock().from_window;
                if let Err(e) = mark_reopen(&data, from_window) {
                    applog::warn(&format!("update: the window will not come back ({e})"));
                }
            }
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
                let (version, notes) = (update.version.clone(), notes_of(update.body.as_deref(), &update.raw_json));
                if let Some(updates) = app.try_state::<Updates>() {
                    updates.lock().found = Some(update);
                }
                Event::Found { version, notes }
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

/// The before-exit hook stores the reopen flag, and the app's exit cleanup hides the window, before
/// the installer is started. When it then does not start (declined, blocked), an install the window
/// asked for clears the flag and brings the window back now, so the re-offer has somewhere to show.
fn reopen_after_failed_install(app: &AppHandle) {
    let Some(data) = app.try_state::<DataDir>() else { return };
    if !take_reopen(&data) {
        return;
    }
    let main = app.clone();
    if app.run_on_main_thread(move || window::open_logged(&main)).is_err() {
        applog::error("update: the window did not come back after the failed install");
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
            reopen_after_failed_install(&app);
            send(&app, Event::InstallFailed);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> Notes { Notes { en: Some("Fixes".into()), es: Some("Arreglos".into()) } }
    fn offer(version: &str, refreshing: bool) -> State { State::Available { version: version.into(), notes: notes(), refreshing } }
    fn avail() -> State { offer("0.8.1", false) }
    fn installing() -> State { State::Installing { version: "0.8.1".into(), notes: notes() } }
    fn found(version: &str) -> Event { Event::Found { version: version.into(), notes: notes() } }
    fn at(secs: u64) -> SystemTime { SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + secs) }
    const H: u64 = 60 * 60;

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
        assert_eq!(step(s, found("0.8.1")), (avail(), vec![]));
    }

    #[test]
    fn a_check_that_finds_nothing_or_fails_goes_back_to_idle() {
        assert_eq!(step(State::Checking, Event::NothingFound), (State::Idle, vec![]));
        assert_eq!(step(State::Checking, Event::CheckFailed), (State::Idle, vec![]));
    }

    #[test]
    fn about_check_a_check_remembers_its_answer_until_the_next_starts() {
        let (s, last, _) = advance(State::Checking, LastResult::None, Event::NothingFound);
        assert_eq!((s.clone(), last), (State::Idle, LastResult::Newest), "NothingFound must leave Newest");
        assert_eq!(advance(s, last, Event::CheckAsked), (State::Checking, LastResult::None, vec![Effect::StartCheck]));
        assert_eq!(advance(State::Checking, LastResult::None, Event::CheckFailed).1, LastResult::Failed, "CheckFailed must leave Failed");
        assert_eq!(advance(State::Checking, LastResult::Failed, found("0.9.9")).1, LastResult::None);
        // A refresh that fails keeps the offer and says it failed; one that finds nothing says newest.
        assert_eq!(advance(offer("0.9.9", true), LastResult::None, Event::CheckFailed), (offer("0.9.9", false), LastResult::Failed, vec![]));
        assert_eq!(advance(offer("0.9.9", true), LastResult::None, Event::NothingFound).1, LastResult::Newest);
        // A failed install checks again: the old answer goes.
        assert_eq!(advance(installing(), LastResult::Newest, Event::InstallFailed).1, LastResult::None);
        // An answer that does not fit the state changes nothing.
        assert_eq!(advance(State::Idle, LastResult::Failed, Event::NothingFound).1, LastResult::Failed);
        assert_eq!(advance(State::Idle, LastResult::Newest, found("0.9.9")).1, LastResult::Newest, "a Found with no check out must not clear the result");
    }

    #[test]
    fn about_check_the_window_asks_only_on_a_copy_that_can_update() {
        assert_eq!(window_check(true), Ok(Event::CheckAsked));
        assert!(window_check(false).is_err(), "a copy that can't update must refuse the window's check");
    }

    #[test]
    fn about_check_the_panel_shows_version_checking_and_the_answer() {
        let none = about_view("1.0.0", None);
        assert_eq!(none, AboutInfo { version: "1.0.0".into(), can_update: false, checking: false, last_result: LastResult::None, found: None });
        assert!(about_view("1.0.0", Some((&State::Checking, LastResult::None))).checking);
        assert!(about_view("1.0.0", Some((&offer("1.0.1", true), LastResult::None))).checking, "a refresh is a check");
        let found = about_view("1.0.0", Some((&offer("1.0.1", false), LastResult::None)));
        assert_eq!((found.checking, found.found.as_deref()), (false, Some("1.0.1")));
        let newest = about_view("1.0.0", Some((&State::Idle, LastResult::Newest)));
        let json = serde_json::to_value(newest).unwrap();
        assert_eq!(json, serde_json::json!({"version": "1.0.0", "canUpdate": true, "checking": false, "lastResult": "newest", "found": null}));
    }

    #[test]
    fn upd_install_one_install_starts_however_often_it_is_asked() {
        assert_eq!(step(avail(), Event::InstallAsked), (installing(), vec![Effect::StartInstall]));
        assert_eq!(step(installing(), Event::InstallAsked), (installing(), vec![]));
        assert_eq!(step(installing(), Event::CheckAsked), (installing(), vec![]));
    }

    #[test]
    fn upd_install_a_failed_install_checks_again_at_once() {
        assert_eq!(step(installing(), Event::InstallFailed), (State::Checking, vec![Effect::StartCheck]));
        // A refreshing offer still installs, and the refresh's late answer cannot undo the install.
        assert_eq!(step(offer("0.8.1", true), Event::InstallAsked), (installing(), vec![Effect::StartInstall]));
        assert_eq!(step(installing(), found("0.8.2")), (installing(), vec![]));
    }

    #[test]
    fn upd_refresh_a_due_check_while_an_offer_waits_keeps_it_on_screen() {
        assert_eq!(step(offer("0.9.9", false), Event::CheckAsked), (offer("0.9.9", true), vec![Effect::StartCheck]));
        assert_eq!(step(offer("0.9.9", true), found("0.9.10")), (offer("0.9.10", false), vec![]));
        assert_eq!(step(offer("0.9.9", true), Event::NothingFound), (State::Idle, vec![]));
        assert_eq!(step(offer("0.9.9", true), Event::CheckFailed), (offer("0.9.9", false), vec![]));
        // One check out at a time.
        assert_eq!(step(offer("0.9.9", true), Event::CheckAsked), (offer("0.9.9", true), vec![]));
    }

    #[test]
    fn upd_daily_a_check_is_due_once_a_day_after_an_answer() {
        assert!(due(at(0), None, true), "none answered yet counts as due");
        assert!(!due(at(0), None, false), "the switch off means never");
        assert!(!due(at(23 * H), Some(at(0)), true));
        assert!(due(at(24 * H), Some(at(0)), true));
        assert!(!due(at(48 * H), Some(at(0)), false));
        assert!(due(at(0), Some(at(H)), true), "a clock set back cannot hold the check back");
    }

    #[test]
    fn upd_daily_a_failed_check_does_not_move_the_clock() {
        assert!(!answered(&Event::CheckFailed), "a failed check must not move the clock");
        assert!(answered(&found("0.9.9")));
        assert!(answered(&Event::NothingFound));
        assert!(!answered(&Event::CheckAsked));
    }

    #[test]
    fn upd_off_the_switch_is_off_only_for_1() {
        assert!(!checks_on(&Ok(Some("1".into()))));
        assert!(checks_on(&Ok(Some("0".into()))), "a stored 0 is the switch ticked");
        assert!(checks_on(&Ok(None)), "missing means on");
        assert!(checks_on(&Ok(Some("yes".into()))), "anything else means on");
        assert!(checks_on(&Err("locked".into())), "an unreadable state.db means on");
        assert_eq!((switch_value(true), switch_value(false)), ("0", "1"));
    }

    #[test]
    fn upd_off_no_start_check_with_the_switch_off_and_the_tray_still_asks() {
        assert_eq!(at_start(true), Some(Event::CheckAsked));
        assert_eq!(at_start(false), None, "the switch off means no check at start");
        assert!(!due(at(48 * H), None, false), "nor a daily one");
        // The tray's manual check does not read the switch.
        assert_eq!(click(&State::Idle), Some(Event::CheckAsked));
        assert!(!Updates::new(false).due_at(at(0)), "a copy started with the switch off is never due");
    }

    #[test]
    fn upd_reopen_only_a_window_install_writes_the_flag() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path().join("data"));
        mark_reopen(&data, false).unwrap();
        assert_eq!(settings::read(&data, REOPEN_KEY).unwrap(), None, "a tray install leaves no flag");
        mark_reopen(&data, true).unwrap();
        assert_eq!(settings::read(&data, REOPEN_KEY).unwrap().as_deref(), Some("1"));
    }

    #[test]
    fn upd_reopen_every_start_clears_the_flag() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path().join("data"));
        assert!(!take_reopen(&data), "no state.db, no reopen");
        mark_reopen(&data, true).unwrap();
        assert!(take_reopen(&data));
        assert!(!take_reopen(&data), "the flag is used once");
        assert_eq!(settings::read(&data, REOPEN_KEY).unwrap().as_deref(), Some("0"));
    }

    #[test]
    fn upd_offer_no_offer_while_a_game_is_active() {
        let waiting = offer("0.9.9", false);
        assert_eq!(offer_view(&waiting, None, at(0), true, Lang::En), None, "no offer while a game is active");
        let shown = UpdateOffer { version: "0.9.9".into(), notes: Some("Fixes".into()), installing: false };
        assert_eq!(offer_view(&waiting, None, at(0), false, Lang::En), Some(shown));
        assert_eq!(offer_view(&waiting, None, at(0), false, Lang::Es).unwrap().notes.as_deref(), Some("Arreglos"));
        assert!(offer_view(&offer("0.9.9", true), None, at(0), false, Lang::En).is_some(), "a refresh keeps it on screen");
        assert!(offer_view(&installing(), None, at(0), false, Lang::En).unwrap().installing);
        assert_eq!(offer_view(&State::Idle, None, at(0), false, Lang::En), None);
        assert_eq!(offer_view(&State::Checking, None, at(0), false, Lang::En), None);
        assert_eq!(offer_view(&waiting, Some(at(0)), at(H), false, Lang::En), None, "hidden for a day after its x");
        let json = serde_json::to_value(offer_view(&waiting, None, at(0), false, Lang::En)).unwrap();
        assert_eq!(json, serde_json::json!({"version": "0.9.9", "notes": "Fixes", "installing": false}));
    }

    #[test]
    fn upd_dismiss_the_offer_hides_for_a_day_from_the_click() {
        assert!(offer_shown(None, at(0)));
        assert!(!offer_shown(Some(at(0)), at(0)));
        assert!(!offer_shown(Some(at(0)), at(24 * H - 1)));
        assert!(offer_shown(Some(at(0)), at(24 * H)));
    }

    #[test]
    fn upd_notes_spanish_picks_notes_es_else_notes_else_none() {
        let both = notes();
        let en_only = Notes { en: Some("Fixes".into()), es: None };
        assert_eq!(pick_notes(&both, Lang::Es), Some("Arreglos"));
        assert_eq!(pick_notes(&both, Lang::En), Some("Fixes"));
        assert_eq!(pick_notes(&en_only, Lang::Es), Some("Fixes"));
        assert_eq!(pick_notes(&Notes::default(), Lang::Es), None);
        assert_eq!(pick_notes(&Notes::default(), Lang::En), None);
    }

    #[test]
    fn upd_notes_come_from_the_body_and_notes_es() {
        let raw = serde_json::json!({"version": "0.9.9", "notes": "Fixes", "notes_es": "Arreglos"});
        assert_eq!(notes_of(Some("Fixes"), &raw), notes());
        assert_eq!(notes_of(None, &serde_json::json!({})), Notes::default());
        assert_eq!(notes_of(Some("  "), &serde_json::json!({"notes_es": ""})), Notes::default());
        assert_eq!(notes_of(Some("Fixes"), &serde_json::json!({"notes_es": 3})), Notes { en: Some("Fixes".into()), es: None });
    }

    #[test]
    fn an_event_that_does_not_fit_the_state_changes_nothing() {
        for (s, e) in [
            (State::Idle, Event::InstallAsked), (State::Idle, Event::NothingFound), (State::Idle, Event::InstallFailed),
            (State::Checking, Event::CheckAsked), (State::Checking, Event::InstallAsked),
            (avail(), Event::InstallFailed), (installing(), Event::NothingFound), (installing(), Event::CheckFailed),
        ] {
            assert_eq!(step(s.clone(), e), (s, vec![]));
        }
    }

    /// REL-config: the shipped config asks only https://journalko.pages.dev/latest.json.
    #[test]
    fn rel_config_the_shipped_config_asks_only_the_site() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("tauri.conf.json")).unwrap()).unwrap();
        let up = &conf["plugins"]["updater"];
        assert_eq!(
            up["endpoints"],
            serde_json::json!(["https://journalko.pages.dev/latest.json"]),
            "one update address, the site's"
        );
        assert!(up.get("dangerousInsecureTransportProtocol").is_none());
        assert_eq!(up["windows"]["installMode"], "passive");
        assert!(up["pubkey"].as_str().is_some_and(|k| k.len() > 40));
        assert_eq!(conf["bundle"]["createUpdaterArtifacts"], true);
    }

    #[test]
    fn upd_signed_the_shipped_updater_requires_a_signed_version() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("tauri.conf.json")).unwrap()).unwrap();
        assert_eq!(conf["plugins"]["updater"]["requireSignedVersion"], true, "a feed must not pair a new number with an old installer");
    }

    /// The plugin keeps the builder's timeout private, so this reads the builder chain itself.
    #[test]
    fn upd_timeout_the_updater_is_built_with_the_five_minute_timeout() {
        assert_eq!(UPDATE_TIMEOUT, Duration::from_secs(300));
        let src = include_str!("update.rs");
        let start = src.find("fn updater(app: &AppHandle)").unwrap();
        let chain = &src[start..start + src[start..].find(".build()").unwrap()];
        assert!(chain.lines().any(|l| l.trim() == ".timeout(UPDATE_TIMEOUT)"), "the updater must be built with UPDATE_TIMEOUT");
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
