use std::{
    ffi::OsString,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::runtime::{Clock, ShiftedClock, SystemClock};

/// When the window was last created, and whether it was the first one this process created.
pub struct OpenTimer(pub Mutex<Option<(Instant, bool)>>);

const LABEL: &str = "main";
/// Logical pixels. Wide enough that History opens with the list beside the set (1,100 px and up).
const DEFAULT_SIZE: (f64, f64) = (1320.0, 820.0);
/// UTC ms. Moves the window's and the watcher's clock for screenshots of a generated journal, so Home's week is full
/// and a live set's finished games are not too old to settle. Read on test runs only: a real install never looks at it.
const SHOT_CLOCK_VAR: &str = "JOURNALKO_SHOT_CLOCK_MS";

/// The shot clock's UTC ms; `None` on a real run (`overridden` false) or without the variable. A value that is not a
/// number is refused.
fn shot_clock_ms(overridden: bool, value: Option<OsString>) -> Result<Option<i64>, String> {
    let Some(value) = value.filter(|_| overridden) else { return Ok(None) };
    value.to_str().and_then(|v| v.trim().parse().ok()).map(Some).ok_or_else(|| format!("{SHOT_CLOCK_VAR} is not a number: {value:?}"))
}

/// How far the watcher's clock is moved from `now_ms`: to the shot clock, or 0.
fn shot_clock_offset(overridden: bool, value: Option<OsString>, now_ms: i64) -> Result<i64, String> {
    Ok(shot_clock_ms(overridden, value)?.map_or(0, |at_ms| at_ms - now_ms))
}

/// The watcher's clock: the system clock, moved to the shot clock on a test run that sets one.
pub fn watcher_clock() -> ShiftedClock {
    let offset_ms = shot_clock_offset(crate::folders::overridden_from_env(), std::env::var_os(SHOT_CLOCK_VAR), SystemClock.now().0)
        // A test run with a broken clock runs on the real clock; the log says why.
        .unwrap_or_else(|e| {
            crate::applog::error(&e);
            0
        });
    ShiftedClock { offset_ms }
}

/// `(focused, focusable, on top)` for a new window. A test run's window (the window gate's) never takes focus, not when it
/// opens and not when the gate presses its buttons (Windows' no-activate style), so the person at the PC keeps their
/// keyboard and mouse; and it stays on top, because WebView2 stops drawing a covered window and the gate captures it.
fn opening(test_run: bool) -> (bool, bool, bool) {
    (!test_run, !test_run, test_run)
}

/// The page script that moves `Date` to the shot clock and lets it run on from there; `None` when there is none.
fn shot_clock_script(overridden: bool, value: Option<OsString>) -> Result<Option<String>, String> {
    let Some(at_ms) = shot_clock_ms(overridden, value)? else { return Ok(None) };
    Ok(Some(format!(
        "(() => {{ const RealDate = Date, offsetMs = {at_ms} - RealDate.now(); \
         class ShotDate extends RealDate {{ constructor(...a) {{ if (a.length) super(...a); else super(RealDate.now() + offsetMs); }} \
         static now() {{ return RealDate.now() + offsetMs; }} }} window.Date = ShotDate; }})();"
    )))
}

/// When the link was last told that the player is back at the window (UTC ms).
static LAST_LOOK: Mutex<Option<i64>> = Mutex::new(None);
/// The link is told at most this often: each time is a question to the site.
const LOOK_EVERY_MS: i64 = 60_000;

/// Whether the link is told now, which is then the last time.
fn may_look(last: &mut Option<i64>, now_ms: i64) -> bool {
    // A clock set back ends the wait.
    let may = last.is_none_or(|at| !(at..at + LOOK_EVERY_MS).contains(&now_ms));
    if may {
        *last = Some(now_ms);
    }
    may
}

/// What was done on the web is asked for when the player is back.
fn looked(app: &AppHandle) {
    if may_look(&mut LAST_LOOK.lock().unwrap_or_else(PoisonError::into_inner), SystemClock.now().0) {
        crate::worker::poke(app, crate::link::Wake::Looked);
        crate::worker::poke(app, crate::past_games::Wake::Looked);
    }
}

pub fn open_or_focus(app: &AppHandle) -> tauri::Result<()> {
    looked(app);
    if let Some(window) = app.get_webview_window(LABEL) {
        window.unminimize()?;
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }

    let started = Instant::now();
    // Before any page script, so the page mounts in the language with no round trip.
    let mut boot = crate::lang::boot_script(crate::lang::current());
    match shot_clock_script(crate::folders::overridden_from_env(), std::env::var_os(SHOT_CLOCK_VAR)) {
        Ok(Some(clock)) => boot.push_str(&clock),
        Ok(None) => {}
        // A test run with a broken clock still opens, on the real clock; the log says why.
        Err(e) => crate::applog::error(&e),
    }
    let (focused, focusable, on_top) = opening(crate::folders::overridden_from_env());
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("JournalKO")
        .focused(focused)
        .focusable(focusable)
        .always_on_top(on_top)
        .inner_size(DEFAULT_SIZE.0, DEFAULT_SIZE.1)
        .initialization_script(boot)
        .on_new_window(|address, _| {
            send_to_browser(address);
            NewWindowResponse::Deny
        })
        .build()?;
    let focused_in = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Focused(true)) {
            looked(&focused_in);
        }
    });

    match app.try_state::<OpenTimer>() {
        Some(timer) => *timer.0.lock().unwrap() = Some((started, false)),
        None => {
            app.manage(OpenTimer(Mutex::new(Some((started, true)))));
        }
    }
    Ok(())
}

/// Whether a link in the window may open in the browser: the brackets, and nothing else.
fn may_leave(address: &Url) -> bool {
    // A `Url` writes itself one way, with the user name before the host.
    address.as_str().starts_with("https://www.start.gg/")
}

fn send_to_browser(address: Url) {
    if !may_leave(&address) {
        return crate::applog::warn("a link to somewhere other than start.gg was not opened");
    }
    // The window waits for the caller.
    std::thread::spawn(move || {
        if let Err(e) = crate::handover::open_browser(address.as_str()) {
            crate::applog::error(&format!("start.gg did not open in the browser: {e}"));
        }
    });
}

pub fn open_logged(app: &AppHandle) {
    if let Err(e) = open_or_focus(app) {
        crate::applog::error(&format!("the window did not open: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_opens_wide_enough_for_the_list_beside_the_set() {
        // ui/src/App.svelte puts the list beside the set from 1,100 px; the window opens with room to spare.
        assert_eq!(DEFAULT_SIZE, (1320.0, 820.0));
        assert!(DEFAULT_SIZE.0 > 1100.0);
    }

    #[test]
    fn one_focus_coming_back_to_the_window_asks_the_site_once_a_minute_at_most() {
        let mut last = None;
        let at = |seconds: i64| 1_800_000_000_000 + seconds * 1000;
        let asks = [0, 20, 59, 61, 100, 121, -5].map(|seconds| may_look(&mut last, at(seconds)));
        assert_eq!(asks, [true, false, false, true, false, true, true]);
    }

    #[test]
    fn wsg_open_only_start_gg_leaves_for_the_browser() {
        let may = |address: &str| may_leave(&Url::parse(address).unwrap());
        assert!(may("https://www.start.gg/tournament/cup-9/event/main/set/1"));
        assert!(may("HTTPS://WWW.START.GG/user/a1b2c3d4"));
        for other in [
            "https://www.start.gg.evil/x",
            "https://www.start.gg@evil.example/x",
            "https://who@www.start.gg/x",
            "https://www.start.gg:8443/x",
            "https://evil.example/https://www.start.gg/",
            "https://start.gg/x",
            "http://www.start.gg/x",
            "file:///www.start.gg/x",
            "javascript:alert(1)",
        ] {
            assert!(!may(other), "{other}");
        }
    }

    /// SHOT-clock: only a test run moves the window's clock, and only to a number.
    #[test]
    fn shot_clock_only_a_test_run_moves_the_window_clock() {
        let at = Some(OsString::from("1796000000000"));
        assert_eq!(shot_clock_script(false, at.clone()), Ok(None), "a real run never moves the clock");
        assert_eq!(shot_clock_script(true, None), Ok(None));
        let script = shot_clock_script(true, at).unwrap().unwrap();
        assert!(script.contains("offsetMs = 1796000000000 - RealDate.now()"), "{script}");
        assert!(script.contains("window.Date = ShotDate"), "{script}");
        assert!(shot_clock_script(true, Some(OsString::from("sunday"))).is_err());
    }

    /// GATE-quiet: a real install's window takes focus and sits among the others; only a test run's opens unfocused, on top.
    #[test]
    fn gate_quiet_only_a_test_run_window_opens_without_focus() {
        assert_eq!(opening(false), (true, true, false), "a real install opens focused, not on top");
        assert_eq!(opening(true), (false, false, true), "a test run opens unfocused, never focusable, on top");
    }

    /// SHOT-clock: only a test run moves the watcher's clock, to the shot clock.
    #[test]
    fn shot_clock_only_a_test_run_moves_the_watcher_clock() {
        let at = Some(OsString::from("1796000000000"));
        assert_eq!(shot_clock_offset(false, at.clone(), 1_796_100_000_000), Ok(0), "a real run never moves the clock");
        assert_eq!(shot_clock_offset(true, None, 1_796_100_000_000), Ok(0));
        assert_eq!(shot_clock_offset(true, at, 1_796_100_000_000), Ok(-100_000_000), "the watcher runs at the shot clock");
        assert!(shot_clock_offset(true, Some(OsString::from("sunday")), 0).is_err());
    }
}
