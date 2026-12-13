//! Writes the history and every set detail of the recorded fixtures as JSON, for the UI preview:
//! `cargo run -p journal-store --example export_views -- ui/src/dev/views.json`, and in Spanish
//! `… -- ui/src/dev/views.es.json --lang es`.
//! The fixtures hold fake player ids only; the names given here are made up.

#[path = "../tests/common/mod.rs"]
mod common;

use std::collections::{BTreeMap, HashMap};

use common::{fixture_data_dir, FIXTURE_SELF};
use journal_core::ids::{GameId, LogTime};
use journal_core::summary::GameRecord;
use journal_store::paths::DataDir;
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::views::words::Lang;
use journal_store::views::{CharSort, HistoryFilter, HomeWindow, Range, Reader, TrainingWindow};
use rusqlite::Connection;
use serde_json::{json, Value};

/// The opponent of the 22-game set gets a long name with accents, to test the layout.
const LONG_NAME: &str = "ÑandúMágico de la Selva";
const LONG_NAME_SET: &str = "ed8451e9";

fn rebuilt(data: &DataDir) {
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
    drop(rebuild(data, &state).unwrap());
}

/// Every player id of every summary, in order of first appearance (oldest game first).
fn players_by_game(data: &DataDir) -> Vec<(String, Vec<String>)> {
    let mut games: Vec<(String, String, Vec<String>)> = Vec::new();
    for entry in std::fs::read_dir(data.summaries_dir()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        let game = name.trim_end_matches(".summary").to_string();
        let summary: Value = serde_json::from_slice(&std::fs::read(data.summaries_dir().join(&name)).unwrap()).unwrap();
        let started = summary["Stats"]["GameStartUtc"].as_str().unwrap_or_default().to_string();
        let ids = summary["Stats"]["PlayerData"]
            .as_array()
            .map(|p| p.iter().filter_map(|p| p["PUUID"].as_str().map(String::from)).collect())
            .unwrap_or_default();
        games.push((started, game, ids));
    }
    games.sort();
    games.into_iter().map(|(_, game, ids)| (game, ids)).collect()
}

fn long_name_player(data: &DataDir) -> String {
    let conn = Connection::open(data.journal_db()).unwrap();
    let record: String = conn
        .query_row(
            "SELECT record FROM games WHERE series_id LIKE ?1 || '%' AND record IS NOT NULL LIMIT 1",
            [LONG_NAME_SET],
            |r| r.get(0),
        )
        .unwrap();
    let record: GameRecord = serde_json::from_str(&record).unwrap();
    record.them.players[0].puuid.clone()
}

fn main() {
    let out = std::env::args().nth(1).expect("usage: export_views <out.json> [--lang en|es]");
    let lang = std::env::args().skip_while(|a| a != "--lang").nth(1).map_or(Lang::En, |l| Lang::parse(&l).expect("--lang is en or es"));
    let (_tmp, data) = fixture_data_dir();

    // Once to learn who the opponent of the long set is, once more with every name written.
    rebuilt(&data);
    let long = long_name_player(&data);
    let mut names: HashMap<String, String> = HashMap::new();
    names.insert(FIXTURE_SELF.to_string(), "Owner".to_string());
    names.insert(long, LONG_NAME.to_string());
    let games = players_by_game(&data);
    let mut rivals = 0;
    for id in games.iter().flat_map(|(_, ids)| ids) {
        if !names.contains_key(id) {
            rivals += 1;
            names.insert(id.clone(), format!("Rival {}", number_word(rivals)));
        }
    }
    for (game, ids) in &games {
        let file: BTreeMap<&String, &String> = ids.iter().map(|id| (id, &names[id])).collect();
        std::fs::write(data.names(&GameId(game.clone())), serde_json::to_vec(&file).unwrap()).unwrap();
    }
    rebuilt(&data);

    let mut reader = Reader::open(&data.journal_db()).unwrap().expect("the rebuilt journal opens");
    reader.use_lang(lang);
    let history = reader.history_page(None, u32::MAX - 1, LogTime(i64::MAX / 2), &HistoryFilter::default()).unwrap();
    let mut sets = BTreeMap::new();
    for row in &history.rows {
        sets.insert(row.series_id.clone(), serde_json::to_value(reader.set_detail(&row.series_id).unwrap().unwrap()).unwrap());
    }
    let shell = reader.shell_facts().unwrap();
    // Home as of the fixtures' last day (Sunday 2026-11-08, UTC) and its week.
    const DAY: i64 = 86_400_000;
    const SUNDAY: i64 = 1_794_096_000_000;
    let window = HomeWindow { today: (SUNDAY, SUNDAY + DAY), week: (0..8).map(|i| SUNDAY - 6 * DAY + i * DAY).collect() };
    let home = reader.home(&window, None, LogTime(SUNDAY + DAY)).unwrap();
    let teams = reader.team_list(None).unwrap();
    let mut characters = BTreeMap::new();
    for (name, sort) in [("games", CharSort::Games), ("sets", CharSort::Sets), ("winrate", CharSort::Winrate), ("time", CharSort::Time), ("recent", CharSort::Recent)] {
        characters.insert(name, reader.characters(sort, None).unwrap());
    }
    let mut details = BTreeMap::new();
    for entry in &characters["games"].roster {
        let mut ranges = BTreeMap::new();
        for (name, range) in [("7d", Range::Days7), ("30d", Range::Days30), ("all", Range::All)] {
            ranges.insert(name, reader.character_detail(&entry.key, range, LogTime(SUNDAY + DAY), None).unwrap());
        }
        details.insert(entry.key.clone(), ranges);
    }
    // Training: the fixtures' week and November 2026, in UTC days.
    const NOV1: i64 = 1_793_491_200_000;
    let training_window = TrainingWindow { week: (NOV1 + DAY, NOV1 + 8 * DAY), month: (0..=30).map(|i| NOV1 + i * DAY).collect() };
    let mut training = BTreeMap::new();
    for (name, range) in [("7d", Range::Days7), ("30d", Range::Days30), ("all", Range::All)] {
        training.insert(name, reader.training(range, &training_window, None, LogTime(SUNDAY + DAY), LogTime(0)).unwrap());
    }
    let lab_sessions = reader.lab_sessions(None, u32::MAX - 1).unwrap();
    let text = serde_json::to_string_pretty(&json!({
        "history": history, "sets": sets, "shell": shell, "home": home, "teams": teams,
        "characters": characters, "details": details, "training": training, "labSessions": lab_sessions,
    }))
    .unwrap();
    std::fs::write(&out, text + "\n").unwrap();
    eprintln!("{} sets written to {out}", history.rows.len());
}

fn number_word(n: usize) -> String {
    const WORDS: [&str; 10] = ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];
    WORDS.get(n).map_or_else(|| n.to_string(), |w| (*w).to_string())
}
