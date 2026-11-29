//! One value of `state.db`'s settings table, read or written on its own.

use journal_store::paths::DataDir;
use journal_store::state::StateDb;

use crate::watcher::store_error_text;

/// The stored value, if any. A `state.db` that is missing is not created by reading it; one that
/// cannot be read is an error, for the caller to log or to count as no value.
pub fn read(data: &DataDir, key: &str) -> Result<Option<String>, String> {
    if !data.state_db().exists() {
        return Ok(None);
    }
    StateDb::open(&data.state_db()).and_then(|s| s.setting(key)).map_err(|e| store_error_text(&e))
}

/// Stores the value, creating the data folder if needed. A failure is returned; the caller logs it.
pub fn write(data: &DataDir, key: &str, value: &str) -> Result<(), String> {
    data.create().map_err(|e| format!("data folder: {:?}", e.kind()))?;
    let mut state = StateDb::open(&data.state_db()).map_err(|e| store_error_text(&e))?;
    state.set_setting(key, value).map_err(|e| store_error_text(&e))
}
