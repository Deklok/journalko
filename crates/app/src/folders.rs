//! Where the app reads and writes: the data folder, the game's log folder and the Riot Client's
//! config folder. The three `JOURNALKO_*` variables point all of them at test folders. Setting
//! only some of them would be a half-isolated run that touches real folders, so it is refused.
//! The variables of the app's old name (`JOURNAL2XKO_*`) are refused too: a shell or script that
//! still sets them expects an isolated run, and must not fall through to the real folders.

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use journal_store::paths::DataDir;

use crate::runtime::Places;

/// The data folder's name under `%LOCALAPPDATA%`.
pub const DATA_FOLDER: &str = "JournalKO";
/// Its name before the rename.
pub const OLD_DATA_FOLDER: &str = "2xko-journal";

/// What `move_old_data` found and did.
#[derive(Debug, PartialEq, Eq)]
pub enum DataMove {
    /// No old folder: a new install, or moved already.
    Nothing,
    /// The old folder now has the new name.
    Moved,
    /// Both exist. Neither is touched; the new one is used.
    BothExist,
}

/// On a real run, before anything reads or writes the data folder: the folder of the old name
/// takes the new one, in one rename. Never a copy, a merge or a delete, and nothing is created when
/// the rename fails (the old app still running holds its files open).
pub fn move_old_data(local_app_data: &Path) -> io::Result<DataMove> {
    let old = local_app_data.join(OLD_DATA_FOLDER);
    let new = local_app_data.join(DATA_FOLDER);
    if !old.try_exists()? {
        return Ok(DataMove::Nothing);
    }
    if new.try_exists()? {
        return Ok(DataMove::BothExist);
    }
    fs::rename(&old, &new)?;
    Ok(DataMove::Moved)
}

#[derive(Debug, PartialEq, Eq)]
pub enum FoldersError {
    /// One or two, but not all three, of the test-folder variables are set.
    PartlySet,
    /// A variable of the old name (`JOURNAL2XKO_*`) is set.
    OldVariables,
    /// The data folder of the old name is still there and could not take the new name.
    OldDataNotMoved,
    NoLocalAppData,
}

/// Also the text of the tray's problem status.
impl fmt::Display for FoldersError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FoldersError::PartlySet => f.write_str("test folders are only partly set"),
            FoldersError::OldVariables => f.write_str("old test-folder variables are set"),
            FoldersError::OldDataNotMoved => f.write_str("the old data folder could not be moved"),
            FoldersError::NoLocalAppData => f.write_str("LOCALAPPDATA is not set"),
        }
    }
}

/// The data folder variable; also where a refused run writes its log, when it is set.
pub const DATA_VAR: &str = "JOURNALKO_DATA_DIR";
const VARS: [&str; 3] = [DATA_VAR, "JOURNALKO_LOG_DIR", "JOURNALKO_RIOT_DIR"];
const OLD_VARS: [&str; 3] = ["JOURNAL2XKO_DATA_DIR", "JOURNAL2XKO_LOG_DIR", "JOURNAL2XKO_RIOT_DIR"];

/// The data, log and Riot folder variables, in that order.
fn vars_from_env() -> [Option<OsString>; 3] {
    VARS.map(std::env::var_os)
}

/// Whether any variable of the old name is set.
fn old_vars_set() -> bool {
    OLD_VARS.iter().any(|name| std::env::var_os(name).is_some())
}

/// The places and the Riot Client's config folder, from the environment.
pub fn places_from_env() -> Result<(Places, PathBuf), FoldersError> {
    places_from(vars_from_env(), old_vars_set(), std::env::var_os("LOCALAPPDATA"))
}

/// On a real run (`overridden` false), moves the old data folder under `local_app_data`; on a test
/// run, `None` and nothing is looked at. Also `None` without `LOCALAPPDATA` (the places are refused
/// then anyway).
pub fn settle_data(overridden: bool, local_app_data: Option<OsString>) -> Option<io::Result<DataMove>> {
    if overridden {
        return None;
    }
    Some(move_old_data(Path::new(&local_app_data?)))
}

/// Whether any test-folder variable is set, of the new name or the old: a test run, or a
/// half-isolated one. Either way the app must not start with Windows from it.
pub fn overridden_from_env() -> bool {
    old_vars_set() || overridden(&vars_from_env())
}

pub fn overridden(vars: &[Option<OsString>; 3]) -> bool {
    vars.iter().any(Option::is_some)
}

/// `vars` are the data, log and Riot folder overrides, in that order. None set: the real folders
/// under `local_app_data`. All set: those. Anything in between is an error, and so is any variable
/// of the old name (`old_vars_set`), whatever else is set.
pub fn places_from(
    vars: [Option<OsString>; 3],
    old_vars_set: bool,
    local_app_data: Option<OsString>,
) -> Result<(Places, PathBuf), FoldersError> {
    if old_vars_set {
        return Err(FoldersError::OldVariables);
    }
    let (data, log_dir, riot_dir) = match vars {
        [Some(data), Some(log), Some(riot)] => (PathBuf::from(data), PathBuf::from(log), PathBuf::from(riot)),
        [None, None, None] => {
            let base = PathBuf::from(local_app_data.ok_or(FoldersError::NoLocalAppData)?);
            (
                base.join(DATA_FOLDER),
                base.join("Lion").join("Saved").join("Logs"),
                base.join("Riot Games").join("Riot Client").join("Config"),
            )
        }
        _ => return Err(FoldersError::PartlySet),
    };
    // `..\Replays\lastgame.lurf` next to the log folder.
    let replay_file = log_dir.join("..").join("Replays").join("lastgame.lurf");
    Ok((Places { data: DataDir::at(data), log_dir, replay_file }, riot_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> Option<OsString> {
        Some(OsString::from(s))
    }

    #[test]
    fn none_set_means_the_real_folders() {
        let (places, riot) = places_from([None, None, None], false, os(r"C:\Local")).unwrap();
        assert_eq!(places.data.journal_db(), PathBuf::from(r"C:\Local").join("JournalKO").join("journal.db"));
        assert_eq!(places.log_dir, PathBuf::from(r"C:\Local").join("Lion").join("Saved").join("Logs"));
        assert_eq!(riot, PathBuf::from(r"C:\Local").join("Riot Games").join("Riot Client").join("Config"));
        assert_eq!(places.replay_file, places.log_dir.join("..").join("Replays").join("lastgame.lurf"));
        assert_eq!(places_from([None, None, None], false, None).unwrap_err(), FoldersError::NoLocalAppData);
    }

    #[test]
    fn all_set_means_those_folders_whatever_local_app_data_says() {
        let (places, riot) = places_from([os(r"T\data"), os(r"T\logs"), os(r"T\riot")], false, os(r"C:\Local")).unwrap();
        assert_eq!(places.data.journal_db(), PathBuf::from(r"T\data").join("journal.db"));
        assert_eq!(places.log_dir, PathBuf::from(r"T\logs"));
        assert_eq!(riot, PathBuf::from(r"T\riot"));
    }

    #[test]
    fn some_set_is_refused_in_every_combination() {
        for mask in 1..7u8 {
            let pick = |bit: u8| if mask & bit != 0 { os("T") } else { None };
            let err = places_from([pick(1), pick(2), pick(4)], false, os(r"C:\Local")).unwrap_err();
            assert_eq!(err, FoldersError::PartlySet, "mask {mask}");
        }
        assert_eq!(FoldersError::PartlySet.to_string(), "test folders are only partly set");
    }

    #[test]
    fn the_real_data_folder_is_journalko() {
        let (places, _) = places_from([None, None, None], false, os(r"C:\Local")).unwrap();
        assert_eq!(places.data.journal_db(), PathBuf::from(r"C:\Local").join("JournalKO").join("journal.db"));
    }

    #[test]
    fn an_old_variable_is_refused_whatever_else_is_set() {
        assert_eq!(places_from([None, None, None], true, os(r"C:\Local")).unwrap_err(), FoldersError::OldVariables);
        assert_eq!(places_from([os("T"), os("T"), os("T")], true, os(r"C:\Local")).unwrap_err(), FoldersError::OldVariables);
        assert_eq!(FoldersError::OldVariables.to_string(), "old test-folder variables are set");
    }

    /// `base/<folder>/<rel>` with `text` in it, creating the folders on the way.
    fn put(base: &std::path::Path, folder: &str, rel: &str, text: &str) {
        let path = base.join(folder).join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(base: &std::path::Path, folder: &str, rel: &str) -> String {
        std::fs::read_to_string(base.join(folder).join(rel)).unwrap()
    }

    #[test]
    fn old_folder_alone_is_moved() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        put(base, "2xko-journal", "raw/x", "kept");
        put(base, "2xko-journal", "state.db", "state");
        assert_eq!(move_old_data(base).unwrap(), DataMove::Moved);
        assert_eq!(read(base, "JournalKO", "raw/x"), "kept");
        assert_eq!(read(base, "JournalKO", "state.db"), "state");
        assert!(!base.join("2xko-journal").exists());
        // The next start finds nothing left to move.
        assert_eq!(move_old_data(base).unwrap(), DataMove::Nothing);
    }

    #[test]
    fn nothing_to_move() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        assert_eq!(move_old_data(base).unwrap(), DataMove::Nothing);
        assert!(!base.join("JournalKO").exists(), "no folder is created when there is nothing to move");
        put(base, "JournalKO", "state.db", "new");
        assert_eq!(move_old_data(base).unwrap(), DataMove::Nothing);
        assert_eq!(read(base, "JournalKO", "state.db"), "new");
    }

    #[test]
    fn both_folders_are_left_as_they_are() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        put(base, "2xko-journal", "raw/x", "old x");
        put(base, "2xko-journal", "state.db", "old state");
        put(base, "JournalKO", "raw/y", "new y");
        put(base, "JournalKO", "state.db", "new state");
        assert_eq!(move_old_data(base).unwrap(), DataMove::BothExist);
        assert_eq!(read(base, "2xko-journal", "raw/x"), "old x");
        assert_eq!(read(base, "2xko-journal", "state.db"), "old state");
        assert_eq!(read(base, "JournalKO", "raw/y"), "new y");
        assert_eq!(read(base, "JournalKO", "state.db"), "new state");
        assert!(!base.join("JournalKO").join("raw").join("x").exists(), "never merged");
        assert!(!base.join("2xko-journal").join("raw").join("y").exists(), "never merged");
    }

    /// As the old app holds its databases: SQLite on Windows shares read and write, not delete.
    #[cfg(windows)]
    #[test]
    fn a_failed_move_creates_no_new_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        put(base, "2xko-journal", "state.db", "held");
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(base.join("2xko-journal").join("state.db"))
            .unwrap();
        assert!(move_old_data(base).is_err());
        assert!(!base.join("JournalKO").exists());
        assert_eq!(read(base, "2xko-journal", "state.db"), "held");
        drop(held);
        assert_eq!(move_old_data(base).unwrap(), DataMove::Moved, "the next start moves it");
    }

    #[test]
    fn a_test_run_never_moves_the_real_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        put(base, "2xko-journal", "state.db", "real");
        assert!(settle_data(true, Some(base.as_os_str().to_owned())).is_none());
        assert_eq!(read(base, "2xko-journal", "state.db"), "real");
        assert!(!base.join("JournalKO").exists());
        assert!(settle_data(false, None).is_none());
        assert_eq!(settle_data(false, Some(base.as_os_str().to_owned())).unwrap().unwrap(), DataMove::Moved);
        assert_eq!(FoldersError::OldDataNotMoved.to_string(), "the old data folder could not be moved");
    }

    #[test]
    fn any_variable_set_counts_as_overridden() {
        assert!(!overridden(&[None, None, None]));
        for mask in 1..8u8 {
            let pick = |bit: u8| if mask & bit != 0 { os("T") } else { None };
            assert!(overridden(&[pick(1), pick(2), pick(4)]), "mask {mask}");
        }
    }
}
