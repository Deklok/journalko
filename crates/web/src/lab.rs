//! Training games, as the player's PCs send them. `web_lab` is the truth; the journal's own lab tables are filled from it,
//! so every view reads them as it reads the app's.

use journal_store::db::{OptionalExtension, Value as Param};
use journal_store::feed;
use journal_store::journal::LabRow;
use journal_store::Result;
use serde::Deserialize;
use serde_json::Value;

use crate::host::Host;
use crate::player::{text, Player};

/// The most training games of one player.
const MOST: i64 = 20_000;
/// The longest id, and the longest key of a champion or a fuse.
const ID: usize = 64;
const KEY: usize = 40;
pub(crate) const DAY_MS: i64 = 24 * 3_600_000;

/// Whether a PC can have seen this. Its clock may be ahead.
fn makes_sense(row: &LabRow, now: i64) -> bool {
    let id = |id: &str| !id.is_empty() && id.chars().count() <= ID;
    let key = |key: &Option<String>| key.as_ref().is_none_or(|key| key.chars().count() <= KEY);
    id(&row.id)
        && id(&row.series)
        && [&row.point, &row.assist, &row.fuse].into_iter().all(key)
        && row.start_ms > 0
        && (row.start_ms..=now + DAY_MS).contains(&row.end_ms)
        && (0..=row.end_ms - row.start_ms).contains(&row.active_ms)
}

impl<H: Host> Player<H> {
    /// Keeps `games` and lets go of `gone`. False without a journal: nothing is kept, and none is made.
    pub(crate) fn keep_lab(&self, games: &[Value], gone: &[String]) -> Result<bool> {
        if !self.alive()? {
            return Ok(false);
        }
        let (now, mut skipped) = (self.host.now_ms(), 0);
        self.in_batch(|| {
            let (mut put, mut out) = (Vec::new(), Vec::new());
            for id in gone {
                if self.run("DELETE FROM web_lab WHERE game_id = ?1", vec![text(id)])? > 0 {
                    out.push(id.clone());
                }
            }
            let mut held: i64 = self.db.query_row("SELECT count(*) FROM web_lab", [], |r| r.get(0))?;
            for game in games {
                let Some(row) = LabRow::deserialize(game).ok().filter(|row| makes_sense(row, now)) else {
                    skipped += 1;
                    continue;
                };
                match self.lab_rows("WHERE game_id = ?1", vec![text(&row.id)])?.pop() {
                    Some(before) if before == row => continue,
                    Some(_) => {}
                    None if held >= MOST => {
                        skipped += 1;
                        continue;
                    }
                    None => held += 1,
                }
                self.put_lab_row(&row)?;
                put.push(row);
            }
            if put.is_empty() && out.is_empty() {
                return Ok(());
            }
            // While the journal is made again, the end of that fills it.
            if !self.rebuilding()? {
                if let Some(mut journal) = self.journal() {
                    feed::put_lab(&mut journal, &put, &out)?;
                }
            }
            self.changed()
        })?;
        if skipped > 0 {
            self.host.log(&format!("lab: {skipped} of {} games not kept", games.len()));
        }
        Ok(true)
    }

    pub(crate) fn put_lab_row(&self, row: &LabRow) -> Result<()> {
        let sql = format!("INSERT OR REPLACE INTO web_lab({}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)", LabRow::COLUMNS);
        let key = |key: &Option<String>| key.as_deref().map_or(Param::Null, text);
        let number = Param::Integer;
        let (start, end, active) = (number(row.start_ms), number(row.end_ms), number(row.active_ms));
        self.run(&sql, vec![text(&row.id), text(&row.series), start, end, active, key(&row.point), key(&row.assist), key(&row.fuse)])
            .map(drop)
    }

    /// What `web_lab` holds where `which`.
    pub(crate) fn lab_rows(&self, which: &str, params: Vec<Param>) -> Result<Vec<LabRow>> {
        self.db.rows(&format!("SELECT {} FROM web_lab {which}", LabRow::COLUMNS), params, LabRow::read)
    }

    /// Asked of `web_lab`, so it holds while the journal is made again.
    pub(crate) fn has_lab(&self) -> Result<bool> {
        Ok(self.db.query_row("SELECT 1 FROM web_lab LIMIT 1", [], |_| Ok(())).optional()?.is_some())
    }
}
