//! Feeding a journal from a player's matches, as the Riot API gives them.
//!
//! The matches are fed in start order, and the journal depends on nothing else: not on how many come
//! at once, nor on when an idle set was closed. An older match than the newest one fed is refused;
//! only a rebuild from the whole list takes it in.
//!
//! `told`, beside a list of games, says of each whether it continues the set of the game before it.
//! `None`: nobody knows, and the time between them decides.

use journal_core::api::ApiMatch;
use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::machine::set::{ClosedSet, SetEnd};
use journal_core::machine::tracker::{Story, StoryKind};
use journal_core::sets::{continues, SetGame, SET_GAP_S};
use journal_core::summary::GameRecord;

use crate::journal::{AnomalyClass, Journal, LabRow, TourneyRow};
use crate::record::record_game;
use crate::{Result, StoreError};

/// The one run of a journal that has no log. On a PC it holds the past games: it sorts after every run of a log (`run-…`),
/// so it says nothing of those without a clue.
const RUN: &str = "web";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Fed {
    Done,
    /// A match is older than one already fed: nothing was written.
    Stale,
}

/// Names the journal's player, by their coded id. The first call counts.
pub fn begin(journal: &mut Journal, player: &str, now: LogTime) -> Result<()> {
    journal.batch(|j| {
        j.put_run(RUN, now, false)?;
        j.set_run_facts(RUN, None, Some(player))?;
        j.settle_accounts()?;
        Ok(())
    })
}

/// Feeds `matches`, all of them or none. `last`: the last match fed before them. A match the journal
/// already holds is passed over.
pub fn append(journal: &mut Journal, last: Option<&SetGame>, matches: &[ApiMatch], told: &[Option<bool>]) -> Result<Fed> {
    let mut newest = journal.newest_start()?.map(|t| t.0);
    let mut held = Vec::with_capacity(matches.len());
    for m in matches {
        let known = journal.game_row(&m.record.game)?.is_some();
        held.push(known);
        if known {
            continue;
        }
        if newest.is_some_and(|newest| m.started_ms < newest) {
            return Ok(Fed::Stale);
        }
        newest = Some(m.started_ms);
    }
    journal.batch(|j| {
        let mut last = last;
        for (i, m) in matches.iter().enumerate() {
            if !held[i] {
                feed_one(j, last, m, told[i])?;
            }
            last = Some(&m.set_game);
        }
        Ok(())
    })?;
    Ok(Fed::Done)
}

fn feed_one(j: &mut Journal, last: Option<&SetGame>, m: &ApiMatch, told: Option<bool>) -> Result<()> {
    let game = m.record.game.clone();
    let continued = match last.filter(|last| joins(last, &m.set_game, told)) {
        Some(last) => j.game_row(&GameId(last.game.clone()))?.map(|row| row.series),
        None => None,
    };
    let series = match continued {
        Some(series) => {
            j.reopen_set(&series)?;
            series
        }
        None => {
            close_sets(j, |_ended| true)?;
            SeriesId(game.0.clone())
        }
    };
    tell(j, m, &series)?;
    let me = m.record.me.players.iter().find(|p| p.is_self);
    let me = me.ok_or_else(|| StoreError::Other("a match with no own player".into()))?.puuid.clone();
    record(j, m.record.clone(), &series, &me)
}

/// What a log would have told of the match, as the last game of `series`.
pub(crate) fn tell(j: &mut Journal, m: &ApiMatch, series: &SeriesId) -> Result<()> {
    let game = &m.record.game;
    let index = j.games_in(series)? + 1;
    let (started, ended) = (LogTime(m.started_ms), LogTime(m.ended_ms));
    let stories = [
        (started, StoryKind::GameStarted { series: series.clone(), game: game.clone(), index, picks: m.picks.clone() }),
        (ended, StoryKind::GameEnded { series: series.clone(), game: game.clone(), result: m.result.clone() }),
        (ended, StoryKind::FetchWanted { game: game.clone() }),
    ];
    for (ord, (at, kind)) in (0..).zip(stories) {
        j.apply(RUN, m.started_ms, ord, &Story { at, kind }, AnomalyClass::Tracking)?;
    }
    Ok(())
}

/// Records a game of `series`. `me`: the own player, as `record` has them.
pub(crate) fn record(j: &mut Journal, mut record: GameRecord, series: &SeriesId, me: &str) -> Result<()> {
    record.series = series.clone();
    record_game(j, &record.game, series, &record, me, &|j, id| j.stored_record(id))
}

fn joins(last: &SetGame, game: &SetGame, told: Option<bool>) -> bool {
    told.unwrap_or_else(|| continues(last, game, SET_GAP_S))
}

/// Closes the newest set once `wait_ms` went by since its last game. 0: at once. True when it closed one.
pub fn close_idle(journal: &mut Journal, now: LogTime, wait_ms: i64) -> Result<bool> {
    journal.batch(|j| close_sets(j, |ended| wait_ms == 0 || now.0 - ended.0 > wait_ms))
}

/// Closes each open set whose last game's end `over` accepts, as of that end.
fn close_sets(j: &mut Journal, over: impl Fn(LogTime) -> bool) -> Result<bool> {
    let mut closed = false;
    for (series, ended) in j.open_sets()? {
        if !over(ended) {
            continue;
        }
        close_set(j, series, ended)?;
        closed = true;
    }
    Ok(closed)
}

/// `ended`: when its last game was over.
pub(crate) fn close_set(j: &mut Journal, series: SeriesId, ended: LogTime) -> Result<()> {
    let kind = StoryKind::SetClosed(ClosedSet { series, end: SetEnd::AfterGame, games: Vec::new() });
    j.apply(RUN, ended.0, 0, &Story { at: ended, kind }, AnomalyClass::Tracking)
}

/// Training games, which no match says anything of: `put` go in or replace what was there, `gone` go out.
pub fn put_lab(journal: &mut Journal, put: &[LabRow], gone: &[String]) -> Result<()> {
    journal.put_lab_rows(RUN, put, gone)
}

/// Makes `rows` the bracket sets of the whole journal. Answers those no set here holds exactly the games of.
pub fn put_tourneys(journal: &mut Journal, rows: &[TourneyRow]) -> Result<Vec<i64>> {
    journal.put_tourneys(rows)
}

/// Whether `put_tourneys` would change nothing.
pub fn has_tourneys(journal: &Journal, rows: &[TourneyRow]) -> Result<bool> {
    journal.has_tourneys(rows)
}

/// Keeps a trace of a match that could not be read. `why` names no player.
pub fn unreadable(journal: &mut Journal, match_id: &str, at: LogTime, why: &str) -> Result<()> {
    journal.add_anomaly(&format!("match:{match_id}"), 0, 0, at, AnomalyClass::Summary, "match", match_id, why)
}

/// How many of `games` (in start order) belong to the oldest set of a list that was cut off: its start
/// is missing, so it is left out. `last_left_out`: the game before them, when it was left out too. `first`:
/// whether each game is known to be the first of its set.
pub fn edge_len(last_left_out: Option<&SetGame>, games: &[SetGame], told: &[Option<bool>], first: &[bool]) -> usize {
    let mut previous = last_left_out;
    for (i, game) in games.iter().enumerate() {
        if first[i] || previous.is_some_and(|previous| !joins(previous, game, told[i])) {
            return i;
        }
        previous = Some(game);
    }
    games.len()
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use journal_core::log::GameResult;
    use journal_core::machine::series::Picks;
    use rusqlite::Connection;

    use super::*;
    use crate::db::{Db, Row, Value};
    use crate::testdata::rec;
    use crate::totals::{read_kept, recompute_from_rows};
    use crate::views::{HistoryFilter, Reader};

    const MIN: i64 = 60_000;
    const WAIT: i64 = SET_GAP_S * 1000;

    /// A 3-minute game against `opp` that starts at minute `start`.
    fn game(id: &str, start: i64, opp: &str, won: bool) -> ApiMatch {
        let mut record = rec(id, "", ["lux", "thresh"], ["akali", "yasuo"], won, 180);
        record.them.players[0].puuid = opp.into();
        let (started_ms, ended_ms) = (start * MIN, (start + 3) * MIN);
        let set_game = SetGame {
            game: id.into(),
            lobby: "l".into(),
            cabinet: "c".into(),
            players: vec!["me".into(), opp.into()],
            started_ms,
            ended_ms,
        };
        ApiMatch { record, set_game, picks: Picks::default(), started_ms, ended_ms, result: GameResult::Complete }
    }

    fn journal() -> (Rc<dyn Db>, Journal) {
        let db: Rc<dyn Db> = Rc::new(Connection::open_in_memory().unwrap());
        let mut j = Journal::create_over(Rc::clone(&db)).unwrap();
        begin(&mut j, "me", LogTime(0)).unwrap();
        (db, j)
    }

    /// Feeds matches nobody reported anything about.
    fn guessed(j: &mut Journal, last: Option<&SetGame>, matches: &[ApiMatch]) -> Fed {
        append(j, last, matches, &vec![None; matches.len()]).unwrap()
    }

    fn guessed_edge(last_left_out: Option<&SetGame>, games: &[SetGame]) -> usize {
        edge_len(last_left_out, games, &vec![None; games.len()], &vec![false; games.len()])
    }

    fn rows(db: &dyn Db, sql: &str) -> Vec<Row> {
        let mut found = Vec::new();
        db.each_row(sql, &[], &mut |row| {
            found.push(row);
            Ok(())
        })
        .unwrap();
        found
    }

    /// Each set: its id, its games, its score, and whether it is closed.
    fn sets(db: &dyn Db) -> Vec<(String, i64, i64, i64, bool)> {
        let sql = "SELECT s.series_id, count(*), s.wins, s.losses, s.closed_at IS NOT NULL FROM sets s \
                   JOIN games g ON g.series_id = s.series_id GROUP BY s.series_id ORDER BY s.started_at";
        rows(db, sql)
            .iter()
            .map(|r| (r.get(0).unwrap(), r.get(1).unwrap(), r.get(2).unwrap(), r.get(3).unwrap(), r.get(4).unwrap()))
            .collect()
    }

    fn set(id: &str, games: i64, wins: i64, losses: i64, closed: bool) -> (String, i64, i64, i64, bool) {
        (id.into(), games, wins, losses, closed)
    }

    fn dump(db: &dyn Db) -> Vec<(String, Vec<Row>)> {
        let names = rows(db, "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name");
        names
            .iter()
            .map(|r| r.get::<_, String>(0).unwrap())
            .map(|name| (name.clone(), rows(db, &format!("SELECT * FROM {name} ORDER BY 1, 2"))))
            .collect()
    }

    fn assert_totals_equal_the_rows(db: &dyn Db) {
        assert_eq!(read_kept(db).unwrap(), recompute_from_rows(db).unwrap());
    }

    /// WEB-feed: matches become sets with ended games, a score, totals and the player's account.
    #[test]
    fn web_feed_matches_become_sets_totals_and_an_account() {
        let (db, mut j) = journal();
        let matches = [game("a", 0, "x", true), game("b", 4, "x", false), game("c", 18, "x", true)];
        assert_eq!(guessed(&mut j, None, &matches), Fed::Done);
        assert_eq!(sets(&*db), [set("a", 2, 1, 1, true), set("c", 1, 1, 0, false)]);
        let ended = rows(&*db, "SELECT idx, ended_at, result, summary, account, self_id FROM games ORDER BY started_at");
        let one = |idx: i64, ended: i64| {
            let text = |s: &str| Value::Text(s.into());
            Row(vec![Value::Integer(idx), Value::Integer(ended * MIN), text("complete"), text("recorded"), text("me"), text("me")])
        };
        assert_eq!(ended, [one(1, 3), one(2, 7), one(1, 21)]);

        let kept = read_kept(&*db).unwrap();
        assert_eq!(kept.keys().collect::<Vec<_>>(), ["me"]);
        let team = &kept["me"].teams[0];
        assert_eq!((team.games_won, team.games_lost), (2, 1));
        assert_eq!((team.sets_won, team.sets_lost), (0, 0), "an even set and an open one count as no set");
        assert!(close_idle(&mut j, LogTime(40 * MIN), WAIT).unwrap());
        assert_eq!(read_kept(&*db).unwrap()["me"].teams[0].sets_won, 1, "a closed set counts");
        assert_totals_equal_the_rows(&*db);

        let reader = Reader::over(db).unwrap();
        let page = reader.history_page(None, 10, LogTime(41 * MIN), &HistoryFilter::default()).unwrap();
        assert_eq!(page.rows.iter().map(|r| (r.score, r.line.as_str(), r.live)).collect::<Vec<_>>(), [(Some((1, 0)), "w", false), (Some((1, 1)), "wl", false)]);
        assert_eq!(reader.account().unwrap(), "me");
    }

    /// WEB-open: the newest set stays open until the wait is over, and a game that still belongs to it
    /// joins it even after it closed.
    #[test]
    fn web_open_the_newest_set_closes_when_the_wait_is_over_and_can_still_take_a_game() {
        let (db, mut j) = journal();
        let first = [game("a", 0, "x", true), game("b", 4, "x", true), game("c", 18, "x", true)];
        assert_eq!(guessed(&mut j, None, &first), Fed::Done);
        // `c` ended at minute 21.
        assert!(!close_idle(&mut j, LogTime(31 * MIN), WAIT).unwrap());
        assert_eq!(sets(&*db), [set("a", 2, 2, 0, true), set("c", 1, 1, 0, false)]);
        assert!(close_idle(&mut j, LogTime(32 * MIN), WAIT).unwrap());
        assert_eq!(sets(&*db)[1], set("c", 1, 1, 0, true));
        assert!(!close_idle(&mut j, LogTime(33 * MIN), WAIT).unwrap(), "nothing left to close");

        let late = game("d", 23, "x", false);
        assert_eq!(guessed(&mut j, Some(&first[2].set_game), std::slice::from_ref(&late)), Fed::Done);
        assert_eq!(sets(&*db), [set("a", 2, 2, 0, true), set("c", 2, 1, 1, false)], "the late game joined the set");
        assert_totals_equal_the_rows(&*db);
        assert!(close_idle(&mut j, LogTime(40 * MIN), WAIT).unwrap());
        assert_eq!(sets(&*db)[1], set("c", 2, 1, 1, true));
        assert_totals_equal_the_rows(&*db);
    }

    /// WEB-edge: of a list that was cut off, the oldest set is left out, wherever the batches end.
    #[test]
    fn web_edge_the_oldest_set_of_a_cut_list_is_left_out() {
        let games: Vec<SetGame> =
            [game("a", 0, "x", true), game("b", 4, "x", true), game("c", 8, "y", true), game("d", 12, "y", true)].map(|m| m.set_game).into();
        assert_eq!(guessed_edge(None, &games), 2);
        assert_eq!(guessed_edge(None, &games[..1]), 1, "the first batch is all of the oldest set");
        assert_eq!(guessed_edge(Some(&games[0]), &games[1..]), 1);
        assert_eq!(guessed_edge(Some(&games[1]), &games[2..]), 0);
        assert_eq!(guessed_edge(None, &[]), 0);
    }

    /// WEB-order: an older match is refused, not fed into the wrong set.
    #[test]
    fn web_order_an_older_match_is_refused() {
        let (db, mut j) = journal();
        let (a, b, c) = (game("a", 0, "x", true), game("b", 4, "x", true), game("c", 8, "x", true));
        assert_eq!(guessed(&mut j, None, &[a.clone(), c.clone()]), Fed::Done);
        close_idle(&mut j, LogTime(60 * MIN), WAIT).unwrap();
        let before = dump(&*db);
        assert_eq!(guessed(&mut j, Some(&c.set_game), std::slice::from_ref(&b)), Fed::Stale, "an older match splits a set");
        assert_eq!(guessed(&mut j, Some(&c.set_game), &[game("e", 20, "x", true), game("d", 14, "x", true)]), Fed::Stale);
        assert_eq!(dump(&*db), before, "a refused match leaves nothing");
        assert_eq!(guessed(&mut j, Some(&a.set_game), &[a.clone(), c]), Fed::Done);
        assert_eq!(dump(&*db), before, "a match fed twice changes nothing");
    }

    /// WEB-order: the journal is the same however its matches arrived.
    #[test]
    fn web_order_one_at_a_time_gives_what_all_at_once_gives() {
        let matches = [
            game("a", 0, "x", true),
            game("b", 13, "x", false),
            game("c", 17, "x", true),
            game("d", 21, "y", true),
            game("e", 60, "y", false),
        ];
        let (all_at_once, mut j) = journal();
        assert_eq!(guessed(&mut j, None, &matches), Fed::Done);
        close_idle(&mut j, LogTime(90 * MIN), WAIT).unwrap();

        let (one_by_one, mut j) = journal();
        let mut last = None;
        for m in &matches {
            assert_eq!(guessed(&mut j, last, std::slice::from_ref(m)), Fed::Done);
            // An idle set is closed early here, and then takes another game.
            close_idle(&mut j, LogTime(m.ended_ms + 11 * MIN), WAIT).unwrap();
            last = Some(&m.set_game);
        }
        assert_eq!(sets(&*one_by_one), [set("a", 3, 2, 1, true), set("d", 1, 1, 0, true), set("e", 1, 0, 1, true)]);
        assert_eq!(dump(&*one_by_one), dump(&*all_at_once));
    }

    /// SETS-feed: what is told decides a game's set, whatever the time before it; a closed set opens again.
    #[test]
    fn sets_feed_a_game_joins_its_reported_set_whatever_the_time_between() {
        let (db, mut j) = journal();
        let games = [game("a", 0, "x", true), game("b", 25, "x", false), game("c", 29, "x", true)];
        assert_eq!(append(&mut j, None, &games[..1], &[None]).unwrap(), Fed::Done);
        assert!(close_idle(&mut j, LogTime(20 * MIN), WAIT).unwrap());
        assert_eq!(append(&mut j, Some(&games[0].set_game), &games[1..2], &[Some(true)]).unwrap(), Fed::Done);
        assert_eq!(sets(&*db), [set("a", 2, 1, 1, false)], "one set, open again");
        assert_totals_equal_the_rows(&*db);
        assert_eq!(append(&mut j, Some(&games[1].set_game), &games[2..], &[Some(false)]).unwrap(), Fed::Done);
        assert_eq!(sets(&*db), [set("a", 2, 1, 1, true), set("c", 1, 1, 0, false)], "a minute later, and another set");
        assert_totals_equal_the_rows(&*db);

        let (db, mut j) = journal();
        assert_eq!(append(&mut j, None, &games[..1], &[Some(true)]).unwrap(), Fed::Done);
        assert_eq!(sets(&*db), [set("a", 1, 1, 0, false)], "with no game before it, it starts one");
    }

    /// SETS-over, SETS-silent: the caller says how long the newest set waits.
    #[test]
    fn sets_over_closes_at_once_and_sets_silent_waits_as_long_as_it_is_told() {
        let (db, mut j) = journal();
        // `a` ended at minute 3.
        let _ = guessed(&mut j, None, &[game("a", 0, "x", true)]);
        assert!(!close_idle(&mut j, LogTime(33 * MIN), 30 * MIN).unwrap());
        assert!(close_idle(&mut j, LogTime(34 * MIN), 30 * MIN).unwrap());
        let _ = guessed(&mut j, Some(&game("a", 0, "x", true).set_game), &[game("b", 40, "x", true)]);
        assert!(close_idle(&mut j, LogTime(43 * MIN), 0).unwrap(), "over the moment its last game ended");
        assert_eq!(sets(&*db), [set("a", 1, 1, 0, true), set("b", 1, 1, 0, true)]);
        assert_totals_equal_the_rows(&*db);
    }

    /// SETS-cut: a game nobody reported joins the set before it as it would have without a report.
    #[test]
    fn sets_cut_an_unreported_game_joins_by_the_guess() {
        let (db, mut j) = journal();
        let games = [game("a", 0, "x", true), game("b", 25, "x", true), game("c", 30, "x", true), game("d", 50, "x", true)];
        assert_eq!(append(&mut j, None, &games, &[Some(false), Some(true), None, None]).unwrap(), Fed::Done);
        assert_eq!(sets(&*db), [set("a", 3, 3, 0, true), set("d", 1, 1, 0, false)]);
    }

    /// SETS-feed: a reported first game ends the set that was cut off, also as the oldest of the list.
    #[test]
    fn sets_feed_a_reported_set_is_not_left_out_with_the_one_cut_off() {
        let games: Vec<SetGame> = [game("a", 0, "x", true), game("b", 4, "x", true), game("c", 25, "x", true)].map(|m| m.set_game).into();
        let none = [None; 3];
        assert_eq!(edge_len(None, &games, &none, &[true, false, false]), 0);
        assert_eq!(edge_len(None, &games, &[None, Some(false), None], &[false, true, false]), 1);
        assert_eq!(edge_len(None, &games, &[None, None, Some(true)], &[false; 3]), 3, "the cut-off set goes on past the wait");
        assert_eq!(edge_len(Some(&games[0]), &games[1..], &[Some(false), None], &[false; 2]), 0);
    }

    #[test]
    fn web_feed_an_unreadable_match_leaves_one_trace() {
        let (db, mut j) = journal();
        for _ in 0..2 {
            unreadable(&mut j, "m1", LogTime(5), "summary field missing or malformed: Stats").unwrap();
        }
        assert_eq!(rows(&*db, "SELECT class, input FROM anomalies").len(), 1);
        assert_eq!(sets(&*db), []);
    }
}
