//! The lab machine on every fixture log must match the reference timings from an earlier prototype
//! to the millisecond (the numbers held in `REFERENCE` below, computed on the same logs).

mod common;

use std::collections::BTreeMap;

use common::all_stories;
use journal_core::machine::lab::LabGame;
use journal_core::machine::tracker::StoryKind;
use journal_core::roster::{Named, Roster};

/// (series prefix, game start ms, point, assist, fuse, wall ms, active ms) from the reference timings.
const REFERENCE: [(&str, i64, &str, &str, &str, i64, i64); 15] = [
    ("920f3a68", 1_793_666_081_113, "Lux", "Thresh", "2X Assist", 1_050_619, 785_821),
    ("e60e266d", 1_793_749_551_456, "Lux", "Thresh", "2X Assist", 1_389_951, 1_378_099),
    ("eccc1984", 1_793_754_780_726, "Lux", "Thresh", "2X Assist", 449_244, 441_729),
    ("eccc1984", 1_793_755_237_766, "Lux", "Thresh", "2X Assist", 2_351_520, 1_981_027),
    ("79d86614", 1_793_916_702_975, "Sett", "?", "Double Down", 645_139, 472_552),
    ("348eb2b7", 1_793_922_545_723, "Jinx", "Blitzcrank", "Double Down", 1_844_149, 1_733_563),
    ("348eb2b7", 1_793_924_395_894, "Jinx", "Blitzcrank", "Double Down", 489_431, 485_048),
    ("348eb2b7", 1_793_924_890_232, "Jinx", "Blitzcrank", "Double Down", 1_231_337, 256_405),
    ("12d54a7e", 1_794_080_647_293, "Lux", "Thresh", "2X Assist", 3_172_960, 2_761_895),
    ("4c88793b", 1_794_083_863_021, "Lux", "Thresh", "2X Assist", 93_707, 88_481),
    ("72887437", 1_794_101_955_530, "Lux", "Thresh", "2X Assist", 21_409, 18_997),
    ("59075bff", 1_794_110_714_367, "Lux", "Yasuo", "Double Down", 18_663, 10_397),
    ("59075bff", 1_794_110_739_735, "Lux", "Yasuo", "Double Down", 850_699, 835_621),
    ("0a416c73", 1_794_149_479_148, "Lux", "Thresh", "2X Assist", 1_867_797, 1_503_982),
    ("e2a6aec5", 1_794_153_491_141, "Lux", "Thresh", "2X Assist", 448_617, 106_491),
];

/// Team (point and assist names, lower case, sorted, `?` for none): (active ms, wall ms, games).
const TEAMS: [(&str, i64, i64, u32); 4] = [
    ("lux+thresh", 9_066_522, 10_845_824, 9),
    ("blitzcrank+jinx", 2_475_016, 3_564_917, 3),
    ("lux+yasuo", 846_018, 869_362, 2),
    ("?+sett", 472_552, 645_139, 1),
];

fn name(named: Named) -> String {
    match named {
        Named::Known { name, .. } => name,
        Named::Unknown(id) => format!("unknown {id:?}"),
    }
}

/// Every `LabGame` story of every fixture log, one per game id, oldest first.
fn lab_games() -> Vec<LabGame> {
    let mut by_game: BTreeMap<String, LabGame> = BTreeMap::new();
    for (_, stories) in all_stories() {
        for story in stories {
            if let StoryKind::LabGame(g) = story.kind {
                assert_eq!(story.at, g.ended_at, "a lab story is stamped with the game's end");
                by_game.entry(g.game.0.clone()).or_insert(g);
            }
        }
    }
    let mut games: Vec<LabGame> = by_game.into_values().collect();
    games.sort_by_key(|g| g.started_at);
    games
}

#[test]
fn the_fixtures_match_labtime() {
    let roster = Roster::bundled();
    let games = lab_games();
    let got: Vec<(String, i64, String, String, String, i64, i64)> = games
        .iter()
        .map(|g| {
            (
                g.series.0.chars().take(8).collect(),
                g.started_at.0,
                g.point.as_ref().map_or("?".to_string(), |p| name(roster.champion(p))),
                g.assist.as_ref().map_or("?".to_string(), |a| name(roster.champion(a))),
                g.fuse.as_ref().map_or("?".to_string(), |f| name(roster.fuse(f))),
                g.wall_ms,
                g.active_ms,
            )
        })
        .collect();
    let want: Vec<(String, i64, String, String, String, i64, i64)> = REFERENCE
        .iter()
        .map(|&(s, t, p, a, f, w, act)| (s.to_string(), t, p.to_string(), a.to_string(), f.to_string(), w, act))
        .collect();
    assert_eq!(got, want);

    let mut teams: BTreeMap<String, (i64, i64, u32)> = BTreeMap::new();
    for (_, _, p, a, _, wall, active) in &got {
        let mut pair = [p.to_lowercase(), a.to_lowercase()];
        pair.sort();
        let t = teams.entry(pair.join("+")).or_default();
        t.0 += active;
        t.1 += wall;
        t.2 += 1;
    }
    let want_teams: BTreeMap<String, (i64, i64, u32)> =
        TEAMS.iter().map(|&(k, a, w, n)| (k.to_string(), (a, w, n))).collect();
    assert_eq!(teams, want_teams);
    assert_eq!(teams.values().map(|t| t.0).sum::<i64>(), 12_860_108);
}

#[test]
fn no_online_set_of_the_fixtures_is_lab_time() {
    // Every fixture lab game belongs to an offline training series: none of the 33 sets' series.
    let sets: std::collections::HashSet<String> = all_stories()
        .into_iter()
        .flat_map(|(_, s)| s)
        .filter_map(|s| if let StoryKind::GameStarted { series, .. } = s.kind { Some(series.0) } else { None })
        .collect();
    assert!(!sets.is_empty());
    for g in lab_games() {
        assert!(!sets.contains(&g.series.0), "lab game {} is in an online set", g.game.0);
    }
}
