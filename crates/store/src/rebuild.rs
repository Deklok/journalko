//! Rebuilds `journal.db` from the run logs and the raw summaries, through the same code the live app uses.

use std::collections::HashSet;

use journal_core::ids::{GameId, LogTime};
use journal_core::machine::tracker::StoryKind;
use journal_core::roster::Roster;

use crate::journal::{AnomalyClass, Journal};
use crate::{merges, past};
use crate::paths::DataDir;
use crate::pipeline::{apply_names, apply_summary, settle_jobs, Pipeline};
use crate::runlog::{run_files, Record, RunReader};
use crate::state::StateDb;
use crate::Result;

/// Replaces `journal.db` with a freshly derived one. The old file must not be open anywhere.
pub fn rebuild(data: &DataDir, state: &StateDb) -> Result<Journal> {
    let identities = state.identities()?;
    let roster = Roster::bundled();
    let mut journal = Journal::create_unmarked(&data.journal_db())?;
    // The games of the sets that turned out to be training.
    let mut dropped = HashSet::new();
    journal.batch(|j| {
        for path in run_files(&data.logs())? {
            let run = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
                .trim_end_matches(".gz")
                .trim_end_matches(".log")
                .to_string();
            let mut reader = match RunReader::open(&path) {
                Ok(reader) => reader,
                Err(e) => {
                    j.add_anomaly(&run, 0, 0, LogTime(0), AnomalyClass::Store, "runlog", "open", &e.to_string())?;
                    continue;
                }
            };
            let mut pipeline = Pipeline::new(&run, reader.header());
            // The iterator borrows the reader, so take the header's time first.
            let opened_at = reader.header().opened_at;
            for record in reader.by_ref() {
                let stories = match record {
                    Record::Line { end, text } => pipeline.line(j, end, &text)?,
                    Record::Closed { at, .. } => pipeline.closed(j, at)?,
                };
                for story in stories {
                    if let StoryKind::SetDropped { games, .. } = story.kind {
                        dropped.extend(games.into_iter().map(|game| game.0));
                    }
                }
            }
            if reader.damaged() {
                j.add_anomaly(&run, 0, 0, opened_at, AnomalyClass::Store, "runlog", "damaged", "run file is damaged")?;
            }
        }

        let mut summaries = Vec::new();
        if let Ok(entries) = std::fs::read_dir(data.summaries_dir()) {
            for entry in entries {
                let name = entry?.file_name().to_string_lossy().into_owned();
                if let Some(id) = name.strip_suffix(".summary") {
                    summaries.push(GameId(id.to_string()));
                }
            }
        }
        summaries.sort();
        for game in &summaries {
            apply_summary(j, data, game, &identities, &roster)?;
        }

        let mut named = Vec::new();
        if let Ok(entries) = std::fs::read_dir(data.names_dir()) {
            for entry in entries {
                let name = entry?.file_name().to_string_lossy().into_owned();
                if let Some(id) = name.strip_suffix(".json") {
                    named.push(GameId(id.to_string()));
                }
            }
        }
        named.sort();
        for game in &named {
            apply_names(j, data, game)?;
        }

        settle_jobs(j, data, &state.all_jobs()?, &identities, &roster)?;
        if let Some(past) = past::of_link(data, state)?.and_then(|found| found.past) {
            past::put_in(j, data, &past, std::mem::take(&mut dropped), state, &roster)?;
        }
        // The player's merges and splits, past games included: a rebuild cut short never shows a merge undone.
        merges::bring(j, &merges::all(state.db())?)?;
        // Only a finished rebuild is marked complete, in the same transaction as its data.
        j.mark_complete()
    })?;
    Ok(journal)
}
