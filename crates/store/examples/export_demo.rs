//! Writes the demo's games, `games.en.json` and `games.es.json`, into a folder:
//! `cargo run -p journal-store --release --example export_demo -- <out dir> [--now-ms <UTC ms>]`.
//! The demo's now is the last Sunday 22:00 UTC before `--now-ms` (default: this moment). Made-up ids and names only.

#[path = "../tests/common/big.rs"]
mod big;
#[path = "../tests/common/brackets.rs"]
mod brackets;
#[path = "../tests/common/demo.rs"]
mod demo;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use demo::{demo_now, Demo};
use journal_store::views::words::Lang;

fn main() {
    let out = std::env::args().nth(1).expect("usage: export_demo <out dir> [--now-ms <ms>]");
    let clock = match std::env::args().skip_while(|a| a != "--now-ms").nth(1) {
        Some(ms) => ms.parse().expect("--now-ms is a number of ms"),
        None => i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap(),
    };
    let demo = Demo::new(demo_now(clock));
    std::fs::create_dir_all(&out).unwrap();
    for lang in [Lang::En, Lang::Es] {
        let path = Path::new(&out).join(format!("games.{}.json", lang.key()));
        let text = serde_json::to_string(&demo.file(lang)).unwrap();
        std::fs::write(&path, &text).unwrap();
        eprintln!("{}: {} bytes", path.display(), text.len());
    }
}
