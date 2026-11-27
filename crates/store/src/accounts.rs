//! Settling accounts: which account every run, set, game and lab game belongs to.
//!
//! Nothing here is typed in by anybody. The answer is worked out from the runs themselves
//! (`journal_core::accounts`) and applied to the rows. Live tracking and a rebuild both come through
//! here, and the answer depends only on what the journal holds, never on the order it arrived in.

use std::collections::BTreeSet;

use journal_core::accounts::{assign_accounts, disagrees, RunClues};
use journal_core::ids::{LogTime, SeriesId};
use rusqlite::params;

use crate::journal::{AnomalyClass, Journal};
use crate::Result;

/// One run as the journal holds it.
struct RunRow {
    run: String,
    opened_at: i64,
    account: String,
    clues: RunClues,
}

impl Journal {
    /// Works out every run's account from what the journal holds now, and moves what changed:
    /// the run's sets with their games and their share of the kept totals, and its lab games.
    /// Returns true when anything moved. Call it inside the caller's batch.
    ///
    /// A run's summary clue is not stored. It is the player its earliest recorded game was read as
    /// (by start, then game id), so it does not depend on the order summaries arrived in.
    pub fn settle_accounts(&mut self) -> Result<bool> {
        let runs = self.run_rows()?;
        let clues: Vec<RunClues> = runs.iter().map(|r| r.clues.clone()).collect();
        let assigned = assign_accounts(&clues);

        let conn = self.connection();
        let mut lab_changed: BTreeSet<String> = BTreeSet::new();
        let mut moved = false;
        for (row, to) in runs.iter().zip(&assigned) {
            if row.account == *to {
                continue;
            }
            moved = true;
            let sets: Vec<String> = {
                let mut stmt = conn.prepare_cached("SELECT series_id FROM sets WHERE run = ?1 ORDER BY series_id")?;
                let rows = stmt.query_map([&row.run], |r| r.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for series in sets {
                crate::totals::move_set(conn, &SeriesId(series), to)?;
            }
            let lab_games =
                conn.execute("UPDATE lab_games SET account = ?2 WHERE run = ?1 AND account <> ?2", params![row.run, to])?;
            if lab_games > 0 {
                lab_changed.insert(row.account.clone());
                lab_changed.insert(to.clone());
            }
            conn.execute("UPDATE runs SET account = ?2 WHERE run = ?1", params![row.run, to])?;
        }
        for account in &lab_changed {
            crate::totals::rebuild_lab_totals(conn, account)?;
        }

        // One anomaly per run whose player line and summaries name different players, rewritten from
        // what holds now. Its text carries no player id: the report and the app log show it.
        conn.execute("DELETE FROM anomalies WHERE class = ?1", [AnomalyClass::Account.as_str()])?;
        for row in runs.iter().filter(|r| disagrees(&r.clues)) {
            self.add_anomaly(
                &format!("account:{}", row.run),
                0,
                0,
                LogTime(row.opened_at),
                AnomalyClass::Account,
                "run",
                "player line",
                "the run's player line and its summaries name different players; the summaries decide",
            )?;
        }
        Ok(moved)
    }

    /// Every run, oldest first, with its clues.
    fn run_rows(&self) -> Result<Vec<RunRow>> {
        let mut stmt = self.connection().prepare_cached(
            "SELECT r.run, r.opened_at, r.account, r.line_id, \
               (SELECT g.self_id FROM sets s JOIN games g ON g.series_id = s.series_id \
                 WHERE s.run = r.run AND g.self_id IS NOT NULL ORDER BY g.started_at, g.game_id LIMIT 1) \
             FROM runs r ORDER BY r.run",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(RunRow {
                run: r.get(0)?,
                opened_at: r.get(1)?,
                account: r.get(2)?,
                clues: RunClues { line: r.get(3)?, summary: r.get(4)? },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use journal_core::ids::{GameId, LogTime, SeriesId};
    use journal_core::machine::series::Picks;
    use journal_core::machine::set::{ClosedSet, SetEnd};
    use journal_core::machine::tracker::{Story, StoryKind};

    use crate::journal::{AnomalyClass, Journal};
    use crate::testdata::*;
    use crate::totals::{read_kept, recompute_from_rows};

    const LT: [&str; 2] = ["lux", "thresh"];
    const OPP: [&str; 2] = ["akali", "yasuo"];
    const DAY: i64 = 86_400_000;

    fn run(j: &mut Journal, name: &str, at: i64) {
        j.put_run(name, LogTime(at), false).unwrap();
    }
    /// A closed one-game set that the run `run` showed.
    fn set_in(j: &mut Journal, run: &str, series: &str, game: &str, start: i64) {
        let started = Story {
            at: LogTime(start),
            kind: StoryKind::GameStarted {
                series: SeriesId(series.into()),
                game: GameId(game.into()),
                index: 1,
                picks: Picks::default(),
            },
        };
        j.apply(run, start, 0, &started, AnomalyClass::Tracking).unwrap();
        let closed = Story {
            at: LogTime(start + 600_000),
            kind: StoryKind::SetClosed(ClosedSet { series: SeriesId(series.into()), end: SetEnd::AfterGame, games: vec![] }),
        };
        j.apply(run, start + 1, 0, &closed, AnomalyClass::Tracking).unwrap();
    }
    /// The set's game is recorded as read by `self_id`, and its totals are written.
    fn record_as(j: &mut Journal, series: &str, game: &str, self_id: &str, start: i64) {
        let r = rec(game, series, LT, OPP, true, 100);
        j.mark_recorded(&r.game, &r, self_id).unwrap();
        put(j, series, start, &[r]);
    }
    fn lab_under(j: &mut Journal, run: &str, game: &str, start: i64) {
        use journal_core::machine::lab::LabGame;
        let story = Story {
            at: LogTime(start + 6_000),
            kind: StoryKind::LabGame(LabGame {
                series: SeriesId(format!("lab-{game}")),
                game: GameId(game.into()),
                started_at: LogTime(start),
                ended_at: LogTime(start + 6_000),
                wall_ms: 6_000,
                active_ms: 5_000,
                point: Some(roster_guid("champions", "lux")),
                assist: Some(roster_guid("champions", "thresh")),
                fuse: None,
            }),
        };
        j.apply(run, start, 2, &story, AnomalyClass::Tracking).unwrap();
    }
    fn strings(j: &Journal, sql: &str) -> Vec<String> {
        let mut stmt = j.connection().prepare(sql).unwrap();
        let rows = stmt.query_map([], |r| r.get(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }
    fn accounts_of_runs(j: &Journal) -> Vec<String> {
        strings(j, "SELECT account FROM runs ORDER BY run")
    }
    fn kept_accounts(j: &Journal) -> Vec<String> {
        let kept = read_kept(j.connection()).unwrap();
        assert_eq!(kept, recompute_from_rows(j.connection()).unwrap(), "the kept totals equal the rows");
        kept.keys().cloned().collect()
    }
    /// Every account that any row of a split table carries.
    fn accounts_on_rows(j: &Journal) -> Vec<String> {
        strings(
            j,
            "SELECT account FROM sets UNION SELECT account FROM games UNION SELECT account FROM set_summary \
             UNION SELECT account FROM game_champs UNION SELECT account FROM game_versus \
             UNION SELECT account FROM game_opps UNION SELECT account FROM lab_games ORDER BY 1",
        )
    }

    #[test]
    fn with_no_runs_there_is_nothing_to_settle() {
        let (_t, mut j) = fresh();
        play_set(&mut j, "s1", DAY, &[rec("g1", "s1", LT, OPP, true, 100)], true);
        assert!(!j.settle_accounts().unwrap());
        assert_eq!(kept_accounts(&j), [""]);
    }

    #[test]
    fn a_new_run_takes_its_neighbours_account() {
        let (_t, mut j) = fresh();
        run(&mut j, "run-2", 2 * DAY);
        set_in(&mut j, "run-2", "s1", "g1", 2 * DAY);
        record_as(&mut j, "s1", "g1", "a", 2 * DAY);
        assert!(j.settle_accounts().unwrap());
        // A later run with no clue yet takes the nearest earlier run's account at once.
        run(&mut j, "run-3", 3 * DAY);
        assert_eq!(j.run_account("run-3").unwrap(), "a");
        // And one with no earlier run takes the nearest later one.
        run(&mut j, "run-1", DAY);
        assert_eq!(j.run_account("run-1").unwrap(), "a");
        assert!(!j.settle_accounts().unwrap(), "settling finds nothing left to move");
        assert_eq!(accounts_of_runs(&j), ["a", "a", "a"]);
    }

    #[test]
    fn a_run_with_only_a_player_line_is_that_account() {
        let (_t, mut j) = fresh();
        run(&mut j, "run-1", DAY);
        lab_under(&mut j, "run-1", "lab1", DAY);
        assert_eq!(kept_accounts(&j), [""]);
        j.set_run_facts("run-1", None, Some("x")).unwrap();
        assert!(j.settle_accounts().unwrap());
        assert_eq!(accounts_of_runs(&j), ["x"]);
        assert_eq!(accounts_on_rows(&j), ["x"]);
        assert_eq!(kept_accounts(&j), ["x"]);
    }

    fn account_anomalies(j: &Journal) -> Vec<(String, String, String)> {
        let mut stmt =
            j.connection().prepare("SELECT run, state, input FROM anomalies WHERE class = 'account' ORDER BY run").unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    #[test]
    fn a_summary_outranks_the_player_line_and_leaves_one_account_anomaly() {
        let (_t, mut j) = fresh();
        run(&mut j, "run-1", DAY);
        j.set_run_facts("run-1", None, Some("line-player")).unwrap();
        set_in(&mut j, "run-1", "s1", "g1", DAY);
        record_as(&mut j, "s1", "g1", "summary-player", DAY);
        j.settle_accounts().unwrap();
        j.settle_accounts().unwrap();
        assert_eq!(accounts_of_runs(&j), ["summary-player"]);
        let anomalies = account_anomalies(&j);
        assert_eq!(anomalies.len(), 1, "{anomalies:?}");
        assert_eq!(anomalies[0].0, "account:run-1");
        // No player id in what the report and the app log can show.
        let text = format!("{} {}", anomalies[0].1, anomalies[0].2);
        assert!(!text.contains("line-player") && !text.contains("summary-player"), "{text}");
        assert!(j.report(&[]).unwrap().contains("0 store, 1 account"), "{}", j.report(&[]).unwrap());
        // Not a tracking problem: the top bar does not call it one.
        assert_eq!(j.tracking_anomalies("account:run-1").unwrap(), 0);

        // Once the line and the summaries agree, the anomaly is gone.
        j.set_run_facts("run-1", None, Some("summary-player")).unwrap();
        j.settle_accounts().unwrap();
        assert_eq!(account_anomalies(&j), []);
        assert!(j.report(&[]).unwrap().contains("0 store, 0 account"));
    }

    #[test]
    fn a_late_summary_moves_a_run_and_its_clueless_neighbours() {
        let (_t, mut j) = fresh();
        for (name, at) in [("run-1", DAY), ("run-2", 2 * DAY), ("run-3", 3 * DAY)] {
            run(&mut j, name, at);
        }
        lab_under(&mut j, "run-1", "lab1", DAY);
        set_in(&mut j, "run-2", "s1", "g1", 2 * DAY);
        lab_under(&mut j, "run-3", "lab3", 3 * DAY);
        // The summary arrives late: its totals are written while everything is still on ''.
        record_as(&mut j, "s1", "g1", "b", 2 * DAY);
        assert_eq!(kept_accounts(&j), [""]);

        assert!(j.settle_accounts().unwrap());
        assert_eq!(accounts_of_runs(&j), ["b", "b", "b"]);
        assert_eq!(accounts_on_rows(&j), ["b"]);
        assert_eq!(kept_accounts(&j), ["b"]);
        let kept = read_kept(j.connection()).unwrap();
        assert_eq!((kept["b"].teams.len(), kept["b"].lab_teams[0].sessions), (1, 2));
        assert!(!j.settle_accounts().unwrap());
    }

    #[test]
    fn moving_a_set_twice_ends_where_the_rows_say() {
        let (_t, mut j) = fresh();
        run(&mut j, "run-1", DAY);
        run(&mut j, "run-2", 2 * DAY);
        set_in(&mut j, "run-1", "s1", "g1", DAY);
        set_in(&mut j, "run-2", "s2", "g2", 2 * DAY);
        record_as(&mut j, "s1", "g1", "a", DAY);
        record_as(&mut j, "s2", "g2", "a", 2 * DAY);
        j.settle_accounts().unwrap();
        assert_eq!(kept_accounts(&j), ["a"]);

        // The second run's game turns out to be another player's: only that run moves, and the
        // first account's "last played" falls back to its own set (a maximum cannot be subtracted).
        j.connection().execute("UPDATE games SET self_id = 'b' WHERE game_id = 'g2'", []).unwrap();
        assert!(j.settle_accounts().unwrap());
        assert_eq!(accounts_of_runs(&j), ["a", "b"]);
        assert_eq!(kept_accounts(&j), ["a", "b"]);
        let kept = read_kept(j.connection()).unwrap();
        assert_eq!((kept["a"].teams[0].last_at, kept["b"].teams[0].last_at), (DAY, 2 * DAY));
        assert_eq!(strings(&j, "SELECT account FROM sets ORDER BY series_id"), ["a", "b"]);
    }

    #[test]
    fn a_dropped_set_takes_its_clue_with_it() {
        let (_t, mut j) = fresh();
        run(&mut j, "run-1", DAY);
        j.set_run_facts("run-1", None, Some("x")).unwrap();
        set_in(&mut j, "run-1", "s1", "g1", DAY);
        record_as(&mut j, "s1", "g1", "a", DAY);
        j.settle_accounts().unwrap();
        assert_eq!(accounts_of_runs(&j), ["a"]);
        // The set turns out to be cabinet training and is dropped: the run is known by its line again.
        let dropped = Story {
            at: LogTime(DAY + 700_000),
            kind: StoryKind::SetDropped { series: SeriesId("s1".into()), games: vec![GameId("g1".into())] },
        };
        j.apply("run-1", DAY + 2, 0, &dropped, AnomalyClass::Tracking).unwrap();
        assert_eq!(accounts_of_runs(&j), ["x"]);
        assert_eq!(account_anomalies(&j), []);
    }
}
