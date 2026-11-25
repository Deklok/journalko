//! The one-time notice on the first start of an installed copy: what the app is and what it reads.
//! Whether it was dismissed is a setting in `state.db`; a copy that is not placed never shows it.

use std::sync::atomic::{AtomicBool, Ordering};

use journal_store::paths::DataDir;
use journal_store::state::StateDb;

use crate::watcher::store_error_text;

/// The `state.db` setting that marks the notice as dismissed. Any value counts.
pub const KEY: &str = "first_start_notice_dismissed";

/// The notice shows for a placed copy that has not dismissed it.
pub fn shows(placed: bool, dismissed: Option<&str>) -> bool {
    placed && dismissed.is_none()
}

/// Set by the dismiss command whether or not the choice could be stored: once the player has pressed
/// the button, the notice stays away for the rest of this run.
static DISMISSED_THIS_RUN: AtomicBool = AtomicBool::new(false);

pub fn mark_dismissed_this_run() {
    DISMISSED_THIS_RUN.store(true, Ordering::Relaxed);
}

pub fn dismissed_this_run() -> bool {
    DISMISSED_THIS_RUN.load(Ordering::Relaxed)
}

/// The window's answer: no `state.db` is read for a copy that is not placed or after a dismissal.
pub fn notice(placed: bool, dismissed_this_run: bool, stored: impl FnOnce() -> Option<String>) -> bool {
    placed && !dismissed_this_run && shows(placed, stored().as_deref())
}

/// The stored value, if any. A `state.db` that is missing or cannot be read counts as not dismissed.
pub fn stored(data: &DataDir) -> Option<String> {
    if !data.state_db().exists() {
        return None;
    }
    StateDb::open(&data.state_db()).ok().and_then(|s| s.setting(KEY).ok().flatten())
}

/// Marks the notice as dismissed. A failure is returned; the caller logs it.
pub fn dismiss(data: &DataDir) -> Result<(), String> {
    data.create().map_err(|e| format!("data folder: {:?}", e.kind()))?;
    let mut state = StateDb::open(&data.state_db()).map_err(|e| store_error_text(&e))?;
    state.set_setting(KEY, "1").map_err(|e| store_error_text(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_placed_copy_that_has_not_dismissed_it_shows_the_notice() {
        assert!(shows(true, None));
        assert!(!shows(true, Some("1")));
        assert!(!shows(true, Some(""))); // any stored value counts
        assert!(!shows(false, None)); // a test run or a build folder never shows it
        assert!(!shows(false, Some("1")));
    }

    #[test]
    fn a_dismissal_in_this_run_wins_over_a_missing_stored_value() {
        assert!(notice(true, false, || None));
        assert!(!notice(true, true, || None), "the store failed, the notice still stays away");
        assert!(!notice(true, false, || Some("1".into())));
        // Neither a dismissed run nor a copy that is not placed reads state.db.
        assert!(!notice(true, true, || panic!("state.db read")));
        assert!(!notice(false, false, || panic!("state.db read")));
    }

    #[test]
    fn dismissing_is_remembered() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path().join("data"));
        assert_eq!(stored(&data), None);
        dismiss(&data).unwrap();
        assert!(!shows(true, stored(&data).as_deref()));
    }

    #[test]
    fn a_state_db_that_cannot_be_read_counts_as_not_dismissed() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        std::fs::write(data.state_db(), b"not a database").unwrap();
        assert_eq!(stored(&data), None);
        assert!(dismiss(&data).is_err(), "a failed write is returned, not hidden");
    }
}
