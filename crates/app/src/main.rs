// No console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod applog;
mod commands;
mod feedback;
mod first_start;
mod folders;
mod handover;
mod lang;
mod leftovers;
mod choices;
mod link;
mod main_team;
mod past_games;
mod report;
mod runtime;
mod settings;
mod startgg;
mod startup;
#[cfg(test)]
mod testkit;
mod tray;
mod trouble;
mod update;
mod watcher;
mod window;
mod worker;

use journal_store::paths::DataDir;
use tauri::Manager;

use runtime::Status;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Launch {
    /// `--report`: write the report and exit. Wins over everything.
    Report,
    /// `--tray` (what Windows runs at sign-in): no window.
    Tray,
    /// `--quit`: close the running copy, if there is one. Never opens a window or starts tracking.
    Quit,
    /// A plain launch, a double click: the window opens.
    Window,
}

/// What a running copy does when a second launch arrives with these arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SecondLaunch {
    Quit,
    OpenWindow,
    Nothing,
}

fn second_launch(args: impl IntoIterator<Item = String>) -> SecondLaunch {
    match launch_of(args) {
        Launch::Quit => SecondLaunch::Quit,
        Launch::Window => SecondLaunch::OpenWindow,
        Launch::Report | Launch::Tray => SecondLaunch::Nothing,
    }
}

fn launch_of(args: impl IntoIterator<Item = String>) -> Launch {
    let mut launch = Launch::Window;
    for arg in args {
        match arg.as_str() {
            "--report" => return Launch::Report,
            "--quit" => launch = Launch::Quit,
            startup::TRAY_ARG if launch != Launch::Quit => launch = Launch::Tray,
            _ => {}
        }
    }
    launch
}

fn main() {
    let launch = launch_of(std::env::args());
    // Before any Tauri or single-instance code, so it also works while the tray app runs.
    if launch == Launch::Report {
        std::process::exit(write_report());
    }
    let app = tauri::Builder::default()
        // Registered first, as the plugin requires.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A second launch shows the window, unless it asks for the tray only; `--quit` closes this copy.
            match second_launch(args) {
                SecondLaunch::Quit => app.exit(0),
                SecondLaunch::OpenWindow => window::open_logged(app),
                SecondLaunch::Nothing => {}
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::view,
            commands::shell_view,
            commands::ui_ready,
            commands::startup_view,
            commands::set_startup,
            commands::dismiss_startup_notice,
            commands::dismiss_first_start_notice,
            commands::dismiss_past_games,
            commands::set_main_team,
            commands::send_feedback,
            commands::take_feedback_request,
            commands::dismiss_trouble,
            commands::set_language,
            commands::install_update,
            commands::dismiss_update,
            commands::check_for_updates,
            commands::about_info,
            commands::take_about_request,
            commands::link_info,
            commands::link_pc,
            commands::cancel_link,
            commands::unlink_pc,
            commands::startgg_info,
            commands::connect_startgg,
            commands::leave_startgg,
            commands::mark_startgg,
            commands::merge_sets
        ])
        .manage(handover::Handover::default())
        .setup(move |app| {
            // No copy was running: nothing to close, and nothing may start.
            if launch == Launch::Quit {
                std::process::exit(0);
            }
            let (places, moved) = places_after_move();
            // Before the tray, which is worded in it. Without a data folder there is nothing stored.
            let (stored, unread) = lang::stored_at_start(places.as_ref().ok().map(|(places, _)| &places.data));
            let (language, junk) = lang::resolve(stored.as_deref());
            let junk = unread.or(junk);
            lang::set(language);
            let placement = std::env::current_exe()
                .ok()
                .map(|exe| commands::Placement { exe, overridden: folders::overridden_from_env() });
            let can_start_with_windows = places.is_ok() && placement.as_ref().is_some_and(commands::Placement::placed);
            // Only an installed copy updates itself; it does so also when it cannot track.
            let can_update = placement.as_ref().is_some_and(commands::Placement::placed);
            if let Some(placement) = placement {
                app.manage(placement);
            }
            // Before the tray, which shows the switch; logged once the log is open. Without a data
            // folder there is no switch and the checks stay on.
            let check_off_stored = match places.as_ref().ok().filter(|_| can_update) {
                Some((places, _)) => settings::read(&places.data, update::CHECK_OFF_KEY),
                None => Ok(None),
            };
            let checks_on = update::checks_on(&check_off_stored);
            let mut reopen = false;
            tray::build(app.handle(), can_start_with_windows, can_update, feedback::can_send(can_update), checks_on)?;
            if can_update {
                app.manage(update::Updates::new(checks_on));
            }
            match places {
                Ok((places, riot_dir)) => {
                    applog::init(&places.data.diagnostics());
                    applog::info(concat!("JournalKO ", env!("CARGO_PKG_VERSION")));
                    lang::log_pick(language, stored.as_deref(), junk.as_deref());
                    if let Err(e) = &check_off_stored {
                        applog::warn(&format!("update: the daily switch cannot be read ({e}); checks stay on"));
                    }
                    reopen = can_update && update::take_reopen(&places.data);
                    match moved {
                        Some(folders::DataMove::Moved) => applog::info("data folder moved to the new name"),
                        Some(folders::DataMove::BothExist) => {
                            applog::error("old data folder found beside the new one; it is not used");
                        }
                        Some(folders::DataMove::Nothing) | None => {}
                    }
                    // The commands read it; managed before the watcher can signal a change.
                    app.manage(places.data.clone());
                    let (data, site) = (places.data.clone(), link::target(can_update));
                    if let Some(url) = site.clone() {
                        let (linked, sent, team) = (app.handle().clone(), app.handle().clone(), app.handle().clone());
                        let chosen = app.handle().clone();
                        let on_change = move || {
                            commands::tell(&linked, "link-changed");
                            worker::poke(&linked, past_games::Wake::Linked);
                        };
                        let on_sent = move || {
                            worker::poke(&sent, startgg::Wake::Asked);
                            worker::poke(&sent, past_games::Wake::Sent);
                        };
                        let on_team = move || commands::tell(&team, "journal-changed");
                        // The watcher brings the journal to the choices, and tells the window.
                        let on_choices = move || commands::put_marks(&chosen);
                        app.manage(link::spawn(data.clone(), link::Site(url), on_change, on_sent, on_team, on_choices));
                    }
                    let handle = app.handle().clone();
                    let changed = app.handle().clone();
                    let watcher = watcher::spawn(
                        places,
                        riot_dir,
                        move |status| {
                            let app = handle.clone();
                            // Menus and tooltips belong to the main thread.
                            if handle.run_on_main_thread(move || tray::set_status(&app, &status)).is_err() {
                                applog::error("tray update failed");
                            }
                        },
                        move || {
                            commands::tell(&changed, "journal-changed");
                            worker::poke(&changed, link::Wake::Changed);
                            worker::poke(&changed, startgg::Wake::Changed);
                            worker::poke(&changed, past_games::Wake::Changed);
                        },
                    );
                    app.manage(watcher);
                    // After the watcher, which they tell of the marks and the past games.
                    if let Some(url) = site {
                        app.manage(commands::PastSaid::default());
                        app.manage(past_games::spawn(data.clone(), link::Site(url.clone()), commands::Shelf(app.handle().clone())));
                        let (marks, shown) = (app.handle().clone(), app.handle().clone());
                        let look = move || commands::put_marks(&marks);
                        app.manage(startgg::spawn(data, link::Site(url), look, move || {
                            commands::tell(&shown, "startgg-changed");
                            // The site may have refused the link.
                            commands::tell(&shown, "link-changed");
                            worker::poke(&shown, past_games::Wake::Linked);
                        }));
                    }
                    if can_start_with_windows {
                        // After the watcher: a slow or failing registry must not hold up tracking.
                        let handle = app.handle().clone();
                        let spawned = std::thread::Builder::new()
                            .name("startup".into())
                            .spawn(move || commands::apply_startup(&handle));
                        if spawned.is_err() {
                            applog::error("the startup thread did not start");
                        }
                    }
                }
                Err(e) => {
                    // No watcher. The log goes to the data folder only when that one was named.
                    if let Some(dir) = std::env::var_os(folders::DATA_VAR) {
                        applog::init(&DataDir::at(dir).diagnostics());
                        applog::info(concat!("JournalKO ", env!("CARGO_PKG_VERSION")));
                        lang::log_pick(language, stored.as_deref(), junk.as_deref());
                    }
                    applog::error(&format!("not tracking: {e}"));
                    tray::set_status(app.handle(), &Status::Problem(runtime::Problem { kind: runtime::ProblemKind::NotTracking, detail: Some(e.to_string()) }));
                }
            }
            if can_update {
                // After the watcher, on both arms: the check runs in the background and its
                // outcome never reaches the tracking status.
                if let Some(event) = update::at_start(checks_on) {
                    update::send(app.handle(), event);
                }
                update::spawn_checker(app.handle());
                leftovers::spawn(app.package_info().name.clone());
            }
            // An install the window started comes back with the window, also when Windows ran it.
            if launch == Launch::Window || reopen {
                window::open_logged(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the app");

    app.run(|_app, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            applog::exit();
        }
        // Closing the last window requests an exit with no code; the tray app stays alive.
        // An explicit `app.exit(0)` carries a code and goes through.
        if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
}

/// The places, after the data folder of the old name took the new one on a real run. A failed move
/// refuses the places: nothing may create the new folder while the old one is still there, so the
/// failure reaches the tray only (it cannot be written to a log in either folder).
fn places_after_move() -> (Result<(runtime::Places, std::path::PathBuf), folders::FoldersError>, Option<folders::DataMove>) {
    let places = folders::places_from_env();
    if places.is_err() {
        return (places, None);
    }
    match folders::settle_data(folders::overridden_from_env(), std::env::var_os("LOCALAPPDATA")) {
        None => (places, None),
        Some(Ok(moved)) => (places, Some(moved)),
        Some(Err(_)) => (Err(folders::FoldersError::OldDataNotMoved), None),
    }
}

/// `--report`: writes `diagnostics/report.txt` and returns the exit code (0, or 1 when the data
/// folder cannot be opened). Release builds have no console, so the report goes to the file only.
fn write_report() -> i32 {
    // A half-isolated run writes nothing, and neither does one whose old data folder cannot move.
    let Ok((places, _)) = places_after_move().0 else { return 1 };
    let data = places.data;
    let text = report::report_text(&data, false);
    let written = std::fs::create_dir_all(data.diagnostics())
        .and_then(|()| std::fs::write(data.diagnostics().join("report.txt"), text.as_bytes()));
    i32::from(written.is_err() || text.starts_with("report failed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(args: &[&str]) -> Launch {
        launch_of(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn the_version_is_the_same_everywhere() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("crates/app/tauri.conf.json")).unwrap()).unwrap();
        assert_eq!(conf["version"].as_str().unwrap(), env!("CARGO_PKG_VERSION"));
        for krate in ["core", "sources", "store"] {
            let toml = std::fs::read_to_string(root.join("crates").join(krate).join("Cargo.toml")).unwrap();
            assert!(toml.contains(&format!("version = \"{}\"", env!("CARGO_PKG_VERSION"))), "{krate}");
        }
    }

    #[test]
    fn the_tray_argument_is_parsed() {
        assert_eq!(launch(&["journalko.exe"]), Launch::Window);
        assert_eq!(launch(&["journalko.exe", "--tray"]), Launch::Tray);
        assert_eq!(launch(&["journalko.exe", "--other", "--tray"]), Launch::Tray);
        assert_eq!(launch(&["journalko.exe", "--report"]), Launch::Report);
        assert_eq!(launch(&["journalko.exe", "--report", "--tray"]), Launch::Report);
        assert_eq!(launch(&["journalko.exe", "--tray", "--report"]), Launch::Report);
        // Only the exact argument counts.
        assert_eq!(launch(&["journalko.exe", "--trays"]), Launch::Window);
    }

    #[test]
    fn the_quit_argument_is_parsed() {
        assert_eq!(launch(&["journalko.exe", "--quit"]), Launch::Quit);
        assert_eq!(launch(&["journalko.exe", "--tray", "--quit"]), Launch::Quit);
        assert_eq!(launch(&["journalko.exe", "--quit", "--tray"]), Launch::Quit);
        // The report still wins over everything.
        assert_eq!(launch(&["journalko.exe", "--quit", "--report"]), Launch::Report);
        assert_eq!(launch(&["journalko.exe", "--quits"]), Launch::Window);
    }

    #[test]
    fn a_second_launch_closes_opens_or_does_nothing() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(second_launch(args(&["journalko.exe", "--quit"])), SecondLaunch::Quit);
        assert_eq!(second_launch(args(&["journalko.exe"])), SecondLaunch::OpenWindow);
        assert_eq!(second_launch(args(&["journalko.exe", "--tray"])), SecondLaunch::Nothing);
        assert_eq!(second_launch(args(&["journalko.exe", "--report"])), SecondLaunch::Nothing);
    }

    /// Every command the window can call must be registered, listed in the app manifest
    /// (`build.rs`) and allowed by the window's capability. A command missing from either list is
    /// refused at run time, and the screen that calls it only says the journal could not be read.
    #[test]
    fn every_registered_command_is_allowed_for_the_window() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
        let start = main.find("generate_handler![").unwrap() + "generate_handler![".len();
        let end = start + main[start..].find(']').unwrap();
        let mut registered: Vec<String> = main[start..end]
            .split(',')
            .map(|c| c.trim().trim_start_matches("commands::").to_string())
            .filter(|c| !c.is_empty())
            .collect();
        registered.sort();
        let build = std::fs::read_to_string(dir.join("build.rs")).unwrap();
        let start = build.find(".commands(&[").unwrap() + ".commands(&[".len();
        let end = start + build[start..].find(']').unwrap();
        let mut manifest: Vec<String> = build[start..end]
            .split(',')
            .map(|c| c.trim().trim_matches('"').to_string())
            .filter(|c| !c.is_empty())
            .collect();
        manifest.sort();
        assert_eq!(manifest, registered, "build.rs app manifest");
        let caps: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("capabilities/default.json")).unwrap()).unwrap();
        let allowed: Vec<&str> = caps["permissions"].as_array().unwrap().iter().filter_map(|p| p.as_str()).collect();
        for c in &registered {
            let permission = format!("allow-{}", c.replace('_', "-"));
            assert!(allowed.contains(&permission.as_str()), "capabilities/default.json lacks {permission}");
        }
    }

    #[test]
    fn the_report_tells_a_missing_journal_from_one_that_needs_a_rebuild() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        assert_eq!(report::report_text(&data, false), "no journal yet\n");
        std::fs::write(data.journal_db(), b"this is not a database").unwrap();
        assert_eq!(report::report_text(&data, false), "journal needs a rebuild: start the app once\n");
        assert_eq!(report::report_text(&data, true), "journal is being rebuilt\n");
    }

    /// The installer template is a copy of the Tauri CLI's own, for one exact version. A newer CLI
    /// with the old copy would build an installer from a stale script.
    #[test]
    fn the_installer_template_matches_the_tauri_cli_in_use() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let template = std::fs::read_to_string(root.join("crates/app/windows/installer.nsi")).unwrap();
        let first = template.lines().next().unwrap();
        let pinned = first.split("tag tauri-cli-v").nth(1).unwrap().split(',').next().unwrap().trim();
        let lock: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("package-lock.json")).unwrap()).unwrap();
        let in_use = lock["packages"]["node_modules/@tauri-apps/cli"]["version"].as_str().unwrap();
        assert_eq!(pinned, in_use, "refresh crates/app/windows/installer.nsi from the Tauri tag for this CLI");
        assert_eq!(template.matches("JOURNALKO").count(), 3, "the header and exactly two marked changes");
        let lines: Vec<&str> = template.lines().map(str::trim).collect();
        let at = lines
            .iter()
            .position(|l| *l == r#"${IfThen} $UpdateMode = 1 ${|} StrCpy $R1 "$R1 /UPDATE" ${|} ; append /UPDATE"#)
            .expect("the template's own /UPDATE line");
        assert_eq!(lines[at + 1], "; JOURNALKO: an upgrade runs the old uninstaller the way an update does");
        assert_eq!(lines[at + 2], r#"${IfThen} $R0 = 1 ${|} StrCpy $R1 "$R1 /UPDATE /P" ${|}"#);
        assert_eq!(template.matches("/UPDATE /P").count(), 1);
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("crates/app/tauri.conf.json")).unwrap()).unwrap();
        assert_eq!(conf["bundle"]["windows"]["nsis"]["template"], "./windows/installer.nsi");
    }

    #[test]
    fn the_installer_hooks_are_wired_and_name_only_our_own_things() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("tauri.conf.json")).unwrap()).unwrap();
        assert_eq!(conf["bundle"]["windows"]["nsis"]["installerHooks"], "./windows/hooks.nsh");
        let hooks = std::fs::read_to_string(dir.join("windows/hooks.nsh")).unwrap();
        for name in ["NSIS_HOOK_PREINSTALL", "NSIS_HOOK_PREUNINSTALL", "NSIS_HOOK_POSTUNINSTALL"] {
            assert!(hooks.contains(&format!("!macro {name}")), "{name}");
        }
        assert!(hooks.contains("--quit"));
        // `--quit` goes only to a copy whose single-instance window exists. The plugin names that
        // window `{identifier}-sic` / `{identifier}-siw`; its `semver` feature would add the version
        // to both names, so it must stay off (in the manifest and in what the lock file resolved).
        assert!(hooks.contains(r#""${BUNDLEID}-sic""#));
        assert!(hooks.contains(r#""${BUNDLEID}-siw""#));
        // Only the launch depends on that window: the bounded wait for the file follows any lock.
        let lines: Vec<&str> = hooks.lines().map(str::trim).collect();
        let gate = lines.iter().position(|l| *l == "${If} $1 P<> 0").expect("the window check");
        assert_eq!(
            lines[gate + 1..gate + 5],
            [r#"Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'"#, "${EndIf}", "StrCpy $1 0", "${Do}"]
        );
        let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        let plugin_lines: Vec<&str> =
            manifest.lines().filter(|l| l.contains("tauri-plugin-single-instance")).collect();
        assert_eq!(plugin_lines, [r#"tauri-plugin-single-instance = "2""#]);
        let lock = std::fs::read_to_string(dir.join("../../Cargo.lock")).unwrap();
        let entry = lock
            .split("[[package]]")
            .find(|p| p.contains("name = \"tauri-plugin-single-instance\""))
            .expect("the plugin is in the lock file");
        assert!(!entry.contains("\"semver"), "the plugin resolved with its semver feature");
        // No recursive delete that follows links inside the folder. The one recursive delete is
        // the data folder by its full name, and nothing wider.
        assert!(!hooks.to_ascii_lowercase().contains("rmdir /r"));
        let code = hooks.lines().map(str::trim).filter(|l| !l.starts_with(';'));
        let recursive: Vec<&str> = code.filter(|l| l.contains("rd /s /q")).collect();
        assert_eq!(recursive, [r#"nsExec::Exec '"$SYSDIR\cmd.exe" /d /c rd /s /q "$LOCALAPPDATA\JournalKO"'"#]);
        // The start-with-Windows values have the names the app writes, the old one included.
        assert!(hooks.contains(&format!("\"{}\"", crate::startup::APP_NAME)));
        assert!(hooks.contains(&format!("\"{}\"", crate::startup::OLD_APP_NAME)));
    }
}
