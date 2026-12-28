//! Test helpers for the runtime and for the tasks that build on it: a manual clock, a fake Riot
//! client, a fake game that writes `Lion.log`, and the caller's loop in miniature.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use journal_core::ids::{GameId, LogTime};
use journal_core::log::line_time;
use journal_core::machine::fetch::Outcome;
use journal_core::region::RegionKey;
use journal_sources::riot::{retry_routes_here, sgp_servers, FetchResult, Riot};
use journal_store::journal::Journal;
use journal_store::runlog::{RunLog, RunSink};
use journal_store::state::{Job, StateDb};
use tempfile::TempDir;

use crate::runtime::{Clock, FetchOrder, Places, Runtime, Turn, Wake};

/// Made-up past games, as the store's tests have them.
#[path = "../../store/tests/common/past.rs"]
pub mod site;

pub const FIXTURE_SELF: &str = "00000000-0000-5000-8000-000000000001";

#[derive(Clone)]
pub struct ManualClock(pub Arc<AtomicI64>);

impl ManualClock {
    pub fn new(at: i64) -> ManualClock {
        ManualClock(Arc::new(AtomicI64::new(at)))
    }
    pub fn get(&self) -> LogTime {
        LogTime(self.0.load(Ordering::SeqCst))
    }
    pub fn set(&self, at: LogTime) {
        self.0.store(at.0, Ordering::SeqCst);
    }
    /// The clock never goes back.
    pub fn advance_to(&self, at: LogTime) {
        self.0.fetch_max(at.0, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> LogTime {
        self.get()
    }
}

/// Serves the summaries it was given; everything else is "not published". Counts every call.
pub struct FakeRiot {
    pub client: AtomicBool,
    /// True: the lockfile is there but every attempt ends `NoClient` (starting, not logged in, stale).
    silent: AtomicBool,
    served: HashMap<String, Vec<u8>>,
    clock: ManualClock,
    calls: Mutex<Vec<(String, i64)>>,
    /// The region given with each call, by game.
    regions: Mutex<Vec<(String, Option<String>)>>,
    /// When set, every call that is not silent ends with this outcome and no body.
    answer: Mutex<Option<Outcome>>,
    /// The Riot Client's region answer; only a retry looks at it (`retry_routes_here`).
    client_answer: Mutex<Option<String>>,
}

impl FakeRiot {
    pub fn new(served: HashMap<String, Vec<u8>>, clock: &ManualClock) -> Arc<FakeRiot> {
        Arc::new(FakeRiot { client: AtomicBool::new(true), silent: AtomicBool::new(false), served, clock: clock.clone(), calls: Mutex::new(Vec::new()), regions: Mutex::new(Vec::new()), answer: Mutex::new(None), client_answer: Mutex::new(Some("NA".into())) })
    }
    pub fn set_client(&self, present: bool) {
        self.client.store(present, Ordering::SeqCst);
    }
    /// A client that is present but does not answer: every call returns `NoClient`.
    pub fn set_silent(&self, silent: bool) {
        self.silent.store(silent, Ordering::SeqCst);
    }
    pub fn set_client_answer(&self, answer: Option<&str>) {
        *self.client_answer.lock().unwrap() = answer.map(str::to_string);
    }
    pub fn set_answer(&self, outcome: Option<Outcome>) {
        *self.answer.lock().unwrap() = outcome;
    }
    pub fn total_calls(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
    /// The clock time of each call for this game.
    pub fn call_times(&self, game: &GameId) -> Vec<i64> {
        self.calls.lock().unwrap().iter().filter(|(g, _)| *g == game.0).map(|(_, t)| *t).collect()
    }
    pub fn calls_for(&self, game: &GameId) -> usize {
        self.call_times(game).len()
    }
    pub fn called_games(&self) -> Vec<String> {
        let mut games: Vec<String> = self.calls.lock().unwrap().iter().map(|(g, _)| g.clone()).collect();
        games.sort();
        games.dedup();
        games
    }
    /// The region each call for this game was given, in call order.
    pub fn regions_for(&self, game: &GameId) -> Vec<Option<String>> {
        self.regions.lock().unwrap().iter().filter(|(g, _)| *g == game.0).map(|(_, r)| r.clone()).collect()
    }
    pub fn serves(&self, game: &str) -> bool {
        self.served.contains_key(game)
    }
}

impl Riot for FakeRiot {
    fn client_present(&self) -> bool {
        self.client.load(Ordering::SeqCst)
    }
    /// A retry the real client would hold back returns `NoClient` before it counts as a call: nothing left the PC.
    fn fetch_summary(&self, game: &GameId, region: Option<&RegionKey>, retry: bool) -> FetchResult {
        let answer = self.client_answer.lock().unwrap().clone();
        if retry && !retry_routes_here(&sgp_servers(), region, answer.as_deref()) {
            return FetchResult { client_region: answer, ..FetchResult::of(Outcome::NoClient) };
        }
        self.calls.lock().unwrap().push((game.0.clone(), self.clock.get().0));
        self.regions.lock().unwrap().push((game.0.clone(), region.map(|k| k.as_str().to_string())));
        if self.silent.load(Ordering::SeqCst) {
            return FetchResult::of(Outcome::NoClient);
        }
        if let Some(outcome) = *self.answer.lock().unwrap() {
            return FetchResult::of(outcome);
        }
        let body = self.served.get(&game.0).cloned();
        let outcome = if body.is_some() { Outcome::Saved } else { Outcome::NotPublished };
        FetchResult { body, self_puuid: Some(FIXTURE_SELF.to_string()), ..FetchResult::of(outcome) }
    }
}

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

pub fn fixture_names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(repo_root().join("fixtures").join("logs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".kept.log.gz"))
        .collect();
    names.sort();
    names
}

pub fn fixture_lines(part: &str) -> Vec<String> {
    let name = fixture_names().into_iter().find(|n| n.contains(part)).expect("no such fixture");
    let file = std::fs::File::open(repo_root().join("fixtures").join("logs").join(name)).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    text.split('\n').filter(|l| !l.is_empty()).map(str::to_string).collect()
}

pub fn fixture_summaries() -> HashMap<String, Vec<u8>> {
    let mut all = HashMap::new();
    for entry in std::fs::read_dir(repo_root().join("fixtures").join("summaries")).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_stem().unwrap().to_string_lossy().into_owned();
        all.insert(id, std::fs::read(&path).unwrap());
    }
    all
}

/// The fixture summaries of the series whose id starts with `prefix`, by game id.
pub fn summaries_of_series(prefix: &str) -> BTreeMap<String, Vec<u8>> {
    fixture_summaries()
        .into_iter()
        .filter(|(_, bytes)| {
            let v: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            v["SeriesInfo"]["SeriesID"].as_str().is_some_and(|s| s.starts_with(prefix))
        })
        .collect()
}

/// The region line of a run, with the `[stamp][frame]` of `like`.
pub fn region_line(key: &str, like: &str) -> String {
    let stamp_end = like.find(']').expect("a log line has a stamp") + 1;
    let frame_end = stamp_end + like[stamp_end..].find(']').expect("a log line has a frame") + 1;
    format!(r#"{}LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "{key}" in client config"#, &like[..frame_end])
}

pub fn time_of(line: &str) -> LogTime {
    line_time(line).expect("a fixture line has a time")
}

pub fn last_time(lines: &[String]) -> LogTime {
    time_of(lines.last().expect("no lines"))
}

const BOM: &[u8] = b"\xEF\xBB\xBF";
const NOISE: &str = "[2026.11.08-15.30.14:100][476]RGIOPHttp: something the journal drops";

/// Stands in for the game: owns the log folder and writes `Lion.log` the way the game does.
pub struct FakeGame {
    dir: TempDir,
    backups: u32,
}

impl FakeGame {
    pub fn new() -> FakeGame {
        FakeGame { dir: TempDir::new().unwrap(), backups: 0 }
    }
    pub fn log_dir(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }
    fn live(&self) -> PathBuf {
        self.dir.path().join("Lion.log")
    }
    pub fn exists(&self) -> bool {
        self.live().exists()
    }

    /// Appends the kept lines, CRLF-terminated, each followed by one line the journal drops.
    /// Returns the offset where each kept line ends in `Lion.log`.
    pub fn append(&mut self, lines: &[String]) -> Vec<u64> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(self.live()).unwrap();
        let offset = file.metadata().unwrap().len();
        let mut bytes = Vec::new();
        if offset == 0 {
            bytes.extend_from_slice(BOM);
        }
        let mut ends = Vec::new();
        for line in lines {
            bytes.extend_from_slice(line.as_bytes());
            bytes.extend_from_slice(b"\r\n");
            ends.push(offset + bytes.len() as u64);
            bytes.extend_from_slice(NOISE.as_bytes());
            bytes.extend_from_slice(b"\r\n");
        }
        file.write_all(&bytes).unwrap();
        ends
    }

    /// The game starts again: the log is copied to a backup, then emptied in place, so it keeps its file id.
    pub fn relaunch(&mut self) {
        self.backups += 1;
        if self.live().exists() {
            std::fs::copy(self.live(), self.dir.path().join(format!("Lion-backup-{}.log", self.backups))).unwrap();
        }
        std::fs::File::create(self.live()).unwrap();
    }
}

/// The caller's loop in miniature. While a fetch is wanted it runs it synchronously; otherwise it
/// wakes the runtime at its `next_wake` as long as that is not after `until`.
pub fn drive(rt: &mut Runtime, riot: &FakeRiot, clock: &ManualClock, mut turn: Turn, until: LogTime) -> Turn {
    loop {
        if let Some(FetchOrder { game, region, retry }) = turn.start_fetch.take() {
            let result = riot.fetch_summary(&game, region.as_ref(), retry);
            turn = rt.handle(Wake::FetchDone { game, result }).unwrap();
        } else if turn.next_wake <= until {
            clock.advance_to(turn.next_wake);
            turn = rt.handle(Wake::Timer).unwrap();
        } else {
            return turn;
        }
    }
}

/// Appends `lines` to the fake log `chunk` lines at a time. Before a chunk is written the runtime is
/// driven up to the time of the chunk's first line, so timers that fell due in the quiet before it
/// fire on time. Then the clock moves to the chunk's last line, the chunk is written and the runtime
/// is driven to that time.
pub fn play(
    rt: &mut Runtime,
    mut turn: Turn,
    game: &mut FakeGame,
    riot: &FakeRiot,
    clock: &ManualClock,
    lines: &[String],
    chunk: usize,
) -> Turn {
    turn = drive(rt, riot, clock, turn, clock.get());
    for part in lines.chunks(chunk.max(1)) {
        // Every fetch job finishes within 15 minutes, so two hours of quiet is plenty to drive through.
        let first = time_of(&part[0]);
        drive(rt, riot, clock, turn, LogTime(first.0.min(clock.get().0 + 7_200_000)));
        clock.advance_to(first);
        game.append(part);
        let at = last_time(part);
        clock.advance_to(at);
        turn = rt.handle(Wake::Log).unwrap();
        turn = drive(rt, riot, clock, turn, at);
    }
    turn
}

/// `UNIX ms` as the `YYYY.MM.DD-HH.MM.SS:mmm` stamp the game writes (UTC).
fn stamp(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let secs = rest / 1000;
    format!(
        "{year:04}.{month:02}.{day:02}-{:02}.{:02}.{:02}:{:03}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60,
        rest % 1000
    )
}

/// Shifts every timestamp by the same amount so that the last line carries `last_at`.
pub fn restamp(lines: &[String], last_at: LogTime) -> Vec<String> {
    let delta = last_at.0 - last_time(lines).0;
    lines
        .iter()
        .map(|line| match line_time(line) {
            // `[` + 23 characters of stamp + `]`
            Some(t) if line.len() > 25 => format!("[{}]{}", stamp(t.0 + delta), &line[25..]),
            _ => line.clone(),
        })
        .collect()
}

pub fn report(places: &Places) -> String {
    let journal = Journal::open(&places.data.journal_db()).unwrap().expect("journal.db is usable");
    let state = StateDb::open(&places.data.state_db()).unwrap();
    journal.report(&state.open_jobs().unwrap()).unwrap()
}

pub fn jobs(places: &Places) -> Vec<Job> {
    StateDb::open(&places.data.state_db()).unwrap().all_jobs().unwrap()
}

/// A whole test world: temp folders, the fake game, the clock, a fake Riot and the runtime.
pub struct Rig {
    pub places: Places,
    pub clock: ManualClock,
    pub riot: Arc<FakeRiot>,
    pub game: FakeGame,
    rt: Option<Runtime>,
    turn: Option<Turn>,
    /// This rig's own trouble memory, so tests never share the app's.
    pub trouble: &'static Mutex<crate::trouble::Memory>,
    /// Last: an open file in it would keep Windows from deleting it.
    _tmp: TempDir,
}

impl Rig {
    /// Starts the runtime before `Lion.log` exists, as the app does.
    pub fn new(served: HashMap<String, Vec<u8>>) -> Rig {
        let mut rig = Rig::unstarted(served);
        rig.restart();
        rig
    }

    pub fn unstarted(served: HashMap<String, Vec<u8>>) -> Rig {
        let tmp = TempDir::new().unwrap();
        let game = FakeGame::new();
        let places = Places {
            data: journal_store::paths::DataDir::at(tmp.path().join("data")),
            log_dir: game.log_dir(),
            replay_file: tmp.path().join("Lion").join("Saved").join("Replays").join("lastgame.lurf"),
        };
        let clock = ManualClock::new(1_000_000);
        let riot = FakeRiot::new(served, &clock);
        Rig { _tmp: tmp, places, clock, riot, game, rt: None, turn: None, trouble: fresh_trouble() }
    }

    /// Drops the runtime (if any) and starts a new one on the same folders.
    pub fn restart(&mut self) {
        self.restart_with(|log| Box::new(log));
    }

    pub fn restart_with(&mut self, wrap: impl FnOnce(RunLog) -> Box<dyn RunSink>) {
        self.kill();
        let (mut rt, turn) =
            Runtime::start_with_sink(self.places.clone(), Box::new(self.clock.clone()), self.riot.clone(), wrap).unwrap();
        rt.note_trouble_into(self.trouble);
        self.rt = Some(rt);
        self.turn = Some(turn);
    }

    /// Drops the runtime, as a crash would.
    pub fn kill(&mut self) {
        self.rt = None;
        self.turn = None;
    }

    pub fn rt(&mut self) -> &mut Runtime {
        self.rt.as_mut().expect("the runtime is not running")
    }

    pub fn turn(&self) -> &Turn {
        self.turn.as_ref().expect("the runtime is not running")
    }

    pub fn set_turn(&mut self, turn: Turn) {
        self.turn = Some(turn);
    }

    pub fn play(&mut self, lines: &[String], chunk: usize) {
        let turn = self.turn.take().unwrap();
        let rt = self.rt.as_mut().unwrap();
        self.turn = Some(play(rt, turn, &mut self.game, &self.riot, &self.clock, lines, chunk));
    }

    pub fn drive_until(&mut self, until: LogTime) {
        let turn = self.turn.take().unwrap();
        let rt = self.rt.as_mut().unwrap();
        self.turn = Some(drive(rt, &self.riot, &self.clock, turn, until));
    }

    pub fn drive_for(&mut self, ms: i64) {
        self.drive_until(LogTime(self.clock.get().0 + ms));
    }

    /// Plays everything in one chunk, then drives until every fetch job has finished.
    pub fn play_all(&mut self, lines: &[String]) {
        self.play(lines, lines.len());
        self.drive_until(LogTime(last_time(lines).0 + 1_000_000));
    }

    pub fn report(&self) -> String {
        report(&self.places)
    }

    pub fn jobs(&self) -> Vec<Job> {
        jobs(&self.places)
    }

    /// What the window would offer to report, with no tray problem and no game active.
    pub fn trouble(&self) -> Option<String> {
        self.trouble.lock().unwrap().current(&crate::runtime::Status::Watching, false, true, crate::lang::Lang::En).map(|t| t.text)
    }

    /// Forgets what this rig noted so far; the runtime notes into the new memory from now on.
    pub fn forget_trouble(&mut self) {
        self.trouble = fresh_trouble();
        let memory = self.trouble;
        self.rt().note_trouble_into(memory);
    }
}

/// Leaked on purpose: a test's memory must outlive its runtime, and a test is short.
fn fresh_trouble() -> &'static Mutex<crate::trouble::Memory> {
    Box::leak(Box::new(Mutex::new(crate::trouble::Memory::new())))
}
