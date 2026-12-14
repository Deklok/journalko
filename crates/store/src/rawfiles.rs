use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Writes `bytes` to `path` through `path.tmp` (flush, sync, rename) unless `path` exists.
/// Returns false when the file was already there; it is then left untouched.
pub fn write_if_absent(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    replace(path, bytes)?;
    Ok(true)
}

/// Puts `bytes` in place of what `path` holds: after a crash it has the old bytes or the new ones, whole.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = tmp_path(path);
    {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_data()?;
    }
    fs::rename(&tmp, path)
}

pub fn clean_tmp(dir: &Path) -> io::Result<u32> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let mut removed = 0;
    for entry in entries {
        let path = entry?.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "tmp") {
            fs::remove_file(&path)?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_if_absent_never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("a.summary");
        assert!(write_if_absent(&path, b"first").unwrap());
        assert!(!write_if_absent(&path, b"second").unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"first");
        assert!(!tmp_path(&path).exists());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[test]
    fn clean_tmp_removes_only_tmp_files() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("a.summary.tmp"), b"x").unwrap();
        fs::write(tmp.path().join("b.tmp"), b"x").unwrap();
        fs::write(tmp.path().join("keep.summary"), b"x").unwrap();
        assert_eq!(clean_tmp(tmp.path()).unwrap(), 2);
        assert!(tmp.path().join("keep.summary").exists());
        assert_eq!(clean_tmp(&tmp.path().join("missing")).unwrap(), 0);
    }
}
