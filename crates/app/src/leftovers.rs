//! Deletes the installers that past updates left in the temp folder: the updater makes one folder for each and never
//! deletes it.

use std::time::Duration;
use std::{fs, io, path::Path, thread};

use crate::applog;

/// The installer starts the new version before it ends, and Windows keeps the file of a running program.
const INSTALLER_ENDS: Duration = Duration::from_secs(60);

/// `app`: the name the updater puts in front of its folders.
pub fn spawn(app: String) {
    let spawned = thread::Builder::new().name("update-leftovers".into()).spawn(move || {
        thread::sleep(INSTALLER_ENDS);
        match clear(&std::env::temp_dir(), &app, env!("CARGO_PKG_VERSION")) {
            Ok(Cleared { deleted: 0, kept: 0 }) => {}
            Ok(Cleared { deleted, kept }) => {
                applog::info(&format!("update: installers of past updates: {deleted} deleted, {kept} kept until the next start"));
            }
            Err(e) => applog::warn(&format!("update: the temp folder cannot be read ({:?})", e.kind())),
        }
    });
    if spawned.is_err() {
        applog::error("the thread that deletes past installers did not start");
    }
}

/// `kept`: folders that could not be deleted, such as one in use.
#[derive(Debug, PartialEq, Eq)]
struct Cleared {
    deleted: usize,
    kept: usize,
}

fn clear(temp: &Path, app: &str, running: &str) -> io::Result<Cleared> {
    let mut cleared = Cleared { deleted: 0, kept: 0 };
    for entry in fs::read_dir(temp)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(installer) = name.to_str().and_then(|name| installer_in(name, app, running)) else { continue };
        // A link to a folder is not one.
        if !entry.file_type()?.is_dir() {
            continue;
        }
        match delete(&entry.path(), &installer) {
            Ok(true) => cleared.deleted += 1,
            Ok(false) => {}
            // Counted, and tried again at the next start.
            Err(_) => cleared.kept += 1,
        }
    }
    Ok(cleared)
}

/// The file the updater put in `folder`, when that is the name of a folder it made for `running` or an older version.
/// A newer one is an update that has not run yet.
fn installer_in(folder: &str, app: &str, running: &str) -> Option<String> {
    let (version, random) = folder.strip_prefix(app)?.strip_prefix('-')?.split_once("-updater-")?;
    let made_by_updater = random.len() == 6 && random.bytes().all(|b| b.is_ascii_alphanumeric());
    (made_by_updater && numbers(version)? <= numbers(running)?).then(|| format!("{app}-{version}-installer.exe"))
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|part| part.parse().ok()).collect();
    parts?.try_into().ok()
}

/// False, and nothing deleted, when `folder` holds anything but `installer`.
fn delete(folder: &Path, installer: &str) -> io::Result<bool> {
    let inside = fs::read_dir(folder)?.map(|entry| entry.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()?;
    if inside.iter().any(|name| name != installer) {
        return Ok(false);
    }
    if !inside.is_empty() {
        fs::remove_file(folder.join(installer))?;
    }
    // Not `remove_dir_all`: this one refuses a folder that got a file meanwhile.
    fs::remove_dir(folder)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::PathBuf;
    use std::process::Command;
    use tempfile::TempDir;

    const RUNNING: &str = "1.10.0";

    fn leftover(temp: &TempDir, folder: &str, file: &str) -> PathBuf {
        let folder = temp.path().join(folder);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(file), "installer").unwrap();
        folder
    }

    fn cleared(temp: &TempDir) -> (usize, usize) {
        let Cleared { deleted, kept } = clear(temp.path(), "JournalKO", RUNNING).unwrap();
        (deleted, kept)
    }

    fn left(temp: &TempDir) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(temp.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn upd_old_the_folders_of_past_updates_and_of_the_running_version_go() {
        let temp = TempDir::new().unwrap();
        leftover(&temp, "JournalKO-0.9.1-updater-jNeKX6", "JournalKO-0.9.1-installer.exe");
        leftover(&temp, "JournalKO-1.9.12-updater-WQ4qDc", "JournalKO-1.9.12-installer.exe");
        leftover(&temp, "JournalKO-1.10.0-updater-1oaCcL", "JournalKO-1.10.0-installer.exe");
        // An installer that did not start leaves an empty one.
        fs::create_dir(temp.path().join("JournalKO-1.0.0-updater-AAYjAS")).unwrap();
        assert_eq!(cleared(&temp), (4, 0));
        assert_eq!(left(&temp), [""; 0]);
        assert_eq!(cleared(&temp), (0, 0));
    }

    #[test]
    fn upd_newer_the_folder_of_an_update_still_to_come_stays() {
        let temp = TempDir::new().unwrap();
        for version in ["1.10.1", "1.11.0", "2.0.0"] {
            leftover(&temp, &format!("JournalKO-{version}-updater-jNeKX6"), &format!("JournalKO-{version}-installer.exe"));
        }
        assert_eq!((cleared(&temp), left(&temp).len()), ((0, 0), 3));
    }

    #[test]
    fn upd_shape_what_the_updater_did_not_make_stays() {
        let temp = TempDir::new().unwrap();
        let installer = "JournalKO-1.0.0-installer.exe";
        for folder in [
            "JournalKO-1.0.0-updater-jNeKX",
            "JournalKO-1.0.0-updater-jNeKX67",
            "JournalKO-1.0.0-updater-jNe.X6",
            "JournalKO-1.0.0-jNeKX6",
            "My JournalKO-1.0.0-updater-jNeKX6",
            "OtherApp-1.0.0-updater-jNeKX6",
        ] {
            leftover(&temp, folder, installer);
        }
        for version in ["1.0", "1.0.0.0", "1.0.0-beta"] {
            leftover(&temp, &format!("JournalKO-{version}-updater-jNeKX6"), &format!("JournalKO-{version}-installer.exe"));
        }
        let extra = leftover(&temp, "JournalKO-1.0.0-updater-extra1", installer);
        fs::write(extra.join("notes.txt"), "mine").unwrap();
        leftover(&temp, "JournalKO-1.0.0-updater-other1", "JournalKO-0.9.9-installer.exe");
        fs::write(temp.path().join("JournalKO-1.0.0-updater-afile1"), "a file").unwrap();
        let before = left(&temp);
        assert_eq!(cleared(&temp), (0, 0));
        assert_eq!(left(&temp), before);
        assert!(extra.join(installer).exists(), "nor is anything taken out of it");
    }

    #[test]
    fn upd_shape_a_link_and_what_it_points_to_stay() {
        let (temp, elsewhere) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let installer = "JournalKO-1.0.0-installer.exe";
        let target = leftover(&elsewhere, "target", installer);
        let link = temp.path().join("JournalKO-1.0.0-updater-jNeKX6");
        let made = Command::new("cmd").args(["/d", "/c", "mklink", "/j"]).arg(&link).arg(&target).output().unwrap();
        assert!(made.status.success() && link.join(installer).exists());
        assert_eq!(cleared(&temp), (0, 0));
        assert!(link.join(installer).exists());
    }

    #[test]
    fn upd_busy_a_folder_in_use_waits_for_the_next_start_and_the_others_go() {
        let temp = TempDir::new().unwrap();
        for version in ["1.0.0", "1.1.0", "1.2.0"] {
            leftover(&temp, &format!("JournalKO-{version}-updater-jNeKX6"), &format!("JournalKO-{version}-installer.exe"));
        }
        // Windows lists by name: one comes before it and one after.
        let busy = temp.path().join("JournalKO-1.1.0-updater-jNeKX6").join("JournalKO-1.1.0-installer.exe");
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(busy).unwrap();
        assert_eq!(cleared(&temp), (2, 1));
        assert_eq!(left(&temp), ["JournalKO-1.1.0-updater-jNeKX6"]);
        drop(held);
        assert_eq!((cleared(&temp), left(&temp).len()), ((1, 0), 0));
    }
}
