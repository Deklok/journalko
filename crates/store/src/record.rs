//! Writing one game's record, and what its set shows because of it.

use journal_core::derive::{score, swaps};
use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::summary::{GameRecord, Lobby};

use crate::journal::{AnomalyClass, Journal};
use crate::Result;

/// Where a set's recorded games are read again from; `None` for one that no longer reads.
pub(crate) type Load<'a> = &'a dyn Fn(&Journal, &GameId) -> Result<Option<GameRecord>>;

/// Runs inside the caller's batch. `self_id`: the own player id the record was read as.
pub(crate) fn record_game(
    journal: &mut Journal,
    game: &GameId,
    series: &SeriesId,
    record: &GameRecord,
    self_id: &str,
    load: Load,
) -> Result<()> {
    journal.mark_recorded(game, record, self_id)?;
    // A record read as another player than the run's account changes whose run it is.
    // Checked first, so the settling runs once per run and not once per game.
    if journal.game_run_account(game)? != self_id.to_ascii_lowercase() {
        journal.settle_accounts()?;
    }
    journal.put_tags(series, record)?;
    refresh_set(journal, series, load)
}

fn lobby_text(lobby: &Lobby) -> String {
    match lobby {
        Lobby::Casual => "casual".to_string(),
        Lobby::Private => "private".to_string(),
        Lobby::Other(text) => format!("other:{text}"),
    }
}

/// `refresh_set` from the records the journal keeps: after games moved between sets (`merges.rs`).
pub(crate) fn refresh_stored(journal: &mut Journal, series: &SeriesId) -> Result<()> {
    refresh_set(journal, series, &|j, id| j.stored_record(id))
}

/// Reads every recorded game of the set again and rewrites the score, the swaps and the lobby.
fn refresh_set(journal: &mut Journal, series: &SeriesId, load: Load) -> Result<()> {
    let mut records = Vec::new();
    for id in journal.recorded_games(series)? {
        // A game that read once reads again; one that no longer does simply drops out of the set.
        records.extend(load(journal, &id)?);
    }
    let (wins, losses) = score(&records);
    let lobby = records.first().map(|r| lobby_text(&r.lobby));
    journal.set_score(series, wins, losses, lobby.as_deref())?;
    for (record, swap) in records.iter().zip(swaps(&records)) {
        journal.set_swap(&record.game, swap)?;
    }
    let started_at = journal.set_started_at(series)?.unwrap_or(LogTime(0));
    crate::totals::put_set_totals(journal, series, started_at, &records)?;
    // A set is against one opponent: flag one whose opponent changes (once, however often it is applied).
    let opponents = |r: &GameRecord| {
        let mut ids: Vec<String> = r.them.players.iter().map(|p| p.puuid.to_lowercase()).collect();
        ids.sort();
        ids.dedup();
        ids
    };
    if let Some(first) = records.first() {
        let first = opponents(first);
        if records.iter().any(|r| opponents(r) != first) {
            journal.add_anomaly(
                &format!("opponents:{}", series.0),
                0,
                0,
                started_at,
                AnomalyClass::Summary,
                "rivals",
                &series.0,
                "opponent changed within the set",
            )?;
        }
    }
    Ok(())
}
