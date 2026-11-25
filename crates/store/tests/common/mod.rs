//! Shared helpers for the integration tests that replay the captured fixtures.
#![allow(dead_code)]

use std::io::Read;
use std::path::{Path, PathBuf};

use journal_core::ids::LogTime;
use journal_core::log::line_time;
use journal_store::paths::DataDir;
use journal_store::runlog::{RunHeader, RunLog, RunSink};
use tempfile::TempDir;

pub const FIXTURE_SELF: &str = "00000000-0000-5000-8000-000000000001";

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

fn read_gz(path: &Path) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    text
}

/// A temp data folder holding every fixture log as a closed run file and every fixture summary
/// as a raw summary. Line `i` of a file ends at offset `(i + 1) * 100`.
pub fn fixture_data_dir() -> (TempDir, DataDir) {
    let tmp = TempDir::new().unwrap();
    let data = DataDir::at(tmp.path());
    data.create().unwrap();
    for (index, path) in log_files().iter().enumerate() {
        let text = read_gz(path);
        let lines: Vec<&str> = text.split('\n').filter(|l| !l.is_empty()).collect();
        let first = line_time(lines[0]).unwrap();
        let last = line_time(lines[lines.len() - 1]).unwrap();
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
