use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use journal_store::paths::DataDir;
use journal_store::state::StateDb;
use journal_core::roster::Roster;
use journal_store::views::{
    CharSort, CharacterDetail, CharactersView, Face, HistoryFilter, HistoryPage, HomeView, HomeWindow, LabSessionsPage, Range, Reader,
    RivalDetail, RivalSort, RivalsView, RosterEntry, SetDetail, TeamRow, TrainingView, TrainingWindow, LAB_PAGE,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::runtime::{Clock, SystemClock};
use crate::startup::{self, RunKey, StartupView, UNAVAILABLE};
use crate::{applog, first_start, tray};
use crate::watcher::store_error_text;
use crate::window::OpenTimer;

/// Rows in one page of the history.
const PAGE_LIMIT: u32 = 100;

/// The journal opened for reading, or `None` while it is missing or being rebuilt. The caller drops
/// it before answering: an open connection would stop a rebuild from replacing the file on Windows.
pub(crate) fn views(data: &DataDir) -> Result<Option<Reader>, String> {
    Reader::open(&data.journal_db()).map_err(|e| store_error_text(&e))
}

/// A count only: no id and no path reach the log.
fn note_bad_rows(reader: &Reader) {
    let bad = reader.bad_rows();
    if bad > 0 {
        applog::warn(&format!("journal read skipped {bad} bad stored values"));
    }
}

fn history_for(data: &DataDir, before: Option<i64>, filter: Option<HistoryFilter>) -> Result<HistoryPage, String> {
    match views(data)? {
        Some(reader) => {
            let filter = filter.unwrap_or_default();
            let page = reader.history_page(before, PAGE_LIMIT, SystemClock.now(), &filter).map_err(|e| store_error_text(&e))?;
            note_bad_rows(&reader);
            Ok(page)
        }
        None => Ok(HistoryPage::rebuilding()),
    }
}

/// The top bar: who, since when, how many sets, the roster for the filters, and the tray status.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellView {
    pub player: Option<String>,
    pub since_ms: Option<i64>,
    pub sets: u32,
    pub roster: Vec<Face>,
    pub status: String,
    /// True for a placed copy that has not dismissed the first-start notice.
    pub first_start_notice: bool,
}

/// Never an error: without a readable journal (not tracking, none yet, being rebuilt) the bar
/// shows no player and no sets, and the roster comes from the app itself.
fn shell_for(data: Option<&DataDir>, status: String) -> ShellView {
    let facts = data.and_then(|d| views(d).ok().flatten()).and_then(|reader| {
        let facts = reader.shell_facts();
        note_bad_rows(&reader);
        facts.map_err(|e| applog::warn(&format!("shell facts: {}", store_error_text(&e)))).ok()
    });
    match facts {
        Some(f) => ShellView { player: f.player, since_ms: f.since_ms, sets: f.sets, roster: f.roster, status, first_start_notice: false },
        None => {
            let roster = Roster::bundled().champions().into_iter().map(|(slug, name)| Face { slug, name }).collect();
            ShellView { player: None, since_ms: None, sets: 0, roster, status, first_start_notice: false }
        }
    }
}

fn detail_for(data: &DataDir, series_id: &str) -> Result<Option<SetDetail>, String> {
    match views(data)? {
        Some(reader) => {
            let detail = reader.set_detail(series_id).map_err(|e| store_error_text(&e))?;
            note_bad_rows(&reader);
            Ok(detail)
        }
        None => Ok(None),
    }
}

/// The setting in `state.db` that holds the player's main team. `journal.db` is thrown away by a
/// rebuild; `state.db` is not, so the choice survives "Rebuild journal".
pub(crate) const MAIN_TEAM: &str = "main_team";

/// The stored main team, if any. A `state.db` that cannot be read counts as no choice made.
fn stored_main(data: &DataDir) -> Option<String> {
    if !data.state_db().exists() {
        return None;
    }
    StateDb::open(&data.state_db()).ok().and_then(|s| s.setting(MAIN_TEAM).ok().flatten())
}

fn home_for(data: &DataDir, window: &HomeWindow) -> Result<HomeView, String> {
    match views(data)? {
        Some(reader) => {
            let home = reader.home(window, stored_main(data).as_deref(), SystemClock.now()).map_err(|e| store_error_text(&e))?;
            note_bad_rows(&reader);
            Ok(home)
        }
        None => Ok(HomeView::empty()),
    }
}

fn teams_for(data: &DataDir) -> Result<Vec<TeamRow>, String> {
    match views(data)? {
        Some(reader) => reader.team_list(stored_main(data).as_deref()).map_err(|e| store_error_text(&e)),
        None => Ok(Vec::new()),
    }
}

/// Stores `team` as the main team. Refused, with nothing stored, for a team with no games.
fn set_main_for(data: &DataDir, team: &str) -> Result<(), String> {
    let known = match views(data)? {
        Some(reader) => reader.resolve_main(Some(team)).map_err(|e| store_error_text(&e))?.as_deref() == Some(team),
        None => false,
    };
    if !known {
        return Err("That team has no games yet.".to_string());
    }
    data.create().map_err(|e| format!("data folder: {:?}", e.kind()))?;
    let mut state = StateDb::open(&data.state_db()).map_err(|e| store_error_text(&e))?;
    state.set_setting(MAIN_TEAM, team).map_err(|e| store_error_text(&e))
}

/// Without a journal every character reads as not played yet.
fn characters_for(data: &DataDir, sort: CharSort) -> Result<CharactersView, String> {
    match views(data)? {
        Some(reader) => reader.characters(sort).map_err(|e| store_error_text(&e)),
        None => Ok(CharactersView {
            roster: Roster::bundled()
                .champions()
                .into_iter()
                .map(|(slug, name)| RosterEntry { key: slug.clone(), face: Face { slug, name }, played: false, badge: None })
                .collect(),
        }),
    }
}

fn character_for(data: &DataDir, slug: &str, range: Range) -> Result<Option<CharacterDetail>, String> {
    match views(data)? {
        Some(reader) => {
            let detail = reader.character_detail(slug, range, SystemClock.now()).map_err(|e| store_error_text(&e))?;
            note_bad_rows(&reader);
            Ok(detail)
        }
        None => Ok(None),
    }
}

/// Without a journal there is no one to list.
fn rivals_for(data: &DataDir, sort: RivalSort, all: bool, search: Option<&str>) -> Result<RivalsView, String> {
    match views(data)? {
        Some(reader) => {
            let view = reader.rivals(sort, all, search).map_err(|e| store_error_text(&e))?;
            note_bad_rows(&reader);
            Ok(view)
        }
        None => Ok(RivalsView { rivals: Vec::new(), under: 0 }),
    }
}

fn rival_for(data: &DataDir, id: &str, range: Range) -> Result<Option<RivalDetail>, String> {
    match views(data)? {
        Some(reader) => {
            let detail = reader.rival_detail(id, range, SystemClock.now()).map_err(|e| store_error_text(&e))?;
            note_bad_rows(&reader);
            Ok(detail)
        }
        None => Ok(None),
    }
}

fn training_for(data: &DataDir, range: Range, window: &TrainingWindow) -> Result<TrainingView, String> {
    match views(data)? {
        Some(reader) => {
            let view = reader
                .training(range, window, stored_main(data).as_deref(), SystemClock.now())
                .map_err(|e| store_error_text(&e))?;
            note_bad_rows(&reader);
            Ok(view)
        }
        None => Ok(TrainingView::empty(window)),
    }
}

fn lab_sessions_for(data: &DataDir, before: Option<i64>) -> Result<LabSessionsPage, String> {
    match views(data)? {
        Some(reader) => reader.lab_sessions(before, LAB_PAGE).map_err(|e| store_error_text(&e)),
        None => Ok(LabSessionsPage { rows: Vec::new(), next_before: None }),
    }
}

fn data_of(app: &AppHandle) -> Result<DataDir, String> {
    app.try_state::<DataDir>().map(|d| d.inner().clone()).ok_or_else(|| "not tracking".to_string())
}

/// One page of the history, newest first. `async` makes Tauri run it on its worker pool: a plain
/// command would run on the main thread and a slow query would freeze the tray and the window.
#[tauri::command(async)]
pub fn history_page(app: AppHandle, before: Option<i64>, filter: Option<HistoryFilter>) -> Result<HistoryPage, String> {
    history_for(&data_of(&app)?, before, filter)
}

#[tauri::command(async)]
pub fn shell_view(app: AppHandle) -> Result<ShellView, String> {
    let data = app.try_state::<DataDir>();
    let mut view = shell_for(data.as_deref(), tray::last_status());
    // Without a tracked data folder the choice could not be stored, so the notice would stay for good.
    if let (Some(data), Some(placement)) = (data.as_deref(), app.try_state::<Placement>()) {
        view.first_start_notice = first_start::notice(placement.placed(), first_start::dismissed_this_run(), || first_start::stored(data));
    }
    Ok(view)
}

#[tauri::command(async)]
pub fn dismiss_first_start_notice(app: AppHandle) -> Result<(), String> {
    first_start::mark_dismissed_this_run();
    let stored = data_of(&app).and_then(|data| first_start::dismiss(&data));
    if let Err(e) = &stored {
        applog::warn(&format!("first-start notice: not stored ({e}); it shows again at the next start"));
    }
    stored
}

#[tauri::command(async)]
pub fn set_detail(app: AppHandle, series_id: String) -> Result<Option<SetDetail>, String> {
    detail_for(&data_of(&app)?, &series_id)
}

#[tauri::command(async)]
pub fn home_view(app: AppHandle, window: HomeWindow) -> Result<HomeView, String> {
    home_for(&data_of(&app)?, &window)
}

#[tauri::command(async)]
pub fn team_list(app: AppHandle) -> Result<Vec<TeamRow>, String> {
    teams_for(&data_of(&app)?)
}

#[tauri::command(async)]
pub fn set_main_team(app: AppHandle, team: String) -> Result<(), String> {
    set_main_for(&data_of(&app)?, &team)
}

#[tauri::command(async)]
pub fn training_view(app: AppHandle, range: Range, window: TrainingWindow) -> Result<TrainingView, String> {
    training_for(&data_of(&app)?, range, &window)
}

#[tauri::command(async)]
pub fn lab_sessions_page(app: AppHandle, before: Option<i64>) -> Result<LabSessionsPage, String> {
    lab_sessions_for(&data_of(&app)?, before)
}

#[tauri::command(async)]
pub fn characters_view(app: AppHandle, sort: CharSort) -> Result<CharactersView, String> {
    characters_for(&data_of(&app)?, sort)
}

#[tauri::command(async)]
pub fn character_detail(app: AppHandle, slug: String, range: Range) -> Result<Option<CharacterDetail>, String> {
    character_for(&data_of(&app)?, &slug, range)
}

#[tauri::command(async)]
pub fn rivals_view(app: AppHandle, sort: RivalSort, all: bool, search: Option<String>) -> Result<RivalsView, String> {
    rivals_for(&data_of(&app)?, sort, all, search.as_deref())
}

#[tauri::command(async)]
pub fn rival_detail(app: AppHandle, id: String, range: Range) -> Result<Option<RivalDetail>, String> {
    rival_for(&data_of(&app)?, &id, range)
}

/// Where the running exe sits and whether the test-folder variables are set. Fixed for the process.
pub struct Placement {
    pub exe: PathBuf,
    pub overridden: bool,
}

impl Placement {
    pub fn placed(&self) -> bool {
        startup::is_placed(&self.exe, self.overridden)
    }
}

/// Runs one start-with-Windows step. A copy that is not placed answers `available: false` without
/// opening `state.db` or reaching the registry.
fn with_startup(
    app: &AppHandle,
    step: impl FnOnce(&RunKey, &mut StateDb, &Placement, &mut dyn FnMut(&str)) -> StartupView,
) -> Result<StartupView, String> {
    let Some(placement) = app.try_state::<Placement>() else { return Ok(UNAVAILABLE) };
    if !placement.placed() {
        return Ok(UNAVAILABLE);
    }
    let data = data_of(app)?;
    data.create().map_err(|e| format!("data folder: {:?}", e.kind()))?;
    let mut state = StateDb::open(&data.state_db()).map_err(|e| store_error_text(&e))?;
    Ok(step(&RunKey, &mut state, &placement, &mut |m| applog::warn(m)))
}

/// Whether the switch was on at the last completed read or switch. The tray check is only ever set
/// from it, and holding its lock runs the steps one at a time, so a tray click and the window's
/// `Turn off` at once cannot leave the check showing the older answer.
static LAST_ON: Mutex<bool> = Mutex::new(false);

/// Runs a step, sets the tray check from its answer (or, when it failed, from the last good one),
/// and with `announce` tells the window to read the switch again.
fn startup_step(
    app: &AppHandle,
    announce: bool,
    step: impl FnOnce(&RunKey, &mut StateDb, &Placement, &mut dyn FnMut(&str)) -> StartupView,
) -> Result<StartupView, String> {
    let mut last = LAST_ON.lock().unwrap_or_else(PoisonError::into_inner);
    let result = with_startup(app, step);
    if let Ok(view) = &result {
        *last = view.on;
    }
    tray::set_startup(app, *last);
    if announce && app.emit("startup-changed", ()).is_err() {
        applog::error("startup event failed");
    }
    result
}

/// At start, on its own thread. Failures are logged; tracking does not wait for this.
pub fn apply_startup(app: &AppHandle) {
    let applied = startup_step(app, true, |key, state, p, _| startup::apply_at_start(key, state, &p.exe, p.overridden));
    if let Err(e) = applied {
        applog::warn(&format!("start with Windows: {e}"));
    }
}

/// The tray switch and `set_startup` both come here.
pub fn switch_startup(app: &AppHandle, on: bool) -> Result<StartupView, String> {
    startup_step(app, true, |key, state, p, warn| startup::set(key, state, &p.exe, p.overridden, on, warn))
}

#[tauri::command(async)]
pub fn startup_view(app: AppHandle) -> Result<StartupView, String> {
    // Not announced: the window asks for this when it is told of a change.
    startup_step(&app, false, |key, state, p, warn| startup::view(key, state, &p.exe, p.overridden, warn))
}

#[tauri::command(async)]
pub fn set_startup(app: AppHandle, on: bool) -> Result<StartupView, String> {
    switch_startup(&app, on)
}

#[tauri::command(async)]
pub fn dismiss_startup_notice(app: AppHandle) -> Result<StartupView, String> {
    startup_step(&app, false, |key, state, p, warn| startup::dismiss_notice(key, state, &p.exe, p.overridden, warn))
}

/// Called by the UI after its first paint. Returns milliseconds since the window was created
/// and appends the same figure to the skeleton diagnostics log of the tracked data folder.
#[tauri::command]
pub fn ui_ready(app: AppHandle) -> Result<u64, String> {
    let timer = app.try_state::<OpenTimer>().ok_or("no window timer")?;
    let (started, cold) = (*timer.0.lock().unwrap()).ok_or("window timer not set")?;
    let ms = Instant::now().duration_since(started).as_millis() as u64;
    let data = app.try_state::<DataDir>();
    append_log(data.as_deref(), &format!("first_paint_ms={ms} cold={cold}")).map_err(|e| e.to_string())?;
    Ok(ms)
}

/// `data` is the folder the app tracks into, managed only once the start went through (the old
/// data folder moved, or there was none). Without it nothing is written: creating the real folder
/// here would leave a new, empty one beside the old data.
fn append_log(data: Option<&DataDir>, line: &str) -> std::io::Result<()> {
    let Some(data) = data else { return Ok(()) };
    let dir = data.diagnostics();
    fs::create_dir_all(&dir)?;
    let mut file = OpenOptions::new().create(true).append(true).open(dir.join("skeleton.log"))?;
    writeln!(file, "{line}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use journal_core::ids::LogTime;
    use journal_store::rebuild::rebuild;
    use journal_store::runlog::{RunHeader, RunLog, RunSink};
    use journal_store::state::StateDb;

    use journal_store::views::{HistoryFilter, ResultFilter};

    use crate::testkit::{fixture_lines, fixture_names, fixture_summaries, last_time, time_of, FIXTURE_SELF};

    #[test]
    fn the_paint_time_is_written_only_into_a_tracked_data_folder() {
        let tmp = tempfile::tempdir().unwrap();
        // Not tracking (a refused start, or an old data folder that could not move): no folder is
        // made and nothing is written, wherever the real folders would be.
        append_log(None, "first_paint_ms=1 cold=true").unwrap();
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
        let data = DataDir::at(tmp.path().join("data"));
        append_log(Some(&data), "first_paint_ms=2 cold=false").unwrap();
        let text = std::fs::read_to_string(data.diagnostics().join("skeleton.log")).unwrap();
        assert_eq!(text, "first_paint_ms=2 cold=false\n");
    }

    #[test]
    fn no_journal_reads_as_rebuilding() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        let page = history_for(&data, None, None).unwrap();
        assert!(page.rebuilding);
        assert!(page.rows.is_empty());
        assert!(detail_for(&data, "ed8451e9-6889-4f14-8469-26190665bbe1").unwrap().is_none());
    }

    #[test]
    fn a_fixture_journal_is_served() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let page = history_for(&data, None, None).unwrap();
        assert!(!page.rebuilding);
        assert_eq!(page.rows.len(), 33);
        let detail = detail_for(&data, "ed8451e9-6889-4f14-8469-26190665bbe1").unwrap().expect("the 22-game set");
        assert_eq!(detail.tiles.len(), 22);
    }

    #[test]
    fn a_filter_narrows_the_history() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let all = history_for(&data, None, None).unwrap().rows;
        let losses = HistoryFilter { result: Some(ResultFilter::Loss), ..HistoryFilter::default() };
        let rows = history_for(&data, None, Some(losses)).unwrap().rows;
        assert!(!rows.is_empty() && rows.len() < all.len());
        assert!(rows.iter().all(|r| r.outcome == journal_store::views::Outcome::Loss));
        // No filter and an empty one answer the same as before filters existed.
        assert_eq!(history_for(&data, None, Some(HistoryFilter::default())).unwrap().rows, all);
    }

    #[test]
    fn the_shell_never_fails_without_a_journal() {
        let tmp = tempfile::tempdir().unwrap();
        // Not tracking at all.
        let view = shell_for(None, "Problem: LOCALAPPDATA is not set".into());
        assert_eq!((view.player.as_deref(), view.since_ms, view.sets), (None, None, 0));
        assert_eq!(view.status, "Problem: LOCALAPPDATA is not set");
        assert!(!view.roster.is_empty(), "the roster needs no journal");
        // Tracking, no journal yet.
        let data = DataDir::at(tmp.path());
        let view = shell_for(Some(&data), "Watching".into());
        assert_eq!((view.player.as_deref(), view.sets, view.status.as_str()), (None, 0, "Watching"));
        // A journal being rebuilt (not marked complete) reads the same.
        std::fs::write(data.journal_db(), b"not a database").unwrap();
        let view = shell_for(Some(&data), "Game running".into());
        assert_eq!((view.sets, view.status.as_str()), (0, "Game running"));
    }

    #[test]
    fn the_shell_of_a_fixture_journal() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let view = shell_for(Some(&data), "Watching".into());
        assert_eq!(view.sets, 33);
        assert!(view.since_ms.is_some());
        let json = serde_json::to_value(&view).unwrap();
        let mut keys: Vec<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["firstStartNotice", "player", "roster", "sets", "sinceMs", "status"]);
    }

    /// The fixtures' last day (Sunday 2026-11-08, UTC) and its week.
    fn fixtures_window() -> HomeWindow {
        const DAY: i64 = 86_400_000;
        const SUNDAY: i64 = 1_794_096_000_000;
        HomeWindow { today: (SUNDAY, SUNDAY + DAY), week: (0..8).map(|i| SUNDAY - 6 * DAY + i * DAY).collect() }
    }

    #[test]
    fn the_main_team_is_stored_and_outlives_a_rebuild() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        assert_eq!(stored_main(&data), None);
        set_main_for(&data, "lux+thresh").unwrap();
        assert_eq!(stored_main(&data).as_deref(), Some("lux+thresh"));
        let home = home_for(&data, &fixtures_window()).unwrap();
        assert!(home.main.as_ref().is_some_and(|m| m.row.team == "lux+thresh" && m.row.main));
        let state = StateDb::open(&data.state_db()).unwrap();
        drop(rebuild(&data, &state).unwrap());
        drop(state);
        assert_eq!(stored_main(&data).as_deref(), Some("lux+thresh"));
        assert!(teams_for(&data).unwrap()[0].main);
    }

    #[test]
    fn a_team_with_no_games_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        assert_eq!(set_main_for(&data, "ahri+akali"), Err("That team has no games yet.".to_string()));
        assert_eq!(stored_main(&data), None);
        let empty = tempfile::tempdir().unwrap();
        let none = DataDir::at(empty.path());
        assert!(set_main_for(&none, "lux+thresh").is_err());
        assert!(!none.state_db().exists(), "nothing stored, no folder made");
    }

    #[test]
    fn no_journal_gives_the_empty_shapes() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        assert_eq!(home_for(&data, &fixtures_window()).unwrap(), HomeView::empty());
        assert!(teams_for(&data).unwrap().is_empty());
        let roster = characters_for(&data, CharSort::Games).unwrap().roster;
        assert_eq!(roster.len(), 18);
        assert!(roster.iter().all(|e| !e.played && e.badge.is_none()));
        assert_eq!(character_for(&data, "lux", Range::All).unwrap(), None);
    }

    #[test]
    fn the_fixture_journal_serves_home_and_characters() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let home = home_for(&data, &fixtures_window()).unwrap();
        assert_eq!(home.sets_total, 33);
        assert_eq!(teams_for(&data).unwrap().len(), 1);
        let lux = character_for(&data, "lux", Range::All).unwrap().unwrap();
        assert_eq!(lux.games, "33-27");
        assert_eq!(characters_for(&data, CharSort::Games).unwrap().roster[0].face.slug, "lux");
    }

    /// The fixtures' week (Monday 2026-11-02 UTC) and November 2026, in UTC day boundaries.
    fn fixtures_training_window() -> TrainingWindow {
        let nov1 = 1_793_491_200_000;
        TrainingWindow { week: (nov1 + DAY, nov1 + 8 * DAY), month: (0..=30).map(|i| nov1 + i * DAY).collect() }
    }
    const DAY: i64 = 86_400_000;

    #[test]
    fn a_lab_only_team_can_be_main() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        set_main_for(&data, "?+sett").unwrap();
        let home = home_for(&data, &fixtures_window()).unwrap();
        let main = home.main.expect("the card of a lab-only team");
        assert_eq!(main.row.team, "?+sett");
        assert_eq!((main.row.games.as_str(), main.row.sets.as_str(), main.row.games_record.as_str()), ("0", "0-0", "0-0"));
        assert_eq!(main.row.lab.as_deref(), Some("7m"));
        let training = training_for(&data, Range::All, &fixtures_training_window()).unwrap();
        let sett = training.rows.iter().find(|r| r.team == "?+sett").unwrap();
        assert!(sett.main);
    }

    #[test]
    fn the_fixture_journal_serves_training() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let v = training_for(&data, Range::All, &fixtures_training_window()).unwrap();
        let cards: Vec<(&str, &str)> = v.cards.iter().map(|c| (c.team.as_str(), c.lab.as_str())).collect();
        assert_eq!(cards, [("lux+thresh", "2h 31m"), ("blitzcrank+jinx", "41m")]);
        assert_eq!(v.sessions_total, 11, "15 training games in 11 series");
        assert_eq!(v.all_time, "3h 34m");
        let page = lab_sessions_for(&data, None).unwrap();
        assert_eq!(page.rows.len(), 11);
        assert_eq!(page.next_before, None);
    }

    #[test]
    fn no_journal_gives_the_empty_training() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        let window = fixtures_training_window();
        assert_eq!(training_for(&data, Range::All, &window).unwrap(), TrainingView::empty(&window));
        assert_eq!(lab_sessions_for(&data, None).unwrap(), LabSessionsPage { rows: vec![], next_before: None });
    }

    #[test]
    fn a_character_filter_can_ask_for_the_owner_s_side() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let mine = HistoryFilter { character: Some("lux".into()), mine: true, ..HistoryFilter::default() };
        let rows = history_for(&data, None, Some(mine)).unwrap().rows;
        // The six sets with a recorded game, all played as Lux + Thresh.
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().all(|r| r.my_faces.iter().any(|f| f.slug == "lux")));
        let theirs = HistoryFilter { character: Some("ekko".into()), ..HistoryFilter::default() };
        assert!(!history_for(&data, None, Some(theirs)).unwrap().rows.is_empty(), "either side");
        let mine_ekko = HistoryFilter { character: Some("ekko".into()), mine: true, ..HistoryFilter::default() };
        assert!(history_for(&data, None, Some(mine_ekko)).unwrap().rows.is_empty(), "he never played Ekko");
    }

    /// Every fixture log as a closed run and every fixture summary as a raw summary, derived into a journal.
    fn fixture_journal(root: &std::path::Path) -> DataDir {
        let data = DataDir::at(root);
        data.create().unwrap();
        for (index, name) in fixture_names().iter().enumerate() {
            let lines = fixture_lines(name);
            let (first, last) = (time_of(&lines[0]), last_time(&lines));
            let mut log = RunLog::open(&data.logs()).unwrap();
            log.start(RunHeader { file_id: index as u64 + 1, start: 0, opened_at: first }).unwrap();
            for (i, line) in lines.iter().enumerate() {
                log.append((i as u64 + 1) * 100, line).unwrap();
            }
            log.sync().unwrap();
            log.close(LogTime(last.0 + 1), true).unwrap();
        }
        for (id, bytes) in fixture_summaries() {
            std::fs::write(data.summaries_dir().join(format!("{id}.summary")), bytes).unwrap();
        }
        let mut state = StateDb::open(&data.state_db()).unwrap();
        state.add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
        // The Reader below must be the only thing holding the file, so the journal is dropped here.
        drop(rebuild(&data, &state).unwrap());
        data
    }
}
