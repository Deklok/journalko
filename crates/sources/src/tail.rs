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
}

/// What `Lion.log` looks like right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFacts {
    pub file_id: u64,
    pub len: u64,
    /// Written within `ACTIVE_WINDOW_MS` by the system clock, so the game is open: a first look reads its session from 0.
    pub fresh: bool,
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
        let file = match open_shared(&self.log_dir.join(LIVE_NAME)) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let id = file_id(&file)?;
        let meta = file.metadata()?;
        let fresh = is_fresh(meta.modified(), SystemTime::now());
        Ok(Some((file, FileFacts { file_id: id, len: meta.len(), fresh })))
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
        self.following = Some(Following { file_id: facts.file_id, pos: start });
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
        emit_kept(self.buffer.push_lines(&bytes), out);
        Ok(())
    }

    /// Finishes the old file, then forgets it. An error leaves everything as it was (a failed backup
    /// search or read is counted: after `BACKUP_SEARCH_TRIES` of them in a row the file is forgotten undrained).
    fn rotate(&mut self, out: &mut Polled) -> io::Result<()> {
        let Some(following) = self.following.clone() else { return Ok(()) };
        let drained = if let Some(file) = self.handle.as_mut() {
            let bytes = read_from(file, following.pos)?;
            out.bytes += bytes.len() as u64;
            emit_kept(self.buffer.push_lines(&bytes), out);
            true
        } else {
            // Finding the backup and reading it are one step: either can fail with an io error, and
            // either failing again and again must end in giving the backup up.
            match self.read_backup(following.file_id, following.pos) {
                Ok(found) => {
                    self.search_failures = 0;
                    match found {
                        Some(bytes) => {
                            out.bytes += bytes.len() as u64;
                            let mut temp = LineBuffer::at(following.pos);
                            emit_kept(temp.push_lines(&bytes), out);
                            self.dropped_before += temp.dropped();
                            true
                        }
                        None => false,
                    }
                }
                Err(e) => {
                    self.search_failures += 1;
                    if self.search_failures < BACKUP_SEARCH_TRIES {
                        return Err(e);
                    }
                    // Give up on the backup: the old file's tail is lost, but tracking goes on.
                    false
                }
            }
        };
        self.search_failures = 0;
        out.events.push(TailEvent::Rotated { drained });
        self.handle = None;
        self.following = None;
        // An unfinished last line of the old file is dropped with its buffer.
        self.replace_buffer(LineBuffer::new());
        Ok(())
    }

    /// What the backup of the file with this identity holds from `pos` on; `None` when there is none.
    fn read_backup(&self, id: u64, pos: u64) -> io::Result<Option<Vec<u8>>> {
        match self.find_backup(id)? {
            Some(mut file) => read_from(&mut file, pos).map(Some),
            None => Ok(None),
        }
    }

    /// The `Lion-backup-*.log` that is the file with this identity (a rename keeps it).
    /// An error other than NotFound means "cannot tell", never "no such backup".
    fn find_backup(&self, id: u64) -> io::Result<Option<File>> {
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
            let file = match open_shared(&entry.path()) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue, // vanished meanwhile
                Err(e) => return Err(e),
            };
            if file_id(&file)? == id {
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

fn emit_kept(lines: Vec<Line>, out: &mut Polled) {
    let kept: Vec<Line> = lines.into_iter().filter(|l| is_kept(&l.text)).collect();
    if !kept.is_empty() {
        out.events.push(TailEvent::Lines(kept));
    }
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
    /// A tailer that has already looked at an empty folder, so a log created later is read from zero.
    fn running_tailer(dir: &Path) -> Tailer {
        let mut t = Tailer::new(dir.to_path_buf(), None);
        assert!(t.poll().events.is_empty());
        t
    }

    #[test]
    fn decide_follows_its_table() {
        let f = Following { file_id: 7, pos: 100 };
        let live = |file_id, len| Some(FileFacts { file_id, len, fresh: false });
        for first_look in [true, false] {
            assert_eq!(decide(None, None, first_look), Action::Wait);
            assert_eq!(decide(Some(&f), live(7, 150).as_ref(), first_look), Action::Read);
            assert_eq!(decide(Some(&f), live(7, 100).as_ref(), first_look), Action::Wait);
            assert_eq!(decide(Some(&f), live(7, 99).as_ref(), first_look), Action::Rotate);
            assert_eq!(decide(Some(&f), live(8, 150).as_ref(), first_look), Action::Rotate);
            assert_eq!(decide(Some(&f), None, first_look), Action::Rotate);
        }
        let stale = live(7, 10);
        assert_eq!(decide(None, stale.as_ref(), true), Action::StartRun(StartAt::End));
        assert_eq!(decide(None, stale.as_ref(), false), Action::StartRun(StartAt::Zero));
        let fresh = Some(FileFacts { file_id: 7, len: 150, fresh: true });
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
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: nowhere, pos: 10 }));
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
        let following = Following { file_id: id_of(dir.path(), "Lion.log"), pos: after1 };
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
    fn after_a_restart_the_old_run_is_drained_from_its_backup_by_identity() {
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

        let mut b = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: old_id, pos: after1 }));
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
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: nowhere, pos: 10 }));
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
    fn a_truncated_log_is_a_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = running_tailer(dir.path());
        write_log(dir.path(), "Lion.log", &format!("{}{}", kept(1), kept(2)));
        t.poll();

        write_log(dir.path(), "Lion.log", &kept(3)); // same file, now shorter than our position
        assert!(BOM + len(&kept(3)) < BOM + len(&kept(1)) + len(&kept(2)));
        assert_eq!(
            t.poll().events,
            vec![
                TailEvent::Rotated { drained: true },
                TailEvent::RunStarted { file_id: id_of(dir.path(), "Lion.log"), start: 0 },
                lines(vec![line(3, BOM + len(&kept(3)))]),
            ]
        );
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
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: id, pos: after1 }));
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
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: old_id, pos: after1 }));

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
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: old_id, pos: after1 }));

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
        let mut t = Tailer::new(dir.path().to_path_buf(), Some(Following { file_id: old_id, pos: after1 }));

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
        let following = Following {
            file_id: id_of(dir.path(), "Lion.log"),
            pos: BOM + len(&kept(1)),
        };
        let mut a = Tailer::new(dir.path().to_path_buf(), Some(following.clone()));
        let mut b = Tailer::new(dir.path().to_path_buf(), Some(following));
        let (pa, pb) = (a.poll(), b.poll());
        assert_eq!(pa.events, pb.events);
        assert_eq!(pa.bytes, pb.bytes);
        assert_eq!(pa.events.len(), 1);
    }
}
