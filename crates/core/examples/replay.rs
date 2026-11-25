//! Replays one kept game log through the tracker and prints the stories it tells.
//!
//! Usage: cargo run -p journal-core --example replay -- <path to .kept.log or .kept.log.gz>
//!
//! Raw log lines are never printed; ids are shortened to their first 8 characters.

use std::io::Read;

use journal_core::ids::LogTime;
use journal_core::log::{parse_line, GameResult};
use journal_core::machine::set::SetEnd;
use journal_core::machine::tracker::{Story, StoryKind, Tracker};

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: replay <path to .kept.log or .kept.log.gz>");
        std::process::exit(2);
    };
    let text = match read_text(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            std::process::exit(1);
        }
    };

    let mut tracker = Tracker::new();
    let mut stories: Vec<Story> = Vec::new();
    let mut last = LogTime(0);
    for line in text.split('\n') {
        if let Some(event) = parse_line(line) {
            last = event.at;
            let (next, out) = tracker.feed(event);
            tracker = next;
            stories.extend(out);
        }
    }
    // The file is one game process, launch to exit: the log ends where the game did.
    let (_, out) = tracker.rotated(last);
    stories.extend(out);

    let mut totals = Totals::default();
    for story in &stories {
        println!("{} {}", iso(story.at), describe(&story.kind, &mut totals));
    }
    println!(
        "totals: sets closed {} (after game {}, mid game {}, interrupted {}), abandoned {}, games {}, fetches {}, anomalies {}",
        totals.after + totals.mid + totals.interrupted,
        totals.after,
        totals.mid,
        totals.interrupted,
        totals.abandoned,
        totals.games,
        totals.fetches,
        totals.anomalies,
    );
}

#[derive(Default)]
struct Totals {
    after: usize,
    mid: usize,
    interrupted: usize,
    abandoned: usize,
    games: usize,
    fetches: usize,
    anomalies: usize,
}

fn read_text(path: &str) -> std::io::Result<String> {
    let mut text = String::new();
    let file = std::fs::File::open(path)?;
    if path.ends_with(".gz") {
        flate2::read::GzDecoder::new(file).read_to_string(&mut text)?;
    } else {
        std::io::BufReader::new(file).read_to_string(&mut text)?;
    }
    Ok(text)
}

fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

fn result_name(r: &GameResult) -> String {
    match r {
        GameResult::Complete => "Complete".to_string(),
        GameResult::Disconnect => "Disconnect".to_string(),
        GameResult::EndRequested => "EndRequested".to_string(),
        GameResult::SpectateCleanup => "SpectateCleanup".to_string(),
        GameResult::UnhandledTickManagerShutdown => "UnhandledTickManagerShutdown".to_string(),
        GameResult::GvsFailure => "GvsFailure".to_string(),
        GameResult::Other(_) => "Other".to_string(),
    }
}

fn end_name(e: SetEnd) -> &'static str {
    match e {
        SetEnd::AfterGame => "AfterGame",
        SetEnd::MidGame => "MidGame",
        SetEnd::Interrupted => "Interrupted",
    }
}

fn describe(kind: &StoryKind, t: &mut Totals) -> String {
    match kind {
        StoryKind::GameStarted { series, game, index, .. } => {
            format!("GameStarted   series {} game {} #{index}", short(&series.0), short(&game.0))
        }
        StoryKind::GameEnded { series, game, result } => {
            format!("GameEnded     series {} game {} {}", short(&series.0), short(&game.0), result_name(result))
        }
        StoryKind::FetchWanted { game } => {
            t.fetches += 1;
            format!("FetchWanted   game {}", short(&game.0))
        }
        StoryKind::SetClosed(c) => {
            match c.end {
                SetEnd::AfterGame => t.after += 1,
                SetEnd::MidGame => t.mid += 1,
                SetEnd::Interrupted => t.interrupted += 1,
            }
            t.games += c.games.len();
            format!("SetClosed     series {} {} games, ended {}", short(&c.series.0), c.games.len(), end_name(c.end))
        }
        StoryKind::SetAbandoned { series } => {
            t.abandoned += 1;
            format!("SetAbandoned  series {}", short(&series.0))
        }
        StoryKind::SetDropped { series, games } => {
            format!("SetDropped    series {} {} games (cabinet training)", short(&series.0), games.len())
        }
        StoryKind::LabGame(g) => {
            format!("LabGame       game {} wall {} ms, active {} ms", short(&g.game.0), g.wall_ms, g.active_ms)
        }
        StoryKind::Anomaly { machine, state, .. } => {
            t.anomalies += 1;
            format!("Anomaly       {machine} machine in state {state}")
        }
    }
}

/// Unix milliseconds to `YYYY-MM-DDTHH:MM:SS.mmmZ` (UTC).
fn iso(at: LogTime) -> String {
    let ms = at.0.rem_euclid(1000);
    let secs = at.0.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // civil-from-days (proleptic Gregorian), days since 1970-01-01
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
