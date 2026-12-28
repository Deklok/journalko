//! Builds the generated large data folder (1,500 sets, 5,000 games, 40 teams) with a rebuilt
//! journal, for measuring the screens at scale: `cargo run -p journal-store --release --example big_data_dir -- <empty folder>`.
//! With `--split` after the folder, the last third of its days is played by a second account.
//! `--sets <n> --games <n>` writes another number of them, and `--brackets <n>` as many of them as bracket sets.
//! `--lang en|es` stores the app's language in `state.db`. `--startgg` connects a start.gg profile.
//! `--showcase <player name>` writes the journal for the download page's screenshots: that name for the player,
//! made-up gamer tags for opponents, and the 90 days ending at the last UTC midnight before now (or before
//! `--now-ms <UTC ms>`, the clock the screenshots are taken at), so no set is in the future; the newest set is a 3-2.
//! With `--live <empty folder>` it also writes there a set still being played at that clock (see `write_live_set`),
//! for the window gate to feed to the running app.
//! Made-up ids and names only.

#[path = "../tests/common/big.rs"]
mod big;
#[path = "../tests/common/brackets.rs"]
mod brackets;

use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use big::{write_big, write_live_set, BigSpec, Showcase, BIG_SECOND, BIG_SELF, DAY_MS, FULL, FULL_SPLIT};
use journal_core::ids::LogTime;
use journal_store::paths::DataDir;
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::views::words::Lang;

fn main() {
    let out = std::env::args().nth(1).expect("usage: big_data_dir <empty folder> [--split] [--showcase <player name> [--now-ms <ms>] [--live <empty folder>]] [--lang en|es]");
    let split = std::env::args().any(|a| a == "--split");
    let mut spec = if split { FULL_SPLIT } else { FULL };
    let number = |name: &str| std::env::args().skip_while(|a| a != name).nth(1).map(|n| n.parse().expect("a number of sets or games"));
    spec.sets = number("--sets").unwrap_or(spec.sets);
    spec.games = number("--games").unwrap_or(spec.games);
    let mut live_at_ms = None;
    if let Some(player) = std::env::args().skip_while(|a| a != "--showcase").nth(1) {
        let now_ms = match std::env::args().skip_while(|a| a != "--now-ms").nth(1) {
            Some(ms) => ms.parse().expect("--now-ms is a number of ms"),
            None => i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap(),
        };
        let showcase = Showcase { until_ms: now_ms.div_euclid(DAY_MS) * DAY_MS, player: Box::leak(player.into_boxed_str()) };
        spec = BigSpec { showcase: Some(showcase), ..spec };
        live_at_ms = Some(now_ms);
    }
    let lang = std::env::args().skip_while(|a| a != "--lang").nth(1).map(|l| Lang::parse(&l).expect("--lang is en or es"));
    let root = Path::new(&out);
    if root.join("journal.db").exists() || root.join("raw").exists() {
        panic!("{out} already holds a data folder; give an empty one");
    }
    let data = DataDir::at(root);
    let written = Instant::now();
    let counts = write_big(&data, &spec);
    if let Some(side) = std::env::args().skip_while(|a| a != "--live").nth(1) {
        write_live_set(Path::new(&side), &spec, live_at_ms.expect("--live needs --showcase"));
    }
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
    match number("--brackets") {
        Some(count) => brackets::mark_many(&data, count),
        None => brackets::mark(&data),
    }
    if std::env::args().any(|a| a == "--startgg") {
        brackets::connect(&data, None);
    }
    eprintln!(
        "sets {}, games {} ({} pending), written in {write_ms} ms, rebuild {rebuild_ms} ms, into {out}",
        counts.sets, counts.games, counts.pending
    );
}
