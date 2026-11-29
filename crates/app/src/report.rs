//! The diagnostic report: one text for `--report` and for the feedback bundle, so the two never drift.
use journal_store::journal::Journal;
use journal_store::paths::DataDir;
use journal_store::state::StateDb;

use crate::watcher;

/// The report of the journal in `data`. A failure becomes one `report failed: …` line instead of an
/// error, so a feedback bundle still goes out with it. `running_app` picks the wording for a journal
/// that needs a rebuild: the running app is rebuilding it, `--report` asks for a start.
pub(crate) fn report_text(data: &DataDir, running_app: bool) -> String {
    let read = || -> journal_store::Result<String> {
        let Some(journal) = Journal::open(&data.journal_db())? else {
            return Ok(match (data.journal_db().exists(), running_app) {
                (false, _) => "no journal yet\n",
                (true, true) => "journal is being rebuilt\n",
                (true, false) => "journal needs a rebuild: start the app once\n",
            }
            .into());
        };
        let state = StateDb::open(&data.state_db())?;
        journal.report(&state.open_jobs()?)
    };
    read().unwrap_or_else(|e| format!("report failed: {}\n", watcher::store_error_text(&e)))
}
