//! Made-up tournaments for a generated journal. Included by path from the examples and from `tests/demo.rs`.
#![allow(dead_code)]

use journal_store::journal::TourneyRow;
use journal_store::paths::DataDir;

/// A series' key and its name. None is a real tournament's.
type Series = (&'static str, &'static str);
const LADLE: Series = ("midnight ladle", "Midnight Ladle");
const TEAPOT: Series = ("teapot open", "Teapot Open");
/// The player's bracket sets: how many sets are newer, the series, its edition, and the rounds.
const BRACKETS: [(usize, Series, u32, &[&str]); 10] = [
    (2, LADLE, 41, &["Losers Quarter-Final"]),
    (3, TEAPOT, 12, &["Winners Round 1"]),
    (4, LADLE, 41, &["Winners Round 2"]),
    (16, TEAPOT, 11, &["Grand Final", "Grand Final Reset"]),
    (20, LADLE, 40, &["Winners Round 1"]),
    (37, LADLE, 39, &["Grand Final"]),
    (49, TEAPOT, 9, &["Losers Final"]),
    (50, TEAPOT, 9, &["Losers Semi-Final"]),
    (85, TEAPOT, 6, &["Winners Round 2"]),
    (103, LADLE, 33, &["Winners Semi-Final"]),
];

/// Puts them in `state.db`, from where the app marks its journal at every start.
pub fn mark(data: &DataDir) {
    let state = rusqlite::Connection::open(data.state_db()).unwrap();
    let sql = "INSERT INTO web_tourney(bracket_set, games, series_key, series_name, tourney, round, url, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";
    for mark in bracket_sets(data) {
        let games = serde_json::to_string(&mark.games).unwrap();
        let row = rusqlite::params![mark.bracket_set, games, mark.series_key, mark.series_name, mark.tourney, mark.round, mark.url, mark.at];
        state.execute(sql, row).unwrap();
    }
}

/// Those of them the journal has sets for.
pub fn bracket_sets(data: &DataDir) -> Vec<TourneyRow> {
    let db = rusqlite::Connection::open(data.journal_db()).unwrap();
    let newest_first = "SELECT group_concat(game_id), max(started_at) FROM games GROUP BY series_id ORDER BY 2 DESC";
    let sets: Vec<(String, i64)> = db.prepare(newest_first).unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
    let mut marks = Vec::new();
    for (newer, (key, name), edition, rounds) in BRACKETS {
        let Some((games, at)) = sets.get(newer) else { continue };
        for round in rounds {
            marks.push(TourneyRow {
                bracket_set: marks.len() as i64 + 1,
                games: games.split(',').map(str::to_string).collect(),
                series_key: key.into(),
                series_name: name.into(),
                tourney: format!("{name} #{edition}"),
                round: round.to_string(),
                url: "https://www.start.gg/".into(),
                at: *at,
                event: None,
                event_id: None,
            });
        }
    }
    marks
}
