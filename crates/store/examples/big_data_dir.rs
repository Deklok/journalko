//! Builds the generated large data folder (1,500 sets, 5,000 games, 40 teams) with a rebuilt
//! journal, for measuring the screens at scale: `cargo run -p journal-store --release --example big_data_dir -- <empty folder>`.
//! With `--split` after the folder, the last third of its days is played by a second account.
//! `--lang en|es` stores the app's language in `state.db`.
//! Made-up ids and names only.

#[path = "../tests/common/big.rs"]
mod big;

use std::path::Path;
use std::time::Instant;

use big::{write_big, BIG_SECOND, BIG_SELF, FULL, FULL_SPLIT};
use journal_core::ids::LogTime;
use journal_store::paths::DataDir;
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::views::words::Lang;

fn main() {
    let out = std::env::args().nth(1).expect("usage: big_data_dir <empty folder> [--split] [--lang en|es]");
    let split = std::env::args().any(|a| a == "--split");
    let lang = std::env::args().skip_while(|a| a != "--lang").nth(1).map(|l| Lang::parse(&l).expect("--lang is en or es"));
    let root = Path::new(&out);
    if root.join("journal.db").exists() || root.join("raw").exists() {
        panic!("{out} already holds a data folder; give an empty one");
    }
    let data = DataDir::at(root);
    let written = Instant::now();
    let counts = write_big(&data, if split { &FULL_SPLIT } else { &FULL });
    let write_ms = written.elapsed().as_millis();
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(BIG_SELF, LogTime(0)).unwrap();
    if split {
        state.add_identity(BIG_SECOND, LogTime(0)).unwrap();
    }
    if let Some(lang) = lang {
        state.set_setting(Lang::SETTING_KEY, lang.key()).unwrap();
    }
    let started = Instant::now();
    drop(rebuild(&data, &state).unwrap());
    let rebuild_ms = started.elapsed().as_millis();
    eprintln!(
        "sets {}, games {} ({} pending), written in {write_ms} ms, rebuild {rebuild_ms} ms, into {out}",
        counts.sets, counts.games, counts.pending
    );
}
