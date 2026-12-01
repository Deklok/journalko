use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use tauri::{
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Wry,
};

use journal_store::views::words::{word, Word};

use crate::lang::{self, Lang};
use crate::runtime::{Problem, ProblemKind, Status};
use crate::watcher::WatcherHandle;
use crate::{applog, commands, feedback, update, window};

/// The menu items, kept so every one can be worded again after a switch.
pub struct TrayItems {
    /// The menu the icon shows; kept so the icon can be created again.
    menu: Menu<Wry>,
    open: MenuItem<Wry>,
    /// Its text follows the watcher's status.
    status: MenuItem<Wry>,
    rebuild: MenuItem<Wry>,
    feedback: MenuItem<Wry>,
    /// Start with Windows; only for a placed copy. Its check follows the registry.
    startup: Option<CheckMenuItem<Wry>>,
    /// The daily update checks; only for a copy that can update and has a data folder.
    autocheck: Option<CheckMenuItem<Wry>>,
    /// Check for and install updates; only for a copy that can update itself. Its text follows
    /// the update state.
    update: Option<MenuItem<Wry>>,
    about: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

/// A problem's reason. One that never let tracking start shows its technical text, in English.
pub fn reason_text(problem: &Problem, lang: Lang) -> String {
    let reason = match problem.kind {
        ProblemKind::GameLog => Word::ProblemGameLog,
        ProblemKind::Tracking => Word::ProblemTracking,
        ProblemKind::Disk => Word::ProblemDisk,
        ProblemKind::Database => Word::ProblemDatabase,
        ProblemKind::Restarting => Word::ProblemRestarting,
        ProblemKind::NotTracking => return problem.detail.clone().unwrap_or_default(),
    };
    word(reason, lang).to_string()
}

pub fn status_text(status: &Status, lang: Lang) -> String {
    match status {
        Status::Watching => word(Word::Watching, lang).into(),
        Status::GameRunning => word(Word::GameRunning, lang).into(),
        Status::Fetching => word(Word::Fetching, lang).into(),
        Status::Problem(problem) => format!("{} {}", word(Word::Problem, lang), reason_text(problem, lang)),
    }
}

/// Why the app is not tracking, for the bug report: always English, as the report reads the same
/// from every player.
pub fn not_tracking_reason(status: &Status) -> String {
    match status {
        Status::Problem(problem) => reason_text(problem, Lang::En),
        other => status_text(other, Lang::En),
    }
}

/// The last status set; none before the first one, which reads as `Watching`. Kept as a value, so a
/// switch of language words it again.
static LAST_STATUS: Mutex<Option<Status>> = Mutex::new(None);

/// Keeps `status` as the last one; true when it differs from the one before.
fn remember(last: &Mutex<Option<Status>>, status: &Status) -> bool {
    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
    if last.as_ref() == Some(status) {
        return false;
    }
    *last = Some(status.clone());
    true
}

fn kept(last: &Mutex<Option<Status>>) -> Status {
    last.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or(Status::Watching)
}

/// What the tray shows now, for the window's top bar and the bug report.
pub fn last_status() -> Status {
    kept(&LAST_STATUS)
}

/// The text of every item but the update one (which follows the update state).
#[derive(Debug, PartialEq)]
struct ItemTexts {
    open: &'static str,
    status: String,
    rebuild: &'static str,
    feedback: &'static str,
    startup: &'static str,
    autocheck: &'static str,
    about: &'static str,
    quit: &'static str,
}

fn item_texts(status: &Status, lang: Lang) -> ItemTexts {
    ItemTexts {
        open: word(Word::OpenApp, lang),
        status: status_line(status, lang),
        rebuild: word(Word::RebuildJournal, lang),
        feedback: word(Word::ReportBugItem, lang),
        startup: word(Word::StartWithWindows, lang),
        autocheck: word(Word::CheckDaily, lang),
        about: word(Word::AboutItem, lang),
        quit: word(Word::Quit, lang),
    }
}

fn status_line(status: &Status, lang: Lang) -> String {
    format!("{} {}", word(Word::StatusLine, lang), status_text(status, lang))
}

fn tooltip(status: &Status, lang: Lang) -> String {
    format!("JournalKO: {}", status_text(status, lang))
}

/// Call on the main thread. The window hears of a change of status (`status-changed`), not of
/// every repeat of the same one.
pub fn set_status(app: &AppHandle, status: &Status) {
    let lang = lang::current();
    if remember(&LAST_STATUS, status) && app.emit("status-changed", ()).is_err() {
        applog::error("status event failed");
    }
    if let Some(items) = app.try_state::<TrayItems>() {
        if items.status.set_text(status_line(status, lang)).is_err() {
            applog::error("status item update failed");
        }
    }
    if let Some(tray) = app.tray_by_id("main") {
        if tray.set_tooltip(Some(tooltip(status, lang))).is_err() {
            applog::error("tooltip update failed");
        }
    }
}

/// Words every item, the status line and the tooltip again in the current language, from the
/// kept status and update state. Call on the main thread.
pub fn retext(app: &AppHandle) {
    let Some(items) = app.try_state::<TrayItems>() else { return };
    let (status, lang) = (last_status(), lang::current());
    // Destructured whole, so an item added to `ItemTexts` cannot be left out here.
    let ItemTexts { open, status: line, rebuild, feedback, startup, autocheck, about, quit } = item_texts(&status, lang);
    let mut failed = false;
    for done in [
        items.open.set_text(open),
        items.status.set_text(line),
        items.rebuild.set_text(rebuild),
        items.feedback.set_text(feedback),
        items.startup.as_ref().map_or(Ok(()), |item| item.set_text(startup)),
        items.autocheck.as_ref().map_or(Ok(()), |item| item.set_text(autocheck)),
        items.about.set_text(about),
        items.quit.set_text(quit),
    ] {
        failed |= done.is_err();
    }
    if let (Some(item), Some(updates)) = (&items.update, app.try_state::<update::Updates>()) {
        let (text, enabled) = update::item(&updates.state(), lang);
        failed |= item.set_text(text).is_err() || item.set_enabled(enabled).is_err();
    }
    if let Some(tray) = app.tray_by_id("main") {
        failed |= tray.set_tooltip(Some(tooltip(&status, lang))).is_err();
    }
    if failed {
        applog::error("tray retext failed");
    }
}

/// The menu, top to bottom. The switch is there only for a copy that can start with Windows, the
/// update item only for a copy that can update itself. The daily switch needs both: a copy that can
/// start with Windows has a data folder to store it in.
fn menu_ids(startup: bool, update: bool, can_feedback: bool) -> Vec<&'static str> {
    let mut ids = vec!["open", "status", "rebuild"];
    if can_feedback {
        ids.push("feedback");
    }
    if startup {
        ids.push("startup");
    }
    if startup && update {
        ids.push("autocheck");
    }
    if update {
        ids.push("update");
    }
    ids.push("about");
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

/// Shows the update state in the update item. Safe from any thread. Worded on the main thread, in
/// the language current there, so a switch's `retext` that runs first is not undone in the old words.
pub fn set_update(app: &AppHandle, state: update::State) {
    let handle = app.clone();
    let done = app.run_on_main_thread(move || {
        let (text, enabled) = update::item(&state, lang::current());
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

fn click_update(app: &AppHandle) {
    let Some(updates) = app.try_state::<update::Updates>() else { return };
    if let Some(event) = update::click(&updates.state()) {
        update::send(app, event);
    }
}

/// The menu has already flipped the check; the switch holds from now on.
fn toggle_autocheck(app: &AppHandle) {
    let Some(Some(item)) = app.try_state::<TrayItems>().map(|items| items.autocheck.clone()) else { return };
    match item.is_checked() {
        Ok(on) => update::switch_checks(app, on),
        Err(e) => applog::error(&format!("update: the daily switch cannot be read from the menu ({e})")),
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
/// `checks_on`: the daily switch's stored state, its check.
pub fn build(app: &AppHandle, startup: bool, update: bool, can_feedback: bool, checks_on: bool) -> tauri::Result<()> {
    let lang = lang::current();
    let ItemTexts { open, status, rebuild, feedback: feedback_text, startup: startup_text, autocheck: autocheck_text, about, quit } =
        item_texts(&last_status(), lang);
    let open = MenuItem::with_id(app, "open", open, true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", status, false, None::<&str>)?;
    let rebuild = MenuItem::with_id(app, "rebuild", rebuild, true, None::<&str>)?;
    let send_feedback = MenuItem::with_id(app, "feedback", feedback_text, true, None::<&str>)?;
    let switch = if startup {
        Some(CheckMenuItem::with_id(app, "startup", startup_text, true, false, None::<&str>)?)
    } else {
        None
    };
    let autocheck = if startup && update {
        Some(CheckMenuItem::with_id(app, "autocheck", autocheck_text, true, checks_on, None::<&str>)?)
    } else {
        None
    };
    let updater = if update {
        let (text, enabled) = update::item(&update::State::Idle, lang);
        Some(MenuItem::with_id(app, "update", text, enabled, None::<&str>)?)
    } else {
        None
    };
    let about = MenuItem::with_id(app, "about", about, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    let items: Vec<&dyn IsMenuItem<Wry>> = menu_ids(startup, update, can_feedback)
        .into_iter()
        .filter_map(|id| -> Option<&dyn IsMenuItem<Wry>> {
            match id {
                "open" => Some(&open),
                "status" => Some(&status),
                "rebuild" => Some(&rebuild),
                "feedback" => Some(&send_feedback),
                "startup" => switch.as_ref().map(|s| s as &dyn IsMenuItem<Wry>),
                "autocheck" => autocheck.as_ref().map(|s| s as &dyn IsMenuItem<Wry>),
                "update" => updater.as_ref().map(|u| u as &dyn IsMenuItem<Wry>),
                "about" => Some(&about),
                "quit" => Some(&quit),
                _ => None,
            }
        })
        .collect();
    let menu = Menu::with_items(app, &items)?;
    app.manage(TrayItems { menu, open, status, rebuild, feedback: send_feedback, startup: switch, autocheck, update: updater, about, quit });
    // Registered once: the app keeps every menu handler it is given, also those of an icon that
    // was removed, so registering it in `show` would run each click once more per restore.
    app.on_menu_event(|app, event| {
        if let Some(dialog) = window_dialog(event.id.as_ref()) {
            open_on(app, dialog);
            return;
        }
        match event.id.as_ref() {
            "open" => {
                window::open_logged(app);
            }
            "rebuild" => {
                if let Some(watcher) = app.try_state::<WatcherHandle>() {
                    watcher.rebuild();
                }
            }
            "startup" => toggle_startup(app),
            "autocheck" => toggle_autocheck(app),
            "update" => click_update(app),
            "quit" => app.exit(0),
            _ => {}
        }
    });
    show(app)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialog {
    Feedback,
    About,
}

fn window_dialog(id: &str) -> Option<Dialog> {
    match id {
        "feedback" => Some(Dialog::Feedback),
        "about" => Some(Dialog::About),
        _ => None,
    }
}

/// A flag, not only an event, so a window the click itself creates still opens on the panel.
static ABOUT_REQUESTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn take_about_request() -> bool {
    ABOUT_REQUESTED.swap(false, Ordering::SeqCst)
}

/// The flag reaches a window this click creates; the event, one already open.
fn open_on(app: &AppHandle, dialog: Dialog) {
    let event = match dialog {
        Dialog::Feedback => {
            feedback::mark_requested();
            "feedback-requested"
        }
        Dialog::About => {
            ABOUT_REQUESTED.store(true, Ordering::SeqCst);
            "about-requested"
        }
    };
    window::open_logged(app);
    let _ = app.emit(event, ());
}

/// Creates the tray icon `main` from the kept menu, with the tooltip of the last status. The one
/// place that creates it: it runs at every start and again when an installer did not start. An
/// icon `main` that still exists is removed first, so there is never more than one. Call on the
/// main thread.
pub fn show(app: &AppHandle) -> tauri::Result<()> {
    let Some(items) = app.try_state::<TrayItems>() else { return Ok(()) };
    let _ = app.remove_tray_by_id("main");
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip(tooltip(&last_status(), lang::current()))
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
    fn upd_menu_the_daily_switch_sits_between_start_with_windows_and_the_update_item() {
        assert_eq!(menu_ids(true, true, false), ["open", "status", "rebuild", "startup", "autocheck", "update", "about", "quit"]);
        assert_eq!(item_texts(&Status::Watching, Lang::En).autocheck, "Check for updates daily");
        assert_eq!(item_texts(&Status::Watching, Lang::Es).autocheck, "Buscar actualizaciones a diario");
    }

    #[test]
    fn the_update_item_sits_between_the_switch_and_quit() {
        assert_eq!(menu_ids(false, true, false), ["open", "status", "rebuild", "update", "about", "quit"], "no data folder, no daily switch");
        assert_eq!(menu_ids(true, false, false), ["open", "status", "rebuild", "startup", "about", "quit"]);
        assert_eq!(menu_ids(false, false, false), ["open", "status", "rebuild", "about", "quit"]);
    }

    #[test]
    fn about_open_the_about_item_sits_above_quit_and_opens_the_panel() {
        assert_eq!(menu_ids(false, false, false), ["open", "status", "rebuild", "about", "quit"]);
        assert_eq!(item_texts(&Status::Watching, Lang::En).about, "About JournalKO");
        assert_eq!(window_dialog("about"), Some(Dialog::About), "the tray's about item must open the About panel");
        assert_eq!(window_dialog("feedback"), Some(Dialog::Feedback));
        assert_eq!(window_dialog("quit"), None);
        take_about_request();
        ABOUT_REQUESTED.store(true, Ordering::SeqCst);
        assert!(take_about_request(), "a tray request reaches a window built afterwards");
        assert!(!take_about_request(), "and opens the panel once");
    }

    #[test]
    fn bug_words_the_tray_item_reads_report_a_bug() {
        assert_eq!(item_texts(&Status::Watching, Lang::En).feedback, "Report a bug\u{2026}");
    }

    #[test]
    fn fb_entry_send_feedback_sits_between_rebuild_and_the_switch() {
        assert_eq!(menu_ids(true, true, true), ["open", "status", "rebuild", "feedback", "startup", "autocheck", "update", "about", "quit"]);
        assert_eq!(menu_ids(false, false, true), ["open", "status", "rebuild", "feedback", "about", "quit"]);
    }

    #[test]
    fn a_status_counts_as_changed_only_when_it_does() {
        let last = Mutex::new(None);
        assert!(remember(&last, &Status::Watching));
        assert!(!remember(&last, &Status::Watching));
        assert!(remember(&last, &Status::GameRunning));
        assert!(remember(&last, &Status::Watching));
        assert_eq!(kept(&last), Status::Watching);
    }

    #[test]
    fn the_open_item_says_the_new_name() {
        assert_eq!(item_texts(&Status::Watching, Lang::En).open, "Open JournalKO");
    }

    #[test]
    fn status_texts() {
        assert_eq!(status_text(&Status::Watching, Lang::En), "Watching");
        assert_eq!(status_text(&Status::GameRunning, Lang::En), "Game running");
        assert_eq!(status_text(&Status::Fetching, Lang::En), "Fetching results");
        assert_eq!(status_text(&Status::problem(ProblemKind::Database), Lang::En), "Problem: database problem");
    }

    #[test]
    fn i18n_status_problems_are_worded_per_language() {
        // I18N-status: a kind is worded where it is shown; a not-tracking detail stays as it is.
        let cases = [
            (ProblemKind::GameLog, "Problem: can't read the game log", "Problema: no se puede leer el log del juego"),
            (ProblemKind::Disk, "Problem: can't write to disk", "Problema: no se puede escribir en el disco"),
            (ProblemKind::Tracking, "Problem: tracking may be broken", "Problema: el registro podría estar fallando"),
            (ProblemKind::Database, "Problem: database problem", "Problema: problema con la base de datos"),
            (ProblemKind::Restarting, "Problem: watcher restarting", "Problema: reiniciando el registro"),
        ];
        for (kind, en, es) in cases {
            assert_eq!(status_text(&Status::problem(kind), Lang::En), en);
            assert_eq!(status_text(&Status::problem(kind), Lang::Es), es);
        }
        let not_tracking = Status::Problem(Problem { kind: ProblemKind::NotTracking, detail: Some("io error (5)".into()) });
        assert_eq!(status_text(&not_tracking, Lang::Es), "Problema: io error (5)");
        assert_eq!(status_text(&Status::Watching, Lang::Es), "Esperando");
        assert_eq!(status_text(&Status::GameRunning, Lang::Es), "Partida en curso");
        assert_eq!(status_text(&Status::Fetching, Lang::Es), "Bajando resultados");
    }

    #[test]
    fn i18n_status_a_switch_while_watching_rewords_the_status() {
        // I18N-status: the kept status is a value, so the other language words it with no new status sent.
        let last = Mutex::new(None);
        remember(&last, &Status::GameRunning);
        let status = kept(&last);
        assert_eq!(item_texts(&status, Lang::Es).status, "Estado: Partida en curso", "a switch while Watching re-words the status");
        assert_eq!(tooltip(&status, Lang::Es), "JournalKO: Partida en curso");
        assert_eq!(item_texts(&status, Lang::En).status, "Status: Game running");
        assert_eq!(tooltip(&status, Lang::En), "JournalKO: Game running");
        assert_eq!(item_texts(&kept(&Mutex::new(None)), Lang::Es).status, "Estado: Esperando");
    }

    #[test]
    fn i18n_tray_every_item_reads_spanish_after_a_switch() {
        // I18N-tray: retext and build word every item from these texts.
        let expected = ItemTexts {
            open: "Abrir JournalKO",
            status: "Estado: Esperando".into(),
            rebuild: "Reconstruir diario",
            feedback: "Reportar un error\u{2026}",
            startup: "Iniciar con Windows",
            autocheck: "Buscar actualizaciones a diario",
            about: "Acerca de JournalKO",
            quit: "Salir",
        };
        assert_eq!(item_texts(&Status::Watching, Lang::Es), expected, "every item reads Spanish after a switch");
        assert_eq!(tooltip(&Status::Watching, Lang::Es), "JournalKO: Esperando");
    }

    #[test]
    fn i18n_report_en_the_bundle_stays_english_with_spanish_on() {
        // I18N-report-en: the not-tracking reason in a bug report is English whatever is shown.
        let detail = Status::Problem(Problem { kind: ProblemKind::NotTracking, detail: Some("io error (5)".into()) });
        assert_eq!(not_tracking_reason(&detail), "io error (5)");
        assert_eq!(not_tracking_reason(&Status::problem(ProblemKind::Disk)), "can't write to disk", "the bundle stays English with Spanish on");
        assert_eq!(not_tracking_reason(&Status::Watching), "Watching");
    }
}
