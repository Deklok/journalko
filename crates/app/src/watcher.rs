//! The watcher thread: owns the `Runtime` (built and kept on this thread), wakes it, runs fetches on
//! helper threads. Fetch results carry the generation of the `Runtime` that started them. A supervisor
//! catches panics and errors, tells the tray, backs off and starts a new `Runtime` from disk.

use std::mem::discriminant;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use journal_core::ids::GameId;
use journal_core::machine::fetch::Outcome;
use journal_core::machine::run::RunRegion;
use journal_core::region::RegionKey;
use journal_sources::riot::{FetchResult, Riot, RiotHttp};
use journal_sources::tail::IDLE_POLL_MS;
use journal_store::past::Went;
use journal_store::paths::DataDir;
use journal_store::rawfiles::write_if_absent;
use journal_store::runlog::{RunLog, RunSink};
use journal_store::state::StateDb;
use journal_store::StoreError;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use crate::applog;
use crate::runtime::{Clock, Event, FetchOrder, Places, ProblemKind, Runtime, ShiftedClock, Status, SystemClock, Turn, Wake};

pub const RESTART_BACKOFF_S: [u64; 4] = [1, 5, 30, 60];
/// This long without a failure and the next one starts the backoff over.
const BACKOFF_RESET: Duration = Duration::from_secs(600);

/// The longest a restart waits for a running fetch (its own timeouts end it sooner).
const FETCH_WAIT: Duration = Duration::from_secs(90);

/// What the watcher thread's channel carries. A fetch result remembers which `Runtime` started its
/// worker: a result from an earlier one must never reach a later one.
enum Msg {
    Wake(Wake),
    Fetched { generation: u64, game: GameId, result: FetchResult },
}

pub struct WatcherHandle {
    tx: Sender<Msg>,
}

impl WatcherHandle {
    pub fn rebuild(&self) {
        let _ = self.tx.send(Msg::Wake(Wake::Rebuild));
    }

    pub fn put_marks(&self) {
        let _ = self.tx.send(Msg::Wake(Wake::Marks));
    }

    pub fn settle_past(&self) {
        let _ = self.tx.send(Msg::Wake(Wake::Past));
    }
}

/// The real thing: `RiotHttp` against the Riot Client in `riot_dir`.
pub fn spawn(
    places: Places,
    riot_dir: PathBuf,
    on_status: impl Fn(Status) + Send + 'static,
    on_change: impl Fn() + Send + 'static,
) -> WatcherHandle {
    let riot = Arc::new(RiotHttp::real(&riot_dir));
    let backoff = RESTART_BACKOFF_S.iter().map(|s| Duration::from_secs(*s)).collect();
    spawn_with(places, riot, riot_dir, |log| Box::new(log), backoff, on_status, on_change)
}

/// `wrap_sink` is called afresh on every start of the runtime. `backoff` is the wait before each
/// restart (the last step repeats).
pub fn spawn_with(
    places: Places,
    riot: Arc<dyn Riot>,
    lock_dir: PathBuf,
    wrap_sink: impl Fn(RunLog) -> Box<dyn RunSink> + Send + 'static,
    backoff: Vec<Duration>,
    on_status: impl Fn(Status) + Send + 'static,
    on_change: impl Fn() + Send + 'static,
) -> WatcherHandle {
    let (tx, rx) = mpsc::channel();
    let handle = WatcherHandle { tx: tx.clone() };
    let thread = thread::Builder::new().name("watcher".into()).spawn(move || {
        let mut world = World {
            places,
            riot,
            wrap_sink: Box::new(wrap_sink),
            backoff,
            tx,
            rx,
            generation: 0,
            rebuild_pending: false,
            workers: Arc::new(AtomicUsize::new(0)),
            clock: crate::window::watcher_clock(),
            notifier: Notifier { last: None, callback: Box::new(on_status) },
            on_change: Box::new(on_change),
        };
        world.supervise(lock_dir);
    });
    if let Err(e) = thread {
        applog::error(&format!("the watcher thread did not start: {:?}", e.kind()));
    }
    handle
}

struct Notifier {
    last: Option<Status>,
    callback: Box<dyn Fn(Status) + Send>,
}

impl Notifier {
    fn set(&mut self, status: Status) {
        if self.last.as_ref() != Some(&status) {
            applog::info(&format!("status: {status:?}"));
            self.last = Some(status.clone());
            (self.callback)(status);
        }
    }
}

/// What a log line may say about a `notify` error: its kind, never its text (which carries paths).
fn notify_kind(kind: &notify::ErrorKind) -> String {
    match kind {
        notify::ErrorKind::Generic(_) => "generic".into(),
        notify::ErrorKind::Io(e) => format!("io {:?}", e.kind()),
        notify::ErrorKind::PathNotFound => "path not found".into(),
        notify::ErrorKind::WatchNotFound => "watch not found".into(),
        notify::ErrorKind::InvalidConfig(_) => "invalid config".into(),
        notify::ErrorKind::MaxFilesWatch => "too many watches".into(),
    }
}

/// The log line for a failed watch: what failed for which folder, and the error's kind.
fn watch_problem(step: &str, role: &str, e: &notify::Error) -> String {
    format!("could not {step} the {role}: {}", notify_kind(&e.kind))
}

/// The two folder watches. A deleted and recreated folder silently kills its watch, so both are
/// armed again every `IDLE_POLL_MS`, which also finds a folder that did not exist yet.
struct Watches {
    tx: Sender<Msg>,
    dirs: [(&'static str, PathBuf); 2],
    held: Vec<RecommendedWatcher>,
    /// The last problem logged for each folder, so a failure repeats in the log only when it changes.
    reported: [Option<String>; 2],
    tried: Instant,
}

impl Watches {
    fn new(tx: Sender<Msg>, log_dir: PathBuf, lock_dir: PathBuf) -> Watches {
        let dirs = [("log folder", log_dir), ("riot folder", lock_dir)];
        let mut watches = Watches { tx, dirs, held: Vec::new(), reported: [None, None], tried: Instant::now() };
        watches.arm();
        watches
    }

    fn arm(&mut self) {
        self.tried = Instant::now();
        self.held.clear();
        for (i, (role, dir)) in self.dirs.iter().enumerate() {
            let mut problem = None;
            if dir.is_dir() {
                let tx = self.tx.clone();
                let is_log = i == 0;
                let created = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                    if event.is_ok() {
                        let _ = tx.send(Msg::Wake(if is_log { Wake::Log } else { Wake::Lockfile }));
                    }
                });
                match created {
                    Ok(mut w) => match w.watch(dir, RecursiveMode::NonRecursive) {
                        Ok(()) => self.held.push(w),
                        Err(e) => problem = Some(watch_problem("watch", role, &e)),
                    },
                    Err(e) => problem = Some(watch_problem("create a watch for", role, &e)),
                }
            }
            if problem != self.reported[i] {
                if let Some(line) = &problem {
                    applog::warn(line);
                }
                self.reported[i] = problem;
            }
        }
    }

    fn maintain(&mut self) {
        if self.tried.elapsed() >= Duration::from_millis(IDLE_POLL_MS.unsigned_abs()) {
            self.arm();
        }
    }
}

struct World {
    places: Places,
    riot: Arc<dyn Riot>,
    wrap_sink: Box<dyn Fn(RunLog) -> Box<dyn RunSink> + Send>,
    backoff: Vec<Duration>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    notifier: Notifier,
    on_change: Box<dyn Fn() + Send>,
    /// Counts the runtimes started so far; the current one's number tags its fetch workers.
    generation: u64,
    /// A "Rebuild journal" request was dropped while the supervisor slept: the next runtime gets it.
    rebuild_pending: bool,
    /// Fetch workers alive right now (from before the thread starts until its result is sent).
    workers: Arc<AtomicUsize>,
    /// The runtime's clock, and the one its wakes are measured on.
    clock: ShiftedClock,
}

struct Live(Arc<AtomicUsize>);

impl Drop for Live {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What the log may say about a store error: for a disk error only the kind of the io error.
pub fn store_error_text(e: &StoreError) -> String {
    match e {
        StoreError::Io(e) => format!("io error ({:?})", e.kind()),
        StoreError::Db(e) => database_error_text(e),
        StoreError::NoRow => database_error_text(&e.to_string()),
        StoreError::Other(e) => format!("store error: {}", e.chars().take(120).collect::<String>()),
    }
}

/// A database error's text may name the database file (and so the user's folders), so it is shown
/// only when it looks path-free: no slash, no backslash, no "path". Even then only its start.
fn database_error_text(message: &str) -> String {
    if message.contains(['\\', '/']) || message.to_ascii_lowercase().contains("path") {
        "database error (details withheld)".into()
    } else {
        format!("database error: {}", message.chars().take(80).collect::<String>())
    }
}

impl World {
    fn supervise(&mut self, lock_dir: PathBuf) {
        applog::info(&format!(
            "start: data folder exists={} log folder exists={} riot folder exists={}",
            self.places.data.diagnostics().exists(),
            self.places.log_dir.exists(),
            lock_dir.exists()
        ));
        let mut watches = Watches::new(self.tx.clone(), self.places.log_dir.clone(), lock_dir);
        let mut failures = 0usize;
        let mut last_failure: Option<Instant> = None;
        loop {
            let ran = catch_unwind(AssertUnwindSafe(|| self.run(&mut watches)));
            let (kind, why) = match ran {
                Ok(Ok(())) => return,
                Ok(Err(e @ StoreError::Io(_))) => (ProblemKind::Disk, store_error_text(&e)),
                Ok(Err(e)) => (ProblemKind::Database, store_error_text(&e)),
                Err(_) => (ProblemKind::Restarting, "panic in the watcher loop".to_string()),
            };
            if last_failure.is_some_and(|t| t.elapsed() >= BACKOFF_RESET) {
                failures = 0;
            }
            let wait = self.backoff[failures.min(self.backoff.len() - 1)];
            failures += 1;
            last_failure = Some(Instant::now());
            applog::error(&format!("watcher restart in {} ms: {why}", wait.as_millis()));
            self.notifier.set(Status::problem(kind));
            thread::sleep(wait);
            // A fetch worker that is still running would overlap the next runtime's own attempt.
            self.wait_for_workers();
            // Whatever arrived meanwhile is dropped: the new runtime reads the disk afresh, and a
            // lost `FetchDone` leaves its job in flight on disk, which the start counts and reschedules.
            while let Ok(msg) = self.rx.try_recv() {
                self.rebuild_pending |= matches!(msg, Msg::Wake(Wake::Rebuild));
                if let Msg::Fetched { game, result, .. } = &msg {
                    keep_bytes(&self.places.data, game, result);
                }
            }
        }
    }

    fn wait_for_workers(&self) {
        let until = Instant::now() + FETCH_WAIT;
        while self.workers.load(Ordering::SeqCst) > 0 {
            if Instant::now() >= until {
                applog::warn("a fetch is still running after the wait; starting anyway");
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Runs until the channel closes (`Ok`) or the runtime fails (`Err`).
    fn run(&mut self, watches: &mut Watches) -> Result<(), StoreError> {
        self.generation += 1;
        let wrap = &self.wrap_sink;
        let (mut runtime, mut turn) =
            Runtime::start_with_sink(self.places.clone(), Box::new(self.clock), self.riot.clone(), |log| wrap(log))?;
        self.after(&mut turn);
        if self.rebuild_pending {
            turn = runtime.handle(Wake::Rebuild)?;
            // Cleared only once the rebuild worked: an error here restarts with the request intact.
            self.rebuild_pending = false;
            self.after(&mut turn);
        }
        loop {
            let wait = u64::try_from(turn.next_wake.0 - self.clock.now().0).unwrap_or(0);
            let first = match self.rx.recv_timeout(Duration::from_millis(wait)) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => {
                    watches.maintain();
                    Msg::Wake(Wake::Timer)
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            let mut wakes = collapse(first, &self.rx, self.generation, &self.places.data).into_iter();
            while let Some(wake) = wakes.next() {
                let was_rebuild = matches!(wake, Wake::Rebuild);
                match runtime.handle(wake) {
                    // Every turn may have started a fetch and has its own events.
                    Ok(next) => {
                        turn = next;
                        self.after(&mut turn);
                    }
                    Err(e) => {
                        // The request was consumed: the next runtime must do it.
                        if was_rebuild {
                            self.rebuild_pending = true;
                        }
                        // The rest of the batch is dropped with this runtime: a fetch result in it
                        // still carries the bytes of a summary, so they are kept first.
                        for left in wakes {
                            if let Wake::FetchDone { game, result } = &left {
                                keep_bytes(&self.places.data, game, result);
                            }
                            // A rebuild request later in the batch is not lost with it.
                            self.rebuild_pending |= matches!(left, Wake::Rebuild);
                        }
                        return Err(e);
                    }
                }
            }
        }
    }

    /// Logs the turn's events, reports its status, signals a change and starts the fetch it asks for.
    fn after(&mut self, turn: &mut Turn) {
        for event in std::mem::take(&mut turn.events) {
            log_event(&event);
        }
        self.notifier.set(turn.status.clone());
        if turn.changed {
            (self.on_change)();
        }
        if let Some(order) = turn.start_fetch.take() {
            self.workers.fetch_add(1, Ordering::SeqCst);
            start_fetch(self.riot.clone(), self.tx.clone(), order, self.generation, Live(self.workers.clone()));
        }
    }
}

/// A fetch result that is not going to be handled still carries the bytes of a summary: they are
/// saved so the next start finishes that job without asking again. The player id that came with
/// them is saved first, as `finish_fetch` does, because bytes without it could not be read: if the
/// id cannot be saved the bytes are not written either, and the job is simply asked again. A
/// failure is ignored.
fn keep_bytes(data: &DataDir, game: &GameId, result: &FetchResult) {
    let Some(body) = &result.body else { return };
    if let Some(puuid) = &result.self_puuid {
        let saved = StateDb::open(&data.state_db()).and_then(|mut state| state.add_identity(puuid, SystemClock.now()));
        if saved.is_err() {
            return;
        }
    }
    let _ = write_if_absent(&data.summary(game), body);
}

/// The wake a message stands for. A fetch result from another generation is dropped (its bytes kept).
fn accept(msg: Msg, generation: u64, data: &DataDir) -> Option<Wake> {
    match msg {
        Msg::Wake(wake) => Some(wake),
        Msg::Fetched { generation: from, game, result } if from == generation => Some(Wake::FetchDone { game, result }),
        Msg::Fetched { game, result, .. } => {
            keep_bytes(data, &game, &result);
            applog::info(&format!("dropped a fetch result from an earlier start: game {}", game.0));
            None
        }
    }
}

/// Several queued plain wakes (a log, a lockfile, a timer) do the same work, so they become one; so do several for the marks, and for
/// the past games.
/// Fetch results and rebuild requests are all kept, in order.
fn collapse(first: Msg, rx: &Receiver<Msg>, generation: u64, data: &DataDir) -> Vec<Wake> {
    fn plain(wake: &Wake) -> bool {
        matches!(wake, Wake::Log | Wake::Lockfile | Wake::Timer)
    }
    let mut wakes: Vec<Wake> = accept(first, generation, data).into_iter().collect();
    while let Ok(msg) = rx.try_recv() {
        if let Some(wake) = accept(msg, generation, data) {
            let is_again = matches!(wake, Wake::Marks | Wake::Past) && wakes.iter().any(|other| discriminant(other) == discriminant(&wake));
            if !is_again && !(plain(&wake) && wakes.iter().any(plain)) {
                wakes.push(wake);
            }
        }
    }
    wakes
}

fn unreachable_result() -> FetchResult {
    FetchResult::of(Outcome::Unreachable)
}

/// One attempt on its own thread. A panic becomes `Unreachable`, as if the network had failed.
/// `live` is released only after the result has been sent.
fn start_fetch(riot: Arc<dyn Riot>, tx: Sender<Msg>, order: FetchOrder, generation: u64, live: Live) {
    let FetchOrder { game, region, retry } = order;
    let done = tx.clone();
    let id = game.clone();
    let job = move || {
        let _live = live;
        let result = catch_unwind(AssertUnwindSafe(|| riot.fetch_summary(&id, region.as_ref(), retry))).unwrap_or_else(|_| unreachable_result());
        let _ = done.send(Msg::Fetched { generation, game: id, result });
    };
    if let Err(e) = thread::Builder::new().name("fetch".into()).spawn(job) {
        // The job is in flight on disk; without a result it would stay so until the next start.
        applog::error(&format!("the fetch thread did not start: {:?}", e.kind()));
        let _ = tx.send(Msg::Fetched { generation, game, result: unreachable_result() });
    }
}

/// The log line of a finished fetch attempt: ids, counts, a region key and host names, never a
/// player id or a URL. `client` is the Riot Client's region answer.
fn fetch_line(
    game: &GameId,
    outcome: Outcome,
    requests: u8,
    region: Option<&RegionKey>,
    lookup_host: Option<&str>,
    client_region: Option<&str>,
    download_host: Option<&str>,
) -> String {
    format!(
        "fetch: game {} outcome {outcome:?} requests {requests} region {} lookup {} client {} host {}",
        game.0,
        region.map_or("none", RegionKey::as_str),
        lookup_host.unwrap_or("none"),
        client_region.unwrap_or("none"),
        download_host.unwrap_or("none")
    )
}

fn run_region_line(region: &RunRegion) -> String {
    match region {
        RunRegion::Known(key) => format!("run region: {}", key.as_str()),
        RunRegion::Unknown => "run region: none".to_string(),
        RunRegion::Conflicted => "run region: two different region lines, treated as none".to_string(),
    }
}

fn log_event(event: &Event) {
    match event {
        Event::RunStarted => applog::info("run started"),
        Event::RunRegion(region) => applog::info(&run_region_line(region)),
        Event::Rotated { drained } => applog::info(&format!("log rotated: drained={drained}")),
        Event::SetClosed { series, games } => applog::info(&format!("set closed: series {series}, {games} games")),
        Event::SetDropped { series, games } => {
            applog::info(&format!("set dropped as cabinet training: series {series}, {games} games"))
        }
        Event::FetchFinished { game, outcome, requests, region, lookup_host, client_region, download_host } => {
            applog::info(&fetch_line(
                game,
                *outcome,
                *requests,
                region.as_ref(),
                lookup_host.as_deref(),
                client_region.as_deref(),
                download_host.as_deref(),
            ))
        }
        Event::NamesCaptured { game, names } => applog::info(&format!("names captured: game {}, {names} names", game.0)),
        Event::RetryRound { games, saved } => applog::info(&format!("lookup retry: {games} games, {saved} saved")),
        Event::Rebuilt { runs, ms } => applog::info(&format!("rebuild: {runs} runs read in {ms} ms")),
        Event::PastGames(Went { new, filled, clashes }) => applog::info(&format!(
            "past games: {new} this PC never saw, {filled} that got their stats, {clashes} players two games disagree on"
        )),
        Event::PastKept { count } => applog::warn(&format!("past games of another link that could not be removed: {count}")),
        Event::FetchAnomaly { game, state, input } => {
            applog::warn(&format!("fetch machine anomaly: game {} state {state} input {input}", game.0));
        }
        Event::Ignored(what) => applog::warn(&format!("ignored: {what}")),
        Event::LogUnreadable => applog::warn("the game log has not been readable for a minute"),
        Event::LinesDropped { total } => applog::warn(&format!("oversized log lines dropped so far: {total}")),
        Event::LeftoversKept { count } => applog::warn(&format!("folders with a leftover temp file that could not be removed at start: {count}")),
        Event::RunFilesSkipped { count } => applog::warn(&format!("old run files left alone at start: {count}")),
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use journal_core::ids::LogTime;
    use journal_core::machine::fetch::FetchState;
    use journal_core::machine::tracker::StoryKind;
    use journal_sources::riot::{FetchResult, Riot};
    use journal_store::journal::Journal;
    use journal_store::paths::DataDir;
    use journal_store::runlog::{Position, RunHeader, RunLog, RunSink};
    use journal_store::pipeline::Pipeline;
    use journal_store::state::StateDb;
    use tempfile::TempDir;

    use super::*;
    use crate::testkit::*;

    const A: &str = "01.39.51";

    #[test]
    fn the_fetch_line_names_region_and_servers() {
        let game = journal_core::ids::GameId("aaaaaaaa-0000-4000-8000-000000000001".into());
        let eu = journal_core::region::RegionKey::parse("eu").unwrap();
        assert_eq!(
            fetch_line(
                &game,
                Outcome::Saved,
                1,
                Some(&eu),
                Some("euc1-red.pp.sgp.pvp.net"),
                Some("EUW"),
                Some("s3.eu-central-1.amazonaws.com")
            ),
            "fetch: game aaaaaaaa-0000-4000-8000-000000000001 outcome Saved requests 1 region eu \
             lookup euc1-red.pp.sgp.pvp.net client EUW host s3.eu-central-1.amazonaws.com"
        );
        assert_eq!(
            fetch_line(&game, Outcome::UnsupportedRegion, 1, None, None, None, None),
            "fetch: game aaaaaaaa-0000-4000-8000-000000000001 outcome UnsupportedRegion requests 1 region none \
             lookup none client none host none"
        );
    }

    #[test]
    fn the_run_region_line_has_three_texts() {
        use journal_core::machine::run::RunRegion;
        let eu = journal_core::region::RegionKey::parse("eu").unwrap();
        assert_eq!(run_region_line(&RunRegion::Known(eu)), "run region: eu");
        assert_eq!(run_region_line(&RunRegion::Unknown), "run region: none");
        assert_eq!(run_region_line(&RunRegion::Conflicted), "run region: two different region lines, treated as none");
    }
    const B: &str = "06.07.16";

    struct World {
        _tmp: TempDir,
        places: Places,
        game: FakeGame,
        statuses: Arc<Mutex<Vec<Status>>>,
        changes: Arc<AtomicUsize>,
    }

    impl World {
        fn new() -> World {
            let tmp = TempDir::new().unwrap();
            let game = FakeGame::new();
            let places = Places {
                data: DataDir::at(tmp.path().join("data")),
                log_dir: game.log_dir(),
                replay_file: tmp.path().join("Replays").join("lastgame.lurf"),
            };
            World { _tmp: tmp, places, game, statuses: Arc::new(Mutex::new(Vec::new())), changes: Arc::new(AtomicUsize::new(0)) }
        }

        fn start(&self, riot: Arc<dyn Riot>, wrap: impl Fn(RunLog) -> Box<dyn RunSink> + Send + 'static) -> WatcherHandle {
            let seen = self.statuses.clone();
            let changes = self.changes.clone();
            let handle = spawn_with(
                self.places.clone(),
                riot,
                self._tmp.path().join("riot"),
                wrap,
                vec![Duration::from_millis(100)],
                move |status| seen.lock().unwrap().push(status),
                move || {
                    changes.fetch_add(1, Ordering::SeqCst);
                },
            );
            // The first status arrives after the runtime's first poll: the log may be created now.
            wait_for("the first status", || !self.statuses.lock().unwrap().is_empty());
            handle
        }

        /// The report, or `None` while the files are not readable yet.
        fn report(&self) -> Option<String> {
            let journal = Journal::open(&self.places.data.journal_db()).ok()??;
            let state = StateDb::open(&self.places.data.state_db()).ok()?;
            journal.report(&state.open_jobs().ok()?).ok()
        }

        fn counts(&self) -> Option<String> {
            let report = self.report()?;
            report.lines().nth(1).map(|l| l.split("  recorded").next().unwrap_or(l).to_string())
        }

        fn jobs(&self) -> Vec<journal_store::state::Job> {
            StateDb::open(&self.places.data.state_db()).map(|s| s.all_jobs().unwrap_or_default()).unwrap_or_default()
        }
    }

    /// For waits that include the journal's one-second delete retry.
    fn wait_for_longer(what: &str, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            if done() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("timed out after 10 s waiting for {what}");
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out after 3 s waiting for {what}");
    }

    /// When the last game of `lines` ended, as the machines see it.
    fn last_game_end(lines: &[String]) -> LogTime {
        let tmp = TempDir::new().unwrap();
        let mut journal = Journal::create(&tmp.path().join("journal.db")).unwrap();
        let header = RunHeader { file_id: 1, start: 0, opened_at: time_of(&lines[0]) };
        let mut pipeline = Pipeline::new("scan", &header);
        let mut last = None;
        for (i, line) in lines.iter().enumerate() {
            for story in pipeline.line(&mut journal, (i as u64 + 1) * 100, line).unwrap() {
                if matches!(story.kind, StoryKind::GameEnded { .. }) {
                    last = Some(story.at);
                }
            }
        }
        last.expect("the fixture has a finished game")
    }

    fn now_ms() -> i64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
    }

    fn fake_riot() -> Arc<FakeRiot> {
        FakeRiot::new(fixture_summaries(), &ManualClock::new(0))
    }

    fn identity(log: RunLog) -> Box<dyn RunSink> {
        Box::new(log)
    }

    /// A Riot whose fetch always panics.
    struct PanickingRiot;

    impl Riot for PanickingRiot {
        fn client_present(&self) -> bool {
            true
        }
        fn fetch_summary(&self, _game: &journal_core::ids::GameId, _region: Option<&journal_core::region::RegionKey>, _retry: bool) -> FetchResult {
            panic!("the fetch blew up");
        }
    }

    /// Fails its first `append` with an io error, then behaves.
    struct FailsOnce {
        inner: RunLog,
        armed: Arc<AtomicBool>,
    }

    impl RunSink for FailsOnce {
        fn start(&mut self, header: RunHeader) -> io::Result<()> {
            self.inner.start(header)
        }
        fn append(&mut self, end: u64, text: &str) -> io::Result<bool> {
            if self.armed.swap(false, Ordering::SeqCst) {
                return Err(io::Error::other("disk gone"));
            }
            self.inner.append(end, text)
        }
        fn sync(&mut self) -> io::Result<()> {
            self.inner.sync()
        }
        fn close(&mut self, at: LogTime, drained: bool) -> io::Result<()> {
            self.inner.close(at, drained)
        }
        fn position(&self) -> Option<Position> {
            self.inner.position()
        }
        fn open_run(&self) -> Option<String> {
            self.inner.open_run()
        }
    }

    /// Holds its first `sync` at a gate, then lets it through; once `fail_next` is set, the
    /// next `append` fails with an io error.
    struct GatedThenFails {
        inner: RunLog,
        first: Arc<AtomicBool>,
        blocked: Arc<AtomicBool>,
        open: Arc<AtomicBool>,
        fail_next: Arc<AtomicBool>,
    }

    impl RunSink for GatedThenFails {
        fn start(&mut self, header: RunHeader) -> io::Result<()> {
            self.inner.start(header)
        }
        fn append(&mut self, end: u64, text: &str) -> io::Result<bool> {
            if self.fail_next.swap(false, Ordering::SeqCst) {
                return Err(io::Error::other("disk gone"));
            }
            self.inner.append(end, text)
        }
        fn sync(&mut self) -> io::Result<()> {
            if self.first.swap(false, Ordering::SeqCst) {
                self.blocked.store(true, Ordering::SeqCst);
                while !self.open.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(10));
                }
            }
            self.inner.sync()
        }
        fn close(&mut self, at: LogTime, drained: bool) -> io::Result<()> {
            self.inner.close(at, drained)
        }
        fn position(&self) -> Option<Position> {
            self.inner.position()
        }
        fn open_run(&self) -> Option<String> {
            self.inner.open_run()
        }
    }

    /// Serves like `FakeRiot`, but every call waits at a gate and the calls inside at once are counted.
    struct BlockingRiot {
        inner: Arc<FakeRiot>,
        open: Mutex<bool>,
        gate: std::sync::Condvar,
        inside: std::sync::atomic::AtomicUsize,
        most: std::sync::atomic::AtomicUsize,
        /// The first game a call was made for.
        first: Mutex<Option<journal_core::ids::GameId>>,
    }

    impl BlockingRiot {
        fn new() -> Arc<BlockingRiot> {
            Arc::new(BlockingRiot {
                inner: fake_riot(),
                open: Mutex::new(false),
                gate: std::sync::Condvar::new(),
                inside: std::sync::atomic::AtomicUsize::new(0),
                most: std::sync::atomic::AtomicUsize::new(0),
                first: Mutex::new(None),
            })
        }
        fn release(&self) {
            *self.open.lock().unwrap() = true;
            self.gate.notify_all();
        }
        fn most_at_once(&self) -> usize {
            self.most.load(Ordering::SeqCst)
        }
        fn inside_now(&self) -> usize {
            self.inside.load(Ordering::SeqCst)
        }
    }

    impl Riot for BlockingRiot {
        fn client_present(&self) -> bool {
            true
        }
        fn fetch_summary(&self, game: &journal_core::ids::GameId, region: Option<&journal_core::region::RegionKey>, retry: bool) -> FetchResult {
            self.first.lock().unwrap().get_or_insert_with(|| game.clone());
            let now = self.inside.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            let open = self.open.lock().unwrap();
            let _held = self.gate.wait_timeout_while(open, Duration::from_secs(20), |open| !*open).unwrap();
            let result = self.inner.fetch_summary(game, region, retry);
            self.inside.fetch_sub(1, Ordering::SeqCst);
            result
        }
    }

    /// Fails its next `append` with an io error once armed.
    struct FailsWhenArmed {
        inner: RunLog,
        armed: Arc<AtomicBool>,
    }

    impl RunSink for FailsWhenArmed {
        fn start(&mut self, header: RunHeader) -> io::Result<()> {
            self.inner.start(header)
        }
        fn append(&mut self, end: u64, text: &str) -> io::Result<bool> {
            if self.armed.swap(false, Ordering::SeqCst) {
                return Err(io::Error::other("disk gone"));
            }
            self.inner.append(end, text)
        }
        fn sync(&mut self) -> io::Result<()> {
            self.inner.sync()
        }
        fn close(&mut self, at: LogTime, drained: bool) -> io::Result<()> {
            self.inner.close(at, drained)
        }
        fn position(&self) -> Option<Position> {
            self.inner.position()
        }
        fn open_run(&self) -> Option<String> {
            self.inner.open_run()
        }
    }

    #[test]
    fn keep_bytes_saves_the_player_id_before_the_body() {
        let tmp = TempDir::new().unwrap();
        let data = DataDir::at(tmp.path().join("data"));
        data.create().unwrap();
        let game = GameId("game-one".into());
        let result = FetchResult {
            body: Some(b"{}".to_vec()),
            self_puuid: Some(FIXTURE_SELF.to_string()),
            ..FetchResult::of(journal_core::machine::fetch::Outcome::Saved)
        };
        // A folder where state.db goes: the identity cannot be written.
        std::fs::create_dir(data.state_db()).unwrap();
        keep_bytes(&data, &game, &result);
        assert!(!data.summary(&game).exists(), "the body was written without its player id");

        // With a usable state.db both are saved.
        std::fs::remove_dir(data.state_db()).unwrap();
        keep_bytes(&data, &game, &result);
        assert!(data.summary(&game).exists());
        assert_eq!(StateDb::open(&data.state_db()).unwrap().identities().unwrap().len(), 1);
    }

    #[test]
    fn results_left_in_a_failed_batch_keep_their_bytes() {
        let mut world = World::new();
        // A client that is present but never answers: the attempts of the worker threads end without bytes.
        let riot = FakeRiot::new(fixture_summaries(), &ManualClock::new(0));
        riot.set_silent(true);
        let armed = Arc::new(AtomicBool::new(false));
        let flag = armed.clone();
        // The watcher thread parks in the status callback when a fetch is first reported, which is
        // before its worker starts: whatever is queued meanwhile reaches it as one batch.
        let (reached_tx, reached_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Mutex::new(release_rx);
        let parked = AtomicBool::new(false);
        let seen = world.statuses.clone();
        let handle = spawn_with(
            world.places.clone(),
            riot.clone(),
            world._tmp.path().join("riot"),
            move |inner| Box::new(FailsWhenArmed { inner, armed: flag.clone() }),
            vec![Duration::from_millis(100)],
            move |status| {
                let fetching = status == Status::Fetching;
                seen.lock().unwrap().push(status);
                if fetching && !parked.swap(true, Ordering::SeqCst) {
                    let _ = reached_tx.send(());
                    let _ = release_rx.lock().unwrap().recv();
                }
            },
            || {},
        );
        wait_for("the first status", || !world.statuses.lock().unwrap().is_empty());

        let lines = fixture_lines(A);
        let shift = now_ms() - 20_000 - last_game_end(&lines).0;
        let lines = restamp(&lines, LogTime(last_time(&lines).0 + shift));
        let split = lines.len() * 3 / 4;
        world.game.append(&lines[..split]);
        reached_rx.recv_timeout(Duration::from_secs(3)).expect("a fetch was reported");

        // The job is in flight on disk and the watcher thread is parked. Queue, in this order: a log
        // wake whose lines the sink refuses, and the result of the attempt with its bytes.
        let job = world.jobs().into_iter().find(|j| matches!(j.state, FetchState::InFlight { .. })).expect("a job in flight");
        let body = fixture_summaries().remove(&job.game.0).unwrap();
        armed.store(true, Ordering::SeqCst);
        world.game.append(&lines[split..]);
        handle.tx.send(Msg::Wake(Wake::Log)).unwrap();
        let result = FetchResult {
            body: Some(body),
            self_puuid: Some(FIXTURE_SELF.to_string()),
            ..FetchResult::of(journal_core::machine::fetch::Outcome::Saved)
        };
        handle.tx.send(Msg::Fetched { generation: 1, game: job.game.clone(), result }).unwrap();
        release_tx.send(()).unwrap();

        wait_for("the problem status", || {
            world.statuses.lock().unwrap().contains(&Status::problem(ProblemKind::Disk))
        });
        let summary = world.places.data.summary(&job.game);
        wait_for("the summary of the lost result on disk", || summary.exists());
        wait_for("the job finished", || {
            world.jobs().iter().any(|j| j.game == job.game && j.state == FetchState::Done)
        });
        // Only the parked worker's own call was made for this game: the restart asked for nothing more.
        assert_eq!(riot.calls_for(&job.game), 1);
    }

    #[test]
    fn a_restart_waits_for_the_running_fetch_and_never_runs_two_at_once() {
        let counts_of = |report: String| report.lines().nth(1).unwrap().to_string();
        let reference = {
            let mut rig = Rig::new(fixture_summaries());
            rig.play_all(&fixture_lines(A));
            counts_of(rig.report())
        };
        let mut world = World::new();
        let riot = BlockingRiot::new();
        let armed = Arc::new(AtomicBool::new(false));
        let flag = armed.clone();
        let _handle = world.start(riot.clone(), move |inner| Box::new(FailsWhenArmed { inner, armed: flag.clone() }));

        let lines = fixture_lines(A);
        let shift = now_ms() - 20_000 - last_game_end(&lines).0;
        let lines = restamp(&lines, LogTime(last_time(&lines).0 + shift));
        let split = lines.len() * 3 / 4;
        world.game.append(&lines[..split]);
        wait_for("a fetch to be running", || riot.inside_now() == 1);

        // The sink fails on the next stored line: the runtime errors while the fetch is still running.
        armed.store(true, Ordering::SeqCst);
        world.game.append(&lines[split..]);
        wait_for("the problem status", || {
            world.statuses.lock().unwrap().contains(&Status::problem(ProblemKind::Disk))
        });
        // The restart has to wait for the fetch: no second one may start meanwhile.
        std::thread::sleep(Duration::from_millis(1_500));
        assert_eq!(riot.most_at_once(), 1);
        riot.release();
        wait_for("every game recorded, once", || world.report().is_some_and(|r| counts_of(r) == reference));
        assert_eq!(riot.most_at_once(), 1);
        // The attempt that ran across the restart is the only call for its game: its bytes were kept.
        let running = riot.first.lock().unwrap().clone().expect("a fetch ran");
        assert_eq!(riot.inner.calls_for(&running), 1);
    }

    #[test]
    fn the_watcher_hands_the_runs_region_to_the_fetch() {
        let mut world = World::new();
        let riot = fake_riot();
        let _handle = world.start(riot.clone(), identity);
        let lines = fixture_lines(A);
        let mut run = vec![region_line("eu", &lines[0])];
        run.extend(lines);
        // A minute ago, so the first attempt is already due and the game is not too old to fetch.
        world.game.append(&restamp(&run, LogTime(now_ms() - 60_000)));
        wait_for_longer("a fetch attempt", || world.jobs().iter().any(|j| riot.calls_for(&j.game) > 0));
        let asked: Vec<Option<String>> = world.jobs().iter().flat_map(|j| riot.regions_for(&j.game)).collect();
        assert!(!asked.is_empty());
        assert!(asked.iter().all(|r| r.as_deref() == Some("eu")), "{asked:?}");
    }

    #[test]
    fn a_line_written_to_the_log_reaches_the_journal_within_three_seconds() {
        let mut world = World::new();
        let _handle = world.start(fake_riot(), identity);
        world.game.append(&fixture_lines(A));
        wait_for("the set in the journal", || world.counts().is_some_and(|c| !c.starts_with("sets: 0")));
    }

    #[test]
    fn the_change_callback_fires_once_per_changed_turn() {
        let mut world = World::new();
        let handle = world.start(fake_riot(), identity);
        wait_for("the start turn's signal", || world.changes.load(Ordering::SeqCst) >= 1);
        std::thread::sleep(Duration::from_millis(300));
        let settled = world.changes.load(Ordering::SeqCst);
        for _ in 0..5 {
            handle.tx.send(Msg::Wake(Wake::Timer)).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(world.changes.load(Ordering::SeqCst), settled, "idle turns must not signal");

        world.game.append(&fixture_lines(A));
        wait_for("a signal for the new lines", || world.changes.load(Ordering::SeqCst) > settled);
    }

    /// Holds `path` open without delete sharing, as a window reading the journal does.
    #[cfg(windows)]
    fn hold(path: &std::path::Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(1 | 2).open(path).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_rebuild_that_fails_is_done_by_the_next_runtime() {
        use journal_store::journal::AnomalyClass;
        let world = World::new();
        let handle = world.start(fake_riot(), identity);
        let db = world.places.data.journal_db();
        // A mark only a rebuild removes.
        wait_for("the journal", || Journal::open(&db).ok().flatten().is_some());
        let mark = || {
            let mut journal = Journal::open(&db).unwrap().unwrap();
            journal.add_anomaly("mark", 0, 0, LogTime(0), AnomalyClass::Store, "test", "mark", "mark").unwrap();
        };
        mark();
        let marked = world.report().unwrap();

        // The file is held for longer than the delete waits: the rebuild fails and the runtime restarts.
        let held = hold(&db);
        handle.tx.send(Msg::Wake(Wake::Rebuild)).unwrap();
        wait_for_longer("the problem status", || {
            world.statuses.lock().unwrap().contains(&Status::problem(ProblemKind::Disk))
        });
        drop(held);
        wait_for_longer("the rebuild by the next runtime", || world.report().is_some_and(|r| r != marked));
    }

    #[cfg(windows)]
    #[test]
    fn a_rebuild_queued_behind_a_failing_wake_is_kept() {
        use journal_store::journal::AnomalyClass;
        let mut world = World::new();
        let (blocked, open, fail_next) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (b, o, f) = (blocked.clone(), open.clone(), fail_next.clone());
        let first = Arc::new(AtomicBool::new(true));
        let handle = world.start(fake_riot(), move |inner| {
            Box::new(GatedThenFails { inner, first: first.clone(), blocked: b.clone(), open: o.clone(), fail_next: f.clone() })
        });
        let db = world.places.data.journal_db();
        wait_for("the journal", || Journal::open(&db).ok().flatten().is_some());
        // A mark only a rebuild removes.
        let mut journal = Journal::open(&db).unwrap().unwrap();
        journal.add_anomaly("mark", 0, 0, LogTime(0), AnomalyClass::Store, "test", "mark", "mark").unwrap();
        drop(journal);

        // The watcher is held inside its first wake while a second log wake and a rebuild queue up
        // behind it: they arrive as one batch, and the log wake fails.
        world.game.append(&fixture_lines(A));
        wait_for("the first wake to be held", || blocked.load(Ordering::SeqCst));
        world.game.append(&fixture_lines(B));
        handle.tx.send(Msg::Wake(Wake::Log)).unwrap();
        handle.tx.send(Msg::Wake(Wake::Rebuild)).unwrap();
        fail_next.store(true, Ordering::SeqCst);
        open.store(true, Ordering::SeqCst);

        wait_for("the problem status", || world.statuses.lock().unwrap().contains(&Status::problem(ProblemKind::Disk)));
        wait_for_longer("the rebuild by the next runtime", || world.report().is_some_and(|r| r.contains("0 store")));
    }

    #[test]
    fn a_panicking_fetch_does_not_stop_tracking() {
        let mut world = World::new();
        let _handle = world.start(Arc::new(PanickingRiot), identity);
        // Shifted so that the last game of the set ended 20 s ago: its first slot (15 s) is due.
        let lines = fixture_lines(A);
        let shift = now_ms() - 20_000 - last_game_end(&lines).0;
        world.game.append(&restamp(&lines, LogTime(last_time(&lines).0 + shift)));
        wait_for("the last game's job to survive a panicked attempt", || {
            let jobs = world.jobs();
            let last = jobs.iter().max_by_key(|j| j.ended_at.0);
            last.is_some_and(|j| matches!(j.state, FetchState::Scheduled { requests: 1, .. }))
        });
        let before = world.counts().unwrap();
        world.game.append(&restamp(&fixture_lines(B), LogTime(now_ms() - 10_000)));
        wait_for("the second set", || world.counts().is_some_and(|c| c != before));
    }

    #[test]
    fn a_runtime_error_restarts_the_watcher_from_disk() {
        let reference = {
            let mut rig = Rig::new(fixture_summaries());
            rig.play_all(&fixture_lines(A));
            rig.report().lines().nth(1).unwrap().split("  recorded").next().unwrap().to_string()
        };
        let mut world = World::new();
        let armed = Arc::new(AtomicBool::new(true));
        let flag = armed.clone();
        let _handle = world.start(fake_riot(), move |inner| Box::new(FailsOnce { inner, armed: flag.clone() }));
        world.game.append(&fixture_lines(A));
        wait_for("the problem status", || {
            world.statuses.lock().unwrap().contains(&Status::problem(ProblemKind::Disk))
        });
        wait_for_longer("the set, once", || world.counts().is_some_and(|c| c == reference));
        assert!(!armed.load(Ordering::SeqCst));
        // The journal is written before the status is reported: wait for the status, do not sample it.
        wait_for_longer("game running after the restart", || {
            world.statuses.lock().unwrap().last() == Some(&Status::GameRunning)
        });
    }

    #[test]
    fn a_watch_problem_line_carries_no_path() {
        let path = std::path::PathBuf::from(r"C:\Users\someone\AppData\Local\Lion\Saved\Logs");
        let with_path = notify::Error::path_not_found().add_path(path.clone());
        let io = notify::Error::io(io::Error::new(io::ErrorKind::PermissionDenied, path.display().to_string()));
        let generic = notify::Error::generic(&path.display().to_string());
        for e in [with_path, io, generic] {
            let line = watch_problem("watch", "log folder", &e);
            assert!(!line.contains("someone") && !line.contains("Users"), "{line}");
            assert!(line.starts_with("could not watch the log folder: "), "{line}");
        }
        let io = notify::Error::io(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(watch_problem("create a watch for", "riot folder", &io), "could not create a watch for the riot folder: io PermissionDenied");
    }

    #[test]
    fn a_store_error_line_for_a_disk_error_is_only_the_kind() {
        let e = StoreError::Io(io::Error::new(io::ErrorKind::NotFound, r"C:\Users\someone\x"));
        assert_eq!(store_error_text(&e), "io error (NotFound)");
    }

    #[test]
    fn a_store_error_line_for_a_database_error_carries_no_path() {
        let invalid = StoreError::Db(r"Invalid path: C:\Users\someone\AppData\Local\JournalKO\state.db".into());
        let line = store_error_text(&invalid);
        assert!(!line.contains("someone") && !line.contains("AppData"), "{line}");
        assert_eq!(line, "database error (details withheld)");
        assert_eq!(store_error_text(&StoreError::Db("no such table: games".into())), "database error: no such table: games");
        assert_eq!(store_error_text(&StoreError::Db("x".repeat(200))).len(), "database error: ".len() + 80);
        assert_eq!(store_error_text(&StoreError::Other("y".repeat(300))).len(), "store error: ".len() + 120);
        assert_eq!(store_error_text(&StoreError::Other("journal.db is not open".into())), "store error: journal.db is not open");
    }

    #[test]
    fn the_status_callback_fires_only_on_change() {
        let world = World::new();
        let _handle = world.start(fake_riot(), identity);
        std::thread::sleep(Duration::from_millis(500));
        let seen = world.statuses.lock().unwrap().clone();
        assert_eq!(seen, vec![Status::Watching]);

        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = log.clone();
        let mut notifier = Notifier { last: None, callback: Box::new(move |s| sink.lock().unwrap().push(s)) };
        for status in [Status::Watching, Status::Watching, Status::Fetching, Status::Fetching, Status::Watching] {
            notifier.set(status);
        }
        assert_eq!(*log.lock().unwrap(), vec![Status::Watching, Status::Fetching, Status::Watching]);
    }
}
