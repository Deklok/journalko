use std::sync::{Mutex, PoisonError};

use tauri::{
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Wry,
};

use crate::runtime::Status;
use crate::watcher::WatcherHandle;
use crate::{applog, commands, feedback, update, window};

/// The menu items that change after the menu is built.
pub struct TrayItems {
    /// The menu the icon shows; kept so the icon can be created again.
    menu: Menu<Wry>,
    /// Its text follows the watcher's status.
    status: MenuItem<Wry>,
    /// Start with Windows; only for a placed copy. Its check follows the registry.
    startup: Option<CheckMenuItem<Wry>>,
    /// Check for and install updates; only for a copy that can update itself. Its text follows
    /// the update state.
    update: Option<MenuItem<Wry>>,
}

pub fn status_text(status: &Status) -> String {
    match status {
        Status::Watching => "Watching".into(),
        Status::GameRunning => "Game running".into(),
        Status::Fetching => "Fetching results".into(),
        Status::Problem(reason) => format!("Problem: {reason}"),
    }
}

/// The text of the last status set; empty before the first one, which reads as `Watching`.
static LAST_STATUS: Mutex<String> = Mutex::new(String::new());

const OPEN_TEXT: &str = "Open JournalKO";
const FEEDBACK_TEXT: &str = "Report a bug…";

/// Keeps `text` as the last status; true when it differs from the one before.
fn remember(last: &Mutex<String>, text: &str) -> bool {
    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
    if *last == text {
        return false;
    }
    text.clone_into(&mut last);
    true
}

/// What the tray shows now, for the window's top bar.
pub fn last_status() -> String {
    let last = LAST_STATUS.lock().unwrap_or_else(PoisonError::into_inner);
    if last.is_empty() {
        status_text(&Status::Watching)
    } else {
        last.clone()
    }
}

/// Call on the main thread. The window hears of a change of text (`status-changed`), not of
/// every repeat of the same status.
pub fn set_status(app: &AppHandle, status: &Status) {
    let text = status_text(status);
    if remember(&LAST_STATUS, &text) && app.emit("status-changed", ()).is_err() {
        applog::error("status event failed");
    }
    if let Some(items) = app.try_state::<TrayItems>() {
        if items.status.set_text(format!("Status: {text}")).is_err() {
            applog::error("status item update failed");
        }
    }
    if let Some(tray) = app.tray_by_id("main") {
        if tray.set_tooltip(Some(format!("JournalKO: {text}"))).is_err() {
            applog::error("tooltip update failed");
        }
    }
}

/// The menu, top to bottom. The switch is there only for a copy that can start with Windows, the
/// update item only for a copy that can update itself.
fn menu_ids(startup: bool, update: bool, can_feedback: bool) -> Vec<&'static str> {
    let mut ids = vec!["open", "status", "rebuild"];
    if can_feedback {
        ids.push("feedback");
    }
    if startup {
        ids.push("startup");
    }
    if update {
        ids.push("update");
    }
    ids.push("quit");
    ids
}

/// Sets the switch's check. Safe from any thread.
pub fn set_startup(app: &AppHandle, on: bool) {
    let handle = app.clone();
    let done = app.run_on_main_thread(move || {
        if let Some(Some(item)) = handle.try_state::<TrayItems>().map(|items| items.startup.clone()) {
            if item.set_checked(on).is_err() {
                applog::error("startup item update failed");
            }
        }
    });
    if done.is_err() {
        applog::error("startup item update failed");
    }
}

/// Sets the update item's text and whether it can be clicked. Safe from any thread.
pub fn set_update(app: &AppHandle, text: &str, enabled: bool) {
    let handle = app.clone();
    let text = text.to_string();
    let done = app.run_on_main_thread(move || {
        if let Some(Some(item)) = handle.try_state::<TrayItems>().map(|items| items.update.clone()) {
            if item.set_text(text).is_err() || item.set_enabled(enabled).is_err() {
                applog::error("update item update failed");
            }
        }
    });
    if done.is_err() {
        applog::error("update item update failed");
    }
}

/// A click on the update item: what it means follows the update state.
fn click_update(app: &AppHandle) {
    let Some(updates) = app.try_state::<update::Updates>() else { return };
    if let Some(event) = update::click(&updates.state()) {
        update::send(app, event);
    }
}

/// The menu has already flipped the check. The registry work runs off the main thread, and the
/// check is then set to what the registry holds, also when the switch failed.
fn toggle_startup(app: &AppHandle) {
    let Some(Some(item)) = app.try_state::<TrayItems>().map(|items| items.startup.clone()) else { return };
    let on = item.is_checked().unwrap_or(false);
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("startup-switch".into()).spawn(move || {
        if let Err(e) = commands::switch_startup(&app, on) {
            applog::warn(&format!("start with Windows: {e}"));
        }
    });
    if spawned.is_err() {
        applog::error("the startup switch thread did not start");
    }
}

/// `startup`: the copy can start with Windows, so the switch is shown (unchecked until the registry
/// has been read). `update`: the copy can update itself, so the update item is shown.
/// `can_feedback`: the copy has somewhere to send a report, so Report a bug… is shown.
pub fn build(app: &AppHandle, startup: bool, update: bool, can_feedback: bool) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", OPEN_TEXT, true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", "Status: Watching", false, None::<&str>)?;
    let rebuild = MenuItem::with_id(app, "rebuild", "Rebuild journal", true, None::<&str>)?;
    let send_feedback = MenuItem::with_id(app, "feedback", FEEDBACK_TEXT, true, None::<&str>)?;
    let switch = if startup {
        Some(CheckMenuItem::with_id(app, "startup", "Start with Windows", true, false, None::<&str>)?)
    } else {
        None
    };
    let updater = if update {
        let (text, enabled) = update::item(&update::State::Idle);
        Some(MenuItem::with_id(app, "update", text, enabled, None::<&str>)?)
    } else {
        None
    };
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let items: Vec<&dyn IsMenuItem<Wry>> = menu_ids(startup, update, can_feedback)
        .into_iter()
        .filter_map(|id| -> Option<&dyn IsMenuItem<Wry>> {
            match id {
                "open" => Some(&open),
                "status" => Some(&status),
                "rebuild" => Some(&rebuild),
                "feedback" => Some(&send_feedback),
                "startup" => switch.as_ref().map(|s| s as &dyn IsMenuItem<Wry>),
                "update" => updater.as_ref().map(|u| u as &dyn IsMenuItem<Wry>),
                "quit" => Some(&quit),
                _ => None,
            }
        })
        .collect();
    let menu = Menu::with_items(app, &items)?;
    app.manage(TrayItems { menu, status, startup: switch, update: updater });
    // Registered once: the app keeps every menu handler it is given, also those of an icon that
    // was removed, so registering it in `show` would run each click once more per restore.
    app.on_menu_event(|app, event| match event.id.as_ref() {
        "open" => {
            window::open_logged(app);
        }
        "rebuild" => {
            if let Some(watcher) = app.try_state::<WatcherHandle>() {
                watcher.rebuild();
            }
        }
        "feedback" => {
            // The flag reaches a window this click creates; the event, one already open.
            feedback::mark_requested();
            window::open_logged(app);
            let _ = app.emit("feedback-requested", ());
        }
        "startup" => toggle_startup(app),
        "update" => click_update(app),
        "quit" => app.exit(0),
        _ => {}
    });
    show(app)
}

/// Creates the tray icon `main` from the kept menu, with the tooltip of the last status. The one
/// place that creates it: it runs at every start and again when an installer did not start. An
/// icon `main` that still exists is removed first, so there is never more than one. Call on the
/// main thread.
pub fn show(app: &AppHandle) -> tauri::Result<()> {
    let Some(items) = app.try_state::<TrayItems>() else { return Ok(()) };
    let _ = app.remove_tray_by_id("main");
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip(format!("JournalKO: {}", last_status()))
        .menu(&items.menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::open_logged(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_update_item_sits_between_the_switch_and_quit() {
        assert_eq!(menu_ids(true, true, false), ["open", "status", "rebuild", "startup", "update", "quit"]);
        assert_eq!(menu_ids(false, true, false), ["open", "status", "rebuild", "update", "quit"]);
        assert_eq!(menu_ids(true, false, false), ["open", "status", "rebuild", "startup", "quit"]);
        assert_eq!(menu_ids(false, false, false), ["open", "status", "rebuild", "quit"]);
    }

    #[test]
    fn bug_words_the_tray_item_reads_report_a_bug() {
        assert_eq!(FEEDBACK_TEXT, "Report a bug\u{2026}");
    }

    #[test]
    fn fb_entry_send_feedback_sits_between_rebuild_and_the_switch() {
        assert_eq!(menu_ids(true, true, true), ["open", "status", "rebuild", "feedback", "startup", "update", "quit"]);
        assert_eq!(menu_ids(false, false, true), ["open", "status", "rebuild", "feedback", "quit"]);
    }

    #[test]
    fn a_status_counts_as_changed_only_when_its_text_does() {
        let last = Mutex::new(String::new());
        assert!(remember(&last, "Watching"));
        assert!(!remember(&last, "Watching"));
        assert!(remember(&last, "Game running"));
        assert!(remember(&last, "Watching"));
        assert_eq!(*last.lock().unwrap(), "Watching");
    }

    #[test]
    fn the_open_item_says_the_new_name() {
        assert_eq!(OPEN_TEXT, "Open JournalKO");
    }

    #[test]
    fn status_texts() {
        assert_eq!(status_text(&Status::Watching), "Watching");
        assert_eq!(status_text(&Status::GameRunning), "Game running");
        assert_eq!(status_text(&Status::Fetching), "Fetching results");
        assert_eq!(status_text(&Status::Problem("database problem".into())), "Problem: database problem");
    }
}
