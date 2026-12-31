//! Times every view on a data folder, to check that every sort, filter or range change answers without a
//! visible wait: `cargo run -p journal-store --release --example time_views -- <data folder>`.
//! Each call runs 20 times; the median and the worst time of each are printed. Read only. With `--cold` after the folder, every
//! call opens a fresh reader first (and the time includes the open), as each command of the app does.
//! With `--mode <mode>` Characters and Rivals are timed on that mode's sets alone.

use std::path::Path;
use std::time::Instant;

use journal_core::ids::LogTime;
use journal_store::views::{CharSort, HistoryFilter, HomeWindow, Range, Reader, RivalSort, TourneySort, TrainingWindow, LAB_PAGE};

const RUNS: usize = 20;
const DAY: i64 = 86_400_000;

fn worst(label: &str, mut f: impl FnMut()) -> u128 {
    let mut times = [0; RUNS];
    for time in &mut times {
        let started = Instant::now();
        f();
        *time = started.elapsed().as_micros();
    }
    times.sort_unstable();
    let (median, worst) = (times[RUNS / 2], times[RUNS - 1]);
    println!("{label:<40} median {:>8.2} ms, worst {:>8.2} ms", median as f64 / 1000.0, worst as f64 / 1000.0);
    worst
}

fn main() {
    let dir = std::env::args().nth(1).expect("usage: time_views <data folder> [--cold] [--mode <mode>]");
    let cold = std::env::args().any(|a| a == "--cold");
    let mode = std::env::args().skip_while(|a| a != "--mode").nth(1);
    let path = Path::new(&dir).join("journal.db");
    println!("{}", if cold { "cold: a fresh reader per call" } else { "warm: one reader for every call" });
    let accounts = Reader::open(&path).unwrap().expect("a current, complete journal.db").accounts().unwrap();
    let mut worst_of_all = 0;
    for account in &accounts {
        println!("\naccount {} ({}), {} in the journal", account.label, account.id, accounts.len());
        worst_of_all = worst_of_all.max(time_account(&path, cold, &account.id, mode.as_deref()));
    }
    println!("\nworst of every call on every account: {:.2} ms", worst_of_all as f64 / 1000.0);
}

/// Times every view for one account; returns the worst time of any call, in microseconds.
fn time_account(path: &Path, cold: bool, account: &str, mode: Option<&str>) -> u128 {
    let reader = Reader::open(path).unwrap().expect("a current, complete journal.db");
    reader.use_account(account).unwrap();
    let run = |f: &mut dyn FnMut(&Reader)| {
        if cold {
            // What a command of the app does: open, go to the account asked for, answer.
            let fresh = Reader::open(path).unwrap().unwrap();
            fresh.use_account(account).unwrap();
            f(&fresh);
        } else {
            f(&reader);
        }
    };
    // The newest set's day (UTC) is "today"; its week starts on the Monday before.
    let newest = reader.history_page(None, 1, LogTime(0), &HistoryFilter::default()).unwrap().rows[0].started_at_ms;
    let today = newest.div_euclid(DAY) * DAY;
    // 1970-01-01 was a Thursday: days since a Monday = (days + 3) mod 7.
    let monday = today - ((today / DAY + 3).rem_euclid(7)) * DAY;
    let window = HomeWindow { today: (today, today + DAY), week: (0..8).map(|i| monday + i * DAY).collect() };
    let now = LogTime(today + DAY);
    let most = reader.characters(CharSort::Games, mode).unwrap().roster[0].face.slug.clone();

    let mut all = Vec::new();
    all.push(worst("history_page (no filter, 50)", || run(&mut |r| {
        r.history_page(None, 50, now, &HistoryFilter::default()).unwrap();
    })));
    let sets = reader.history_page(None, u32::MAX - 1, now, &HistoryFilter::default()).unwrap().rows;
    let longest = sets.iter().max_by_key(|row| row.games).unwrap();
    all.push(worst(&format!("set_detail (the longest, {} games)", longest.games), || run(&mut |r| {
        r.set_detail(&longest.series_id).unwrap();
    })));
    all.push(worst("home", || run(&mut |r| {
        r.home(&window, None, now).unwrap();
    })));
    all.push(worst("team_list", || run(&mut |r| {
        r.team_list(None).unwrap();
    })));
    for (name, sort) in [("games", CharSort::Games), ("sets", CharSort::Sets), ("winrate", CharSort::Winrate), ("time", CharSort::Time), ("recent", CharSort::Recent)] {
        all.push(worst(&format!("characters ({name})"), || run(&mut |r| {
            r.characters(sort, mode).unwrap();
        })));
    }
    for (name, range) in [("7d", Range::Days7), ("30d", Range::Days30), ("all", Range::All)] {
        all.push(worst(&format!("character_detail ({most}, {name})"), || run(&mut |r| {
            r.character_detail(&most, range, now, mode).unwrap();
        })));
    }
    for (name, sort) in [("games", RivalSort::Games), ("sets", RivalSort::Sets), ("winrate", RivalSort::Winrate), ("recent", RivalSort::Recent)] {
        for (all_name, everyone) in [("cut", false), ("all", true)] {
            all.push(worst(&format!("rivals ({name}, {all_name})"), || run(&mut |r| {
                r.rivals(sort, everyone, None, mode).unwrap();
            })));
        }
    }
    let everyone = reader.rivals(RivalSort::Games, true, None, mode).unwrap().rivals;
    let top = everyone.first().expect("at least one rival").id.clone();
    let search = everyone.first().map(|r| r.name.chars().take(4).collect::<String>()).unwrap_or_default();
    all.push(worst(&format!("rivals (search \"{search}\")"), || run(&mut |r| {
        r.rivals(RivalSort::Games, false, Some(&search), mode).unwrap();
    })));
    let one_set = everyone.iter().rev().find(|r| r.sets == "1 set").map(|r| r.id.clone()).unwrap_or_else(|| everyone.last().unwrap().id.clone());
    for (who, id) in [("top", &top), ("one set", &one_set)] {
        for (name, range) in [("7d", Range::Days7), ("30d", Range::Days30), ("all", Range::All)] {
            all.push(worst(&format!("rival_detail ({who}, {name})"), || run(&mut |r| {
                r.rival_detail(id, range, now, mode).unwrap();
            })));
        }
    }
    for (name, sort) in [("recent", TourneySort::Recent), ("winrate", TourneySort::Winrate)] {
        all.push(worst(&format!("tournaments ({name})"), || run(&mut |r| {
            r.tournaments(sort).unwrap();
        })));
    }
    all.push(worst("tournament_detail (all of them)", || run(&mut |r| {
        r.tournament_detail(None, None, now).unwrap();
    })));
    let training_window = TrainingWindow { week: (monday, monday + 7 * DAY), month: (0..=30).map(|i| today - 29 * DAY + i * DAY).collect() };
    for (name, range) in [("7d", Range::Days7), ("30d", Range::Days30), ("all", Range::All)] {
        all.push(worst(&format!("training ({name})"), || run(&mut |r| {
            r.training(range, &training_window, None, now, LogTime(0)).unwrap();
        })));
    }
    all.push(worst("lab_sessions (first page)", || run(&mut |r| {
        r.lab_sessions(None, LAB_PAGE).unwrap();
    })));
    let oldest_page = {
        let mut before = None;
        loop {
            let page = reader.lab_sessions(before, LAB_PAGE).unwrap();
            match page.next_before {
                Some(b) => before = Some(b),
                None => break before,
            }
        }
    };
    all.push(worst("lab_sessions (last page)", || run(&mut |r| {
        r.lab_sessions(oldest_page, LAB_PAGE).unwrap();
    })));
    let worst_here = *all.iter().max().unwrap();
    println!("worst of all: {:.2} ms", worst_here as f64 / 1000.0);
    worst_here
}
