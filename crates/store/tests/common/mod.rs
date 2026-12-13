//! Shared helpers for the integration tests that replay the captured fixtures.
#![allow(dead_code)]

use std::io::Read;
use std::path::{Path, PathBuf};

use journal_core::ids::LogTime;
use journal_core::log::line_time;
use journal_store::views::{HomeWindow, TrainingWindow};
use journal_store::paths::DataDir;
use journal_store::runlog::{RunHeader, RunLog, RunSink};
use tempfile::TempDir;

pub const FIXTURE_SELF: &str = "00000000-0000-5000-8000-000000000001";
/// A second made-up own player id, for journals that hold two accounts.
pub const FIXTURE_SECOND: &str = "00000000-0000-5000-8000-0000000000aa";

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

pub fn log_files() -> Vec<PathBuf> {
    let dir = repo_root().join("fixtures").join("logs");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with(".kept.log.gz"))
        .collect();
    files.sort();
    files
}

fn read_gz(path: &Path) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    text
}

thread_local! {
    /// For the test on this thread: the player id whose line opens fixture run `i`, if any. Empty
    /// (the default) leaves every run as recorded: the fixture logs hold no player line.
    pub static PLAYER_LINES: std::cell::RefCell<Vec<Option<&'static str>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The kept lines of fixture log `index`, with the player line the test on this thread asked for in
/// front (carrying the `[stamp][frame]` of the log's first line).
pub fn run_lines(index: usize, path: &Path) -> Vec<String> {
    let text = read_gz(path);
    let mut lines: Vec<String> = text.split('\n').filter(|l| !l.is_empty()).map(str::to_string).collect();
    let player = PLAYER_LINES.with(|p| p.borrow().get(index).copied().flatten());
    if let Some(id) = player {
        let first = &lines[0];
        let stamp_end = first.find(']').unwrap() + 1;
        let frame_end = stamp_end + first[stamp_end..].find(']').unwrap() + 1;
        let line = format!(
            "{}LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo [{id}X=150.000 Y=150.000]",
            &first[..frame_end]
        );
        lines.insert(0, line);
    }
    lines
}

/// A temp data folder holding every fixture log as a closed run file and every fixture summary
/// as a raw summary. Line `i` of a file ends at offset `(i + 1) * 100`.
pub fn fixture_data_dir() -> (TempDir, DataDir) {
    let tmp = TempDir::new().unwrap();
    let data = DataDir::at(tmp.path());
    data.create().unwrap();
    for (index, path) in log_files().iter().enumerate() {
        let lines = run_lines(index, path);
        let first = line_time(&lines[0]).unwrap();
        let last = line_time(&lines[lines.len() - 1]).unwrap();
        let mut log = RunLog::open(&data.logs()).unwrap();
        log.start(RunHeader { file_id: index as u64 + 1, start: 0, opened_at: first }).unwrap();
        for (i, line) in lines.iter().enumerate() {
            log.append((i as u64 + 1) * 100, line).unwrap();
        }
        log.sync().unwrap();
        log.close(LogTime(last.0 + 1), true).unwrap();
    }
    let summaries = repo_root().join("fixtures").join("summaries");
    for entry in std::fs::read_dir(summaries).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_stem().unwrap().to_string_lossy().into_owned();
        std::fs::copy(&path, data.summaries_dir().join(format!("{id}.summary"))).unwrap();
    }
    (tmp, data)
}

/// `fixture_data_dir()` as two accounts would have left it: the games of the last fixture log were
/// played by `FIXTURE_SECOND`, everything else by `FIXTURE_SELF`.
pub fn two_account_data_dir() -> (TempDir, DataDir) {
    let (tmp, data) = fixture_data_dir();
    let last = log_files().pop().expect("there are fixture logs");
    let text = read_gz(&last);
    let mut rewritten = 0;
    for entry in std::fs::read_dir(data.summaries_dir()).unwrap() {
        let path = entry.unwrap().path();
        let game = path.file_stem().unwrap().to_string_lossy().into_owned();
        if text.contains(&game) {
            let summary = std::fs::read_to_string(&path).unwrap();
            assert!(summary.contains(FIXTURE_SELF), "the fixture summary names the fixture player");
            std::fs::write(&path, summary.replace(FIXTURE_SELF, FIXTURE_SECOND)).unwrap();
            rewritten += 1;
        }
    }
    assert!(rewritten > 0, "the last fixture log has summaries");
    (tmp, data)
}

pub const DAY: i64 = 86_400_000;
/// The fixtures' last day (Sunday 2026-11-08) and the first of its month, in UTC.
pub const SUNDAY: i64 = 1_794_096_000_000;
pub const NOV_1: i64 = 1_793_491_200_000;

/// The fixtures' last day and its week, as the UI would send them at UTC.
pub fn fixtures_home_window() -> HomeWindow {
    HomeWindow { today: (SUNDAY, SUNDAY + DAY), week: (0..8).map(|i| SUNDAY - 6 * DAY + i * DAY).collect() }
}

/// The fixtures' last week (from Monday Nov 2) and November, as the UI would send them at UTC.
pub fn fixtures_training_window() -> TrainingWindow {
    TrainingWindow { week: (NOV_1 + DAY, NOV_1 + 8 * DAY), month: (0..=30).map(|i| NOV_1 + i * DAY).collect() }
}
