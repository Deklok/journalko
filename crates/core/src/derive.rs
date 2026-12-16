//! Values derived from one set's normalized games.
use crate::summary::{GameRecord, TeamRecord};

/// Score of one set as (my wins, their wins).
pub fn score(games: &[GameRecord]) -> (u32, u32) {
    let mine = games.iter().filter(|g| g.won).count() as u32;
    (mine, games.len() as u32 - mine)
}

/// Per game: true when either side's set of champions or its fuse differs from the previous game.
/// Expects one set's games sorted by `started_at`.
pub fn swaps(games: &[GameRecord]) -> Vec<bool> {
    games
        .iter()
        .enumerate()
        .map(|(i, g)| match i.checked_sub(1).and_then(|p| games.get(p)) {
            Some(prev) => !same_team(&prev.me, &g.me) || !same_team(&prev.them, &g.them),
            None => false,
        })
        .collect()
}

/// Same fuse and the same champions playing, in any order.
fn same_team(a: &TeamRecord, b: &TeamRecord) -> bool {
    a.fuse == b.fuse
        && a.played().all(|x| b.played().any(|y| y.champ == x.champ))
        && b.played().all(|y| a.played().any(|x| x.champ == y.champ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{GameId, Guid, SeriesId};
    use crate::roster::{Named, Roster};
    use crate::summary::{ChampRecord, Lobby, Stats, normalize_summary};
    use std::collections::BTreeMap;

    const FIXTURE_SELF: &str = "00000000-0000-5000-8000-000000000001";

    fn load_sets() -> BTreeMap<String, Vec<GameRecord>> {
        let dir = format!("{}/../../fixtures/summaries", env!("CARGO_MANIFEST_DIR"));
        let roster = Roster::bundled();
        let mut sets: BTreeMap<String, Vec<GameRecord>> = BTreeMap::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let g = normalize_summary(&text, FIXTURE_SELF, &roster)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            sets.entry(g.series.0.clone()).or_default().push(g);
        }
        for games in sets.values_mut() {
            games.sort_by(|a, b| a.started_at.cmp(&b.started_at));
        }
        sets
    }

    fn set_starting<'a>(sets: &'a BTreeMap<String, Vec<GameRecord>>, prefix: &str) -> &'a [GameRecord] {
        let mut found = sets.iter().filter(|(id, _)| id.starts_with(prefix));
        let (_, games) = found.next().unwrap_or_else(|| panic!("no series {prefix}"));
        assert!(found.next().is_none(), "prefix {prefix} is ambiguous");
        games
    }

    #[test]
    fn scores_match_the_captured_sets() {
        let expected = [
            ("a77ea608", 5, (5, 0)),
            ("ed8451e9", 22, (9, 13)),
            ("e248ef72", 2, (2, 0)),
            ("d64f49f6", 4, (3, 1)),
            ("04aa6bc5", 11, (6, 5)),
            ("38be9dd0", 16, (8, 8)),
        ];
        let sets = load_sets();
        assert_eq!(sets.len(), 6);
        for (prefix, count, pair) in expected {
            let games = set_starting(&sets, prefix);
            assert_eq!(games.len(), count, "{prefix} game count");
            assert_eq!(score(games), pair, "{prefix} score");
        }
    }

    #[test]
    fn the_long_set_has_exactly_one_swap_at_game_four() {
        let sets = load_sets();
        let s = swaps(set_starting(&sets, "ed8451e9"));
        assert_eq!(s.len(), 22);
        let true_at: Vec<usize> = s.iter().enumerate().filter(|(_, &b)| b).map(|(i, _)| i).collect();
        assert_eq!(true_at, vec![3]);
    }

    #[test]
    fn empty_and_single_game_sets() {
        assert_eq!(score(&[]), (0, 0));
        assert!(swaps(&[]).is_empty());
        let one = [synth(true, &["a", "b"], &["c", "d"])];
        assert_eq!(score(&one), (1, 0));
        assert_eq!(swaps(&one), vec![false]);
    }

    fn named(slug: &str) -> Named {
        Named::Known { slug: slug.to_string(), name: slug.to_string() }
    }

    fn team(slugs: &[&str]) -> TeamRecord {
        TeamRecord {
            fuse: named("fuse"),
            rounds_won: 0,
            players: vec![],
            champs: slugs
                .iter()
                .map(|s| ChampRecord {
                    champ: named(s),
                    player: 0,
                    seconds: 0,
                    stats: Stats { damage: 0, clean_hits: 0, punish_hits: 0, max_combo: 0, throws: 0, blocked: 0, saves: 0 },
                    special: vec![],
                })
                .collect(),
        }
    }

    fn synth(won: bool, mine: &[&str], theirs: &[&str]) -> GameRecord {
        GameRecord {
            game: GameId(String::new()),
            series: SeriesId(String::new()),
            started_at: String::new(),
            length_s: 0,
            lobby: Lobby::Casual,
            won,
            me: team(mine),
            them: team(theirs),
        }
    }

    #[test]
    fn same_champions_in_a_different_order_is_not_a_swap() {
        let games = [synth(true, &["a", "b"], &["c", "d"]), synth(false, &["b", "a"], &["d", "c"])];
        assert_eq!(swaps(&games), vec![false, false]);
    }

    /// JUG-them
    #[test]
    fn jug_them_another_second_champion_on_juggernaut_is_not_a_swap() {
        let mut games = [synth(true, &["warwick", "sett"], &["ahri", "vi"]), synth(true, &["warwick", "lux"], &["ahri", "ekko"])];
        assert_eq!(swaps(&games), vec![false, true]);
        for g in &mut games {
            (g.me.fuse, g.them.fuse) = (named("juggernaut"), named("juggernaut"));
        }
        assert_eq!(swaps(&games), vec![false, false]);
        games[1].them.champs.swap(0, 1);
        assert_eq!(swaps(&games), vec![false, true], "another point is");
    }

    #[test]
    fn a_change_on_only_my_side_is_a_swap() {
        let games = [synth(true, &["a", "b"], &["c", "d"]), synth(true, &["a", "x"], &["c", "d"])];
        assert_eq!(swaps(&games), vec![false, true]);
    }

    #[test]
    fn a_change_on_only_their_side_is_a_swap() {
        let games = [synth(true, &["a", "b"], &["c", "d"]), synth(true, &["a", "b"], &["c", "y"])];
        assert_eq!(swaps(&games), vec![false, true]);
    }

    #[test]
    fn a_fuse_change_on_only_my_side_is_a_swap() {
        let mut games = [synth(true, &["a", "b"], &["c", "d"]), synth(true, &["a", "b"], &["c", "d"])];
        games[1].me.fuse = named("another fuse");
        assert_eq!(swaps(&games), vec![false, true]);
    }

    #[test]
    fn a_fuse_change_on_only_their_side_is_a_swap() {
        let mut games = [synth(true, &["a", "b"], &["c", "d"]), synth(true, &["a", "b"], &["c", "d"])];
        games[1].them.fuse = named("another fuse");
        assert_eq!(swaps(&games), vec![false, true]);
    }

    #[test]
    fn unknown_champions_compare_by_guid_and_empty_teams_do_not_panic() {
        let mut g1 = synth(true, &[], &[]);
        let mut g2 = synth(true, &[], &[]);
        let u = Named::Unknown(Guid::parse("0123456789abcdef0123456789abcdef").unwrap());
        for g in [&mut g1, &mut g2] {
            g.me.champs.push(ChampRecord {
                champ: u.clone(),
                player: 0,
                seconds: 0,
                stats: Stats { damage: 0, clean_hits: 0, punish_hits: 0, max_combo: 0, throws: 0, blocked: 0, saves: 0 },
                special: vec![],
            });
        }
        assert_eq!(swaps(&[g1, g2]), vec![false, false]);
    }

    #[test]
    fn two_different_unknown_champions_on_one_side_are_a_swap() {
        let unknown = |hex: &str| Named::Unknown(Guid::parse(hex).unwrap());
        let mut g1 = synth(true, &["a"], &["c"]);
        let mut g2 = synth(true, &["a"], &["c"]);
        g1.me.champs[0].champ = unknown("0123456789abcdef0123456789abcdef");
        g2.me.champs[0].champ = unknown("fedcba9876543210fedcba9876543210");
        assert_eq!(swaps(&[g1, g2]), vec![false, true]);
    }

    #[test]
    fn a_team_that_shrinks_is_a_swap() {
        let games = [synth(true, &["a", "b"], &["c", "d"]), synth(true, &["a"], &["c", "d"])];
        assert_eq!(swaps(&games), vec![false, true]);
    }
}
