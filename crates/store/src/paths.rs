use std::io;
use std::path::PathBuf;

use journal_core::ids::GameId;

#[derive(Debug, Clone)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    pub fn at(root: impl Into<PathBuf>) -> DataDir {
        DataDir { root: root.into() }
    }

    pub fn create(&self) -> io::Result<()> {
        std::fs::create_dir_all(self.logs())?;
        std::fs::create_dir_all(self.summaries_dir())?;
        std::fs::create_dir_all(self.names_dir())?;
        std::fs::create_dir_all(self.diagnostics())
    }

    pub fn logs(&self) -> PathBuf {
        self.root.join("raw").join("logs")
    }

    pub fn summary(&self, game: &GameId) -> PathBuf {
        self.summaries_dir().join(format!("{}.summary", game.0))
    }

    pub fn names(&self, game: &GameId) -> PathBuf {
        self.names_dir().join(format!("{}.json", game.0))
    }

    pub fn names_dir(&self) -> PathBuf {
        self.root.join("raw").join("names")
    }

    pub fn summaries_dir(&self) -> PathBuf {
        self.root.join("raw").join("summaries")
    }

    /// What came from the linked web account (`past`). Made by the first download.
    pub fn past(&self) -> PathBuf {
        self.root.join("raw").join("past")
    }

    pub fn journal_db(&self) -> PathBuf {
        self.root.join("journal.db")
    }

    pub fn state_db(&self) -> PathBuf {
        self.root.join("state.db")
    }

    pub fn diagnostics(&self) -> PathBuf {
        self.root.join("diagnostics")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_makes_the_folders_and_paths_line_up() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = DataDir::at(tmp.path());
        dir.create().unwrap();
        let game = GameId("0a1b2c3d-0000-4000-8000-000000000001".into());
        assert!(dir.logs().is_dir());
        assert!(dir.summaries_dir().is_dir());
        assert!(dir.diagnostics().is_dir());
        assert!(dir.names(&game).parent().unwrap().is_dir());
        assert_eq!(dir.summary(&game), dir.summaries_dir().join("0a1b2c3d-0000-4000-8000-000000000001.summary"));
        assert_eq!(dir.journal_db(), tmp.path().join("journal.db"));
        assert_eq!(dir.state_db(), tmp.path().join("state.db"));
    }
}
