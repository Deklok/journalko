//! The language the app is worded in: the player's stored choice, else a guess from Windows.
//! Kept in one app-wide value, set at start and on a switch; commands and the tray read it.

use std::sync::atomic::{AtomicU8, Ordering};

use journal_store::paths::DataDir;
pub use journal_store::views::words::Lang;


/// The `state.db` setting that holds the choice: `en` or `es`.
pub const KEY: &str = Lang::SETTING_KEY;

/// Spanish when the Windows display language is Spanish (primary id 0x0a, any sublanguage) or the
/// region is (`es` or `es-*`). Many Spanish-speaking players keep Windows itself in English.
pub fn detect(ui_langid: u16, region: &str) -> Lang {
    let region = region.to_ascii_lowercase();
    if ui_langid & 0x3ff == 0x0a || region == "es" || region.starts_with("es-") {
        Lang::Es
    } else {
        Lang::En
    }
}

/// A valid stored value wins; otherwise Windows decides. The second value is a log line when a
/// non-empty stored value was not a language.
pub fn resolve(stored: Option<&str>) -> (Lang, Option<String>) {
    resolve_with(stored, || {
        let (ui_langid, region) = system_language();
        detect(ui_langid, &region)
    })
}

fn resolve_with(stored: Option<&str>, detected: impl FnOnce() -> Lang) -> (Lang, Option<String>) {
    if let Some(lang) = stored.and_then(Lang::parse) {
        return (lang, None);
    }
    let junk = stored
        .filter(|value| !value.is_empty())
        .map(|value| format!("language setting {value:?} is not en or es; detected instead"));
    (detected(), junk)
}

/// Logs what was picked and why, once the log is up.
pub fn log_pick(lang: Lang, stored: Option<&str>, junk: Option<&str>) {
    if let Some(junk) = junk {
        crate::applog::warn(junk);
    }
    let source = if stored.and_then(Lang::parse).is_some() { "stored" } else { "detected" };
    crate::applog::info(&format!("language: {} ({source})", lang.key()));
}

/// The stored choice, if any. A `state.db` that is missing is not created by reading it.
pub fn stored(data: &DataDir) -> Result<Option<String>, String> {
    crate::settings::read(data, KEY)
}

/// The stored choice at start, and a log line when it could not be read (then Windows decides).
pub fn stored_at_start(data: Option<&DataDir>) -> (Option<String>, Option<String>) {
    match data.map(stored).transpose() {
        Ok(value) => (value.flatten(), None),
        Err(e) => (None, Some(format!("language setting could not be read ({e}); detected instead"))),
    }
}

/// Saves the choice. A failure is returned; the caller logs it.
pub fn store(data: &DataDir, lang: Lang) -> Result<(), String> {
    crate::settings::write(data, KEY, lang.key())
}

/// A switch: the language changes for this run first, then is stored for the next start. A store
/// that fails (or has no data folder) is returned for the log; the switch stands either way.
pub fn switch(lang: Lang, data: Option<&DataDir>) -> Result<(), String> {
    set(lang);
    match data {
        Some(data) => store(data, lang),
        None => Err("no data folder".into()),
    }
}

/// The script the window runs before its page, so the page mounts in the language.
pub fn boot_script(lang: Lang) -> String {
    format!("window.__JOURNALKO_LANG__ = '{}';", lang.key())
}

#[cfg(not(test))]
static CURRENT: AtomicU8 = AtomicU8::new(0);

// In tests each thread has its own, so a test that switches cannot change the words another test
// reads at the same time.
#[cfg(test)]
thread_local! {
    static CURRENT: AtomicU8 = const { AtomicU8::new(0) };
}

fn with_current<T>(f: impl FnOnce(&AtomicU8) -> T) -> T {
    #[cfg(not(test))]
    return f(&CURRENT);
    #[cfg(test)]
    return CURRENT.with(f);
}

pub fn current() -> Lang {
    match with_current(|c| c.load(Ordering::Relaxed)) {
        1 => Lang::Es,
        _ => Lang::En,
    }
}

pub fn set(lang: Lang) {
    let value = match lang {
        Lang::En => 0,
        Lang::Es => 1,
    };
    with_current(|c| c.store(value, Ordering::Relaxed));
}

/// The Windows display language id and the region's locale name.
#[cfg(windows)]
fn system_language() -> (u16, String) {
    use windows::Win32::Globalization::{GetUserDefaultLocaleName, GetUserDefaultUILanguage};
    // LOCALE_NAME_MAX_LENGTH, counting the closing nul.
    let mut name = [0u16; 85];
    // SAFETY: both calls only read user settings; the buffer is ours and its length is passed.
    let (ui_langid, written) = unsafe { (GetUserDefaultUILanguage(), GetUserDefaultLocaleName(&mut name)) };
    // 0 is a failure; otherwise the count includes the nul. A failure leaves the region empty.
    let len = usize::try_from(written).unwrap_or(0).saturating_sub(1);
    (ui_langid, String::from_utf16_lossy(&name[..len]))
}

#[cfg(not(windows))]
fn system_language() -> (u16, String) {
    (0, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use journal_store::state::StateDb;

    #[test]
    fn i18n_detect_en_display_es_mx_region_is_es() {
        // I18N-detect: Windows in English with the region set to Mexico.
        assert_eq!(detect(0x0409, "es-MX"), Lang::Es, "en display, es-MX region is es");
    }

    #[test]
    fn i18n_detect_spanish_display_any_region_is_es() {
        // I18N-detect: es-MX display (0x080a) with an English region.
        assert_eq!(detect(0x080a, "en-US"), Lang::Es);
        assert_eq!(detect(0x0c0a, ""), Lang::Es);
    }

    #[test]
    fn i18n_detect_english_everywhere_is_en() {
        // I18N-detect: nothing Spanish, and look-alike names that are not Spanish.
        assert_eq!(detect(0x0409, "en-US"), Lang::En);
        assert_eq!(detect(0x0409, "et-EE"), Lang::En);
        assert_eq!(detect(0x0409, "esx"), Lang::En);
        assert_eq!(detect(0x0409, "ES-es"), Lang::Es);
    }

    #[test]
    fn i18n_stored_a_stored_es_wins_over_detection() {
        // I18N-stored
        assert_eq!(resolve_with(Some("es"), || Lang::En), (Lang::Es, None), "a stored es wins over detection");
        assert_eq!(resolve_with(Some("en"), || Lang::Es), (Lang::En, None), "a stored en wins over detection");
    }

    #[test]
    fn i18n_stored_junk_reads_as_none() {
        // I18N-stored: any other value, or nothing, is detected; only a non-empty value is logged.
        let (lang, line) = resolve_with(Some("fr"), || Lang::Es);
        assert_eq!(lang, Lang::Es, "junk reads as none");
        assert!(line.is_some_and(|l| l.contains("\"fr\"")), "junk is logged");
        assert_eq!(resolve_with(Some("ES"), || Lang::En), (Lang::En, Some("language setting \"ES\" is not en or es; detected instead".into())));
        assert_eq!(resolve_with(Some(""), || Lang::Es), (Lang::Es, None));
        assert_eq!(resolve_with(None, || Lang::Es), (Lang::Es, None));
    }

    #[test]
    fn i18n_stored_missing_state_db_is_none_and_not_created() {
        // I18N-stored: a missing file reads as none and stays missing.
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::at(dir.path().join("data"));
        assert_eq!(stored(&data), Ok(None));
        assert!(!data.state_db().exists());
    }

    #[test]
    fn i18n_stored_an_unreadable_state_db_is_logged_and_detection_decides() {
        // I18N-stored: a state.db that is not a database is not silently "nothing stored".
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::at(dir.path());
        data.create().unwrap();
        std::fs::write(data.state_db(), b"not a database, not at all: just some bytes that sqlite will refuse").unwrap();
        let (value, problem) = stored_at_start(Some(&data));
        assert_eq!(value, None);
        assert!(problem.is_some_and(|p| p.starts_with("language setting could not be read")), "an unreadable state.db is logged");
        assert_eq!(stored_at_start(None), (None, None));
    }

    #[test]
    fn i18n_stored_the_setting_is_read_back() {
        // I18N-stored: what a switch stores is what the next start reads.
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::at(dir.path());
        data.create().unwrap();
        StateDb::open(&data.state_db()).unwrap().set_setting(KEY, "es").unwrap();
        assert_eq!(resolve_with(stored(&data).unwrap().as_deref(), || Lang::En), (Lang::Es, None));
    }

    #[test]
    fn i18n_stored_current_follows_set() {
        set(Lang::Es);
        assert_eq!(current(), Lang::Es);
        set(Lang::En);
        assert_eq!(current(), Lang::En);
    }

    #[test]
    fn i18n_stored_a_switch_is_read_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::at(dir.path().join("data"));
        assert_eq!(switch(Lang::Es, Some(&data)), Ok(()));
        assert_eq!(resolve_with(stored(&data).unwrap().as_deref(), || Lang::En), (Lang::Es, None), "a switch is read at the next start");
        assert_eq!(switch(Lang::En, Some(&data)), Ok(()));
        assert_eq!(stored(&data), Ok(Some("en".into())));
    }

    #[test]
    fn i18n_stored_a_failed_store_still_switches_this_run() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the data folder should be: it cannot be created.
        let blocked = dir.path().join("data");
        std::fs::write(&blocked, b"").unwrap();
        set(Lang::En);
        assert!(switch(Lang::Es, Some(&DataDir::at(&blocked))).is_err());
        assert_eq!(current(), Lang::Es, "a failed store still switches this run");
        set(Lang::En);
        assert!(switch(Lang::Es, None).is_err());
        assert_eq!(current(), Lang::Es, "a failed store still switches this run");
        set(Lang::En);
    }

    #[test]
    fn i18n_boot_the_window_mounts_in_the_injected_language() {
        assert_eq!(boot_script(Lang::Es), "window.__JOURNALKO_LANG__ = 'es';");
        assert_eq!(boot_script(Lang::En), "window.__JOURNALKO_LANG__ = 'en';");
    }
}
