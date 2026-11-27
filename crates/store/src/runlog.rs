//! The run log: the append-only file of kept log lines for one run of the game's log.
//! Each line is stored with the byte offset where it ended in the game's log, so the
//! last stored offset is the read position after a restart.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use journal_core::ids::LogTime;
use journal_core::log::{line_time, run_fact, RunFact};

use crate::rawfiles::clean_tmp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunHeader {
    pub file_id: u64,
    pub start: u64,
    pub opened_at: LogTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Record {
    Line { end: u64, text: String },
    Closed { at: LogTime, drained: bool },
}

/// Where reading Lion.log continues.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub file_id: u64,
    pub pos: u64,
}

pub trait RunSink {
    /// Error if a run is already open.
    fn start(&mut self, header: RunHeader) -> io::Result<()>;
    /// False = not stored, and not to be fed either: the line was already stored (`end` <= last
    /// stored end), or it is a player line this run must not keep (see `is_player_line`).
    fn append(&mut self, end: u64, text: &str) -> io::Result<bool>;
    /// Flush and `sync_data`.
    fn sync(&mut self) -> io::Result<()>;
    fn close(&mut self, at: LogTime, drained: bool) -> io::Result<()>;
    /// None when no run is open.
    fn position(&self) -> Option<Position>;
    /// The open run's key, `run-<ms>`, same as `RunReader::name`.
    fn open_run(&self) -> Option<String>;
}

/// A line that carries a player id. A run keeps the first one only, because it names the signed-in
/// player and every later one names somebody else. A run keeps none when its first one cannot be
/// told from a later one: a run that was joined after it began, and a run picked up after a restart
/// with lines already stored and no player line among them. So no other player's id is ever written
/// here. A run that keeps none gets its account from its summaries or from the run before it.
fn is_player_line(text: &str) -> bool {
    matches!(run_fact(text), Some(RunFact::Player(_)))
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

fn header_line(h: &RunHeader) -> String {
    format!("#run v1 file_id={:016x} start={} opened_at={}\n", h.file_id, h.start, h.opened_at.0)
}

fn closed_line(at: LogTime, drained: bool) -> String {
    format!("#closed at={} drained={}\n", at.0, u8::from(drained))
}

/// The value of the `key=value` word, if present.
fn field<'a>(words: &[&'a str], key: &str) -> Option<&'a str> {
    words.iter().find_map(|w| w.strip_prefix(key)?.strip_prefix('='))
}

fn parse_header(line: &str) -> Option<RunHeader> {
    let words: Vec<&str> = line.split(' ').collect();
    if words.len() != 5 || words[0] != "#run" || words[1] != "v1" {
        return None;
    }
    let id = field(&words, "file_id")?;
    if id.len() != 16 {
        return None;
    }
    Some(RunHeader {
        file_id: u64::from_str_radix(id, 16).ok()?,
        start: field(&words, "start")?.parse().ok()?,
        opened_at: LogTime(field(&words, "opened_at")?.parse().ok()?),
    })
}

/// One record line without its newline. `None` when it is not well-formed.
fn parse_record(line: &str) -> Option<Record> {
    if let Some(rest) = line.strip_prefix("#closed ") {
        let words: Vec<&str> = rest.split(' ').collect();
        if words.len() != 2 {
            return None;
        }
        let drained = match field(&words, "drained")? {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        return Some(Record::Closed { at: LogTime(field(&words, "at")?.parse().ok()?), drained });
    }
    let (end, text) = line.split_once('\t')?;
    Some(Record::Line { end: end.parse().ok()?, text: text.to_string() })
}

/// Reads one `\n`-terminated line. `Ok(None)` at end of file or when the last line has no
/// newline (a torn tail); the second value is the bytes consumed including the newline.
fn read_complete_line<R: BufRead>(r: &mut R, buf: &mut Vec<u8>) -> io::Result<Option<usize>> {
    buf.clear();
    let n = r.read_until(b'\n', buf)?;
    if n == 0 || buf.last() != Some(&b'\n') {
        return Ok(None);
    }
    buf.pop();
    Ok(Some(n))
}

/// What a scan of a `.log` found: the length of its valid prefix and what it holds.
struct Scan {
    header: RunHeader,
    valid_len: u64,
    last_end: u64,
    last_text: Option<String>,
    closed: bool,
    /// A player line is stored in this run.
    player_line: bool,
    /// Any line at all is stored in this run.
    any_line: bool,
}

/// Finds the last complete, well-formed record. `None` if the header itself is unusable.
fn scan(path: &Path) -> io::Result<Option<Scan>> {
    let mut r = BufReader::new(File::open(path)?);
    let mut buf = Vec::new();
    let Some(n) = read_complete_line(&mut r, &mut buf)? else { return Ok(None) };
    let Some(header) = std::str::from_utf8(&buf).ok().and_then(parse_header) else { return Ok(None) };
    let mut s = Scan { valid_len: n as u64, last_end: header.start, header, last_text: None, closed: false, player_line: false, any_line: false };
    while !s.closed {
        let Some(n) = read_complete_line(&mut r, &mut buf)? else { break };
        let Some(record) = std::str::from_utf8(&buf).ok().and_then(parse_record) else { break };
        match record {
            Record::Line { end, text } => {
                if end <= s.last_end {
                    break;
                }
                s.last_end = end;
                s.player_line |= is_player_line(&text);
                s.any_line = true;
                s.last_text = Some(text);
            }
            Record::Closed { .. } => s.closed = true,
        }
        s.valid_len += n as u64;
    }
    Ok(Some(s))
}

fn run_name(path: &Path) -> String {
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let file = file.strip_suffix(".gz").unwrap_or(&file);
    file.strip_suffix(".log").unwrap_or(file).to_string()
}

fn gz_path(log: &Path) -> PathBuf {
    let mut name = log.as_os_str().to_owned();
    name.push(".gz");
    PathBuf::from(name)
}

/// Compresses the first `valid_len` bytes of a `.log`, followed by `tail`, into `.log.gz` (through a
/// `.tmp` and a rename), then deletes the `.log`. The `.log` is not touched until the `.gz` is in place.
fn compress(log: &Path, valid_len: u64, tail: &[u8]) -> io::Result<()> {
    let gz = gz_path(log);
    let mut tmp_name = gz.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    {
        let mut enc = GzEncoder::new(File::create(&tmp)?, Compression::default());
        io::copy(&mut File::open(log)?.take(valid_len), &mut enc)?;
        enc.write_all(tail)?;
        let file = enc.finish()?;
        file.sync_data()?;
    }
    fs::rename(&tmp, &gz)?;
    fs::remove_file(log)
}

/// The writer side. At most one run is open.
pub struct RunLog {
    dir: PathBuf,
    open: Option<OpenRun>,
    /// Old run files `open` could not repair, close or compress and left as they were. A leftover
    /// it could not remove counts here too.
    skipped: u32,
    /// Old unclosed runs `open` closed by repair: their last lines never reached the live journal.
    repaired_old_runs: u32,
    /// Set by the first io error: a log that failed once refuses everything after.
    failed: bool,
}

struct OpenRun {
    path: PathBuf,
    header: RunHeader,
    pos: u64,
    /// No player line is taken any more: one is stored, or the run was picked up with lines already
    /// stored and none of them a player line. Such a run was not read from its top by a build that
    /// keeps player lines (the build before dropped them all, and its run files look the same), so
    /// the next player line could be anybody's.
    player_line: bool,
    out: BufWriter<File>,
}

impl RunLog {
    /// Opens the run log folder, repairing what a crash left behind (see the repair order below).
    pub fn open(dir: &Path) -> io::Result<RunLog> {
        fs::create_dir_all(dir)?;
        let mut skipped = 0;
        // A leftover that cannot be removed (something holds it open) must not stop the tracking.
        if clean_tmp(dir).is_err() {
            skipped += 1;
        }
        // A .log whose .gz exists is a crash during close: the .gz is complete, drop the .log.
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "log") && gz_path(&path).is_file() && fs::remove_file(&path).is_err() {
                skipped += 1;
            }
        }
        let logs: Vec<PathBuf> =
            run_files(dir)?.into_iter().filter(|p| p.extension().is_some_and(|e| e == "log")).collect();
        let newest = logs.len().checked_sub(1);
        let mut open = None;
        let mut repaired_old_runs = 0;
        for (i, path) in logs.iter().enumerate() {
            // Only the newest run that is not closed has to work; any other file is left as it is.
            let mut must_work = Some(i) == newest;
            match repair(path, &mut must_work, &mut repaired_old_runs) {
                Ok(Some(run)) => open = Some(run),
                Ok(None) => {}
                Err(e) if must_work => return Err(e),
                Err(_) => skipped += 1,
            }
        }
        Ok(RunLog { dir: dir.to_path_buf(), open, skipped, repaired_old_runs, failed: false })
    }

    /// How many old run files `open` left alone because they could not be repaired.
    pub fn skipped(&self) -> u32 {
        self.skipped
    }

    /// How many old runs `open` found unclosed and closed by repair. Their lines are in the run
    /// files but were never fed to the live journal.
    pub fn repaired_old_runs(&self) -> u32 {
        self.repaired_old_runs
    }

    #[cfg(test)]
    fn mark_failed(&mut self) {
        self.failed = true;
    }

    /// Runs one operation; the first error poisons the log.
    fn guarded<T>(&mut self, op: impl FnOnce(&mut RunLog) -> io::Result<T>) -> io::Result<T> {
        if self.failed {
            return Err(io::Error::other("the run log failed earlier and is not used any more"));
        }
        let result = op(self);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
}

/// Moves a file whose header is unusable out of the way, keeping its bytes.
fn set_aside(path: &Path) -> io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(".bad");
    let mut target = PathBuf::from(&name);
    let mut n = 1;
    while target.exists() {
        let mut numbered = name.clone();
        numbered.push(format!(".{n}"));
        target = PathBuf::from(numbered);
        n += 1;
    }
    fs::rename(path, target)
}

/// Repairs one `.log`: sets a bad file aside, cuts a torn tail, closes an old unclosed run and
/// compresses closed ones. Returns the run when it is the newest unclosed one. `must_work` is
/// cleared as soon as the file turns out to be closed. `repaired` counts an old unclosed run that
/// was closed here.
fn repair(path: &Path, must_work: &mut bool, repaired: &mut u32) -> io::Result<Option<OpenRun>> {
    let Some(s) = scan(path)? else {
        // Not even a header survived: keep the bytes, out of the way.
        set_aside(path)?;
        return Ok(None);
    };
    if s.closed {
        *must_work = false;
    }
    if !s.closed && *must_work {
        OpenOptions::new().write(true).open(path)?.set_len(s.valid_len)?;
        let out = BufWriter::new(OpenOptions::new().append(true).open(path)?);
        return Ok(Some(OpenRun {
            path: path.to_path_buf(),
            pos: s.last_end,
            player_line: s.player_line || s.any_line,
            header: s.header,
            out,
        }));
    }
    let tail = if s.closed {
        String::new()
    } else {
        let at = s.last_text.as_deref().and_then(line_time).map_or(s.header.opened_at, |t| LogTime(t.0 + 1));
        closed_line(at, false)
    };
    compress(path, s.valid_len, tail.as_bytes())?;
    if !s.closed {
        *repaired += 1;
    }
    Ok(None)
}

impl RunSink for RunLog {
    fn start(&mut self, header: RunHeader) -> io::Result<()> {
        self.guarded(|log| {
            if log.open.is_some() {
                return Err(io::Error::other("a run is already open"));
            }
            let mut ms = header.opened_at.0;
            let (path, file) = loop {
                let path = log.dir.join(format!("run-{ms:013}.log"));
                if !gz_path(&path).exists() {
                    match OpenOptions::new().write(true).create_new(true).open(&path) {
                        Ok(file) => break (path, file),
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(e) => return Err(e),
                    }
                }
                ms += 1;
            };
            let mut out = BufWriter::new(file);
            out.write_all(header_line(&header).as_bytes())?;
            out.flush()?;
            out.get_ref().sync_data()?;
            log.open = Some(OpenRun { path, pos: header.start, player_line: false, header, out });
            Ok(())
        })
    }

    fn append(&mut self, end: u64, text: &str) -> io::Result<bool> {
        self.guarded(|log| {
            let run = log.open.as_mut().ok_or_else(|| io::Error::other("no run is open"))?;
            if text.contains('\n') {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "a log line cannot contain a newline"));
            }
            if end <= run.pos {
                return Ok(false);
            }
            let player_line = is_player_line(text);
            if player_line && (run.player_line || run.header.start > 0) {
                // Not stored, and the position stays: nothing of this line is on disk.
                return Ok(false);
            }
            // One write per record, so a failure cannot leave half a record followed by more.
            let record = format!("{end}\t{text}\n");
            run.out.write_all(record.as_bytes())?;
            run.pos = end;
            run.player_line |= player_line;
            Ok(true)
        })
    }

    fn sync(&mut self) -> io::Result<()> {
        self.guarded(|log| {
            if let Some(run) = log.open.as_mut() {
                run.out.flush()?;
                run.out.get_ref().sync_data()?;
            }
            Ok(())
        })
    }

    fn close(&mut self, at: LogTime, drained: bool) -> io::Result<()> {
        self.guarded(|log| {
            let mut run = log.open.take().ok_or_else(|| io::Error::other("no run is open"))?;
            run.out.write_all(closed_line(at, drained).as_bytes())?;
            run.out.flush()?;
            run.out.get_ref().sync_data()?;
            let path = run.path;
            drop(run.out); // release the handle before the .log is deleted
            compress(&path, u64::MAX, &[])
        })
    }

    fn position(&self) -> Option<Position> {
        self.open.as_ref().map(|r| Position { file_id: r.header.file_id, pos: r.pos })
    }

    fn open_run(&self) -> Option<String> {
        self.open.as_ref().map(|r| run_name(&r.path))
    }
}

/// Every run in `dir`, oldest first, `.log` and `.log.gz`. A `.log` whose `.log.gz` exists is skipped.
pub fn run_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let is_run = name.starts_with("run-") && (name.ends_with(".log") || name.ends_with(".log.gz"));
        if is_run && path.is_file() && !(name.ends_with(".log") && gz_path(&path).is_file()) {
            files.push(path);
        }
    }
    files.sort_by_key(|p| run_name(p));
    Ok(files)
}

/// Streams one run's records.
pub struct RunReader {
    name: String,
    header: RunHeader,
    input: Box<dyn BufRead>,
    buf: Vec<u8>,
    done: bool,
    damaged: bool,
}

impl RunReader {
    pub fn open(path: &Path) -> io::Result<RunReader> {
        let file = File::open(path)?;
        let mut input: Box<dyn BufRead> = if path.extension().is_some_and(|e| e == "gz") {
            Box::new(BufReader::new(GzDecoder::new(file)))
        } else {
            Box::new(BufReader::new(file))
        };
        let mut buf = Vec::new();
        read_complete_line(&mut input, &mut buf)?;
        let header = std::str::from_utf8(&buf).ok().and_then(parse_header).ok_or_else(|| bad("bad run header"))?;
        Ok(RunReader { name: run_name(path), header, input, buf, done: false, damaged: false })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn header(&self) -> &RunHeader {
        &self.header
    }

    /// True after iteration stopped at a bad record (or a torn end).
    pub fn damaged(&self) -> bool {
        self.damaged
    }

    fn stop(&mut self, damaged: bool) -> Option<Record> {
        self.done = true;
        self.damaged = damaged;
        None
    }
}

impl Iterator for RunReader {
    type Item = Record;

    fn next(&mut self) -> Option<Record> {
        if self.done {
            return None;
        }
        match read_complete_line(&mut self.input, &mut self.buf) {
            Err(_) => self.stop(true),
            // A clean end of file is a missing line; a torn tail is bytes without a newline.
            Ok(None) => {
                let torn = !self.buf.is_empty();
                self.stop(torn)
            }
            Ok(Some(_)) => match std::str::from_utf8(&self.buf).ok().and_then(parse_record) {
                Some(record) => {
                    if matches!(record, Record::Closed { .. }) {
                        self.done = true;
                    }
                    Some(record)
                }
                None => self.stop(true),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const L1: &str = "[2026.11.08-15.30.13:321][475]LogLionSeries: one";
    const L2: &str = "[2026.11.08-15.30.14:000][476]LogLionSeries: two";
    const L3: &str = "[2026.11.08-15.30.15:500][477]LogLionSeries: three";

    fn header(opened_at: i64, start: u64) -> RunHeader {
        RunHeader { file_id: 0xabc, start, opened_at: LogTime(opened_at) }
    }

    fn logs_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    const ME: &str = "00000000-0000-5000-8000-000000000001";
    const FRIEND: &str = "00000000-0000-5000-8000-0000000000f1";
    /// The icon-generator line that carries a player id.
    fn photo(id: &str) -> String {
        format!("[2026.11.08-15.30.12:000][400]LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo [{id}X=150.000 Y=150.000]")
    }
    fn stored_lines(dir: &Path) -> Vec<String> {
        let files = run_files(dir).unwrap();
        assert_eq!(files.len(), 1);
        RunReader::open(&files[0])
            .unwrap()
            .filter_map(|r| if let Record::Line { text, .. } = r { Some(text) } else { None })
            .collect()
    }
    fn player_lines(dir: &Path) -> Vec<String> {
        stored_lines(dir).into_iter().filter(|l| l.contains("LionRGIFriendsPlayerIconGenerator")).collect()
    }
    fn bytes_on_disk(dir: &Path) -> String {
        let files = run_files(dir).unwrap();
        String::from_utf8_lossy(&fs::read(&files[0]).unwrap()).into_owned()
    }

    #[test]
    fn only_the_first_player_line_of_a_run_is_stored() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        assert!(log.append(100, &photo(ME)).unwrap());
        assert!(!log.append(200, &photo(FRIEND)).unwrap());
        assert!(!log.append(300, &photo(ME)).unwrap());
        log.sync().unwrap();
        assert_eq!(player_lines(tmp.path()), vec![photo(ME)]);
        assert!(!bytes_on_disk(tmp.path()).contains(FRIEND));
    }

    #[test]
    fn a_run_joined_late_stores_no_player_line() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 4096)).unwrap();
        assert!(!log.append(5000, &photo(ME)).unwrap());
        assert!(log.append(5100, L1).unwrap());
        log.sync().unwrap();
        assert_eq!(player_lines(tmp.path()), Vec::<String>::new());
        assert!(!bytes_on_disk(tmp.path()).contains(ME));
        assert_eq!(stored_lines(tmp.path()), vec![L1.to_string()]);
    }

    #[test]
    fn a_restart_mid_run_keeps_exactly_one_player_line() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        assert!(log.append(100, &photo(ME)).unwrap());
        assert!(log.append(200, L1).unwrap());
        log.sync().unwrap();
        drop(log);

        let mut log = RunLog::open(tmp.path()).unwrap();
        assert!(!log.append(300, &photo(FRIEND)).unwrap());
        assert!(!log.append(400, &photo(ME)).unwrap());
        assert!(log.append(500, L2).unwrap());
        log.sync().unwrap();
        assert_eq!(player_lines(tmp.path()), vec![photo(ME)]);
        assert!(!bytes_on_disk(tmp.path()).contains(FRIEND));
    }

    /// A run that is picked up again with lines already stored and no player line among them was not
    /// read from its top by a build that keeps player lines (the build before this one dropped them
    /// all). The next one it sees could be anybody's, so it takes none.
    #[test]
    fn a_run_picked_up_with_lines_and_no_player_line_takes_none() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        assert!(log.append(100, L1).unwrap());
        log.sync().unwrap();
        drop(log);
        let mut log = RunLog::open(tmp.path()).unwrap();
        assert!(!log.append(200, &photo(FRIEND)).unwrap());
        assert!(!log.append(300, &photo(ME)).unwrap());
        assert!(log.append(400, L2).unwrap());
        log.sync().unwrap();
        assert_eq!(player_lines(tmp.path()), Vec::<String>::new());
        assert!(!bytes_on_disk(tmp.path()).contains(FRIEND) && !bytes_on_disk(tmp.path()).contains(ME));
        // And it stays that way after one more restart.
        drop(log);
        let mut log = RunLog::open(tmp.path()).unwrap();
        assert!(!log.append(500, &photo(ME)).unwrap());
    }

    /// The run file as the build before this one left it when the app was closed with the game open:
    /// a header that starts at the top, lifecycle lines only, not closed.
    #[test]
    fn a_run_file_written_by_the_previous_build_takes_no_player_line() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join("run-0000000001000.log"),
            format!("#run v1 file_id={:016x} start=0 opened_at=1000\n60\t{L1}\n130\t{L2}\n", 0xabc),
        )
        .unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.position(), Some(Position { file_id: 0xabc, pos: 130 }));
        assert!(!log.append(900, &photo(FRIEND)).unwrap());
        assert!(log.append(1000, L3).unwrap());
        log.sync().unwrap();
        assert!(!bytes_on_disk(tmp.path()).contains(FRIEND));
        assert_eq!(stored_lines(tmp.path()), vec![L1.to_string(), L2.to_string(), L3.to_string()]);
    }

    /// Picked up before anything was stored, the run is still read from its top: the first player
    /// line is the run's.
    #[test]
    fn a_run_picked_up_with_nothing_stored_still_takes_the_first() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        log.sync().unwrap();
        drop(log);
        let mut log = RunLog::open(tmp.path()).unwrap();
        assert!(log.append(200, &photo(ME)).unwrap());
        assert!(!log.append(300, &photo(FRIEND)).unwrap());
        log.sync().unwrap();
        assert_eq!(player_lines(tmp.path()), vec![photo(ME)]);
    }

    #[test]
    fn a_refused_player_line_does_not_stop_the_lines_after_it() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        assert!(log.append(100, &photo(ME)).unwrap());
        assert!(!log.append(200, &photo(FRIEND)).unwrap());
        // A refused line does not move the position: nothing was stored for it.
        assert_eq!(log.position().unwrap().pos, 100);
        assert!(log.append(300, L1).unwrap());
        log.sync().unwrap();
        drop(log);
        let log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.position().unwrap().pos, 300);
        assert_eq!(stored_lines(tmp.path()), vec![photo(ME), L1.to_string()]);
    }

    #[test]
    fn a_run_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.position(), None);
        assert_eq!(log.open_run(), None);
        log.start(header(1_000, 0)).unwrap();
        assert!(log.append(60, L1).unwrap());
        assert!(log.append(130, L2).unwrap());
        assert!(log.append(200, L3).unwrap());
        log.sync().unwrap();
        drop(log);

        let log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.position(), Some(Position { file_id: 0xabc, pos: 200 }));
        let files = run_files(tmp.path()).unwrap();
        assert_eq!(files.len(), 1);
        let reader = RunReader::open(&files[0]).unwrap();
        assert_eq!(reader.name(), "run-0000000001000");
        assert_eq!(log.open_run().as_deref(), Some("run-0000000001000"));
        assert_eq!(*reader.header(), header(1_000, 0));
        let records: Vec<Record> = reader.collect();
        assert_eq!(
            records,
            vec![
                Record::Line { end: 60, text: L1.into() },
                Record::Line { end: 130, text: L2.into() },
                Record::Line { end: 200, text: L3.into() },
            ]
        );
    }

    #[test]
    fn an_empty_run_continues_from_its_start() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 4096)).unwrap();
        log.sync().unwrap();
        drop(log);
        let log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.position().unwrap().pos, 4096);
    }

    #[test]
    fn a_line_at_or_before_the_last_stored_offset_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        assert!(log.append(100, L1).unwrap());
        assert!(!log.append(100, L1).unwrap());
        assert!(!log.append(50, L2).unwrap());
        log.sync().unwrap();
        drop(log);
        let files = run_files(tmp.path()).unwrap();
        let records: Vec<Record> = RunReader::open(&files[0]).unwrap().collect();
        assert_eq!(records, vec![Record::Line { end: 100, text: L1.into() }]);
    }

    #[test]
    fn a_torn_last_record_is_cut_off() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        log.append(60, L1).unwrap();
        log.append(130, L2).unwrap();
        log.sync().unwrap();
        drop(log);
        let path = run_files(tmp.path()).unwrap().remove(0);
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(b"250\thalf a li");
        fs::write(&path, bytes).unwrap();

        let mut log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.position().unwrap().pos, 130);
        assert!(log.append(250, L3).unwrap());
        log.sync().unwrap();
        drop(log);
        let reader = RunReader::open(&path).unwrap();
        let records: Vec<Record> = reader.collect();
        assert_eq!(
            records,
            vec![
                Record::Line { end: 60, text: L1.into() },
                Record::Line { end: 130, text: L2.into() },
                Record::Line { end: 250, text: L3.into() },
            ]
        );
    }

    #[test]
    fn closing_compresses_and_the_reader_reads_both_forms() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        log.append(60, L1).unwrap();
        log.append(130, L2).unwrap();
        log.sync().unwrap();
        // Before closing: a plain .log, read without a Closed record.
        let plain = run_files(tmp.path()).unwrap().remove(0);
        assert!(plain.to_string_lossy().ends_with(".log"));
        let before: Vec<Record> = RunReader::open(&plain).unwrap().collect();
        assert_eq!(before.len(), 2);

        log.close(LogTime(9_999), true).unwrap();
        assert_eq!(log.position(), None);
        assert_eq!(logs_in(tmp.path()), vec!["run-0000000001000.log.gz".to_string()]);
        let files = run_files(tmp.path()).unwrap();
        let mut reader = RunReader::open(&files[0]).unwrap();
        assert_eq!(reader.name(), "run-0000000001000");
        let records: Vec<Record> = reader.by_ref().collect();
        assert_eq!(
            records,
            vec![
                Record::Line { end: 60, text: L1.into() },
                Record::Line { end: 130, text: L2.into() },
                Record::Closed { at: LogTime(9_999), drained: true },
            ]
        );
        assert!(!reader.damaged());
    }

    #[test]
    fn leftovers_of_a_crash_during_close_are_cleaned() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        log.append(60, L1).unwrap();
        log.sync().unwrap();
        let log_path = run_files(tmp.path()).unwrap().remove(0);
        let log_bytes = {
            log.close(LogTime(2_000), false).unwrap();
            fs::read(tmp.path().join("run-0000000001000.log.gz")).unwrap()
        };
        drop(log);
        // Rebuild the crash state: a closed .log next to its .gz, plus a .gz.tmp.
        fs::write(
            &log_path,
            "#run v1 file_id=0000000000000abc start=0 opened_at=1000\n60\tx\n#closed at=2000 drained=0\n",
        )
        .unwrap();
        fs::write(tmp.path().join("run-0000000001000.log.gz.tmp"), b"junk").unwrap();
        assert_eq!(fs::read(tmp.path().join("run-0000000001000.log.gz")).unwrap(), log_bytes);

        let log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.position(), None);
        assert_eq!(logs_in(tmp.path()), vec!["run-0000000001000.log.gz".to_string()]);
    }

    #[test]
    fn an_older_unclosed_run_is_closed_undrained() {
        let tmp = tempfile::tempdir().unwrap();
        for (opened, line) in [(1_000, L1), (5_000, L2)] {
            let mut log = RunLog::open(tmp.path()).unwrap();
            log.start(header(opened, 0)).unwrap();
            log.append(60, line).unwrap();
            log.sync().unwrap();
            drop(log); // the app died: no close
            if opened == 1_000 {
                // RunLog::open would already close this one, so write the second by hand.
                let first = tmp.path().join("run-0000000001000.log");
                let bytes = fs::read(&first).unwrap();
                let _ = fs::remove_file(&first);
                fs::write(tmp.path().join("hold"), bytes).unwrap();
            }
        }
        // Put the first one back: two unclosed .log files.
        fs::rename(tmp.path().join("hold"), tmp.path().join("run-0000000001000.log")).unwrap();
        assert_eq!(logs_in(tmp.path()), vec!["run-0000000001000.log".to_string(), "run-0000000005000.log".to_string()]);

        let log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.open_run().as_deref(), Some("run-0000000005000"));
        assert_eq!(log.position().unwrap().pos, 60);
        assert_eq!(
            logs_in(tmp.path()),
            vec!["run-0000000001000.log.gz".to_string(), "run-0000000005000.log".to_string()]
        );
        let files = run_files(tmp.path()).unwrap();
        let records: Vec<Record> = RunReader::open(&files[0]).unwrap().collect();
        // Last line is at 15:30:13.321 = 1_794_151_813_321; closed one ms later.
        assert_eq!(
            records,
            vec![
                Record::Line { end: 60, text: L1.into() },
                Record::Closed { at: LogTime(1_794_151_813_322), drained: false },
            ]
        );
    }

    #[test]
    fn only_the_first_tab_separates_the_offset() {
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        log.append(20, "a\tb\t").unwrap();
        log.sync().unwrap();
        drop(log);
        let files = run_files(tmp.path()).unwrap();
        let records: Vec<Record> = RunReader::open(&files[0]).unwrap().collect();
        assert_eq!(records, vec![Record::Line { end: 20, text: "a\tb\t".into() }]);
    }

    #[test]
    fn a_reader_flags_a_torn_tail_as_damaged() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("run-0000000001000.log");
        fs::write(&path, "#run v1 file_id=0000000000000abc start=0 opened_at=1000\n60\tx\n70\tha").unwrap();
        let mut reader = RunReader::open(&path).unwrap();
        assert_eq!(reader.by_ref().count(), 1);
        assert!(reader.damaged());
    }

    #[test]
    fn run_files_are_listed_oldest_first() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["run-0000000003000.log", "run-0000000001000.log.gz", "run-0000000002000.log.gz", "notes.txt"] {
            fs::write(tmp.path().join(name), b"").unwrap();
        }
        let names: Vec<String> = run_files(tmp.path())
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["run-0000000001000.log.gz", "run-0000000002000.log.gz", "run-0000000003000.log"]);
    }

    #[test]
    fn after_an_error_every_call_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("runs");
        let mut log = RunLog::open(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert!(log.start(header(1_000, 0)).is_err());
        fs::create_dir_all(&dir).unwrap();
        // The folder is back, but the log stays failed.
        assert!(log.start(header(1_000, 0)).is_err());
        assert!(log.append(10, L1).is_err());
        assert!(log.sync().is_err());
        assert!(log.close(LogTime(1), false).is_err());
    }

    #[test]
    fn a_failed_flag_stops_a_run_that_was_going_fine() {
        // A writer that fails on demand would need the file type replaced; the hook marks the log
        // failed exactly where the first io error would.
        let tmp = tempfile::tempdir().unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        log.start(header(1_000, 0)).unwrap();
        assert!(log.append(60, L1).unwrap());
        log.mark_failed();
        assert!(log.append(130, L2).is_err());
        assert!(log.sync().is_err());
        assert!(log.close(LogTime(1), false).is_err());
        assert!(log.start(header(2_000, 0)).is_err());
    }

    #[test]
    fn a_torn_or_unknown_header_is_set_aside_not_deleted() {
        let tmp = tempfile::tempdir().unwrap();
        let torn = b"#run v1 file_id=0000000000000abc sta".to_vec();
        let v2 = b"#run v2 file_id=0000000000000abc start=0 opened_at=1000\n60\tx\n".to_vec();
        fs::write(tmp.path().join("run-0000000001000.log"), &torn).unwrap();
        fs::write(tmp.path().join("run-0000000002000.log"), &v2).unwrap();
        let log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.position(), None);
        assert_eq!(log.skipped(), 0);
        assert_eq!(
            logs_in(tmp.path()),
            vec!["run-0000000001000.log.bad".to_string(), "run-0000000002000.log.bad".to_string()]
        );
        assert_eq!(fs::read(tmp.path().join("run-0000000001000.log.bad")).unwrap(), torn);
        assert_eq!(fs::read(tmp.path().join("run-0000000002000.log.bad")).unwrap(), v2);
        assert!(run_files(tmp.path()).unwrap().is_empty());
    }

    #[test]
    fn an_old_run_that_cannot_be_compressed_is_skipped_and_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let old = "#run v1 file_id=0000000000000abc start=0 opened_at=1000\n60\tx\n#closed at=2000 drained=0\n";
        let old_path = tmp.path().join("run-0000000001000.log");
        fs::write(&old_path, old).unwrap();
        // A folder where the .gz has to go makes the compression fail every time.
        fs::create_dir(tmp.path().join("run-0000000001000.log.gz")).unwrap();
        let mut log = RunLog::open(tmp.path()).unwrap();
        assert_eq!(log.skipped(), 1);
        assert_eq!(fs::read_to_string(&old_path).unwrap(), old);
        // The newest run still works.
        log.start(header(5_000, 0)).unwrap();
        assert!(log.append(60, L1).unwrap());
        assert_eq!(RunLog::open(tmp.path()).unwrap().skipped(), 1);
    }

    /// Opens with no sharing: nobody else can open, rename or delete the file while this is held.
    fn hold(path: &Path) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        OpenOptions::new().read(true).share_mode(0).open(path).unwrap()
    }

    #[test]
    fn an_unclosed_newest_run_that_cannot_be_opened_still_fails_open() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("run-0000000001000.log");
        fs::write(&path, "#run v1 file_id=0000000000000abc start=0 opened_at=1000\n60\tx\n").unwrap();
        // Held with no sharing, the newest run cannot be scanned.
        let _held = hold(&path);
        assert!(RunLog::open(tmp.path()).is_err());
    }

    #[test]
    fn open_survives_a_leftover_that_cannot_be_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let closed = "#run v1 file_id=0000000000000abc start=0 opened_at=1000\n60\tx\n#closed at=2000 drained=0\n";
        let log_path = tmp.path().join("run-0000000001000.log");
        fs::write(&log_path, closed).unwrap();
        // The crash state of a close: the .gz is complete and the .log is still there.
        compress(&log_path, u64::MAX, &[]).unwrap();
        fs::write(&log_path, closed).unwrap();
        fs::write(tmp.path().join("x.tmp"), b"junk").unwrap();
        let _tmp_held = hold(&tmp.path().join("x.tmp"));
        let _log_held = hold(&log_path);

        let log = RunLog::open(tmp.path()).expect("a leftover that stays must not fail open");
        assert_eq!(log.skipped(), 2);
        assert_eq!(log.position(), None);
        // The held .log is not listed: its .gz is the run.
        assert_eq!(run_files(tmp.path()).unwrap().len(), 1);
    }

    #[test]
    fn run_files_lists_only_files() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("run-0000000001000.log.gz"), b"").unwrap();
        fs::create_dir(tmp.path().join("run-0000000005000.log")).unwrap();
        fs::create_dir(tmp.path().join("run-0000000006000.log.gz")).unwrap();
        let names: Vec<String> = run_files(tmp.path())
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["run-0000000001000.log.gz"]);
    }

    #[test]
    fn old_runs_closed_by_repair_are_counted() {
        let tmp = tempfile::tempdir().unwrap();
        let unclosed = "#run v1 file_id=0000000000000abc start=0 opened_at=1000\n60\tx\n";
        fs::write(tmp.path().join("run-0000000001000.log"), unclosed).unwrap();
        fs::write(tmp.path().join("run-0000000005000.log"), unclosed).unwrap();
        let log = RunLog::open(tmp.path()).unwrap();
        // The newest stays open; only the older one was closed by repair.
        assert_eq!(log.repaired_old_runs(), 1);
        drop(log);
        assert_eq!(RunLog::open(tmp.path()).unwrap().repaired_old_runs(), 0);
    }
}
