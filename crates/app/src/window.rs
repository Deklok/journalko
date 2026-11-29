use std::{sync::Mutex, time::Instant};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// When the window was last created, and whether it was the first one this process created.
pub struct OpenTimer(pub Mutex<Option<(Instant, bool)>>);

const LABEL: &str = "main";
/// Logical pixels. Wide enough that History opens with the list beside the set (1,100 px and up).
const DEFAULT_SIZE: (f64, f64) = (1320.0, 820.0);

/// Creates the `main` window if it does not exist, otherwise un-minimizes and focuses it.
pub fn open_or_focus(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(LABEL) {
        window.unminimize()?;
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }

    let started = Instant::now();
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("JournalKO")
        .inner_size(DEFAULT_SIZE.0, DEFAULT_SIZE.1)
        // Before any page script, so the page mounts in the language with no round trip.
        .initialization_script(crate::lang::boot_script(crate::lang::current()))
        .build()?;

    match app.try_state::<OpenTimer>() {
        Some(timer) => *timer.0.lock().unwrap() = Some((started, false)),
        None => {
            app.manage(OpenTimer(Mutex::new(Some((started, true)))));
        }
    }
    Ok(())
}

/// `open_or_focus`, with a failure written to the log.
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
}
