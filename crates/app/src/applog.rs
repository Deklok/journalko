//! The app's own log: `diagnostics/app.log`. Ids, counts and states only; never line text, names,
//! player ids or URLs. A failed write is ignored: logging must never take the app down.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 1 << 20;

static EXIT_LOGGED: AtomicBool = AtomicBool::new(false);
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Logs into `dir/app.log` from now on. Before this, every call is a no-op.
pub fn init(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    if let Ok(mut slot) = DIR.lock() {
        *slot = Some(dir.to_path_buf());
    }
}

pub fn info(msg: &str) {
    log("INFO", msg);
}

/// Writes the `exit` line, once per process however many exit paths reach it.
pub fn exit() {
    if first_time(&EXIT_LOGGED) {
        info("exit");
    }
}

/// Lets the next `exit()` write its line again: for an exit that was announced and did not happen.
pub fn exit_did_not_happen() {
    EXIT_LOGGED.store(false, Ordering::SeqCst);
}

/// True for the first caller of a flag, false for every later one.
fn first_time(flag: &AtomicBool) -> bool {
    !flag.swap(true, Ordering::SeqCst)
}

pub fn warn(msg: &str) {
    log("WARN", msg);
}

pub fn error(msg: &str) {
    log("ERROR", msg);
}

fn log(level: &str, msg: &str) {
    let Ok(slot) = DIR.lock() else { return };
    let Some(dir) = slot.as_deref() else { return };
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let line = format!("{} {level} {msg}", iso_from_ms(i64::try_from(ms).unwrap_or(i64::MAX)));
    let _ = append(dir, &line);
}

/// Appends one line. A log that has reached 1 MiB is first renamed to `app.log.1`, replacing it.
fn append(dir: &Path, line: &str) -> std::io::Result<()> {
    let path = dir.join("app.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_BYTES) {
        fs::rename(&path, dir.join("app.log.1"))?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{line}")
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn iso_from_ms(ms: i64) -> String {
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let (y, mo, d) = civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exit_line_is_written_once() {
        let flag = AtomicBool::new(false);
        assert!(first_time(&flag));
        assert!(!first_time(&flag));
    }

    #[test]
    fn an_exit_that_did_not_happen_is_logged_when_the_real_one_comes() {
        // The process-wide flag; no other test touches it.
        assert!(first_time(&EXIT_LOGGED));
        assert!(!first_time(&EXIT_LOGGED));
        exit_did_not_happen();
        assert!(first_time(&EXIT_LOGGED));
    }

    #[test]
    fn the_log_rolls_over_at_one_mebibyte() {
        let tmp = tempfile::tempdir().unwrap();
        let line = "x".repeat(1023);
        for _ in 0..1100 {
            append(tmp.path(), &line).unwrap();
        }
        assert!(tmp.path().join("app.log.1").exists());
        assert!(fs::metadata(tmp.path().join("app.log")).unwrap().len() < 100 * 1024);
        // A second rollover replaces the old backup.
        for _ in 0..1100 {
            append(tmp.path(), &line).unwrap();
        }
        assert!(fs::metadata(tmp.path().join("app.log.1")).unwrap().len() >= MAX_BYTES);
    }

    #[test]
    fn timestamps_format() {
        assert_eq!(iso_from_ms(1_794_151_813_321), "2026-11-08T15:30:13.321Z");
        assert_eq!(iso_from_ms(0), "1970-01-01T00:00:00.000Z");
    }
}
