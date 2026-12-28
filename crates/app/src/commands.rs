use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, PoisonError,
    },
    time::Instant,
};

use journal_store::marks::Shown;
use journal_store::paths::DataDir;
use journal_store::state::{StateDb, PAST_TOLD};
use journal_core::ids::LogTime;
use journal_core::roster::Roster;
use journal_core::tourney::NOT_A_PROFILE;
use journal_store::views::{dispatch, AccountRow, Face, Reader, SeriesName, ViewCtx};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::handover::{self, Handover};
use crate::lang::Lang;
use crate::runtime::{Clock, Status, SystemClock};
use crate::startup::{self, RunKey, StartupView, UNAVAILABLE};
use crate::{applog, feedback, first_start, lang, link, main_team, past_games, startgg, tray, trouble, update};
use crate::watcher::{store_error_text, WatcherHandle};
use crate::window::OpenTimer;
use crate::worker::poke;

const PAGE_LIMIT: u32 = 100;
/// Fewer past games than this come in without a word.
const PAST_TO_TELL: u32 = 20;

/// The journal opened for reading, or `None` while it is missing or being rebuilt. The caller drops
/// it before answering: an open connection would stop a rebuild from replacing the file on Windows.
fn views_in(data: &DataDir, lang: Lang) -> Result<Option<Reader>, String> {
    let reader = Reader::open(&data.journal_db()).map_err(|e| store_error_text(&e))?;
    Ok(reader.map(|mut reader| {
        reader.use_lang(lang);
        reader
    }))
}

/// Whose data a command reads: the data folder, and the account asked for (`None`: the account
/// that played last). An account that is asked for but is not in the journal reads as `None`.
#[derive(Clone, Copy)]
struct Scope<'a> {
    data: &'a DataDir,
    account: Option<&'a str>,
}

impl Scope<'_> {
    /// Worded in the app's current language.
    fn views(self) -> Result<Option<Reader>, String> {
        let Some(reader) = views_in(self.data, lang::current())? else { return Ok(None) };
        // A reader opens on the account that played last.
        if let Some(asked) = self.account {
            let account = reader.resolve_account(Some(asked)).map_err(|e| store_error_text(&e))?;
            reader.use_account(&account).map_err(|e| store_error_text(&e))?;
        }
        Ok(Some(reader))
    }
}

/// The account a reader is on; a journal that cannot say reads as the empty account.
fn account_of(reader: &Reader) -> String {
    reader.account().unwrap_or_default()
}

/// A count only: no id and no path reach the log.
fn note_bad_rows(reader: &Reader) {
    let bad = reader.bad_rows();
    if bad > 0 {
        applog::warn(&format!("journal read skipped {bad} bad stored values"));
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
    /// What the status is, for the parts of the bar that change with it.
    pub status_kind: StatusKind,
    /// True for a placed copy that has not dismissed the first-start notice.
    pub first_start_notice: bool,
    /// Games the linked account gave that the player was not told of yet; 0 while they are too few to tell.
    pub past_games: u32,
    /// The account the facts above are for; empty while the journal does not know whose it is.
    pub account: String,
    /// Every account in the journal, the one that played last first. With fewer than two the top
    /// bar shows no picker.
    pub accounts: Vec<AccountRow>,
    /// The copy has somewhere to send a report: the top bar shows Report a bug.
    pub can_feedback: bool,
    /// Trouble worth a bug report, for the strip under the top bar; none during a game.
    pub trouble: Option<trouble::Trouble>,
    /// A newer version waiting to be installed, for the strip under the trouble strip; none during a
    /// game or for a day after its ×.
    pub update: Option<update::UpdateOffer>,
    /// The tournament series with sets of this account, the newest first.
    pub series: Vec<SeriesName>,
    /// There is somewhere to ask for bracket sets, and no start.gg profile to ask for.
    pub startgg_to_connect: bool,
    /// The start.gg profile connected, `null` for none. Left out when that could not be read: the window keeps what it knew.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startgg: Option<Option<Shown>>,
    /// Another number when the bracket sets are others.
    pub marks: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusKind {
    Watching,
    GameRunning,
    Fetching,
    Problem,
}

impl StatusKind {
    fn of(status: &Status) -> StatusKind {
        match status {
            Status::Watching => StatusKind::Watching,
            Status::GameRunning => StatusKind::GameRunning,
            Status::Fetching => StatusKind::Fetching,
            Status::Problem(_) => StatusKind::Problem,
        }
    }
}

/// Never an error: without a readable journal (not tracking, none yet, being rebuilt) the bar
/// shows no player and no sets, and the roster comes from the app itself.
fn shell_for(data: Option<&DataDir>, status: &Status, lang: Lang, account: Option<&str>) -> ShellView {
    let (status_kind, status) = (StatusKind::of(status), tray::status_text(status, lang));
    let read = data.and_then(|d| Scope { data: d, account }.views().ok().flatten()).and_then(|reader| {
        let read = reader.shell_facts().and_then(|facts| Ok((facts, reader.accounts()?, account_of(&reader), reader.past_games()?)));
        note_bad_rows(&reader);
        read.map_err(|e| applog::warn(&format!("shell facts: {}", store_error_text(&e)))).ok()
    });
    match read {
        Some((f, accounts, account, past)) => ShellView {
            player: f.player,
            since_ms: f.since_ms,
            sets: f.sets,
            roster: f.roster,
            status,
            status_kind,
            first_start_notice: false,
            past_games: data.map_or(0, |data| past_untold(data, past)),
            account,
            accounts,
            can_feedback: false,
            trouble: None,
            update: None,
            series: f.series,
            startgg_to_connect: false,
            startgg: None,
            marks: f.marks,
        },
        None => {
            let roster = Roster::bundled().champions().into_iter().map(|(slug, name)| Face { slug, name }).collect();
            ShellView {
                player: None,
                since_ms: None,
                sets: 0,
                roster,
                status,
                status_kind,
                first_start_notice: false,
                past_games: 0,
                account: String::new(),
                accounts: Vec::new(),
                can_feedback: false,
                trouble: None,
                update: None,
                series: Vec::new(),
                startgg_to_connect: false,
                startgg: None,
                marks: 0,
            }
        }
    }
}

/// Of `past` games, those the player was not told of. A `state.db` that cannot be read hides the line.
fn past_untold(data: &DataDir, past: u32) -> u32 {
    if past < PAST_TO_TELL {
        return 0;
    }
    let told = link::open_state(data).and_then(|state| {
        let Some(state) = state else { return Ok(past) };
        // Unlinked: they only wait for a game to end to be gone.
        let is_linked = state.link_key().map_err(|e| store_error_text(&e))?.is_some();
        let told = state.setting(PAST_TOLD).map_err(|e| store_error_text(&e))?;
        Ok(if is_linked { told.and_then(|told| told.parse().ok()).unwrap_or(0) } else { past })
    });
    let told = match told {
        Ok(told) => told,
        Err(e) => {
            applog::warn(&format!("past games: what was told is not known: {e}"));
            past
        }
    };
    let untold = past.saturating_sub(told);
    if untold < PAST_TO_TELL { 0 } else { untold }
}

fn past_told(scope: Scope) -> Result<(), String> {
    let Some(reader) = scope.views()? else { return Ok(()) };
    let past = reader.past_games().map_err(|e| store_error_text(&e))?;
    crate::settings::write(scope.data, PAST_TOLD, &past.to_string())
}

/// A `state.db` that cannot be read counts as no choice made.
fn stored_main(data: &DataDir, account: &str) -> Option<String> {
    main_team::stored(&link::open_state(data).ok()??, account).ok()?
}

/// Stores `team` as the main team of the scope's account. Refused, with nothing stored, for a team with no games.
fn set_main_for(scope: Scope, team: &str) -> Result<(), String> {
    let (known, account) = match scope.views()? {
        Some(reader) => {
            let known = reader.has_team(team).map_err(|e| store_error_text(&e))?;
            (known, account_of(&reader))
        }
        None => (false, String::new()),
    };
    if !known {
        return Err("That team has no games yet.".to_string());
    }
    crate::settings::write(scope.data, &main_team::main_key(&account), team)
}

fn data_of(app: &AppHandle) -> Result<DataDir, String> {
    app.try_state::<DataDir>().map(|d| d.inner().clone()).ok_or_else(|| "not tracking".to_string())
}

/// One read view by name, for the account `args` names.
fn view_in(data: &DataDir, name: &str, args: &Value) -> Result<Value, String> {
    // A wrong-typed account is refused: read as none, it would answer with another account's data.
    let account: Option<String> = serde_json::from_value(args.get("account").cloned().unwrap_or_default())
        .map_err(|e| format!("{name}: bad account: {e}"))?;
    let scope = Scope { data, account: account.as_deref() };
    let reader = scope.views()?;
    let main_team = |account: &str| stored_main(data, account);
    let ctx = ViewCtx { now: SystemClock.now(), page_size: PAGE_LIMIT, main_team: &main_team, games_from: LogTime(0) };
    let view = dispatch(&ctx, reader.as_ref(), name, args).map_err(|e| store_error_text(&e));
    if let Some(reader) = &reader {
        note_bad_rows(reader);
    }
    view
}

/// `async` makes Tauri run it on its worker pool: a plain command would run on the main thread and a
/// slow query would freeze the tray and the window.
#[tauri::command(async)]
pub fn view(app: AppHandle, name: String, args: Value) -> Result<Value, String> {
    view_in(&data_of(&app)?, &name, &args)
}

#[tauri::command(async)]
pub fn shell_view(app: AppHandle, account: Option<String>) -> Result<ShellView, String> {
    let data = app.try_state::<DataDir>();
    let placement = app.try_state::<Placement>();
    let placed = placement.as_ref().is_some_and(|p| p.placed());
    let (status, lang) = (tray::last_status(), lang::current());
    let mut view = shell_for(data.as_deref(), &status, lang, account.as_deref());
    view.can_feedback = feedback::can_send(placed);
    view.trouble = trouble::current(&status, view.can_feedback, lang);
    view.update = app.try_state::<update::Updates>().and_then(|updates| updates.offer(trouble::game_active(), lang));
    if let Some(data) = data.as_deref() {
        if let Some(info) = startgg::read_info(data, link_site(&app).is_some()) {
            view.startgg_to_connect = info.can_connect && info.nothing_connected();
            view.startgg = Some(info.startgg);
        }
    }
    // Without a tracked data folder the choice could not be stored, so the notice would stay for good.
    if let (Some(data), Some(_)) = (data.as_deref(), placement) {
        view.first_start_notice = first_start::notice(placed, first_start::dismissed_this_run(), || first_start::stored(data));
    }
    Ok(view)
}

/// The update strip's `Install and restart`: the tray's install, through the same machine, so
/// however many clicks it is one install. The window comes back after it.
#[tauri::command(async)]
pub fn install_update(app: AppHandle) {
    update::install_from_window(&app);
}

/// The answer arrives as `update-changed`.
#[tauri::command(async)]
pub fn check_for_updates(app: AppHandle) -> Result<(), String> {
    let event = update::window_check(app.try_state::<update::Updates>().is_some())?;
    update::send(&app, event);
    Ok(())
}

#[tauri::command(async)]
pub fn about_info(app: AppHandle) -> update::AboutInfo {
    match app.try_state::<update::Updates>() {
        Some(updates) => updates.about(),
        None => update::about_view(env!("CARGO_PKG_VERSION"), None),
    }
}

/// The update strip's ×: hidden for a day, then shown again while the update still waits.
#[tauri::command(async)]
pub fn dismiss_update(app: AppHandle) {
    if let Some(updates) = app.try_state::<update::Updates>() {
        updates.dismiss();
    }
}

/// The strip's ×: that reason (by its id) stays hidden for the rest of this run.
#[tauri::command(async)]
pub fn dismiss_trouble(id: String) {
    trouble::dismiss(&id);
}

/// True once after the tray's Report a bug: the window then opens the dialog.
#[tauri::command(async)]
pub fn take_feedback_request() -> bool {
    feedback::take_request()
}

#[tauri::command(async)]
pub fn take_about_request() -> bool {
    tray::take_about_request()
}

/// Sends one bug report and answers why, as a kind, when it did not go out.
/// A copy with no target (not placed, and no test address in a test build) sends nothing.
#[tauri::command(async)]
pub fn send_feedback(app: AppHandle, message: String) -> Result<(), feedback::FeedbackError> {
    use journal_sources::feedback::send;
    let placed = app.try_state::<Placement>().is_some_and(|p| p.placed());
    let Some(url) = feedback::target(placed) else {
        return Err(feedback::FeedbackError::of(feedback::FeedbackKind::NoTarget));
    };
    let data = app.try_state::<DataDir>().map(|d| d.inner().clone());
    let not_tracking = tray::not_tracking_reason(&tray::last_status());
    let body = feedback::bundle(&message, data.as_ref().ok_or(not_tracking.as_str()), &feedback::windows_version())?;
    match send(&url, &body, std::time::Duration::from_secs(20)) {
        Ok(()) => {
            applog::info("feedback sent");
            Ok(())
        }
        Err(e) => {
            applog::warn(&format!("feedback not sent: {e:?}"));
            Err(e.into())
        }
    }
}

/// Where this copy sends which games make up each set, if it may and has a data folder.
fn link_site(app: &AppHandle) -> Option<link::Site> {
    app.try_state::<DataDir>()?;
    link::target(app.try_state::<Placement>().is_some_and(|p| p.placed())).map(link::Site)
}

/// For About as it opens: the server is asked too, and `link-changed` or `startgg-changed` follows when it says otherwise.
#[tauri::command(async)]
pub fn link_info(app: AppHandle) -> link::LinkInfo {
    poke(&app, link::Wake::Looked);
    poke(&app, startgg::Wake::Asked);
    link_now(&app)
}

fn link_now(app: &AppHandle) -> link::LinkInfo {
    let state = data_of(app).and_then(|data| link::open_state(&data)).ok().flatten();
    let mut info = app.state::<Handover>().over(link::info(state.as_ref(), link_site(app).is_some()));
    if let (link::LinkState::Linked, Some(said)) = (info.state, app.try_state::<PastSaid>()) {
        info.past = *said.0.lock().unwrap_or_else(PoisonError::into_inner);
    }
    info
}

/// With no window open nothing listens, and that is fine.
pub(crate) fn tell(app: &AppHandle, event: &str) {
    if app.emit(event, ()).is_err() {
        applog::error(&format!("the event {event} failed"));
    }
}

/// What an attempt to link uses when it is not a test.
struct Desk {
    app: AppHandle,
    data: DataDir,
    site: link::Site,
}

impl handover::World for Desk {
    fn now_ms(&self) -> i64 {
        SystemClock.now().0
    }

    fn open(&self, address: &str) -> Result<(), String> {
        handover::open_browser(address)
    }

    fn link(&self, code: &str, secret: &str) -> Result<(), String> {
        let mut state = StateDb::open(&self.data.state_db()).map_err(|e| store_error_text(&e))?;
        link::link(&mut state, &self.site, code, secret, &std::env::var("COMPUTERNAME").unwrap_or_default())
    }

    fn tell(&self) {
        tell(&self.app, "link-changed");
    }

    fn linked(&self) {
        poke(&self.app, link::Wake::Changed);
        poke(&self.app, past_games::Wake::Linked);
    }
}

/// What the thread that fetches the past games said last, for About.
#[derive(Default)]
pub(crate) struct PastSaid(Mutex<past_games::Said>);

/// Where the past games go to when it is not a test.
pub(crate) struct Shelf(pub AppHandle);

impl past_games::World for Shelf {
    fn settle(&self) {
        settle_past(&self.0);
    }

    fn say(&self, said: past_games::Said) {
        if let Some(last) = self.0.try_state::<PastSaid>() {
            *last.0.lock().unwrap_or_else(PoisonError::into_inner) = said;
        }
        // Not `link-changed`: it makes About ask the site, once for every few games here.
        if self.0.emit("past-games", said).is_err() {
            applog::error("the event past-games failed");
        }
    }

    fn refused(&self) {
        tell(&self.0, "link-changed");
    }
}

/// Opens the browser on the question and waits for its answer; `link-changed` follows each time the attempt moves on.
#[tauri::command(async)]
pub fn link_pc(app: AppHandle) -> Result<link::LinkInfo, String> {
    if let Some(site) = link_site(&app) {
        let address = link::site_of(&site.0).to_string();
        let desk = Desk { app: app.clone(), data: data_of(&app)?, site };
        app.state::<Handover>().start(&address, desk);
    }
    Ok(link_now(&app))
}

#[tauri::command(async)]
pub fn cancel_link(app: AppHandle) -> link::LinkInfo {
    app.state::<Handover>().cancel();
    link_now(&app)
}

#[tauri::command(async)]
pub fn unlink_pc(app: AppHandle) -> Result<link::LinkInfo, String> {
    let site = link_site(&app);
    if let Some(mut state) = link::open_state(&data_of(&app)?)? {
        link::unlink(&mut state, site.as_ref())?;
        applog::info("link: unlinked");
        settle_past(&app);
    }
    poke(&app, link::Wake::Changed);
    poke(&app, past_games::Wake::Linked);
    Ok(link_now(&app))
}

#[tauri::command(async)]
pub fn startgg_info(app: AppHandle) -> Result<startgg::StartggInfo, String> {
    Ok(startgg::info(&data_of(&app)?, link_site(&app).is_some()))
}

/// Connect and Disconnect, as often as they were pressed: an answer that takes long is dropped after another press.
static STARTGG_PRESSES: AtomicU64 = AtomicU64::new(0);

/// Connects a start.gg profile, in place of the one there is. `"not a profile"` is the one error the window words.
#[tauri::command(async)]
pub fn connect_startgg(app: AppHandle, link: String) -> Result<startgg::StartggInfo, String> {
    let site = link_site(&app).ok_or("nowhere to ask")?;
    let press = STARTGG_PRESSES.fetch_add(1, Ordering::SeqCst) + 1;
    let newest = || STARTGG_PRESSES.load(Ordering::SeqCst) == press;
    startgg_changed(&app, |data| startgg::connect(data, &site, &link, newest))
}

#[tauri::command(async)]
pub fn leave_startgg(app: AppHandle) -> Result<startgg::StartggInfo, String> {
    STARTGG_PRESSES.fetch_add(1, Ordering::SeqCst);
    startgg_changed(&app, startgg::leave)
}

/// "Not this one" on a set's bracket set, and its undo.
#[tauri::command(async)]
pub fn mark_startgg(app: AppHandle, bracket_set: i64, undo: bool) -> Result<startgg::StartggInfo, String> {
    startgg_changed(&app, |data| startgg::mark(data, bracket_set, undo))
}

fn startgg_changed(app: &AppHandle, work: impl FnOnce(&DataDir) -> Result<bool, String>) -> Result<startgg::StartggInfo, String> {
    let moved = work(&data_of(app)?).inspect_err(|why| {
        if why != NOT_A_PROFILE {
            applog::warn(&format!("start.gg: not done: {why}"));
        }
    })?;
    if moved {
        put_marks(app);
    }
    poke(app, startgg::Wake::Asked);
    // Now, not once start.gg answered: the window has the tab while its sets are looked for.
    tell(app, "startgg-changed");
    startgg_info(app.clone())
}

/// Merge pressed on a set with the one before or after it (`with`), or Split on a merged set (`with` is `None`).
#[tauri::command(async)]
pub fn merge_sets(app: AppHandle, series_id: String, with: Option<String>) -> Result<(), String> {
    if choose(&data_of(&app)?, &series_id, with.as_deref(), SystemClock.now().0)? {
        put_marks(&app);
        poke(&app, link::Wake::Changed);
    }
    Ok(())
}

/// Keeps the choice the press makes in `state.db`; the watcher brings the journal to it. False when the sets can't
/// be merged or split any more (the journal moved since the page was drawn): nothing is kept.
fn choose(data: &DataDir, series: &str, with: Option<&str>, now_ms: i64) -> Result<bool, String> {
    use journal_store::merges;
    let state = StateDb::open(&data.state_db()).map_err(|e| store_error_text(&e))?;
    let at = merges::press_at(state.db(), now_ms).map_err(|e| store_error_text(&e))?;
    let journal = Reader::open_whole(&data.journal_db()).map_err(|e| store_error_text(&e))?.ok_or("no journal")?;
    let choice = match with {
        Some(with) => merges::to_merge(&*journal, series, with, at),
        None => merges::to_split(&*journal, series, at),
    }
    .map_err(|e| store_error_text(&e))?;
    let Some(choice) = choice else { return Ok(false) };
    merges::add(state.db(), &choice, false).map_err(|e| store_error_text(&e))
}

/// The bracket sets in `state.db` are others: the watcher puts them in the journal.
pub(crate) fn put_marks(app: &AppHandle) {
    if let Some(watcher) = app.try_state::<WatcherHandle>() {
        watcher.put_marks();
    }
}

/// The past games of the link are others, or there is no link: the watcher puts the journal right.
pub(crate) fn settle_past(app: &AppHandle) {
    if let Some(watcher) = app.try_state::<WatcherHandle>() {
        watcher.settle_past();
    }
}

#[tauri::command(async)]
pub fn dismiss_past_games(app: AppHandle, account: Option<String>) -> Result<(), String> {
    past_told(Scope { data: &data_of(&app)?, account: account.as_deref() })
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

/// The language switch: this run at once (tray included), the next start from `state.db`. A failed
/// store is logged and the switch stands. The window re-reads its Rust words on `journal-changed`.
#[tauri::command(async)]
pub fn set_language(app: AppHandle, lang: String) -> Result<(), String> {
    let Some(lang) = Lang::parse(&lang) else { return Err(format!("not a language: {lang:?}")) };
    if let Err(e) = lang::switch(lang, data_of(&app).ok().as_ref()) {
        applog::warn(&format!("language: not stored ({e}); kept for this run"));
    }
    applog::info(&format!("language: {} (switched)", lang.key()));
    let handle = app.clone();
    if app.run_on_main_thread(move || tray::retext(&handle)).is_err() {
        applog::error("tray retext failed");
    }
    tell(&app, "journal-changed");
    Ok(())
}

#[tauri::command(async)]
pub fn set_main_team(app: AppHandle, account: Option<String>, team: String) -> Result<(), String> {
    set_main_for(Scope { data: &data_of(&app)?, account: account.as_deref() }, &team)?;
    poke(&app, link::Wake::Changed);
    Ok(())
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

/// `data` is the folder the app tracks into, managed only once the start went through.
/// Without it nothing is written: a refused run must not create the real folder.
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
    use crate::main_team::MAIN_TEAM;
    use crate::runtime::{Problem, ProblemKind};
    use journal_store::rebuild::rebuild;
    use journal_store::runlog::{RunHeader, RunLog, RunSink};
    use journal_store::state::StateDb;

    use journal_store::views::{HistoryFilter, HistoryPage, HomeView, TrainingView};
    use serde_json::json;

    use crate::testkit::{fixture_lines, fixture_names, fixture_summaries, last_time, time_of, FIXTURE_SELF};

    #[test]
    fn the_paint_time_is_written_only_into_a_tracked_data_folder() {
        let tmp = tempfile::tempdir().unwrap();
        // Not tracking (a refused start): no folder is made and nothing is written, wherever the
        // real folders would be.
        append_log(None, "first_paint_ms=1 cold=true").unwrap();
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
        let data = DataDir::at(tmp.path().join("data"));
        append_log(Some(&data), "first_paint_ms=2 cold=false").unwrap();
        let text = std::fs::read_to_string(data.diagnostics().join("skeleton.log")).unwrap();
        assert_eq!(text, "first_paint_ms=2 cold=false\n");
    }

    fn read(data: &DataDir, name: &str, args: Value) -> Value {
        view_in(data, name, &args).unwrap()
    }

    fn rows(view: &Value) -> &Vec<Value> {
        view["rows"].as_array().expect("a view with rows")
    }

    fn filtered(data: &DataDir, filter: Value) -> Vec<Value> {
        rows(&read(data, "history_page", json!({ "filter": filter }))).clone()
    }

    #[test]
    fn no_journal_reads_as_rebuilding() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        assert_eq!(read(&data, "history_page", json!({})), serde_json::to_value(HistoryPage::rebuilding()).unwrap());
        assert_eq!(read(&data, "set_detail", json!({ "seriesId": "ed8451e9-6889-4f14-8469-26190665bbe1" })), Value::Null);
    }

    #[test]
    fn a_fixture_journal_is_served() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let page = read(&data, "history_page", json!({}));
        assert_eq!(page["rebuilding"], false);
        assert_eq!(rows(&page).len(), 33);
        let detail = read(&data, "set_detail", json!({ "seriesId": "ed8451e9-6889-4f14-8469-26190665bbe1" }));
        assert_eq!(detail["tiles"].as_array().expect("the 22-game set").len(), 22);
    }

    /// MRG-choice: Merge pressed in the app is kept in `state.db` for the watcher; a press the journal does not allow keeps nothing.
    #[test]
    fn mrg_choice_a_merge_pressed_in_the_app_is_kept_for_the_watcher() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let ids: Vec<String> = rows(&read(&data, "history_page", json!({}))).iter().map(|row| row["seriesId"].as_str().unwrap().to_string()).collect();
        let offered = |id: &String| read(&data, "set_detail", json!({ "seriesId": id }))["mergeBefore"]["seriesId"].as_str().map(str::to_string);
        let (later, earlier) = ids.iter().find_map(|id| offered(id).map(|before| (id.clone(), before))).expect("a fixture set that may merge with the one before");
        let kept = || journal_store::merges::all(StateDb::open(&data.state_db()).unwrap().db()).unwrap();
        assert!(!choose(&data, &later, Some(&later), 5).unwrap());
        assert!(!choose(&data, &later, None, 5).unwrap(), "MRG-choice: Split kept for a set that is not merged");
        assert_eq!(kept(), []);
        assert!(choose(&data, &later, Some(&earlier), 5).unwrap());
        let kept = kept();
        let what: Vec<_> = kept.iter().map(|choice| (choice.kind, choice.by, choice.groups.len())).collect();
        use journal_store::merges::{By, Kind};
        assert_eq!(what, [(Kind::Merge, By::Hand, 2)], "MRG-choice: Merge pressed in the app is not kept");
    }

    #[test]
    fn a_filter_narrows_the_history() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let all = filtered(&data, Value::Null);
        let rows = filtered(&data, json!({ "result": "loss" }));
        assert!(!rows.is_empty() && rows.len() < all.len());
        assert!(rows.iter().all(|r| r["outcome"] == "loss"));
        // No filter and an empty one answer the same as before filters existed.
        assert_eq!(filtered(&data, json!({})), all);
    }

    #[test]
    fn the_shell_never_fails_without_a_journal() {
        let tmp = tempfile::tempdir().unwrap();
        // Not tracking at all.
        let not_tracking = Status::Problem(Problem { kind: ProblemKind::NotTracking, detail: Some("LOCALAPPDATA is not set".into()) });
        let view = shell_for(None, &not_tracking, Lang::En, None);
        assert_eq!((view.player.as_deref(), view.since_ms, view.sets), (None, None, 0));
        assert_eq!((view.status.as_str(), view.status_kind), ("Problem: LOCALAPPDATA is not set", StatusKind::Problem));
        assert!(!view.roster.is_empty(), "the roster needs no journal");
        // Tracking, no journal yet.
        let data = DataDir::at(tmp.path());
        let view = shell_for(Some(&data), &Status::Watching, Lang::En, None);
        assert_eq!((view.player.as_deref(), view.sets, view.status.as_str()), (None, 0, "Watching"));
        // A journal being rebuilt (not marked complete) reads the same.
        std::fs::write(data.journal_db(), b"not a database").unwrap();
        let view = shell_for(Some(&data), &Status::GameRunning, Lang::En, None);
        assert_eq!((view.sets, view.status.as_str(), view.status_kind), (0, "Game running", StatusKind::GameRunning));
        // I18N-kinds: the kind is the same in Spanish; only the words change.
        let es = shell_for(Some(&data), &Status::GameRunning, Lang::Es, None);
        assert_eq!((es.status.as_str(), es.status_kind), ("Partida en curso", StatusKind::GameRunning));
        assert_eq!(serde_json::to_value(es.status_kind).unwrap(), "gameRunning");
    }

    #[test]
    fn i18n_views_es_commands_read_in_the_language_given() {
        // I18N-views-es: every view's reader comes from `views_in`.
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let page = |lang| {
            let reader = views_in(&data, lang).unwrap().unwrap();
            reader.history_page(None, 50, LogTime(1_800_000_000_000), &HistoryFilter::default()).unwrap()
        };
        let private = |rows: &[journal_store::views::HistoryRow]| rows.iter().filter_map(|r| r.lobby.clone()).find(|l| l != "Casual");
        assert_eq!(private(&page(Lang::En).rows).as_deref(), Some("Private"));
        assert_eq!(private(&page(Lang::Es).rows).as_deref(), Some("Privada"), "a command reads Spanish with Spanish on");
    }

    #[test]
    fn the_shell_of_a_fixture_journal() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let view = shell_for(Some(&data), &Status::Watching, Lang::En, None);
        assert_eq!(view.sets, 33);
        assert!(view.since_ms.is_some());
        let json = serde_json::to_value(&view).unwrap();
        let mut keys: Vec<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["account", "accounts", "canFeedback", "firstStartNotice", "marks", "pastGames", "player", "roster", "series", "sets", "sinceMs", "startggToConnect", "status", "statusKind", "trouble", "update"]);
    }

    /// TOUR-icon: the window shows pictures of its own and of start.gg, and nobody else's.
    #[test]
    fn tour_icon_the_window_may_load_start_ggs_pictures_only() {
        let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["app"]["security"]["csp"], "default-src 'self'; img-src 'self' https://images.start.gg", "TOUR-icon");
    }

    /// PST-notice: twenty or more games the player was not told of are told, once, and again after another link.
    #[test]
    fn pst_notice_twenty_past_games_are_told_until_got_it() {
        use crate::testkit::site::{link, won, Site, SEALED};
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let mut state = StateDb::open(&data.state_db()).unwrap();
        link(&mut state, SEALED);
        let told = || shell_for(Some(&data), &Status::Watching, Lang::En, None).past_games;
        // `n` games, each a set.
        let give = |state: &StateDb, n: u32| {
            let site = (1..=n).fold(Site::new(FIXTURE_SELF), |site, i| site.with(i, &[won(i, -100 * i64::from(i))]));
            site.keep(&data);
            drop(rebuild(&data, state).unwrap());
        };
        assert_eq!(told(), 0);
        give(&state, 19);
        assert_eq!(told(), 0, "a few come in without a word");
        give(&state, 21);
        assert_eq!(told(), 21);
        past_told(Scope { data: &data, account: None }).unwrap();
        assert_eq!(told(), 0, "got it");
        give(&state, 40);
        assert_eq!(told(), 0, "19 more");
        give(&state, 41);
        assert_eq!(told(), 20, "only the new ones");
        assert_eq!(shell_for(Some(&data), &Status::Watching, Lang::En, None).sets, 33 + 41, "the top bar counts them all");

        link(&mut state, SEALED);
        assert_eq!(told(), 41, "another link starts anew");
        state.set_link(None, None).unwrap();
        assert_eq!(told(), 0, "unlinked, the journal still has them");
    }

    /// The fixtures' last day (Sunday 2026-11-08, UTC) and its week.
    fn fixtures_window() -> Value {
        const DAY: i64 = 86_400_000;
        const SUNDAY: i64 = 1_794_096_000_000;
        json!({ "today": [SUNDAY, SUNDAY + DAY], "week": (0..8).map(|i| SUNDAY - 6 * DAY + i * DAY).collect::<Vec<_>>() })
    }

    fn home_of(data: &DataDir, account: Option<&str>) -> Value {
        read(data, "home_view", json!({ "account": account, "window": fixtures_window() }))
    }

    fn training_of(data: &DataDir) -> Value {
        read(data, "training_view", json!({ "range": "all", "window": fixtures_training_window() }))
    }

    #[test]
    fn the_main_team_is_stored_and_outlives_a_rebuild() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        assert_eq!(stored_main(&data, FIXTURE_SELF), None);
        set_main_for(Scope { data: &data, account: None }, "lux+thresh").unwrap();
        assert_eq!(stored_main(&data, FIXTURE_SELF).as_deref(), Some("lux+thresh"));
        let home = home_of(&data, None);
        assert_eq!((&home["main"]["row"]["team"], &home["main"]["row"]["main"]), (&json!("lux+thresh"), &json!(true)));
        let state = StateDb::open(&data.state_db()).unwrap();
        drop(rebuild(&data, &state).unwrap());
        drop(state);
        assert_eq!(stored_main(&data, FIXTURE_SELF).as_deref(), Some("lux+thresh"));
        assert_eq!(read(&data, "team_list", json!({}))[0]["main"], true);
    }

    #[test]
    fn a_team_with_no_games_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        assert_eq!(set_main_for(Scope { data: &data, account: None }, "ahri+akali"), Err("That team has no games yet.".to_string()));
        assert_eq!(stored_main(&data, FIXTURE_SELF), None);
        let empty = tempfile::tempdir().unwrap();
        let none = DataDir::at(empty.path());
        assert!(set_main_for(Scope { data: &none, account: None }, "lux+thresh").is_err());
        assert!(!none.state_db().exists(), "nothing stored, no folder made");
    }

    #[test]
    fn no_journal_gives_the_empty_shapes() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        assert_eq!(home_of(&data, None), serde_json::to_value(HomeView::empty()).unwrap());
        assert_eq!(read(&data, "team_list", json!({})), json!([]));
        let characters = read(&data, "characters_view", json!({ "sort": "games" }));
        let roster = characters["roster"].as_array().unwrap();
        assert_eq!(roster.len(), 18);
        assert!(roster.iter().all(|e| e["played"] == false && e["badge"].is_null()));
        assert_eq!(read(&data, "character_detail", json!({ "slug": "lux", "range": "all" })), Value::Null);
    }

    #[test]
    fn the_fixture_journal_serves_home_and_characters() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        assert_eq!(home_of(&data, None)["setsTotal"], 33);
        assert_eq!(read(&data, "team_list", json!({})).as_array().unwrap().len(), 1);
        assert_eq!(read(&data, "character_detail", json!({ "slug": "lux", "range": "all" }))["games"], "33-27");
        assert_eq!(read(&data, "characters_view", json!({ "sort": "games" }))["roster"][0]["face"]["slug"], "lux");
    }

    /// The fixtures' week (Monday 2026-11-02 UTC) and November 2026, in UTC day boundaries.
    fn fixtures_training_window() -> Value {
        let nov1: i64 = 1_793_491_200_000;
        json!({ "week": [nov1 + DAY, nov1 + 8 * DAY], "month": (0..=30).map(|i| nov1 + i * DAY).collect::<Vec<_>>() })
    }
    const DAY: i64 = 86_400_000;

    #[test]
    fn a_lab_only_team_can_be_main() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        set_main_for(Scope { data: &data, account: None }, "?+sett").unwrap();
        let home = home_of(&data, None);
        let main = &home["main"]["row"];
        assert_eq!(main["team"], "?+sett", "the card of a lab-only team");
        assert_eq!((&main["games"], &main["sets"], &main["gamesRecord"]), (&json!("0"), &json!("0-0"), &json!("0-0")));
        assert_eq!(main["lab"], "7m");
        let training = training_of(&data);
        let sett = rows(&training).iter().find(|r| r["team"] == "?+sett").unwrap();
        assert_eq!(sett["main"], true);
    }

    #[test]
    fn the_fixture_journal_serves_training() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let v = training_of(&data);
        let cards: Vec<[&Value; 2]> = v["cards"].as_array().unwrap().iter().map(|c| [&c["team"], &c["lab"]]).collect();
        assert_eq!(json!(cards), json!([["lux+thresh", "2h 31m"], ["blitzcrank+jinx", "41m"]]));
        assert_eq!(v["sessionsTotal"], 11, "15 training games in 11 series");
        assert_eq!(v["allTime"], "3h 34m");
        let page = read(&data, "lab_sessions_page", json!({}));
        assert_eq!(rows(&page).len(), 11);
        assert_eq!(page["nextBefore"], Value::Null);
    }

    #[test]
    fn no_journal_gives_the_empty_training() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        let window = serde_json::from_value(fixtures_training_window()).unwrap();
        assert_eq!(training_of(&data), serde_json::to_value(TrainingView::empty(&window)).unwrap());
        assert_eq!(read(&data, "lab_sessions_page", json!({})), json!({ "rows": [], "nextBefore": null }));
    }

    #[test]
    fn a_character_filter_can_ask_for_the_owner_s_side() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let rows = filtered(&data, json!({ "character": "lux", "mine": true }));
        // The six sets with a recorded game, all played as Lux + Thresh.
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().all(|r| r["myFaces"].as_array().unwrap().iter().any(|f| f["slug"] == "lux")));
        assert!(!filtered(&data, json!({ "character": "ekko" })).is_empty(), "either side");
        assert!(filtered(&data, json!({ "character": "ekko", "mine": true })).is_empty(), "he never played Ekko");
    }

    fn scope<'a>(data: &'a DataDir, account: &'a str) -> Scope<'a> {
        Scope { data, account: Some(account) }
    }

    fn series_of(data: &DataDir, account: Option<&str>) -> Vec<String> {
        let page = read(data, "history_page", json!({ "account": account }));
        rows(&page).iter().map(|r| r["seriesId"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn the_shell_of_one_account_lists_just_it() {
        let tmp = tempfile::tempdir().unwrap();
        let data = fixture_journal(tmp.path());
        let view = shell_for(Some(&data), &Status::Watching, Lang::En, None);
        assert_eq!(view.account, FIXTURE_SELF);
        assert_eq!(view.accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [FIXTURE_SELF]);
        // Asking for an account that is not there reads as the one that played last.
        assert_eq!(shell_for(Some(&data), &Status::Watching, Lang::En, Some("nobody")), view);
    }

    #[test]
    fn the_shell_lists_accounts_and_names_the_one_asked() {
        let tmp = tempfile::tempdir().unwrap();
        let data = two_account_journal(tmp.path());
        let last = shell_for(Some(&data), &Status::Watching, Lang::En, None);
        assert_eq!(last.accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [SECOND, FIXTURE_SELF]);
        assert_eq!(last.account, SECOND);
        let other = shell_for(Some(&data), &Status::Watching, Lang::En, Some(FIXTURE_SELF));
        assert_eq!(other.account, FIXTURE_SELF);
        assert_eq!(other.accounts, last.accounts);
        assert!(last.sets > 0 && other.sets > 0);
        let all_sets = shell_for(Some(&fixture_journal(tempfile::tempdir().unwrap().path())), &Status::Watching, Lang::En, None).sets;
        assert_eq!(last.sets + other.sets, all_sets, "every set is under exactly one account");
        assert_ne!(last.since_ms, other.since_ms);
        assert_eq!(shell_for(Some(&data), &Status::Watching, Lang::En, Some("nobody")).account, SECOND);
    }

    #[test]
    fn each_command_reads_the_account_it_is_asked_for() {
        let tmp = tempfile::tempdir().unwrap();
        let data = two_account_journal(tmp.path());
        let first = series_of(&data, Some(FIXTURE_SELF));
        let second = series_of(&data, Some(SECOND));
        assert!(!first.is_empty() && !second.is_empty());
        assert!(first.iter().all(|s| !second.contains(s)), "no set is in both histories");
        // No account asked for: the one that played last.
        assert_eq!(series_of(&data, None), second);
        let wrong = view_in(&data, "history_page", &json!({ "account": 7 }));
        assert!(wrong.is_err_and(|e| e.starts_with("history_page: bad account: ")), "a wrong-typed account is refused");
        let played = |account: &str| {
            let view = read(&data, "characters_view", json!({ "account": account, "sort": "games" }));
            view["roster"].as_array().unwrap().iter().filter(|c| c["played"] == true).count()
        };
        assert!(played(FIXTURE_SELF) > 0 && played(SECOND) > 0);
        assert_ne!(home_of(&data, Some(FIXTURE_SELF)), home_of(&data, Some(SECOND)));
    }

    #[test]
    fn the_main_team_is_kept_per_account_and_the_old_choice_still_counts() {
        let tmp = tempfile::tempdir().unwrap();
        let data = two_account_journal(tmp.path());
        let main_of = |account| home_of(&data, Some(account))["main"]["row"]["team"].as_str().map(str::to_string);
        // With nothing stored both accounts lead with the team they played most.
        assert_eq!(main_of(FIXTURE_SELF).as_deref(), Some("lux+thresh"));
        assert_eq!(main_of(SECOND).as_deref(), Some("lux+thresh"));

        // A choice made before accounts existed is in the plain setting. It is a team only one of the
        // two accounts ever trained: that account keeps it, the other falls back to its most played.
        StateDb::open(&data.state_db()).unwrap().set_setting(MAIN_TEAM, "?+sett").unwrap();
        let mains = [main_of(FIXTURE_SELF), main_of(SECOND)];
        let trained = if mains[0].as_deref() == Some("?+sett") { FIXTURE_SELF } else { SECOND };
        let never = if trained == FIXTURE_SELF { SECOND } else { FIXTURE_SELF };
        assert_eq!(main_of(trained).as_deref(), Some("?+sett"), "{mains:?}");
        assert_eq!(main_of(never).as_deref(), Some("lux+thresh"), "{mains:?}");

        // That account makes a choice of its own: only it changes, and the old setting stays put.
        set_main_for(scope(&data, trained), "lux+thresh").unwrap();
        assert_eq!(main_of(trained).as_deref(), Some("lux+thresh"));
        let state = StateDb::open(&data.state_db()).unwrap();
        assert_eq!(state.setting(MAIN_TEAM).unwrap().as_deref(), Some("?+sett"));
        assert_eq!(state.setting(&format!("{MAIN_TEAM}:{trained}")).unwrap().as_deref(), Some("lux+thresh"));
        assert_eq!(state.setting(&format!("{MAIN_TEAM}:{never}")).unwrap(), None);
        // A team an account never played or trained is refused for it, and nothing is stored.
        assert!(set_main_for(scope(&data, never), "?+sett").is_err());
        assert_eq!(state.setting(&format!("{MAIN_TEAM}:{never}")).unwrap(), None);
    }

    #[test]
    fn an_accounts_own_choice_outranks_the_old_setting() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::at(tmp.path());
        data.create().unwrap();
        let state = StateDb::open(&data.state_db()).unwrap();
        state.set_setting(MAIN_TEAM, "old+choice").unwrap();
        state.set_setting(&format!("{MAIN_TEAM}:{SECOND}"), "own+choice").unwrap();
        drop(state);
        assert_eq!(stored_main(&data, SECOND).as_deref(), Some("own+choice"));
        assert_eq!(stored_main(&data, FIXTURE_SELF).as_deref(), Some("old+choice"));
        assert_eq!(stored_main(&data, "").as_deref(), Some("old+choice"));
    }

    const SECOND: &str = "00000000-0000-5000-8000-0000000000aa";

    /// Every fixture log as a closed run and every fixture summary as a raw summary, derived into a journal.
    fn fixture_journal(root: &std::path::Path) -> DataDir {
        journal_of(root, false)
    }

    /// The same, as two accounts would have left it: the games of the last fixture log were played by `SECOND`.
    fn two_account_journal(root: &std::path::Path) -> DataDir {
        journal_of(root, true)
    }

    fn journal_of(root: &std::path::Path, two_accounts: bool) -> DataDir {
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
        let last_log = fixture_lines(fixture_names().last().unwrap()).join("\n");
        for (id, bytes) in fixture_summaries() {
            let bytes = if two_accounts && last_log.contains(&id) {
                String::from_utf8(bytes).unwrap().replace(FIXTURE_SELF, SECOND).into_bytes()
            } else {
                bytes
            };
            std::fs::write(data.summaries_dir().join(format!("{id}.summary")), bytes).unwrap();
        }
        let mut state = StateDb::open(&data.state_db()).unwrap();
        state.add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
        if two_accounts {
            state.add_identity(SECOND, LogTime(0)).unwrap();
        }
        // The Reader below must be the only thing holding the file, so the journal is dropped here.
        drop(rebuild(&data, &state).unwrap());
        data
    }
}
