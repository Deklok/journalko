//! Follows the game's log across the game's own rotation without losing a line.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use journal_core::log::{is_kept, Line, LineBuffer};

use crate::fsx::{file_id, open_shared};

/// Poll interval while bytes arrived in the last minute.
pub const ACTIVE_POLL_MS: i64 = 2_000;
pub const IDLE_POLL_MS: i64 = 60_000;
pub const ACTIVE_WINDOW_MS: i64 = 60_000;

const LIVE_NAME: &str = "Lion.log";
const BACKUP_PREFIX: &str = "Lion-backup-";
const BACKUP_SUFFIX: &str = ".log";
/// How far back from the end a startup looks for a line boundary.
const BOUNDARY_SEARCH: u64 = 64 * 1024;
const MAX_ROUNDS: usize = 4;
/// After this many polls in a row whose search for the old file's backup failed, the tailer stops
/// looking and rotates as undrained, so one stuck backup cannot stop the tracking.
pub const BACKUP_SEARCH_TRIES: u32 = 5;

/// The file being followed and how far it has been read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Following {
    pub file_id: u64,
    pub pos: u64,
    /// The last kept line read, which tells this session's log from another one: the game rewrites the same file.
    pub last_line: Option<Line>,
}

/// What `Lion.log` looks like right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFacts {
    pub file_id: u64,
    pub len: u64,
    /// Written within `ACTIVE_WINDOW_MS` by the system clock, so the game is open: a first look reads its session from 0.
    pub fresh: bool,
    /// Whether the followed session's last kept line is still in its place. None when there is no line to look for.
    pub line_held: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartAt {
    Zero,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Wait,
    Read,
    StartRun(StartAt),
    Rotate,
}

/// The tailer's whole policy. `live` is `Lion.log` as it is now.
pub fn decide(following: Option<&Following>, live: Option<&FileFacts>, first_look: bool) -> Action {
    match (following, live) {
        (None, None) => Action::Wait,
        (None, Some(l)) if first_look && !l.fresh => Action::StartRun(StartAt::End),
        (None, Some(_)) => Action::StartRun(StartAt::Zero),
        (Some(_), None) => Action::Rotate,
        (Some(f), Some(l)) if f.file_id != l.file_id => Action::Rotate,
        // With no line to look for, a first look cannot tell and takes a log that grew as a new session. One that did not
        // grow is left alone, or every start with the game closed would close an empty run and open another.
        (Some(f), Some(l)) if !l.line_held.unwrap_or(!first_look || l.len == f.pos) => Action::Rotate,
        (Some(f), Some(l)) if l.len > f.pos => Action::Read,
        (Some(f), Some(l)) if l.len == f.pos => Action::Wait,
        (Some(_), Some(_)) => Action::Rotate,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TailEvent {
    RunStarted { file_id: u64, start: u64 },
    /// Kept lines only, in file order.
    Lines(Vec<Line>),
    Rotated { drained: bool },
}

#[derive(Debug, Default)]
pub struct Polled {
    pub events: Vec<TailEvent>,
    /// Bytes read in this poll, kept or not, from the live file and from a drained old file.
    pub bytes: u64,
    /// This poll ended early because of an io error (looking at the log, reading it, or searching
    /// for a backup). The next poll retries.
    pub blocked: bool,
}

pub struct Tailer {
    log_dir: PathBuf,
    /// `pos` is how many bytes have been read, so it can be past a partial line held in `buffer`.
    following: Option<Following>,
    handle: Option<File>,
    buffer: LineBuffer,
    first_look: bool,
    /// Oversized lines dropped by buffers that have since been replaced.
    dropped_before: u64,
    /// Consecutive polls whose backup search or read failed with an io error.
    search_failures: u32,
}

impl Tailer {
    pub fn new(log_dir: PathBuf, following: Option<Following>) -> Tailer {
        let buffer = LineBuffer::at(following.as_ref().map_or(0, |f| f.pos));
        Tailer { log_dir, following, handle: None, buffer, first_look: true, dropped_before: 0, search_failures: 0 }
    }

    pub fn dropped_lines(&self) -> u64 {
        self.dropped_before + self.buffer.dropped()
    }

    /// Reads whatever is new. An IO error means "nothing new this time"; the next poll retries.
    pub fn poll(&mut self) -> Polled {
        let mut out = Polled::default();
        for _ in 0..MAX_ROUNDS {
            // Only a missing file counts as absent. Any other failure ends the poll with nothing
            // changed, so no position moves past bytes that were not returned.
            let Ok(observed) = self.observe() else {
                out.blocked = true;
                break;
            };
            let facts = observed.as_ref().map(|(_, facts)| facts.clone());
            match decide(self.following.as_ref(), facts.as_ref(), self.first_look) {
                Action::Wait => {
                    self.first_look = false;
                    break;
                }
                Action::Read => {
                    self.first_look = false;
                    if self.handle.is_none() {
                        self.handle = observed.map(|(file, _)| file);
                    }
                    out.blocked = self.read_live(&mut out).is_err();
                    break;
                }
                Action::StartRun(at) => {
                    let Some((file, facts)) = observed else { break };
                    if self.start_run(file, &facts, at, &mut out).is_err() {
                        self.following = None;
                        self.handle = None;
                        out.blocked = true;
                        break;
                    }
                    self.first_look = false;
                    break;
                }
                Action::Rotate => {
                    // A log rewritten in place: the held handle shows the new session, only a backup has the old one.
                    if self.following.as_ref().map(|f| f.file_id) == facts.map(|l| l.file_id) {
                        self.handle = None;
                    }
                    if self.rotate(&mut out).is_err() {
                        out.blocked = true;
                        break;
                    }
                }
            }
        }
        out
    }

    /// `Lion.log` as it is now, with a handle to it. `None` only when it does not exist.
    fn observe(&self) -> io::Result<Option<(File, FileFacts)>> {
        let mut file = match open_shared(&self.log_dir.join(LIVE_NAME)) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let id = file_id(&file)?;
        let meta = file.metadata()?;
        let fresh = is_fresh(meta.modified(), SystemTime::now());
        let last_line = self.following.as_ref().and_then(|f| f.last_line.as_ref());
        let line_held = last_line.map(|line| holds(&mut file, line)).transpose()?;
        Ok(Some((file, FileFacts { file_id: id, len: meta.len(), fresh, line_held })))
    }

    fn start_run(
        &mut self,
        mut file: File,
        facts: &FileFacts,
        at: StartAt,
        out: &mut Polled,
    ) -> io::Result<()> {
        let start = match at {
            StartAt::Zero => 0,
            StartAt::End => last_line_boundary(&mut file, facts.len)?,
        };
        self.replace_buffer(LineBuffer::at(start));
        self.following = Some(Following { file_id: facts.file_id, pos: start, last_line: None });
        self.handle = Some(file);
        out.events.push(TailEvent::RunStarted { file_id: facts.file_id, start });
        // A failed first read is retried by the next poll from `start`.
        out.blocked = self.read_live(out).is_err();
        Ok(())
    }

    /// Reads from the held handle to its end and emits the kept lines.
    fn read_live(&mut self, out: &mut Polled) -> io::Result<()> {
        let (Some(file), Some(following)) = (self.handle.as_mut(), self.following.as_mut()) else {
            return Ok(());
        };
        let bytes = read_from(file, following.pos)?;
        following.pos += bytes.len() as u64;
        out.bytes += bytes.len() as u64;
        if let Some(last) = emit_kept(self.buffer.push_lines(&bytes), out) {
            following.last_line = Some(last);
        }
        Ok(())
    }

    /// Finishes the old file, then forgets it. An error leaves everything as it was (a failed backup
    /// search or read is counted: after `BACKUP_SEARCH_TRIES` of them in a row the file is forgotten undrained).
    fn rotate(&mut self, out: &mut Polled) -> io::Result<()> {
        let Some(following) = self.following.clone() else { return Ok(()) };
        let rest = if let Some(file) = self.handle.as_mut() {
            Some(read_from(file, following.pos)?)
        } else {
            // Finding the backup and reading it are one step: either can fail with an io error, and
            // either failing again and again must end in giving the backup up.
            match self.read_backup(&following) {
                Ok(found) => found,
                Err(e) => {
                    self.search_failures += 1;
                    if self.search_failures < BACKUP_SEARCH_TRIES {
                        return Err(e);
                    }
                    // Give up on the backup: the old file's tail is lost, but tracking goes on.
                    None
                }
            }
        };
        self.search_failures = 0;
        let drained = rest.is_some();
        if let Some(bytes) = rest {
            out.bytes += bytes.len() as u64;
            // The same bytes go on in either file, so a line read in part is completed here.
            emit_kept(self.buffer.push_lines(&bytes), out);
        }
        out.events.push(TailEvent::Rotated { drained });
        self.handle = None;
        self.following = None;
        // An unfinished last line of the old file is dropped with its buffer.
        self.replace_buffer(LineBuffer::new());
        Ok(())
    }

    /// What the followed session's backup holds from `pos` on; `None` when no backup is known to be its own.
    fn read_backup(&self, following: &Following) -> io::Result<Option<Vec<u8>>> {
        let Some(last_line) = &following.last_line else { return Ok(None) };
        match self.find_backup(last_line)? {
            Some(mut file) => read_from(&mut file, following.pos).map(Some),
            None => Ok(None),
        }
    }

    /// The `Lion-backup-*.log` with this line in its place: the game's copy of that session's log, under another file id.
    /// An error other than NotFound means "cannot tell", never "no such backup".
    fn find_backup(&self, last_line: &Line) -> io::Result<Option<File>> {
        let entries = match std::fs::read_dir(&self.log_dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !(name.starts_with(BACKUP_PREFIX) && name.ends_with(BACKUP_SUFFIX)) {
                continue;
            }
            let mut file = match open_shared(&entry.path()) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue, // vanished meanwhile
                Err(e) => return Err(e),
            };
            if holds(&mut file, last_line)? {
                return Ok(Some(file));
            }
        }
        Ok(None)
    }

    fn replace_buffer(&mut self, next: LineBuffer) {
        self.dropped_before += self.buffer.dropped();
        self.buffer = next;
    }
}

fn read_from(file: &mut File, pos: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(pos))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether the file has this line where it was first read. A line starts with its own time, so another session's log
/// never has the same one there.
fn holds(file: &mut File, line: &Line) -> io::Result<bool> {
    // Decoding never makes a line shorter, so this starts at the line's first byte or in the line before it.
    let from = line.end.saturating_sub(line.text.len() as u64 + 2);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(line.end - from).read_to_end(&mut bytes)?;
    Ok(LineBuffer::at(from).push_lines(&bytes).last() == Some(line))
}

/// An unreadable write time or one in the future is not fresh: the first look then enters at the end, as for a closed game.
fn is_fresh(modified: io::Result<SystemTime>, now: SystemTime) -> bool {
    let window = Duration::from_millis(ACTIVE_WINDOW_MS.unsigned_abs());
    modified.is_ok_and(|m| now.duration_since(m).is_ok_and(|age| age < window))
}

/// Offset just past the last `\n` in the final 64 KiB; `0` when the whole file is that short and
/// has none; the file length when the last 64 KiB have none.
fn last_line_boundary(file: &mut File, len: u64) -> io::Result<u64> {
    let from = len.saturating_sub(BOUNDARY_SEARCH);
    file.seek(SeekFrom::Start(from))?;
    let mut tail = Vec::new();
    file.take(BOUNDARY_SEARCH).read_to_end(&mut tail)?;
    Ok(match tail.iter().rposition(|&b| b == b'\n') {
        Some(i) => from + i as u64 + 1,
        None if from == 0 => 0,
        None => len,
    })
}

/// Emits the kept lines and returns the last of them.
fn emit_kept(lines: Vec<Line>, out: &mut Polled) -> Option<Line> {
    let kept: Vec<Line> = lines.into_iter().filter(|l| is_kept(&l.text)).collect();
    let last = kept.last().cloned();
    if last.is_some() {
        out.events.push(TailEvent::Lines(kept));
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::Path;

    const BOM: u64 = 3;

    fn text(n: u32) -> String {
        format!("[2026.11.08-15.30.13:321][475]LogLionSeries: cleaning up series {n}")
    }
    /// A kept line as the game writes it: CRLF-terminated.
    fn kept(n: u32) -> String {
        format!("{}\r\n", text(n))
    }
    fn noise(n: u32) -> String {
        format!("[2026.11.08-15.30.14:100][476]RGIOPHttp: something we drop {n}\r\n")
    }
    fn len(s: &str) -> u64 {
        s.len() as u64
    }
    fn line(n: u32, end: u64) -> Line {
        Line { end, text: text(n) }
    }
    fn lines(v: Vec<Line>) -> TailEvent {
        TailEvent::Lines(v)
    }

    #[test]
    fn a_player_line_is_handed_on_like_any_kept_line() {
        let dir = tempfile::tempdir().unwrap();
        let photo = "[2026.11.08-15.30.12:000][400]LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo [00000000-0000-5000-8000-000000000001X=150.000 Y=150.000]";
        let capture = "[2026.11.08-15.30.12:100][401]LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator CaptureSuccess [00000000-0000-5000-8000-000000000001X=150.000 Y=150.000]";
        write_log(dir.path(), LIVE_NAME, &format!("{}{photo}\r\n{capture}\r\n{}", noise(1), kept(1)));
        let mut tailer = Tailer::new(dir.path().to_path_buf(), None);
        // The first look at an existing log starts at its end; a second tailer state reads from zero.
        tailer.first_look = false;
        let texts: Vec<String> = tailer
            .poll()
            .events
            .into_iter()
            .filter_map(|e| if let TailEvent::Lines(lines) = e { Some(lines) } else { None })
            .flatten()
            .map(|l| l.text)
            .collect();
        assert_eq!(texts, vec![photo.to_string(), text(1)]);
    }

    fn write_log(dir: &Path, name: &str, body: &str) {
        let mut bytes = b"\xEF\xBB\xBF".to_vec();
        bytes.extend_from_slice(body.as_bytes());
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    fn append(dir: &Path, name: &str, body: &str) {
        let mut f = std::fs::OpenOptions::new().append(true).open(dir.join(name)).unwrap();
        f.write_all(body.as_bytes()).unwrap();
    }
    fn set_written(dir: &Path, name: &str, at: SystemTime) {
        std::fs::OpenOptions::new().write(true).open(dir.join(name)).unwrap().set_modified(at).unwrap();
    }
    /// A log the game stopped writing a while ago: a first look enters it at its end.
    fn backdate(dir: &Path, name: &str) {
        set_written(dir, name, SystemTime::now() - Duration::from_secs(600));
    }
    fn id_of(dir: &Path, name: &str) -> u64 {
        file_id(&open_shared(&dir.join(name)).unwrap()).unwrap()
    }
    /// The followed file, read up to and including line `n`, which ends at `end`.
    fn read_to(file_id: u64, n: u32, end: u64) -> Following {
        Following { file_id, pos: end, last_line: Some(line(n, end)) }
    }
    /// The game starts again: it copies its log to `backup`, then rewrites the same file with `body`.
    fn relaunch(dir: &Path, backup: &str, body: &str) {
        let id = id_of(dir, LIVE_NAME);
        std::fs::copy(dir.join(LIVE_NAME), dir.join(backup)).unwrap();
        write_log(dir, LIVE_NAME, body);
        assert_eq!(id_of(dir, LIVE_NAME), id, "the rewritten log is the same file");
        assert_ne!(id_of(dir, backup), id, "the backup is another file");
    }
    /// A tailer that has already looked at an empty folder, so a log created later is read from zero.
    fn running_tailer(dir: &Path) -> Tailer {
        let mut t = Tailer::new(dir.to_path_buf(), None);
        assert!(t.poll().events.is_empty());
        t
    }

    #[test]
    fn decide_follows_its_table() {
        let f = read_to(7, 1, 100);
        let live = |file_id, len| Some(FileFacts { file_id, len, fresh: false, line_held: Some(true) });
        for first_look in [true, false] {
            assert_eq!(decide(None, None, first_look), Action::Wait);
            assert_eq!(decide(Some(&f), live(7, 150).as_ref(), first_look), Action::Read);
            assert_eq!(decide(Some(&f), live(7, 100).as_ref(), first_look), Action::Wait);
            assert_eq!(decide(Some(&f), live(7, 99).as_ref(), first_look), Action::Rotate);
            assert_eq!(decide(Some(&f), live(8, 150).as_ref(), first_look), Action::Rotate);
            assert_eq!(decide(Some(&f), None, first_look), Action::Rotate);
            for len in [99, 100, 150] {
                let other = FileFacts { file_id: 7, len, fresh: false, line_held: Some(false) };
                assert_eq!(decide(Some(&f), Some(&other), first_look), Action::Rotate, "SESSION-longer: {len} bytes");
            }
        }
        let no_line = FileFacts { file_id: 7, len: 150, fresh: false, line_held: None };
        assert_eq!(decide(Some(&f), Some(&no_line), true), Action::Rotate, "SESSION-noline");
        assert_eq!(decide(Some(&f), Some(&no_line), false), Action::Read, "SESSION-noline: app open");
        let not_grown = FileFacts { len: 100, ..no_line };
        assert_eq!(decide(Some(&f), Some(&not_grown), true), Action::Wait, "SESSION-noline: not grown");
        let stale = live(7, 10);
        assert_eq!(decide(None, stale.as_ref(), true), Action::StartRun(StartAt::End));
        assert_eq!(decide(None, stale.as_ref(), false), Action::StartRun(StartAt::Zero));
        let fresh = Some(FileFacts { file_id: 7, len: 150, fresh: true, line_held: Some(true) });
        assert_eq!(decide(None, fresh.as_ref(), true), Action::StartRun(StartAt::Zero), "LATE-fresh");
        assert_eq!(decide(None, fresh.as_ref(), false), Action::StartRun(StartAt::Zero));
        for first_look in [true, false] {
            assert_eq!(decide(Some(&f), fresh.as_ref(), first_look), Action::Read);
        }
    }

    #[test]
    fn late_fresh_a_first_look_at_a_log_written_just_now_reads_it_from_zero() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        let mut t = Tailer::new(dir.path().to_path_buf(), None);
        let end1 = BOM + len(&kept(1));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::RunStarted { file_id: id_of(dir.path(), "Lion.log"), start: 0 },
                lines(vec![line(1, end1), line(2, end1 + len(&kept(2)))]),
            ],
            "LATE-fresh"
        );
    }

    #[test]
    fn late_fresh_after_a_restart_the_log_the_game_is_writing_is_read_from_zero() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &kept(1));
        let nowhere = id_of(dir.path(), "Lion.log") ^ 0xFFFF;
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(nowhere, 7, 10)));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::Rotated { drained: false },
                TailEvent::RunStarted { file_id: id_of(dir.path(), "Lion.log"), start: 0 },
                lines(vec![line(1, BOM + len(&kept(1)))]),
            ],
            "LATE-fresh"
        );
    }

    #[test]
    fn late_stale_a_first_look_at_a_log_not_written_in_the_last_minute_starts_at_its_end() {
        let now = SystemTime::now();
        for (label, written) in [("10 min ago", now - Duration::from_secs(600)), ("1 h ahead", now + Duration::from_secs(3600))] {
            let dir = tempfile::tempdir().unwrap();
            write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
            set_written(dir.path(), "Lion.log", written);
            let mut t = Tailer::new(dir.path().to_path_buf(), None);
            let start = BOM + len(&kept(1)) + len(&kept(2));
            assert_eq!(
                t.poll().events,
                vec![TailEvent::RunStarted { file_id: id_of(dir.path(), "Lion.log"), start }],
                "LATE-stale: written {label}"
            );
        }
    }

    #[test]
    fn late_stale_freshness_is_a_write_time_inside_the_last_minute() {
        let now = SystemTime::now();
        let window = Duration::from_millis(ACTIVE_WINDOW_MS as u64);
        assert!(is_fresh(Ok(now), now));
        assert!(is_fresh(Ok(now - window + Duration::from_millis(1)), now));
        assert!(!is_fresh(Ok(now - window), now), "LATE-stale: 60 s old");
        assert!(!is_fresh(Ok(now + Duration::from_millis(1)), now), "LATE-stale: in the future");
        assert!(!is_fresh(Err(io::Error::other("no time")), now), "LATE-stale: unreadable");
    }

    #[test]
    fn only_kept_lines_come_out_with_their_offsets() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = running_tailer(dir.path());
        let body = format!("{}{}{}", kept(1), noise(1), kept(2));
        write_log(dir.path(), "Lion.log", &body);
        let polled = t.poll();
        let end1 = BOM + len(&kept(1));
        let end2 = BOM + len(&body);
        assert_eq!(
            polled.events,
            vec![
                TailEvent::RunStarted { file_id: id_of(dir.path(), "Lion.log"), start: 0 },
                lines(vec![line(1, end1), line(2, end2)]),
            ]
        );
        assert_eq!(polled.bytes, BOM + len(&body));
    }

    #[test]
    fn an_unknown_log_at_startup_starts_at_the_last_line_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let third = kept(3);
        let (first_half, second_half) = third.split_at(20);
        write_log(dir.path(), "Lion.log", &format!("{}{}{}", kept(1), kept(2), first_half));
        backdate(dir.path(), "Lion.log");
        let id = id_of(dir.path(), "Lion.log");
        let mut t = Tailer::new(dir.path().to_path_buf(), None);
        let start = BOM + len(&kept(1)) + len(&kept(2));
        assert_eq!(t.poll().events, vec![TailEvent::RunStarted { file_id: id, start }]);

        append(dir.path(), "Lion.log", second_half);
        assert_eq!(t.poll().events, vec![lines(vec![line(3, start + len(&third))])]);
    }

    #[test]
    fn a_log_that_appears_while_running_is_read_from_zero() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = Tailer::new(dir.path().to_path_buf(), None);
        assert!(t.poll().events.is_empty());
        write_log(dir.path(), "Lion.log", &kept(1));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::RunStarted { file_id: id_of(dir.path(), "Lion.log"), start: 0 },
                lines(vec![line(1, BOM + len(&kept(1)))]),
            ]
        );
    }

    #[test]
    fn following_continues_from_the_stored_position() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        let after1 = BOM + len(&kept(1));
        let following = read_to(id_of(dir.path(), "Lion.log"), 1, after1);
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(following));
        assert_eq!(t.poll().events, vec![lines(vec![line(2, after1 + len(&kept(2)))])]);
    }

    #[test]
    fn lines_before_rotation_are_drained_from_the_renamed_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = running_tailer(dir.path());
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        t.poll();
        let after2 = BOM + len(&kept(1)) + len(&kept(2));

        append(dir.path(), "Lion.log", &kept(3));
        std::fs::rename(dir.path().join("Lion.log"), dir.path().join("Lion-backup-x.log")).unwrap();
        write_log(dir.path(), "Lion.log", &kept(4));

        assert_eq!(
            t.poll().events,
            vec![
                lines(vec![line(3, after2 + len(&kept(3)))]),
                TailEvent::Rotated { drained: true },
                TailEvent::RunStarted { file_id: id_of(dir.path(), "Lion.log"), start: 0 },
                lines(vec![line(4, BOM + len(&kept(4)))]),
            ]
        );
    }

    #[test]
    fn after_a_restart_the_old_run_is_drained_from_its_renamed_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = running_tailer(dir.path());
        write_log(dir.path(), "Lion.log", &kept(1));
        assert_eq!(a.poll().events.len(), 2);
        drop(a);
        let old_id = id_of(dir.path(), "Lion.log");
        let after1 = BOM + len(&kept(1));

        append(dir.path(), "Lion.log", &kept(2));
        std::fs::rename(dir.path().join("Lion.log"), dir.path().join("Lion-backup-x.log")).unwrap();
        write_log(dir.path(), "Lion-backup-y.log", &kept(5));
        write_log(dir.path(), "Lion.log", &kept(9));
        backdate(dir.path(), "Lion.log");

        let mut b = Tailer::new(dir.path().to_path_buf(), Some(read_to(old_id, 1, after1)));
        assert_eq!(
            b.poll().events,
            vec![
                lines(vec![line(2, after1 + len(&kept(2)))]),
                TailEvent::Rotated { drained: true },
                TailEvent::RunStarted {
                    file_id: id_of(dir.path(), "Lion.log"),
                    start: BOM + len(&kept(9)),
                },
            ]
        );
    }

    #[test]
    fn a_missing_backup_is_an_undrained_rotation() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &kept(1));
        backdate(dir.path(), "Lion.log");
        let nowhere = id_of(dir.path(), "Lion.log") ^ 0xFFFF;
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(nowhere, 7, 10)));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::Rotated { drained: false },
                TailEvent::RunStarted {
                    file_id: id_of(dir.path(), "Lion.log"),
                    start: BOM + len(&kept(1)),
                },
            ]
        );
    }

    #[test]
    fn a_truncated_log_with_no_backup_is_an_undrained_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = running_tailer(dir.path());
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        t.poll();

        write_log(dir.path(), "Lion.log", &kept(3)); // same file, now shorter than our position
        assert!(BOM + len(&kept(3)) < BOM + len(&kept(1)) + len(&kept(2)));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::Rotated { drained: false },
                TailEvent::RunStarted { file_id: id_of(dir.path(), "Lion.log"), start: 0 },
                lines(vec![line(3, BOM + len(&kept(3)))]),
            ]
        );
    }

    #[test]
    fn session_longer_a_longer_new_session_is_read_from_its_first_line_at_start() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), LIVE_NAME, &kept(1));
        let id = id_of(dir.path(), LIVE_NAME);
        let end1 = BOM + len(&kept(1));
        relaunch(dir.path(), "Lion-backup-x.log", &format!("{}{}", kept(5), kept(6)));
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(id, 1, end1)));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::Rotated { drained: true },
                TailEvent::RunStarted { file_id: id, start: 0 },
                lines(vec![line(5, end1), line(6, end1 + len(&kept(6)))]),
            ],
            "SESSION-longer"
        );
    }

    #[test]
    fn session_longer_a_new_session_that_already_ended_is_entered_at_its_end() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), LIVE_NAME, &kept(1));
        let id = id_of(dir.path(), LIVE_NAME);
        let end1 = BOM + len(&kept(1));
        relaunch(dir.path(), "Lion-backup-x.log", &format!("{}{}", kept(5), kept(6)));
        backdate(dir.path(), LIVE_NAME);
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(id, 1, end1)));
        assert_eq!(
            t.poll().events,
            vec![TailEvent::Rotated { drained: true }, TailEvent::RunStarted { file_id: id, start: end1 + len(&kept(6)) }],
            "SESSION-longer: closed game"
        );
    }

    #[test]
    fn session_same_a_start_in_the_same_session_reads_only_what_is_new() {
        for stale in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            write_log(dir.path(), LIVE_NAME, &format!("{}{}{}", kept(1), noise(1), kept(2)));
            let id = id_of(dir.path(), LIVE_NAME);
            let end1 = BOM + len(&kept(1));
            let end2 = end1 + len(&noise(1)) + len(&kept(2));
            if stale {
                backdate(dir.path(), LIVE_NAME);
            }
            let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(id, 1, end1)));
            assert_eq!(t.poll().events, vec![lines(vec![line(2, end2)])], "SESSION-same");
            drop(t);
            let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(id, 2, end2)));
            assert_eq!(t.poll().events, vec![], "SESSION-same: nothing new");
        }
    }

    #[test]
    fn session_same_a_saved_line_with_undecodable_bytes_is_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut raw = b"\xEF\xBB\xBF".to_vec();
        raw.extend_from_slice(noise(1).as_bytes());
        raw.extend_from_slice(b"[2026.11.08-15.30.13:321][475]LogLionSeries: name \xFF\xFE end\r\n");
        let end = raw.len() as u64;
        std::fs::write(dir.path().join(LIVE_NAME), raw).unwrap();
        append(dir.path(), LIVE_NAME, &kept(2));
        let text = "[2026.11.08-15.30.13:321][475]LogLionSeries: name \u{FFFD}\u{FFFD} end".to_string();
        let following = Following { file_id: id_of(dir.path(), LIVE_NAME), pos: end, last_line: Some(Line { end, text }) };
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(following));
        assert_eq!(t.poll().events, vec![lines(vec![line(2, end + len(&kept(2)))])], "SESSION-same: undecodable bytes");
    }

    #[test]
    fn session_same_a_log_that_cannot_be_read_is_retried_not_a_new_session() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), LIVE_NAME, &format!("{}{}", kept(1), kept(2)));
        let end1 = BOM + len(&kept(1));
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(id_of(dir.path(), LIVE_NAME), 1, end1)));
        // A lock on the whole file: it opens, but reading it fails.
        let locked = std::fs::OpenOptions::new().read(true).open(dir.path().join(LIVE_NAME)).unwrap();
        locked.lock().unwrap();
        for _ in 0..=BACKUP_SEARCH_TRIES {
            let polled = t.poll();
            assert!(polled.events.is_empty() && polled.bytes == 0 && polled.blocked, "SESSION-same: unreadable {polled:?}");
        }
        drop(locked);
        assert_eq!(t.poll().events, vec![lines(vec![line(2, end1 + len(&kept(2)))])], "SESSION-same: readable again");
    }

    #[test]
    fn session_noline_a_run_with_no_saved_line_is_a_new_session_at_start() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), LIVE_NAME, &format!("{}{}", kept(1), kept(2)));
        let id = id_of(dir.path(), LIVE_NAME);
        let end1 = BOM + len(&kept(1));
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: id, pos: end1, last_line: None }));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::Rotated { drained: false },
                TailEvent::RunStarted { file_id: id, start: 0 },
                lines(vec![line(1, end1), line(2, end1 + len(&kept(2)))]),
            ],
            "SESSION-noline"
        );
    }

    #[test]
    fn session_noline_a_start_with_nothing_new_in_the_log_keeps_the_empty_run() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), LIVE_NAME, &format!("{}{}", kept(1), kept(2)));
        backdate(dir.path(), LIVE_NAME);
        let id = id_of(dir.path(), LIVE_NAME);
        let end = BOM + 2 * len(&kept(1));
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: id, pos: end, last_line: None }));
        assert_eq!(t.poll().events, vec![], "SESSION-noline: not grown");

        relaunch(dir.path(), "Lion-backup-x.log", &kept(5));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::Rotated { drained: false },
                TailEvent::RunStarted { file_id: id, start: 0 },
                lines(vec![line(5, BOM + len(&kept(5)))]),
            ],
            "SESSION-noline: the next session"
        );
    }

    #[test]
    fn session_noline_a_run_followed_since_its_start_goes_on_before_its_first_kept_line() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = running_tailer(dir.path());
        write_log(dir.path(), LIVE_NAME, &noise(1));
        t.poll();
        append(dir.path(), LIVE_NAME, &noise(2));
        assert_eq!(t.poll().events, vec![], "SESSION-noline: app open");
        append(dir.path(), LIVE_NAME, &kept(1));
        let end1 = BOM + len(&noise(1)) + len(&noise(2)) + len(&kept(1));
        assert_eq!(t.poll().events, vec![lines(vec![line(1, end1)])], "SESSION-noline: app open");
    }

    #[test]
    fn session_backup_the_old_sessions_last_lines_come_from_its_own_backup() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), LIVE_NAME, &format!("{}{}", kept(1), kept(2)));
        let id = id_of(dir.path(), LIVE_NAME);
        let end1 = BOM + len(&kept(1));
        // Other sessions' backups on both sides of the right one, each longer than the saved position.
        write_log(dir.path(), "Lion-backup-a.log", &format!("{}{}", kept(3), kept(4)));
        write_log(dir.path(), "Lion-backup-c.log", &format!("{}{}", kept(7), kept(8)));
        relaunch(dir.path(), "Lion-backup-b.log", &format!("{}{}{}", kept(5), kept(6), kept(9)));
        backdate(dir.path(), LIVE_NAME);
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(id, 1, end1)));
        assert_eq!(
            t.poll().events,
            vec![
                lines(vec![line(2, end1 + len(&kept(2)))]),
                TailEvent::Rotated { drained: true },
                TailEvent::RunStarted { file_id: id, start: BOM + 3 * len(&kept(5)) },
            ],
            "SESSION-backup"
        );
    }

    #[test]
    fn session_live_a_restart_with_the_app_open_loses_no_lines() {
        let new_session = format!("{}{}{}", kept(6), kept(7), kept(8));
        // The new log is seen while still shorter than the old position, or already longer.
        for body in [kept(6), new_session] {
            let dir = tempfile::tempdir().unwrap();
            let mut t = running_tailer(dir.path());
            let second = kept(2);
            let (first_half, second_half) = second.split_at(20);
            write_log(dir.path(), LIVE_NAME, &format!("{}{first_half}", kept(1)));
            assert_eq!(t.poll().events.len(), 2);
            append(dir.path(), LIVE_NAME, &format!("{second_half}{}", kept(3)));
            relaunch(dir.path(), "Lion-backup-x.log", &body);

            let end = |n: u64| BOM + n * len(&kept(1));
            let new_lines = (0..len(&body) / len(&kept(6))).map(|i| line(6 + i as u32, end(i + 1))).collect();
            assert_eq!(
                t.poll().events,
                vec![
                    lines(vec![line(2, end(2)), line(3, end(3))]),
                    TailEvent::Rotated { drained: true },
                    TailEvent::RunStarted { file_id: id_of(dir.path(), LIVE_NAME), start: 0 },
                    lines(new_lines),
                ],
                "SESSION-live: a new log of {} bytes",
                len(&body)
            );
        }
    }

    /// Opens with no sharing, so the tailer's own open fails with a sharing violation (not NotFound).
    fn lock_out(dir: &Path, name: &str) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join(name)).unwrap()
    }

    #[test]
    fn a_log_that_cannot_be_opened_is_not_a_rotation() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        let after1 = BOM + len(&kept(1));
        let id = id_of(dir.path(), "Lion.log");
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(id, 1, after1)));
        let lock = lock_out(dir.path(), "Lion.log");
        let polled = t.poll();
        assert!(polled.events.is_empty() && polled.bytes == 0 && polled.blocked);
        drop(lock);
        let polled = t.poll();
        assert!(!polled.blocked);
        assert_eq!(polled.events, vec![lines(vec![line(2, after1 + len(&kept(2)))])]);
    }

    #[test]
    fn an_open_failure_does_not_end_the_first_look() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        backdate(dir.path(), "Lion.log");
        let mut t = Tailer::new(dir.path().to_path_buf(), None);
        let lock = lock_out(dir.path(), "Lion.log");
        assert!(t.poll().events.is_empty());
        drop(lock);
        // Still the first look: entered at its end, not read from zero.
        assert_eq!(
            t.poll().events,
            vec![TailEvent::RunStarted {
                file_id: id_of(dir.path(), "Lion.log"),
                start: BOM + len(&kept(1)) + len(&kept(2)),
            }]
        );
    }

    #[test]
    fn a_backup_that_cannot_be_opened_is_not_a_missing_backup() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        let old_id = id_of(dir.path(), "Lion.log");
        let after1 = BOM + len(&kept(1));
        std::fs::rename(dir.path().join("Lion.log"), dir.path().join("Lion-backup-x.log")).unwrap();
        write_log(dir.path(), "Lion.log", &kept(9));
        backdate(dir.path(), "Lion.log");
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(old_id, 1, after1)));

        let lock = lock_out(dir.path(), "Lion-backup-x.log");
        for _ in 1..BACKUP_SEARCH_TRIES {
            let polled = t.poll();
            assert!(polled.events.is_empty() && polled.bytes == 0 && polled.blocked);
        }
        drop(lock); // released before the fifth poll
        let polled = t.poll();
        assert!(!polled.blocked);
        assert_eq!(
            polled.events,
            vec![
                lines(vec![line(2, after1 + len(&kept(2)))]),
                TailEvent::Rotated { drained: true },
                TailEvent::RunStarted {
                    file_id: id_of(dir.path(), "Lion.log"),
                    start: BOM + len(&kept(9)),
                },
            ]
        );
    }

    #[test]
    fn a_backup_stuck_for_five_polls_is_given_up_on() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        let old_id = id_of(dir.path(), "Lion.log");
        let after1 = BOM + len(&kept(1));
        std::fs::rename(dir.path().join("Lion.log"), dir.path().join("Lion-backup-x.log")).unwrap();
        write_log(dir.path(), "Lion.log", &kept(9));
        backdate(dir.path(), "Lion.log");
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(old_id, 1, after1)));

        let _lock = lock_out(dir.path(), "Lion-backup-x.log");
        for _ in 1..BACKUP_SEARCH_TRIES {
            let polled = t.poll();
            assert!(polled.events.is_empty() && polled.blocked);
        }
        let polled = t.poll();
        assert!(!polled.blocked);
        assert_eq!(
            polled.events,
            vec![
                TailEvent::Rotated { drained: false },
                TailEvent::RunStarted {
                    file_id: id_of(dir.path(), "Lion.log"),
                    start: BOM + len(&kept(9)),
                },
            ]
        );
        // The counter starts over for the next rotation.
        assert_eq!(t.search_failures, 0);
    }

    #[test]
    fn a_backup_that_opens_but_cannot_be_read_is_given_up_after_five_tries() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        let old_id = id_of(dir.path(), "Lion.log");
        let after1 = BOM + len(&kept(1));
        std::fs::rename(dir.path().join("Lion.log"), dir.path().join("Lion-backup-x.log")).unwrap();
        write_log(dir.path(), "Lion.log", &kept(9));
        backdate(dir.path(), "Lion.log");
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(read_to(old_id, 1, after1)));

        // A lock on the whole file: it opens and has an identity, but reading it fails.
        let locked = std::fs::OpenOptions::new().read(true).open(dir.path().join("Lion-backup-x.log")).unwrap();
        locked.lock().unwrap();
        for _ in 1..BACKUP_SEARCH_TRIES {
            let polled = t.poll();
            assert!(polled.events.is_empty() && polled.bytes == 0 && polled.blocked);
        }
        let polled = t.poll();
        assert!(!polled.blocked);
        assert_eq!(
            polled.events,
            vec![
                TailEvent::Rotated { drained: false },
                TailEvent::RunStarted {
                    file_id: id_of(dir.path(), "Lion.log"),
                    start: BOM + len(&kept(9)),
                },
            ]
        );
        // The counter starts over for the next rotation.
        assert_eq!(t.search_failures, 0);
    }

    #[test]
    fn holding_the_log_open_does_not_block_rename_or_delete() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = running_tailer(dir.path());
        write_log(dir.path(), "Lion.log", &kept(1));
        t.poll(); // the tailer now holds the file
        let live = dir.path().join("Lion.log");
        let backup = dir.path().join("Lion-backup-x.log");
        std::fs::rename(&live, &backup).expect("the game must be able to rotate while we hold the file");
        std::fs::remove_file(&backup).expect("the game must be able to delete while we hold the file");
    }

    #[test]
    fn a_second_tailer_from_the_same_position_reads_the_same_lines() {
        let dir = tempfile::tempdir().unwrap();
        write_log(dir.path(), "Lion.log", &format!("{}{}{}", kept(1), kept(2), kept(3)));
        let following = read_to(id_of(dir.path(), "Lion.log"), 1, BOM + len(&kept(1)));
        let mut a = Tailer::new(dir.path().to_path_buf(), Some(following.clone()));
        let mut b = Tailer::new(dir.path().to_path_buf(), Some(following));
        let (pa, pb) = (a.poll(), b.poll());
        assert_eq!(pa.events, pb.events);
        assert_eq!(pa.bytes, pb.bytes);
        assert_eq!(pa.events.len(), 1);
    }
}
