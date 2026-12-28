//! Builds a data folder with a rebuilt journal from the recorded fixtures, for measuring the window on a
//! journal with content: `cargo run -p journal-store --example fill_data_dir -- <empty folder> [--lang en|es]
//! [--startgg [--icon <address>]]`.
//! `--lang` stores the app's language in `state.db`; `--startgg` connects a start.gg profile, with `--icon` as every
//! tournament's picture.
//! The fixtures hold fake player ids only; the names are made up.

#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/common/brackets.rs"]
mod brackets;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use common::{fixture_data_dir, FIXTURE_SELF};
use journal_core::ids::{GameId, LogTime};
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::views::words::Lang;
use serde_json::Value;

fn copy_all(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_all(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn main() {
    let out = std::env::args().nth(1).expect("usage: fill_data_dir <empty folder> [--lang en|es]");
    let lang = std::env::args().skip_while(|a| a != "--lang").nth(1).map(|l| Lang::parse(&l).expect("--lang is en or es"));
    let (tmp, data) = fixture_data_dir();

    let mut ids = BTreeSet::new();
    let mut per_game: Vec<(String, Vec<String>)> = Vec::new();
    for entry in std::fs::read_dir(data.summaries_dir()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        let summary: Value = serde_json::from_slice(&std::fs::read(data.summaries_dir().join(&name)).unwrap()).unwrap();
        let players: Vec<String> = summary["Stats"]["PlayerData"]
            .as_array()
            .map(|p| p.iter().filter_map(|p| p["PUUID"].as_str().map(String::from)).collect())
            .unwrap_or_default();
        ids.extend(players.iter().cloned());
        per_game.push((name.trim_end_matches(".summary").to_string(), players));
    }
    let names: BTreeMap<&String, String> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id, if id == FIXTURE_SELF { "Owner".to_string() } else { format!("Rival {i}") }))
        .collect();
    for (game, players) in &per_game {
        let file: BTreeMap<&String, &String> = players.iter().map(|id| (id, &names[id])).collect();
        std::fs::write(data.names(&GameId(game.clone())), serde_json::to_vec(&file).unwrap()).unwrap();
    }

    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
    if let Some(lang) = lang {
        state.set_setting(Lang::SETTING_KEY, lang.key()).unwrap();
    }
    drop(rebuild(&data, &state).unwrap());
    brackets::mark(&data);
    drop(state);
    if std::env::args().any(|a| a == "--startgg") {
        brackets::connect(&data, std::env::args().skip_while(|a| a != "--icon").nth(1).as_deref());
    }

    copy_all(tmp.path(), Path::new(&out));
    eprintln!("{} games filled into {out}", per_game.len());
}
