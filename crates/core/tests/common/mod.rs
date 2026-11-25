//! Shared helpers for the integration tests that replay the captured fixtures.
#![allow(dead_code)]

use std::io::Read;
use std::path::{Path, PathBuf};

use journal_core::ids::LogTime;
use journal_core::log::parse_line;
use journal_core::machine::tracker::{Story, StoryKind, Tracker};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// All fixture log files, sorted by name.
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

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// One fixture file is one game process from launch to exit: replay it through a fresh tracker
/// and rotate once at the end, at the time of the last event.
pub fn stories_for(path: &Path) -> Vec<Story> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let mut tracker = Tracker::new();
    let mut stories = Vec::new();
    let mut last = LogTime(0);
    for line in text.split('\n') {
        if let Some(event) = parse_line(line) {
            last = event.at;
            let (next, out) = tracker.feed(event);
            tracker = next;
            stories.extend(out);
        }
    }
    let (_, out) = tracker.rotated(last);
    stories.extend(out);
    stories
}

pub fn all_stories() -> Vec<(String, Vec<Story>)> {
    log_files().iter().map(|p| (file_name(p), stories_for(p))).collect()
}

pub fn short(s: &str) -> String {
    s.chars().take(8).collect()
}

/// A printable form of an anomaly: the input label cut to 80 characters, dotted addresses hidden.
pub fn describe_anomaly(file: &str, kind: &StoryKind) -> String {
    match kind {
        StoryKind::Anomaly { machine, state, input } => {
            let cut: String = input.chars().take(80).collect();
            format!("{file}: machine={machine} state={state} input={}", hide_addresses(&cut))
        }
        StoryKind::GameStarted { .. }
        | StoryKind::GameEnded { .. }
        | StoryKind::FetchWanted { .. }
        | StoryKind::SetClosed(_)
        | StoryKind::SetAbandoned { .. }
        | StoryKind::SetDropped { .. }
        | StoryKind::LabGame(_) => String::new(),
    }
}

fn hide_addresses(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let dots = w.matches('.').count();
            if dots >= 3 && w.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ':') {
                "<addr>"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
