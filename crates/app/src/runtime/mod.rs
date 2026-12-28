//! The runtime: the one place where effects happen. No Tauri types, no threads; a caller passes wakes in.
//! Order that must hold: store and sync a log line, then feed it. When anything on disk or in a
//! database fails, `handle` returns `Err`; the caller drops this `Runtime` and never uses it again,
//! and `Runtime::start` on the same folders recovers (it replays the open run file). No undo code.

mod fetching;
mod names;
#[cfg(test)]
mod tests;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use journal_core::ids::{GameId, LogTime};
use journal_core::log::{line_time, Line};
use journal_core::machine::fetch::{new_job, step, FetchInput, FetchState, Outcome};
use journal_core::machine::run::RunRegion;
use journal_core::region::RegionKey;
use journal_core::machine::tracker::{Story, StoryKind};
use journal_core::roster::Roster;
use journal_sources::riot::{FetchResult, Riot};
use journal_sources::tail::{Following, TailEvent, Tailer, ACTIVE_POLL_MS, ACTIVE_WINDOW_MS, IDLE_POLL_MS};
use journal_store::journal::Journal;
use journal_store::past::{self, Went};
use journal_store::paths::DataDir;
use journal_store::pipeline::{job_summary_state, settle_jobs, Pipeline};
use journal_store::rawfiles::clean_tmp;
use journal_store::rebuild::rebuild;
use journal_store::runlog::{Record, RunHeader, RunLog, RunReader, RunSink};
use journal_store::state::StateDb;
use journal_store::views::Reader;
use journal_store::{Result, StoreError};

use names::Captures;

/// The time source. Tests drive a manual one.
pub trait Clock: Send {
    fn now(&self) -> LogTime;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> LogTime {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        LogTime(i64::try_from(ms).unwrap_or(i64::MAX))
    }
}

/// The system clock moved by `offset_ms` (0 on a real run; see `window::watcher_clock`).
#[derive(Debug, Clone, Copy)]
pub struct ShiftedClock {
    pub offset_ms: i64,
}

impl Clock for ShiftedClock {
    fn now(&self) -> LogTime {
        LogTime(SystemClock.now().0 + self.offset_ms)
    }
}

pub enum Wake {
    Log,
    Lockfile,
    Timer,
    FetchDone { game: GameId, result: FetchResult },
    Rebuild,
    /// The bracket sets in `state.db` are others.
    Marks,
    /// The link is another one, or what it gave (`journal_store::past`).
    Past,
}

/// `FetchResult` carries a player id and a whole response body, so it is never printed.
impl fmt::Debug for Wake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Wake::Log => f.write_str("Log"),
            Wake::Lockfile => f.write_str("Lockfile"),
            Wake::Timer => f.write_str("Timer"),
            Wake::FetchDone { game, result } => write!(f, "FetchDone({}, {:?})", game.0, result.outcome),
            Wake::Rebuild => f.write_str("Rebuild"),
            Wake::Marks => f.write_str("Marks"),
            Wake::Past => f.write_str("Past"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Watching,
    GameRunning,
    Fetching,
    Problem(Problem),
}

/// Why tracking is in trouble: what it is, and the technical text for the few kinds that have one.
/// Worded only where it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub kind: ProblemKind,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    GameLog,
    Tracking,
    Disk,
    Database,
    Restarting,
    /// Tracking never started; the detail says why, in English.
    NotTracking,
}

impl ProblemKind {
    /// Its name in the window's trouble id: `problem-<id>`.
    pub fn id(self) -> &'static str {
        match self {
            ProblemKind::GameLog => "game-log",
            ProblemKind::Tracking => "tracking",
            ProblemKind::Disk => "disk",
            ProblemKind::Database => "database",
            ProblemKind::Restarting => "restarting",
            ProblemKind::NotTracking => "not-tracking",
        }
    }
}

impl Status {
    /// A problem with no detail.
    pub fn problem(kind: ProblemKind) -> Status {
        Status::Problem(Problem { kind, detail: None })
    }
}

/// Something that happened during a turn that the caller may want to log. Ids and counts only:
/// never line text, names, player ids or URLs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    RunStarted,
    /// What a run knows about its region: sent when the region line is seen, when two lines
    /// disagree, and once at the run's end when it never showed one.
    RunRegion(RunRegion),
    Rotated { drained: bool },
    SetClosed { series: String, games: usize },
    /// A set turned out to be cabinet training and was removed with its unfinished fetches.
    SetDropped { series: String, games: usize },
    /// `region` is the region stored with the job; `lookup_host` the server the lookup went to;
    /// `client_region` what the Riot Client answered. Hosts and region names only, never a URL.
    FetchFinished {
        game: GameId,
        outcome: Outcome,
        requests: u8,
        region: Option<RegionKey>,
        lookup_host: Option<String>,
        client_region: Option<String>,
        download_host: Option<String>,
    },
    NamesCaptured { game: GameId, names: usize },
    /// This start's last tries are all answered: how many games were tried and how many got their stats.
    RetryRound { games: usize, saved: usize },
    Rebuilt { runs: usize, ms: u64 },
    /// What a journal that was made has from the linked web account.
    PastGames(Went),
    /// What another link left in `raw/past` and could not be removed.
    PastKept { count: u32 },
    FetchAnomaly { game: GameId, state: &'static str, input: String },
    /// A log line batch or a rotation arrived with no run open, and was ignored.
    Ignored(&'static str),
    /// The game log could not be read for `BLOCKED_AFTER_MS` in a row. Sent once per such stretch.
    LogUnreadable,
    /// Oversized log lines dropped so far (sent whenever the total grows).
    LinesDropped { total: u64 },
    /// Old run files that could not be repaired at start and were left as they were.
    RunFilesSkipped { count: u32 },
    /// Folders of `raw/` whose leftover temporary file could not be removed at start.
    LeftoversKept { count: u32 },
}

/// One fetch attempt the caller is asked to run: the game, and the region of the run it was played
/// in (`None` when that run had none). `retry`: a last try for a given-up game (`Riot::fetch_summary`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchOrder {
    pub game: GameId,
    pub region: Option<RegionKey>,
    pub retry: bool,
}

#[derive(Debug)]
pub struct Turn {
    /// The caller runs `riot.fetch_summary` for this order and later passes `Wake::FetchDone`.
    pub start_fetch: Option<FetchOrder>,
    pub next_wake: LogTime,
    pub status: Status,
    pub events: Vec<Event>,
    /// This turn wrote to `journal.db`: a screen showing it is out of date.
    pub changed: bool,
}

#[derive(Debug, Clone)]
pub struct Places {
    pub data: DataDir,
    pub log_dir: PathBuf,
    /// `...\Lion\Saved\Replays\lastgame.lurf`
    pub replay_file: PathBuf,
}

/// A log that could not be read on every poll for this long makes the status a problem.
pub const BLOCKED_AFTER_MS: i64 = 60_000;

/// True when every poll since `since` was blocked and that has lasted `BLOCKED_AFTER_MS`.
pub(crate) fn blocked_long_enough(since: Option<LogTime>, now: LogTime) -> bool {
    since.is_some_and(|t| now.0 - t.0 >= BLOCKED_AFTER_MS)
}

/// A game that ended this long ago or less may still have its names captured.
pub const NAMES_MAX_AGE_MS: i64 = 600_000;
/// The replay file is read this long after the game ended, so the game has written it.
pub const NAMES_DELAY_MS: i64 = 5_000;

struct OpenRun {
    pipeline: Pipeline,
    opened_at: LogTime,
    /// Where the run ends if the log rotates now: just after its last stored line.
    end: LogTime,
    /// The region state last reported as an event. `None`: nothing reported yet.
    region_said: Option<RunRegion>,
}

impl OpenRun {
    fn new(pipeline: Pipeline, opened_at: LogTime) -> OpenRun {
        OpenRun { pipeline, opened_at, end: opened_at, region_said: None }
    }

    /// The run's region for a fetch job created now.
    fn region(&self) -> Option<RegionKey> {
        self.pipeline.facts().region().cloned()
    }

    /// The event to send when the run's region state is news. A run that has shown no region yet
    /// says nothing until it ends (`closing`): the line may still come.
    fn region_news(&mut self, closing: bool) -> Option<Event> {
        let now = self.pipeline.facts().region.clone();
        let news = match &self.region_said {
            None => closing || now != RunRegion::Unknown,
            Some(said) => *said != now,
        };
        if !news {
            return None;
        }
        self.region_said = Some(now.clone());
        Some(Event::RunRegion(now))
    }

    fn stored(&mut self, text: &str) {
        self.end = line_time(text).map_or(self.opened_at, |t| LogTime(t.0 + 1));
    }
}

pub struct Runtime {
    places: Places,
    clock: Box<dyn Clock>,
    riot: Arc<dyn Riot>,
    state: StateDb,
    /// `None` only while a rebuild replaces the file.
    journal: Option<Journal>,
    sink: Box<dyn RunSink>,
    tailer: Tailer,
    run: Option<OpenRun>,
    roster: Roster,
    names: Captures,
    last_bytes: Option<LogTime>,
    /// The first unblocked read since start is done. Bytes before it may be old: the game wrote them
    /// while the app was not running, so they say a game is active only if the log was written lately.
    backlog_read: bool,
    /// Since when every poll has been blocked by an io error.
    blocked_since: Option<LogTime>,
    blocked_reported: bool,
    /// The tailer's dropped-line total already reported.
    dropped_seen: u64,
    /// After an attempt ended `NoClient`: no attempt starts before this time.
    client_silent_until: Option<LogTime>,
    /// Collected during a turn and handed out in its `Turn`.
    events: Vec<Event>,
    /// Set whenever the runtime writes to `journal.db`; handed out and cleared by `handle`.
    changed: bool,
    /// Where live fetches note trouble worth a bug report.
    trouble: &'static std::sync::Mutex<crate::trouble::Memory>,
    /// Whether the last status saw a game active; a change reloads an open window's strip.
    was_active: bool,
    /// The past games in the journal are still to be compared with the link's.
    past_due: bool,
    retries: fetching::Retries,
}

fn past_kept(count: u32) -> Option<Event> {
    (count > 0).then_some(Event::PastKept { count })
}

fn past_games(journal: &Journal) -> Result<Option<Event>> {
    let went = journal.past_went()?;
    Ok((went != Went::default()).then_some(Event::PastGames(went)))
}

fn journal_of(journal: &mut Option<Journal>) -> Result<&mut Journal> {
    journal.as_mut().ok_or_else(|| StoreError::Other("journal.db is not open".into()))
}

impl Runtime {
    pub fn start_with_sink(
        places: Places,
        clock: Box<dyn Clock>,
        riot: Arc<dyn Riot>,
        wrap: impl FnOnce(RunLog) -> Box<dyn RunSink>,
    ) -> Result<(Runtime, Turn)> {
        let data = &places.data;
        data.create()?;
        // A leftover that cannot be removed (something holds it open) must not stop the start. The
        // run log folder is cleaned by `RunLog::open`, which counts what it could not remove.
        let kept_tmp = u32::from(clean_tmp(&data.summaries_dir()).is_err()) + u32::from(clean_tmp(&data.names_dir()).is_err());
        let state = StateDb::open(&data.state_db())?;
        let run_log = RunLog::open(&data.logs())?;
        let skipped = run_log.skipped();
        // An old run closed by repair holds lines the live journal never saw: derive it afresh.
        let repaired = run_log.repaired_old_runs() > 0;
        let sink = wrap(run_log);
        let mut journal = Journal::open(&data.journal_db())?.filter(|_| !repaired);
        let mut events = Vec::new();
        if let Some(open) = &mut journal {
            let settled = past::settle(open, data, &state)?;
            events.extend(past_kept(settled.left));
            journal = journal.filter(|_| !settled.remake);
        }
        // The old file is closed by now.
        let journal = match journal {
            Some(journal) => journal,
            None => {
                let journal = rebuild(data, &state)?;
                events.extend(past_games(&journal)?);
                journal
            }
        };
        let following = sink.position().map(|p| Following {
            file_id: p.file_id,
            pos: p.pos,
            last_line: p.last_text.map(|text| Line { end: p.pos, text }),
        });
        let tailer = Tailer::new(places.log_dir.clone(), following);
        let mut rt = Runtime {
            places,
            clock,
            riot,
            state,
            journal: Some(journal),
            sink,
            tailer,
            run: None,
            roster: Roster::bundled(),
            names: Captures::default(),
            last_bytes: None,
            backlog_read: false,
            blocked_since: None,
            blocked_reported: false,
            dropped_seen: 0,
            client_silent_until: None,
            events,
            // The first turn always reads as changed: a window opened before it may be stale.
            changed: true,
            trouble: &crate::trouble::MEMORY,
            was_active: false,
            past_due: false,
            retries: fetching::Retries::default(),
        };
        if skipped > 0 {
            rt.events.push(Event::RunFilesSkipped { count: skipped });
        }
        if kept_tmp > 0 {
            rt.events.push(Event::LeftoversKept { count: kept_tmp });
        }
        let now = rt.clock.now();
        rt.replay_open_run(now)?;
        rt.queue_jobless()?;
        rt.restart_jobs(now)?;
        rt.retries = fetching::Retries::load(&rt.state, now)?;
        rt.reapply_recent_names();
        rt.put_marks(now)?;
        let turn = rt.handle(Wake::Timer)?;
        Ok((rt, turn))
    }

    /// Err = a disk or database error: drop this Runtime and start a new one.
    pub fn handle(&mut self, wake: Wake) -> Result<Turn> {
        let now = self.clock.now();
        let mut wakes = Vec::new();
        match wake {
            Wake::FetchDone { game, result } => self.finish_fetch(&game, result, now, &mut wakes)?,
            Wake::Rebuild => self.make_again(now)?,
            Wake::Marks => self.put_marks(now)?,
            Wake::Past => self.past_due = true,
            Wake::Log | Wake::Lockfile | Wake::Timer => {}
        }
        self.read_log(now)?;
        self.settle_past(now)?;
        self.capture_names(now)?;
        let start_fetch = self.schedule(now, &mut wakes)?;
        let next_wake = self.next_wake(now, &wakes)?;
        let status = self.status(now)?;
        Ok(Turn {
            start_fetch,
            next_wake,
            status,
            events: std::mem::take(&mut self.events),
            changed: std::mem::take(&mut self.changed),
        })
    }

    fn make_again(&mut self, now: LogTime) -> Result<()> {
        // The old file must be closed before it is replaced.
        self.journal = None;
        let started = std::time::Instant::now();
        let runs = journal_store::runlog::run_files(&self.places.data.logs())?.len();
        let journal = rebuild(&self.places.data, &self.state)?;
        let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.events.push(Event::Rebuilt { runs, ms });
        self.events.extend(past_games(&journal)?);
        self.journal = Some(journal);
        self.mark_changed();
        self.put_marks(now)?;
        self.queue_jobless()
    }

    /// Makes the journal again when the link has other past games for it. Not while a game is played: until it is over this
    /// looks again at every wake.
    fn settle_past(&mut self, now: LogTime) -> Result<()> {
        if !self.past_due || self.is_playing(now)? {
            return Ok(());
        }
        self.past_due = false;
        let settled = past::settle(journal_of(&mut self.journal)?, &self.places.data, &self.state)?;
        self.events.extend(past_kept(settled.left));
        if settled.remake { self.make_again(now) } else { Ok(()) }
    }

    fn is_playing(&self, now: LogTime) -> Result<bool> {
        let Some(journal) = Reader::open_whole(&self.places.data.journal_db())? else { return Ok(false) };
        Ok(crate::startgg::newest_played_until(&*journal, now.0)?.is_some())
    }

    /// Brings the journal to the player's merges and splits, then puts the bracket sets in it, if they are not there. A mark
    /// whose games are not one set any more goes. Runs at every start and after every rebuild.
    fn put_marks(&mut self, now: LogTime) -> Result<()> {
        let choices = journal_store::merges::all(self.state.db())?;
        if journal_store::merges::bring(journal_of(&mut self.journal)?, &choices)? {
            self.mark_changed();
        }
        if crate::startgg::put_in(&self.state, journal_of(&mut self.journal)?, now.0)? {
            self.mark_changed();
        }
        Ok(())
    }

    fn mark_changed(&mut self) {
        self.changed = true;
    }

    /// Feeds the open run's stored lines through a fresh `Pipeline`. Everything it writes is keyed,
    /// so lines that were already applied change nothing.
    fn replay_open_run(&mut self, now: LogTime) -> Result<()> {
        let Some(key) = self.sink.open_run() else { return Ok(()) };
        let mut reader = RunReader::open(&self.places.data.logs().join(format!("{key}.log")))?;
        let header = reader.header().clone();
        let mut run = OpenRun::new(Pipeline::new(&key, &header), header.opened_at);
        let stories = journal_of(&mut self.journal)?.batch(|j| {
            let mut stories = Vec::new();
            for record in reader.by_ref() {
                if let Record::Line { end, text } = record {
                    stories.extend(run.pipeline.line(j, end, &text)?);
                    run.stored(&text);
                }
            }
            Ok(stories)
        })?;
        let region = run.region();
        self.events.extend(run.region_news(false));
        self.run = Some(run);
        self.mark_changed();
        self.apply_stories(&stories, now, region.as_ref())
    }

    /// Reads whatever the tailer finds, stores and syncs it, then feeds it.
    fn read_log(&mut self, now: LogTime) -> Result<()> {
        let polled = self.tailer.poll();
        if polled.bytes > 0 && (self.backlog_read || log_written_within(&self.places.log_dir, now, ACTIVE_WINDOW_MS)) {
            self.last_bytes = Some(now);
        }
        self.backlog_read |= !polled.blocked;
        if polled.blocked {
            let since = *self.blocked_since.get_or_insert(now);
            if !self.blocked_reported && blocked_long_enough(Some(since), now) {
                self.blocked_reported = true;
                self.events.push(Event::LogUnreadable);
            }
        } else {
            self.blocked_since = None;
            self.blocked_reported = false;
        }
        let dropped = self.tailer.dropped_lines();
        if dropped > self.dropped_seen {
            self.dropped_seen = dropped;
            self.events.push(Event::LinesDropped { total: dropped });
        }
        for event in polled.events {
            match event {
                TailEvent::RunStarted { file_id, start } => {
                    let header = RunHeader { file_id, start, opened_at: now };
                    self.sink.start(header.clone())?;
                    let key = self.sink.open_run().ok_or_else(|| StoreError::Other("no run is open after start".into()))?;
                    self.run = Some(OpenRun::new(Pipeline::new(&key, &header), now));
                    self.events.push(Event::RunStarted);
                }
                TailEvent::Lines(lines) => {
                    let Some(run) = self.run.as_mut() else {
                        self.events.push(Event::Ignored("log lines arrived with no run open"));
                        continue;
                    };
                    let mut kept = Vec::new();
                    for line in lines {
                        if self.sink.append(line.end, &line.text)? {
                            run.stored(&line.text);
                            kept.push(line);
                        }
                    }
                    self.sink.sync()?;
                    let stories = journal_of(&mut self.journal)?.batch(|j| {
                        let mut stories = Vec::new();
                        for line in &kept {
                            stories.extend(run.pipeline.line(j, line.end, &line.text)?);
                        }
                        Ok(stories)
                    })?;
                    let region = run.region();
                    let news = run.region_news(false);
                    self.events.extend(news);
                    if !kept.is_empty() {
                        self.mark_changed();
                    }
                    self.apply_stories(&stories, now, region.as_ref())?;
                }
                TailEvent::Rotated { drained } => {
                    let Some(mut run) = self.run.take() else {
                        self.events.push(Event::Ignored("the log rotated with no run open"));
                        continue;
                    };
                    // The set closes first. A run that is closed on disk is never replayed, so the
                    // other order could lose the set's end for good.
                    let at = run.end;
                    self.mark_changed();
                    let stories = run.pipeline.closed(journal_of(&mut self.journal)?, at)?;
                    self.events.extend(run.region_news(true));
                    self.apply_stories(&stories, now, run.region().as_ref())?;
                    self.sink.close(at, drained)?;
                    self.events.push(Event::Rotated { drained });
                }
            }
        }
        Ok(())
    }

    /// The only side effects of a story outside `journal.db`. `region` is the region of the run the
    /// stories come from: a fetch job stores it, because the job can outlive the run by a day.
    fn apply_stories(&mut self, stories: &[Story], now: LogTime, region: Option<&RegionKey>) -> Result<()> {
        for story in stories {
            match &story.kind {
                StoryKind::FetchWanted { game } => {
                    let state = new_job(story.at);
                    if self.state.add_job(game, story.at, &state, region)? {
                        self.mark_changed();
                        journal_of(&mut self.journal)?.set_summary_state(game, job_summary_state(&state))?;
                    }
                }
                StoryKind::SetClosed(set) => {
                    self.events.push(Event::SetClosed { series: set.series.0.clone(), games: set.games.len() });
                }
                StoryKind::GameEnded { game, .. } => self.names.game_ended(&self.places.data, game, story.at, now),
                StoryKind::SetDropped { series, games } => {
                    if self.state.drop_open_jobs(games)? > 0 {
                        self.mark_changed();
                    }
                    self.names.forget(games);
                    self.events.push(Event::SetDropped { series: series.0.clone(), games: games.len() });
                }
                StoryKind::GameStarted { .. }
                | StoryKind::SetAbandoned { .. }
                | StoryKind::LabGame(_)
                | StoryKind::Anomaly { .. } => {}
            }
        }
        Ok(())
    }

    /// The earliest moment something needs doing, never in the past.
    fn next_wake(&mut self, now: LogTime, wakes: &[LogTime]) -> Result<LogTime> {
        let active = self.is_active(now);
        let poll = now.0 + if active { ACTIVE_POLL_MS } else { IDLE_POLL_MS };
        let mut next = poll;
        let mut consider = |t: LogTime| {
            if t.0 > now.0 {
                next = next.min(t.0);
            }
        };
        wakes.iter().copied().for_each(&mut consider);
        self.names.due_times().for_each(&mut consider);
        for job in self.state.open_jobs()? {
            if let FetchState::Scheduled { due, .. } = job.state {
                consider(due);
            }
        }
        Ok(LogTime(next))
    }

    #[cfg(test)]
    pub(crate) fn note_trouble_into(&mut self, memory: &'static std::sync::Mutex<crate::trouble::Memory>) {
        self.trouble = memory;
    }

    fn is_active(&self, now: LogTime) -> bool {
        self.last_bytes.is_some_and(|t| now.0 - t.0 < ACTIVE_WINDOW_MS)
    }

    /// A game is active: it wrote to its log within the active window. While the log can't be read,
    /// the file's own write time stands in for the bytes the tailer could not get.
    fn game_active(&self, now: LogTime) -> bool {
        if self.is_active(now) {
            return true;
        }
        self.blocked_since.is_some() && log_written_within(&self.places.log_dir, now, ACTIVE_WINDOW_MS)
    }

    fn status(&mut self, now: LogTime) -> Result<Status> {
        // Set before any problem returns: a problem hides that a game is running.
        let active = self.game_active(now);
        crate::trouble::set_game_active_until(if active { now.0 + ACTIVE_WINDOW_MS } else { 0 });
        if active != self.was_active {
            self.was_active = active;
            self.mark_changed();
        }
        if blocked_long_enough(self.blocked_since, now) {
            return Ok(Status::problem(ProblemKind::GameLog));
        }
        if let Some(run) = self.sink.open_run() {
            if journal_of(&mut self.journal)?.tracking_anomalies(&run)? > 0 {
                return Ok(Status::problem(ProblemKind::Tracking));
            }
        }
        if self.fetch_in_flight()? {
            return Ok(Status::Fetching);
        }
        Ok(if self.is_active(now) { Status::GameRunning } else { Status::Watching })
    }

    /// A game the journal holds as `pending` with no fetch job (a rebuild marked it from its log,
    /// after the job was lost or before its end result asked for one) gets the job it would have had.
    /// Only `add_job`, once per game: the fetch machine decides from `ended_at` whether it is too old
    /// to send, so this never sends and never steps a job.
    fn queue_jobless(&mut self) -> Result<()> {
        let pending = journal_of(&mut self.journal)?.pending_games()?;
        for (game, ended_at) in pending {
            if self.state.add_job(&game, ended_at, &new_job(ended_at), None)? {
                self.mark_changed();
            }
        }
        Ok(())
    }

    /// After a restart an attempt that was in flight is counted and rescheduled, unless its bytes
    /// are already in `raw/`: then it is finished, with no second request. Then every game's state
    /// is settled against its job (a job saved as `Done` may never have had its summary applied).
    fn restart_jobs(&mut self, now: LogTime) -> Result<()> {
        for job in self.state.open_jobs()? {
            let held = matches!(job.state, FetchState::InFlight { .. }) && self.places.data.summary(&job.game).exists();
            let input = if held { FetchInput::Finished { now, outcome: Outcome::Saved } } else { FetchInput::Restarted };
            let (state, _) = step(job.state.clone(), job.ended_at, input);
            if state != job.state {
                self.state.save_job(&job.game, &state)?;
            }
        }
        let identities = self.state.identities()?;
        let jobs = self.state.all_jobs()?;
        self.mark_changed();
        settle_jobs(journal_of(&mut self.journal)?, &self.places.data, &jobs, &identities, &self.roster)
    }
}

/// The live log's write time is within `window_ms` of `now`. Unknown (no file, no metadata) is false.
fn log_written_within(log_dir: &std::path::Path, now: LogTime, window_ms: i64) -> bool {
    let modified = std::fs::metadata(log_dir.join("Lion.log")).and_then(|m| m.modified());
    let Ok(ms) = modified.map(|t| t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis())) else { return false };
    now.0 - i64::try_from(ms).unwrap_or(i64::MAX) < window_ms
}
