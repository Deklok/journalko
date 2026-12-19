//! Run machine: what is known about one run of the game as a whole. `step` is pure. The transition
//! table in `docs/machines/run.md` is generated from it by the `run_transition_table_matches_docs`
//! test.

use serde::Serialize;

use crate::log::RunFact;
use crate::region::RegionKey;

/// What a run knows about its region.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub enum RunRegion {
    /// No region line seen.
    #[default]
    Unknown,
    Known(RegionKey),
    /// Two different regions seen in one run. Treated as no region, for good.
    Conflicted,
}

/// What a run knows about who is signed in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub enum RunPlayer {
    #[default]
    Unknown,
    /// The player id of the run's first icon-generator line.
    Line(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RunFacts {
    pub region: RunRegion,
    pub player: RunPlayer,
    /// The app joined this run after it began, so it never saw the run's first lines.
    late: bool,
}

impl RunFacts {
    /// `late`: the app joined the run after it began. Such a run takes no player line, because the
    /// first one it sees is as likely someone else's as the signed-in player's.
    pub fn new(late: bool) -> RunFacts {
        RunFacts { region: RunRegion::Unknown, player: RunPlayer::Unknown, late }
    }

    /// The run's region, when exactly one was seen.
    pub fn region(&self) -> Option<&RegionKey> {
        match &self.region {
            RunRegion::Known(key) => Some(key),
            RunRegion::Unknown | RunRegion::Conflicted => None,
        }
    }

    /// The player id of the run's first player line.
    pub fn player(&self) -> Option<&str> {
        match &self.player {
            RunPlayer::Line(id) => Some(id),
            RunPlayer::Unknown => None,
        }
    }
}

pub fn step(state: RunFacts, fact: RunFact) -> RunFacts {
    match fact {
        RunFact::Region(seen) => {
            let region = match state.region {
                RunRegion::Unknown => RunRegion::Known(seen),
                RunRegion::Known(kept) if kept == seen => RunRegion::Known(kept),
                RunRegion::Known(_) | RunRegion::Conflicted => RunRegion::Conflicted,
            };
            RunFacts { region, player: state.player, late: state.late }
        }
        RunFact::Player(id) => {
            let player = match state.player {
                RunPlayer::Unknown if !state.late => RunPlayer::Line(id),
                kept @ (RunPlayer::Unknown | RunPlayer::Line(_)) => kept,
            };
            RunFacts { region: state.region, player, late: state.late }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(s: &str) -> RegionKey {
        RegionKey::parse(s).unwrap()
    }
    fn fed(keys: &[&str]) -> RunFacts {
        keys.iter().fold(RunFacts::default(), |s, key| step(s, RunFact::Region(k(key))))
    }

    const A: &str = "00000000-0000-5000-8000-000000000001";
    const B: &str = "00000000-0000-5000-8000-0000000000bb";
    fn player(id: &str) -> RunFact {
        RunFact::Player(id.to_string())
    }

    #[test]
    fn a_new_run_has_no_player() {
        assert_eq!(RunFacts::default().player(), None);
        assert_eq!(RunFacts::default(), RunFacts::new(false));
    }
    #[test]
    fn the_first_player_line_is_the_player() {
        assert_eq!(step(RunFacts::default(), player(A)).player(), Some(A));
    }
    #[test]
    fn later_player_lines_change_nothing() {
        assert_eq!(step(step(RunFacts::default(), player(A)), player(B)).player(), Some(A));
    }
    #[test]
    fn a_run_joined_late_takes_no_player() {
        assert_eq!(step(RunFacts::new(true), player(A)).player(), None);
    }
    #[test]
    fn a_run_joined_late_still_takes_a_region() {
        assert_eq!(step(RunFacts::new(true), RunFact::Region(k("eu"))).region(), Some(&k("eu")));
    }
    #[test]
    fn region_and_player_do_not_touch_each_other() {
        let both = step(step(RunFacts::default(), player(A)), RunFact::Region(k("eu")));
        assert_eq!((both.player(), both.region()), (Some(A), Some(&k("eu"))));
    }

    #[test]
    fn a_new_run_has_no_region() {
        assert_eq!(RunFacts::default().region(), None);
    }
    #[test]
    fn the_region_line_sets_it() {
        assert_eq!(fed(&["eu"]).region(), Some(&k("eu")));
    }
    #[test]
    fn the_same_region_again_changes_nothing() {
        assert_eq!(fed(&["eu", "eu"]), fed(&["eu"]));
    }
    #[test]
    fn two_different_regions_mean_none() {
        assert_eq!(fed(&["am", "eu"]).region, RunRegion::Conflicted);
        assert_eq!(fed(&["am", "eu"]).region(), None);
        assert_eq!(fed(&["am", "eu", "am"]).region, RunRegion::Conflicted); // it never recovers
    }

    const LEGEND: &str = "\
One run of the game is the time between the game being opened and being closed. It is one sign-in,
so it has one region. This machine holds what is known about a run as a whole.

The rules behind the table:

- The game writes one \"Looking For Affinity\" line when it starts, naming the region of the run
  (`am`, `eu` or `apac`). That line is the only source of a run's region.
- A run with no such line has no region. This happens when the game wrote none, or when the app's
  first look at a log found it not written in the last minute (the game was closed, so the app entered
  it at its end). A log written in the last minute is read from its first line.
- A run that shows two different regions has no region either, and stays that way: the app does not
  pick one.
- The first \"taking photo\" line of the game's icon generator in a run names the signed-in player.
  Only that first one is taken: later lines of that kind name other people (friends, players in the
  lobby) and change nothing.
- A run the app joined late, after the game had already started, takes no player at all: the first
  such line it would see is as likely someone else's.
- A game played in a run with a region is looked up on that region's server. A game with no region,
  or with a region the app has no server for, follows the Riot Client's answer: `NA` on the Americas
  server, `EUW1` on the Europe server; any other answer sends nothing.

How to read the columns:

- **Input**: the fact a log line stated. `Player(A)` and `Player(B)` are player lines carrying two
  different player ids.
- **Next state**: what the run knows afterwards.

States (a run's region and its player are tracked side by side):

- `region unknown`: no region line seen yet.
- `region am`: one region seen.
- `region conflicted`: two different regions seen. Treated as no region.
- `player unknown` / `player A`: whether the first player line has been seen.
- `joined late`: the app started after the game; this never changes during a run.
";

    fn state_label(s: &RunFacts) -> String {
        let region = match &s.region {
            RunRegion::Unknown => "region unknown".to_string(),
            RunRegion::Known(key) => format!("region {}", key.as_str()),
            RunRegion::Conflicted => "region conflicted".to_string(),
        };
        let player = match s.player() {
            None => "player unknown",
            Some(A) => "player A",
            Some(_) => "player B",
        };
        let late = if s.late { ", joined late" } else { "" };
        format!("{region}, {player}{late}")
    }

    fn render_table() -> String {
        let mut out = String::new();
        out.push_str("# Run machine: transition table\n\n");
        out.push_str(
            "Generated from `crates/core/src/machine/run.rs` by the `run_transition_table_matches_docs` test. \
             Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.\n\n",
        );
        out.push_str(LEGEND);
        let states = [
            RunFacts::default(),
            fed(&["am"]),
            fed(&["am", "eu"]),
            step(RunFacts::default(), player(A)),
            RunFacts::new(true),
        ];
        let inputs = [("Region(am)", RunFact::Region(k("am"))), ("Region(eu)", RunFact::Region(k("eu"))), ("Player(A)", player(A)), ("Player(B)", player(B))];
        for state in states {
            out.push_str(&format!("\n## {}\n\n", state_label(&state)));
            out.push_str("| Input | Next state |\n|---|---|\n");
            for (label, input) in &inputs {
                let next = step(state.clone(), input.clone());
                out.push_str(&format!("| {label} | {} |\n", state_label(&next)));
            }
        }
        out
    }

    #[test]
    fn run_transition_table_matches_docs() {
        let rendered = render_table();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/machines/run.md");
        if std::env::var("UPDATE_TABLES").as_deref() == Ok("1") {
            std::fs::write(&path, &rendered).unwrap();
            return;
        }
        let on_disk = std::fs::read_to_string(&path)
            .expect("docs/machines/run.md is missing: regenerate it (see the command in its first lines)")
            .replace("\r\n", "\n");
        assert_eq!(on_disk, rendered, "docs/machines/run.md is stale: regenerate it (see the command in its first lines)");
    }
}
