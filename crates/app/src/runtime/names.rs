//! Player names: a replay file is read a few seconds after a game ends.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use journal_core::ids::{GameId, LogTime};
use journal_sources::names::{extract_names, names_json, REPLAY_READ_LIMIT};
use journal_store::paths::DataDir;
use journal_store::pipeline::apply_names;
use journal_store::rawfiles::write_if_absent;
use journal_store::Result;

use super::{journal_of, Event, Runtime, NAMES_DELAY_MS, NAMES_MAX_AGE_MS};

/// Games whose names are waiting for their replay file, with the time to look.
#[derive(Default)]
pub(super) struct Captures {
    pending: Vec<(GameId, LogTime)>,
}

impl Captures {
    /// A game ended at `ended_at`. Remember it unless it is old or already has its names.
    pub(super) fn game_ended(&mut self, data: &DataDir, game: &GameId, ended_at: LogTime, now: LogTime) {
        let known = self.pending.iter().any(|(g, _)| g == game);
        if now.0 - ended_at.0 < NAMES_MAX_AGE_MS && !known && !data.names(game).exists() {
            self.pending.push((game.clone(), LogTime(now.0.max(ended_at.0 + NAMES_DELAY_MS))));
        }
    }

    /// Games that turned out not to be part of a set: their names are never read.
    pub(super) fn forget(&mut self, games: &[GameId]) {
        self.pending.retain(|(g, _)| !games.contains(g));
    }

    pub(super) fn due_times(&self) -> impl Iterator<Item = LogTime> + '_ {
        self.pending.iter().map(|(_, due)| *due)
    }

    /// Takes the games whose time has come; they are forgotten either way.
    fn take_due(&mut self, now: LogTime) -> Vec<GameId> {
        let due = self.pending.iter().filter(|(_, at)| at.0 <= now.0).map(|(g, _)| g.clone()).collect();
        self.pending.retain(|(_, at)| at.0 > now.0);
        due
    }
}

/// At most `REPLAY_READ_LIMIT` bytes. A missing or unreadable file is just "nothing to read".
fn read_replay(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path).ok()?.take(REPLAY_READ_LIMIT).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Names files older than this are not read again at start.
const REAPPLY_WITHIN: std::time::Duration = std::time::Duration::from_secs(48 * 3600);

impl Runtime {
    /// A names file can be stored and the journal write after it fail, and nothing retries that
    /// game (it already has its file). So at start every recent names file is applied again; it
    /// changes nothing when the journal already has it. Anything unreadable is skipped.
    pub(super) fn reapply_recent_names(&mut self) {
        let Ok(entries) = std::fs::read_dir(self.places.data.names_dir()) else { return };
        let now = std::time::SystemTime::now();
        for entry in entries.flatten() {
            let recent = entry
                .metadata()
                .and_then(|m| m.modified())
                .map_or(true, |at| now.duration_since(at).map_or(true, |age| age <= REAPPLY_WITHIN));
            let file = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = file.strip_suffix(".json") else { continue };
            if !recent {
                continue;
            }
            if let Ok(journal) = journal_of(&mut self.journal) {
                let _ = apply_names(journal, &self.places.data, &GameId(id.to_string()));
            }
        }
    }


    pub(super) fn capture_names(&mut self, now: LogTime) -> Result<()> {
        for game in self.names.take_due(now) {
            let Some(replay) = read_replay(&self.places.replay_file) else { continue };
            if let Some(names) = extract_names(&replay, &game) {
                write_if_absent(&self.places.data.names(&game), &names_json(&names))?;
                self.mark_changed();
                apply_names(journal_of(&mut self.journal)?, &self.places.data, &game)?;
                self.events.push(Event::NamesCaptured { names: names.len(), game });
            }
        }
        Ok(())
    }
}
