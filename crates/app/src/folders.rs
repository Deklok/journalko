//! Where the app reads and writes: the data folder, the game's log folder and the Riot Client's
//! config folder. The three `JOURNALKO_*` variables point all of them at test folders. Setting
//! only some of them would be a half-isolated run that touches real folders, so it is refused.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

use journal_store::paths::DataDir;

use crate::runtime::Places;

pub const DATA_FOLDER: &str = "JournalKO";

#[derive(Debug, PartialEq, Eq)]
pub enum FoldersError {
    /// One or two, but not all three, of the test-folder variables are set.
    PartlySet,
    NoLocalAppData,
}

/// Also the text of the tray's problem status.
impl fmt::Display for FoldersError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FoldersError::PartlySet => f.write_str("test folders are only partly set"),
            FoldersError::NoLocalAppData => f.write_str("LOCALAPPDATA is not set"),
        }
    }
}

/// The data folder variable; also where a refused run writes its log, when it is set.
pub const DATA_VAR: &str = "JOURNALKO_DATA_DIR";
const VARS: [&str; 3] = [DATA_VAR, "JOURNALKO_LOG_DIR", "JOURNALKO_RIOT_DIR"];

/// The data, log and Riot folder variables, in that order.
fn vars_from_env() -> [Option<OsString>; 3] {
    VARS.map(std::env::var_os)
}

/// The places and the Riot Client's config folder, from the environment.
pub fn places_from_env() -> Result<(Places, PathBuf), FoldersError> {
    places_from(vars_from_env(), std::env::var_os("LOCALAPPDATA"))
}

/// Whether any test-folder variable is set: a test run, or a half-isolated one. Either way the app
/// must not start with Windows from it.
pub fn overridden_from_env() -> bool {
    overridden(&vars_from_env())
}

pub fn overridden(vars: &[Option<OsString>; 3]) -> bool {
    vars.iter().any(Option::is_some)
}

/// `vars` are the data, log and Riot folder overrides, in that order. None set: the real folders
/// under `local_app_data`. All set: those. Anything in between is an error.
pub fn places_from(
    vars: [Option<OsString>; 3],
    local_app_data: Option<OsString>,
) -> Result<(Places, PathBuf), FoldersError> {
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
        let (places, riot) = places_from([None, None, None], os(r"C:\Local")).unwrap();
        assert_eq!(places.data.journal_db(), PathBuf::from(r"C:\Local").join("JournalKO").join("journal.db"));
        assert_eq!(places.log_dir, PathBuf::from(r"C:\Local").join("Lion").join("Saved").join("Logs"));
        assert_eq!(riot, PathBuf::from(r"C:\Local").join("Riot Games").join("Riot Client").join("Config"));
        assert_eq!(places.replay_file, places.log_dir.join("..").join("Replays").join("lastgame.lurf"));
        assert_eq!(places_from([None, None, None], None).unwrap_err(), FoldersError::NoLocalAppData);
    }

    #[test]
    fn all_set_means_those_folders_whatever_local_app_data_says() {
        let (places, riot) = places_from([os(r"T\data"), os(r"T\logs"), os(r"T\riot")], os(r"C:\Local")).unwrap();
        assert_eq!(places.data.journal_db(), PathBuf::from(r"T\data").join("journal.db"));
        assert_eq!(places.log_dir, PathBuf::from(r"T\logs"));
        assert_eq!(riot, PathBuf::from(r"T\riot"));
    }

    #[test]
    fn some_set_is_refused_in_every_combination() {
        for mask in 1..7u8 {
            let pick = |bit: u8| if mask & bit != 0 { os("T") } else { None };
            let err = places_from([pick(1), pick(2), pick(4)], os(r"C:\Local")).unwrap_err();
            assert_eq!(err, FoldersError::PartlySet, "mask {mask}");
        }
        assert_eq!(FoldersError::PartlySet.to_string(), "test folders are only partly set");
    }

    #[test]
    fn the_real_data_folder_is_journalko() {
        let (places, _) = places_from([None, None, None], os(r"C:\Local")).unwrap();
        assert_eq!(places.data.journal_db(), PathBuf::from(r"C:\Local").join("JournalKO").join("journal.db"));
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
