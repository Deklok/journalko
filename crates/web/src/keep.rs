//! Making a player's journal again, and letting it go.

use journal_core::api::{exact_id, read_match};
use journal_core::ids::LogTime;
use journal_store::db::Value as Param;
use journal_store::feed::{self, Fed};
use journal_store::marks::Marks;
use journal_store::Result;

use crate::host::Host;
use crate::index;
use crate::pace::GateAsk;
use crate::pc;
use crate::player::{text, Player};
use crate::work::Work;

/// Matches put back in one alarm.
const STEP: usize = 200;

impl<H: Host> Player<H> {
    // --- rebuilding -------------------------------------------------------------------------------------

    /// Whether the journal is to be made again now. One that only lacks older games can wait for the
    /// import to bring the rest.
    pub(crate) fn rebuild_due(&self) -> Result<bool> {
        if self.rebuilding()? {
            return Ok(true);
        }
        let wanted = self.meta("rebuild")?.is_some();
        Ok(wanted && !self.games_to_come()?)
    }

    /// Empties the journal. The matches it held are to be put back.
    pub(crate) fn begin_rebuild(&self) -> Result<()> {
        self.in_batch(|| {
            self.set("rebuild", "running")?;
            let tables = "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'web\\_%' ESCAPE '\\' \
                          AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND name NOT LIKE '\\_cf\\_%' ESCAPE '\\'";
            let tables: Vec<String> = self.db.rows(tables, [], |r| r.get(0))?;
            for table in tables {
                self.db.run_script(&format!("DROP TABLE \"{table}\""))?;
            }
            self.begin_journal(&self.own_id()?)?;
            self.run("UPDATE web_matches SET state = 'stored' WHERE state = 'fed'", Vec::new())?;
            let again = "UPDATE web_matches SET state = 'listed', tries = 0, retry_at = 0 WHERE state = 'unreadable'";
            self.run(again, Vec::new())?;
            self.changed()
        })
    }

    /// Puts the next matches back, oldest first.
    pub(crate) async fn rebuild_step(&self) -> Work<()> {
        let (life, began) = (self.life.get(), self.host.now_ms());
        if self.meta("rebuild")?.as_deref() != Some("running") {
            self.begin_rebuild()?;
        }
        let next = format!("SELECT match_id FROM web_matches WHERE state = 'stored' ORDER BY started_ms, match_id LIMIT {STEP}");
        let ids: Vec<String> = self.db.rows(&next, [], |r| r.get(0))?;
        let kept = self.kept_matches(&ids).await?;
        self.still(life)?;
        let (own, now) = (exact_id(&self.own_id()?), self.host.now_ms());
        let mut matches = Vec::new();
        for (id, json) in ids.iter().zip(kept) {
            match json.map(|json| read_match(&json, &own, &self.roster)) {
                Some(Ok(m)) => matches.push(m),
                Some(Err(e)) => self.unreadable(id, &e.to_string(), now)?,
                // It is fetched again.
                None => self.set_state(id, "listed")?,
            }
        }
        let told = self.told_of(&matches).await?;
        let joins: Vec<Option<bool>> = told.iter().map(|told| told.joins).collect();
        self.in_batch(|| {
            if let (Some(mut journal), Some(newest)) = (self.journal(), told.last()) {
                if feed::append(&mut journal, self.last_of("fed")?.as_ref(), &matches, &joins)? == Fed::Stale {
                    return Err(journal_store::StoreError::Other("a rebuild out of order".into()));
                }
                self.told_end(newest.end)?;
            }
            for m in &matches {
                self.put_match(m, "fed")?;
            }
            if ids.len() < STEP { self.end_rebuild() } else { Ok(()) }
        })?;
        // A Worker's clock moves only while it waits: this is how long the reads took.
        self.host.log(&format!("recount: {} games in {} ms", ids.len(), self.host.now_ms() - began));
        Ok(())
    }

    fn end_rebuild(&self) -> Result<()> {
        let named = "SELECT player, name, at FROM web_names WHERE name IS NOT NULL";
        let names: Vec<(String, String, i64)> = self.db.rows(named, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        if let Some(mut journal) = self.journal() {
            for (player, name, at) in names {
                journal.put_name(&player, &name, LogTime(at))?;
            }
            feed::put_lab(&mut journal, &self.lab_rows("", Vec::new())?, &[])?;
        }
        self.unset("rebuild")?;
        Marks(self).put_back()
    }

    // --- leaving ----------------------------------------------------------------------------------------

    /// Deletes everything of the player's. Run again after it stopped anywhere, it ends the same.
    pub(crate) async fn leave(&self, player: &str) -> Result<()> {
        self.life.set(self.life.get() + 1);
        if self.alive()? {
            self.set("leaving", 1)?;
        }
        let this = || vec![text(player)];
        self.host.index("UPDATE players SET leaving = 1 WHERE player = ?1", this()).await?;
        index::unshare(&self.host, player).await?;
        self.host.gate(GateAsk::Leave { player: player.to_string() }).await?;
        // While the matches still say who played in them.
        index::take_back(&self.host, player).await?;
        pc::tell(&self.host, index::others(&self.host, player, None).await?, None).await;
        index::forget_pcs(&self.host, player).await?;
        index::let_go_of_all(&self.host, player).await?;
        self.wipe_journal().await?;
        index::uncarry(&self.host, player).await?;
        // Last: while it is there, whoever finds it starts over.
        self.host.index("DELETE FROM players WHERE player = ?1 AND leaving = 1", this()).await.map(drop)
    }

    /// Deletes everything this journal stores. Whatever began since its life last moved on read what was still there.
    pub(crate) async fn wipe_journal(&self) -> Result<()> {
        self.host.wipe().await?;
        self.life.set(self.life.get() + 1);
        Ok(())
    }

    /// Takes a player who asked to be forgotten out of this journal; their matches now name them `alias`.
    pub(crate) async fn scrub(&self, player: &str, alias: &str) -> Result<()> {
        if !self.alive()? {
            return Ok(());
        }
        self.life.set(self.life.get() + 1);
        self.in_batch(|| {
            self.run("DELETE FROM web_names WHERE player = ?1", vec![text(player)])?;
            // It can name them. The look begins again.
            self.unset("startgg_page")?;
            let quoted = |id: &str| Param::Text(format!("\"{id}\""));
            let renamed = "UPDATE web_matches SET set_game = replace(set_game, ?1, ?2)";
            self.run(renamed, vec![quoted(player), quoted(alias)])?;
            self.count_up("edition")?;
            self.begin_rebuild()
        })?;
        self.host.wake(self.host.now_ms()).await
    }
}
