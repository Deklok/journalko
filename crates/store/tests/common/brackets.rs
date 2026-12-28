//! Made-up tournaments for a generated journal. Included by path from the examples and from `tests/demo.rs`.
#![allow(dead_code)]

use journal_store::feed::put_tourneys;
use journal_store::journal::{Journal, TourneyRow};
use journal_store::paths::DataDir;

/// A series' key and its name. None is a real tournament's.
type Series = (&'static str, &'static str);
const LADLE: Series = ("midnight ladle", "Midnight Ladle");
const TEAPOT: Series = ("teapot open", "Teapot Open");
const MAIN: &str = "2XKO Bracket";
const SIDE: &str = "Redemption Bracket";
/// The brackets the player was in: the series, its edition, the event, where they finished of how many, and their sets:
/// how many of the journal's are newer, and the rounds.
type Entered = (Series, i64, &'static str, (i64, i64), &'static [(usize, &'static [&'static str])]);
const BRACKETS: [Entered; 9] = [
    (LADLE, 41, MAIN, (4, 48), &[(2, &["Losers Quarter-Final"]), (4, &["Winners Round 2"])]),
    (TEAPOT, 12, MAIN, (9, 40), &[(3, &["Winners Round 1"])]),
    (TEAPOT, 11, MAIN, (1, 36), &[(16, &["Grand Final", "Grand Final Reset"])]),
    (LADLE, 40, SIDE, (1, 24), &[(19, &["Grand Final"])]),
    (LADLE, 40, MAIN, (17, 52), &[(20, &["Winners Round 1"])]),
    (LADLE, 39, MAIN, (2, 44), &[(37, &["Grand Final"])]),
    (TEAPOT, 9, MAIN, (2, 32), &[(49, &["Losers Final"]), (50, &["Losers Semi-Final"])]),
    (TEAPOT, 6, MAIN, (5, 28), &[(85, &["Winners Round 2"])]),
    (LADLE, 33, MAIN, (3, 40), &[(103, &["Winners Semi-Final"])]),
];

/// Puts them in `state.db`, from where the app marks its journal at every start.
pub fn mark(data: &DataDir) {
    keep(data, bracket_sets(data));
}

/// Connects a made-up start.gg profile, and gives every tournament the picture at `icon`.
pub fn connect(data: &DataDir, icon: Option<&str>) {
    let state = rusqlite::Connection::open(data.state_db()).unwrap();
    state.execute("INSERT OR REPLACE INTO settings(key, value) VALUES ('startgg_user', 'demo')", []).unwrap();
    state.execute("UPDATE web_tourney SET icon = ?1", [icon]).unwrap();
}

/// `count` bracket sets in 20 series, five in each bracket: the size the screens are timed at.
pub fn mark_many(data: &DataDir, count: u32) {
    let of = |(i, (games, at)): (usize, (String, i64))| {
        let (series, edition) = (i / 5 % 20, i / 100);
        TourneyRow {
            bracket_set: i as i64 + 1,
            games: games.split(',').map(str::to_string).collect(),
            series_key: format!("series {series}"),
            series_name: format!("Series {series}"),
            tourney: format!("Series {series} #{edition}"),
            round: format!("Winners Round {}", i % 5 + 1),
            url: "https://www.start.gg/".into(),
            at,
            event: Some(if i / 5 % 4 == 0 { "Redemption Bracket" } else { "2XKO" }.into()),
            event_id: Some(i as i64 / 5),
            tourney_id: Some((series * 1000 + edition) as i64),
            placement: Some(i as i64 / 5 % 32 + 1),
            entrants: Some(32),
            place_final: Some(true),
            icon: None,
        }
    };
    let marks: Vec<TourneyRow> = sets(data).into_iter().take(count as usize).enumerate().map(of).collect();
    // The app would mark the journal at its next start; what reads this one has it now.
    let mut journal = Journal::open(&data.journal_db()).unwrap().unwrap();
    assert!(put_tourneys(&mut journal, &marks).unwrap().is_empty());
    keep(data, marks);
}

fn keep(data: &DataDir, marks: Vec<TourneyRow>) {
    let state = rusqlite::Connection::open(data.state_db()).unwrap();
    state.execute_batch("BEGIN").unwrap();
    let sql = "INSERT INTO web_tourney(bracket_set, games, series_key, series_name, tourney, round, url, at, event, event_id, \
               tourney_id, placement, entrants, place_final, icon) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)";
    for m in marks {
        let games = serde_json::to_string(&m.games).unwrap();
        let row = rusqlite::params![
            m.bracket_set, games, m.series_key, m.series_name, m.tourney, m.round, m.url, m.at, m.event, m.event_id, m.tourney_id, m.placement,
            m.entrants, m.place_final, m.icon
        ];
        state.execute(sql, row).unwrap();
    }
    state.execute_batch("COMMIT").unwrap();
}

/// Every set's games and when its last one began, the newest first.
fn sets(data: &DataDir) -> Vec<(String, i64)> {
    let db = rusqlite::Connection::open(data.journal_db()).unwrap();
    let newest_first = "SELECT group_concat(game_id), max(started_at) FROM games GROUP BY series_id ORDER BY 2 DESC";
    let mut stmt = db.prepare(newest_first).unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Those of them the journal has sets for.
pub fn bracket_sets(data: &DataDir) -> Vec<TourneyRow> {
    let sets = sets(data);
    let mut marks = Vec::new();
    for ((key, name), edition, event, (placement, entrants), played) in BRACKETS {
        let tourney_id = edition * 10 + i64::from(key == TEAPOT.0);
        let rounds = played.iter().flat_map(|(newer, rounds)| rounds.iter().map(move |round| (newer, round)));
        for (newer, round) in rounds {
            let Some((games, at)) = sets.get(*newer) else { continue };
            marks.push(TourneyRow {
                bracket_set: marks.len() as i64 + 1,
                games: games.split(',').map(str::to_string).collect(),
                series_key: key.into(),
                series_name: name.into(),
                tourney: format!("{name} #{edition}"),
                round: round.to_string(),
                url: "https://www.start.gg/".into(),
                at: *at,
                event: Some(event.into()),
                event_id: Some(tourney_id * 10 + i64::from(event == SIDE)),
                tourney_id: Some(tourney_id),
                placement: Some(placement),
                entrants: Some(entrants),
                place_final: Some(true),
                // The demo asks start.gg for nothing.
                icon: None,
            });
        }
    }
    marks
}
