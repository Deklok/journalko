//! Replays every captured game log and cross-checks the result against the captured summaries.

mod common;

use std::collections::{BTreeMap, HashSet};

use common::{all_stories, describe_anomaly, repo_root, stories_for};
use journal_core::machine::set::{ClosedSet, SetEnd};
use journal_core::machine::tracker::{Story, StoryKind};
use journal_core::log::{GameResult, Slot};
use journal_core::roster::Roster;
use journal_core::summary::normalize_summary;

const OWNER: &str = "00000000-0000-5000-8000-000000000001";

fn flat() -> Vec<Story> {
    all_stories().into_iter().flat_map(|(_, s)| s).collect()
}

fn closed_sets(stories: &[Story]) -> Vec<&ClosedSet> {
    stories
        .iter()
        .filter_map(|s| match &s.kind {
            StoryKind::SetClosed(c) => Some(c),
            StoryKind::GameStarted { .. }
            | StoryKind::GameEnded { .. }
            | StoryKind::FetchWanted { .. }
            | StoryKind::SetAbandoned { .. }
            | StoryKind::SetDropped { .. }
            | StoryKind::LabGame(_)
            | StoryKind::Anomaly { .. } => None,
        })
        .collect()
}

fn set_by_prefix<'a>(stories: &'a [Story], prefix: &str) -> &'a ClosedSet {
    let found: Vec<&ClosedSet> =
        closed_sets(stories).into_iter().filter(|c| c.series.0.starts_with(prefix)).collect();
    assert_eq!(found.len(), 1, "exactly one closed set starts with {prefix}");
    found[0]
}

#[test]
fn totals_across_all_fixture_logs() {
    let per_file = all_stories();
    assert_eq!(per_file.len(), 14, "fourteen fixture logs");

    let anomalies: Vec<String> = per_file
        .iter()
        .flat_map(|(file, stories)| stories.iter().map(move |s| describe_anomaly(file, &s.kind)))
        .filter(|d| !d.is_empty())
        .collect();
    assert!(anomalies.is_empty(), "anomalies:\n{}", anomalies.join("\n"));

    let stories: Vec<Story> = per_file.into_iter().flat_map(|(_, s)| s).collect();
    let closed = closed_sets(&stories);
    let count_end = |end: SetEnd| closed.iter().filter(|c| c.end == end).count();
    assert_eq!(closed.len(), 33);
    assert_eq!(count_end(SetEnd::AfterGame), 31);
    assert_eq!(count_end(SetEnd::MidGame), 2);
    assert_eq!(count_end(SetEnd::Interrupted), 0);
    let abandoned = stories.iter().filter(|s| matches!(s.kind, StoryKind::SetAbandoned { .. })).count();
    assert_eq!(abandoned, 1);
    assert_eq!(closed.iter().map(|c| c.games.len()).sum::<usize>(), 148);
    let fetches = stories.iter().filter(|s| matches!(s.kind, StoryKind::FetchWanted { .. })).count();
    assert_eq!(fetches, 148);
}

#[test]
fn the_long_set_reads_correctly() {
    let stories = flat();
    let set = set_by_prefix(&stories, "ed8451e9");
    assert_eq!(set.games.len(), 22);
    assert_eq!(set.end, SetEnd::AfterGame);
    let changed: Vec<u32> =
        set.games.iter().filter(|g| g.options_changed_before).map(|g| g.index).collect();
    assert_eq!(changed, vec![4]);
}

#[test]
fn the_two_mid_game_endings_are_disconnects() {
    let stories = flat();
    for prefix in ["d2671c50", "6306d3e5"] {
        let set = set_by_prefix(&stories, prefix);
        assert_eq!(set.games.len(), 5, "{prefix}");
        assert_eq!(set.end, SetEnd::MidGame, "{prefix}");
        let (last, others) = set.games.split_last().unwrap();
        assert_eq!(last.result, Some(GameResult::Disconnect), "{prefix}");
        for g in others {
            assert_eq!(g.result, Some(GameResult::Complete), "{prefix} game {}", g.index);
        }
    }
}

fn summaries() -> Vec<(String, String)> {
    let dir = repo_root().join("fixtures").join("summaries");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| (common::file_name(&p), std::fs::read_to_string(p).unwrap()))
        .collect()
}

fn ids_of(json: &str) -> (String, String) {
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    let game = v["GameInfo"]["GameID"].as_str().unwrap().to_lowercase();
    let series = v["SeriesInfo"]["SeriesID"].as_str().unwrap().to_lowercase();
    (game, series)
}

#[test]
fn every_captured_summary_belongs_to_a_tracked_game() {
    let stories = flat();
    let fetched: HashSet<&str> = stories
        .iter()
        .filter_map(|s| match &s.kind {
            StoryKind::FetchWanted { game } => Some(game.0.as_str()),
            StoryKind::GameStarted { .. }
            | StoryKind::GameEnded { .. }
            | StoryKind::SetClosed(_)
            | StoryKind::SetAbandoned { .. }
            | StoryKind::SetDropped { .. }
            | StoryKind::LabGame(_)
            | StoryKind::Anomaly { .. } => None,
        })
        .collect();
    let in_set: HashSet<(&str, &str)> = closed_sets(&stories)
        .into_iter()
        .flat_map(|c| c.games.iter().map(move |g| (g.game.0.as_str(), c.series.0.as_str())))
        .collect();

    let all = summaries();
    assert_eq!(all.len(), 60);
    for (name, json) in &all {
        let (game, series) = ids_of(json);
        assert!(fetched.contains(game.as_str()), "{name}: game {game} has no FetchWanted");
        assert!(
            in_set.contains(&(game.as_str(), series.as_str())),
            "{name}: game {game} is not in a closed set of series {series}"
        );
    }
}

#[test]
fn summaries_and_log_agree_on_game_order() {
    let stories = flat();
    let roster = Roster::bundled();
    let mut records = BTreeMap::new();
    for (name, json) in summaries() {
        let rec = normalize_summary(&json, OWNER, &roster)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        records.insert(rec.game.0.clone(), rec);
    }

    let mut checked = 0;
    for set in closed_sets(&stories) {
        let covered: Option<Vec<_>> = set.games.iter().map(|g| records.get(&g.game.0)).collect();
        let Some(mut recs) = covered else { continue };
        for r in &recs {
            assert_eq!(r.series, set.series, "summary {} names another series", r.game.0);
        }
        recs.sort_by(|a, b| a.started_at.cmp(&b.started_at));
        let by_time: Vec<&str> = recs.iter().map(|r| r.game.0.as_str()).collect();
        let by_log: Vec<&str> = set.games.iter().map(|g| g.game.0.as_str()).collect();
        assert_eq!(by_time, by_log, "set {}", set.series.0);
        checked += 1;
    }
    assert_eq!(checked, 6, "six closed sets are fully covered by summaries");
}

#[test]
fn story_snapshots() {
    for path in common::log_files() {
        let name = common::file_name(&path);
        let name = name.trim_end_matches(".kept.log.gz");
        insta::assert_yaml_snapshot!(name, stories_for(&path));
    }
}

/// The picks a game starts with come from log lines that only appear when a pick changes, so they
/// persist across games. This pins that rule against real data: for every captured summary, the
/// picks on that game's `GameStarted` story name the self team's champions and fuse on one side
/// (point and assist slots). The log does not say which side is the local player (it is the left
/// side in some games and the right side in others), so the summary decides: one side must match
/// exactly, as sets of ids, the other side must have no picks at all, and this must hold for every captured summary.
#[test]
fn log_picks_match_the_summaries() {
    use std::collections::BTreeSet;
    let stories = flat();
    let roster = Roster::bundled();
    let all = summaries();
    assert_eq!(all.len(), 60);
    let mut mismatches = Vec::new();
    let (mut left, mut right) = (0, 0);
    for (name, json) in &all {
        let rec = normalize_summary(json, OWNER, &roster).unwrap_or_else(|e| panic!("{name}: {e}"));
        let picks = stories
            .iter()
            .find_map(|s| match &s.kind {
                StoryKind::GameStarted { game, picks, .. } if *game == rec.game => Some(picks),
                StoryKind::GameStarted { .. }
                | StoryKind::GameEnded { .. }
                | StoryKind::FetchWanted { .. }
                | StoryKind::SetClosed(_)
                | StoryKind::SetAbandoned { .. }
                | StoryKind::SetDropped { .. }
                | StoryKind::LabGame(_)
                | StoryKind::Anomaly { .. } => None,
            })
            .unwrap_or_else(|| panic!("{name}: no GameStarted story"));
        let summary_champs: BTreeSet<String> = rec.me.champs.iter().map(|c| format!("{:?}", c.champ)).collect();
        let summary_fuse = format!("{:?}", rec.me.fuse);
        let side_matches = |a: Slot, b: Slot| {
            let champs: BTreeSet<String> = [a, b]
                .iter()
                .filter_map(|slot| picks.champions.get(slot))
                .map(|g| format!("{:?}", roster.champion(g)))
                .collect();
            let fuses: BTreeSet<String> = [a, b]
                .iter()
                .filter_map(|slot| picks.modifiers.get(slot))
                .map(|g| format!("{:?}", roster.fuse(g)))
                .collect();
            champs == summary_champs && fuses == BTreeSet::from([summary_fuse.clone()])
        };
        let side_is_empty = |a: Slot, b: Slot| {
            [a, b].iter().all(|slot| !picks.champions.contains_key(slot) && !picks.modifiers.contains_key(slot))
        };
        if side_matches(Slot::LeftPoint, Slot::LeftAssist) {
            left += 1;
            if !side_is_empty(Slot::RightPoint, Slot::RightAssist) {
                mismatches.push(format!("{name}: the other side has picks"));
            }
        } else if side_matches(Slot::RightPoint, Slot::RightAssist) {
            right += 1;
            if !side_is_empty(Slot::LeftPoint, Slot::LeftAssist) {
                mismatches.push(format!("{name}: the other side has picks"));
            }
        } else {
            mismatches.push(name.clone());
        }
    }
    assert!(mismatches.is_empty(), "{} of 60 differ:\n{}", mismatches.len(), mismatches.join("\n"));
    assert_eq!(left + right, 60);
}
