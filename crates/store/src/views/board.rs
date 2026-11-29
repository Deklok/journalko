//! The stat board of one game or of a whole set: cards, totals and the formatting of both.
use super::build::{face, fuse_text, lobby_text, name_of, team_faces};
use super::{Board, Card, Cell, GameFacts, HeaderPlayer, Lead, Names, StatRow};
use journal_core::roster::Named;
use journal_core::summary::{GameRecord, TeamRecord};

/// The recorded games a board adds up, in order.
pub(super) type Scope<'a> = [(&'a GameFacts, &'a GameRecord)];

const LABELS: [&str; 7] = [
    "Damage",
    "Hits",
    "Punishes",
    "Best combo",
    "Throws",
    "Dyn. saves",
    "Time active",
];
const COMBO: usize = 3;

/// One champion of one player, added up over the games in scope.
struct Total {
    player: usize,
    champ: Named,
    games: Vec<u32>,
    values: [u32; 7],
    special: Vec<(String, i64)>,
}

pub(super) fn board(scope: &Scope, whole: bool, set_games: usize, names: &Names) -> Board {
    let (_, last) = scope[scope.len() - 1];
    let mine = totals(scope, |r| &r.me);
    let theirs = totals(scope, |r| &r.them);
    let score = if whole {
        let wins = scope.iter().filter(|(_, r)| r.won).count() as u32;
        (wins, scope.len() as u32 - wins)
    } else {
        (last.me.rounds_won, last.them.rounds_won)
    };
    let meta = if whole {
        let n = scope.len();
        let count = format!("{n} {}", if n == 1 { "game" } else { "games" });
        match lobby_text(last) {
            Some(lobby) => format!("{lobby} · {count}"),
            None => count,
        }
    } else {
        let (game, _) = scope[0];
        format!("Game {} of {set_games} · {}", game.idx, clock(last.length_s))
    };
    let side_sum = |side: &[Total]| -> [u32; 7] {
        let mut sum = [0u32; 7];
        for t in side {
            for (i, v) in t.values.iter().enumerate() {
                sum[i] = join(i, sum[i], *v);
            }
        }
        sum
    };
    let (my_sum, their_sum) = (side_sum(&mine), side_sum(&theirs));
    let rows = (0..LABELS.len())
        .map(|i| StatRow {
            label: LABELS[i].to_string(),
            mine: format_value(i, my_sum[i]),
            theirs: format_value(i, their_sum[i]),
            lead: match my_sum[i].cmp(&their_sum[i]) {
                std::cmp::Ordering::Greater => Lead::Me,
                std::cmp::Ordering::Less => Lead::Them,
                std::cmp::Ordering::Equal => Lead::None,
            },
        })
        .collect();
    let mut left = cards(&mine, &last.me, scope.len(), whole, names);
    left.reverse();
    Board {
        score,
        meta,
        me: header(&last.me, names, false),
        them: header(&last.them, names, true),
        my_total_label: total_label(&last.me),
        their_total_label: total_label(&last.them),
        left,
        right: cards(&theirs, &last.them, scope.len(), whole, names),
        rows,
    }
}

fn total_label(team: &TeamRecord) -> String {
    if team.players.len() > 1 { "TEAM" } else { "TOTAL" }.to_string()
}

fn header(team: &TeamRecord, names: &Names, opposing: bool) -> Vec<HeaderPlayer> {
    team.players
        .iter()
        .enumerate()
        .map(|(i, p)| HeaderPlayer {
            name: name_of(names, &p.puuid),
            id: opposing.then(|| p.puuid.to_lowercase()),
            fuse: (i == 0).then(|| fuse_text(&team.fuse)),
            faces: team_faces(team, Some(i)),
        })
        .collect()
}

/// Champions in order of first appearance across the games.
fn totals(scope: &Scope, team: fn(&GameRecord) -> &TeamRecord) -> Vec<Total> {
    let mut out: Vec<Total> = Vec::new();
    for (game, record) in scope {
        for c in &team(record).champs {
            let at = match out.iter().position(|t| t.player == c.player && t.champ == c.champ) {
                Some(at) => at,
                None => {
                    out.push(Total {
                        player: c.player,
                        champ: c.champ.clone(),
                        games: Vec::new(),
                        values: [0; 7],
                        special: Vec::new(),
                    });
                    out.len() - 1
                }
            };
            let t = &mut out[at];
            t.games.push(game.idx);
            let s = &c.stats;
            let values = [s.damage, s.clean_hits, s.punish_hits, s.max_combo, s.throws, s.saves, c.seconds];
            for (i, v) in values.into_iter().enumerate() {
                t.values[i] = join(i, t.values[i], v);
            }
            for (key, v) in &c.special {
                match t.special.iter_mut().find(|(k, _)| k == key) {
                    Some((_, sum)) => *sum += v,
                    None => t.special.push((key.clone(), *v)),
                }
            }
        }
    }
    out
}

/// Adds two values of one stat row: the highest for the best combo, the sum for the rest.
fn join(row: usize, a: u32, b: u32) -> u32 {
    if row == COMBO { a.max(b) } else { a.saturating_add(b) }
}

fn cards(side: &[Total], team: &TeamRecord, games_in_scope: usize, whole: bool, names: &Names) -> Vec<Card> {
    // A best cell needs a rival on the same side and a single leader.
    let best = |row: usize, value: u32| -> bool {
        side.len() >= 2 && side.iter().filter(|t| t.values[row] >= value).count() == 1
    };
    let duo = team.players.len() > 1;
    side.iter()
        .map(|t| Card {
            face: face(&t.champ),
            player: duo.then(|| name_of(names, team.players.get(t.player).map_or("", |p| &p.puuid))),
            games: (whole && t.games.len() < games_in_scope).then(|| game_label(&t.games)),
            cells: t
                .values
                .iter()
                .enumerate()
                .map(|(i, v)| Cell { text: format_value(i, *v), best: best(i, *v) })
                .collect(),
            special: t
                .special
                .iter()
                .filter_map(|(k, v)| special_label(k).map(|label| (label.to_string(), v.to_string())))
                .collect(),
        })
        .collect()
}

/// The readable name of a character's own stat, keyed by Riot's name with the character prefix
/// stripped. `None` for a stat with no name yet: the views leave it out, the report lists it.
pub(crate) fn special_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "hooksuccess" => "Hooks landed",
        "teleportsuccess" => "Lantern teleports",
        "rocketgrabsuccesses" => "Rocket grabs",
        "steamattackslanded" => "Steam hits",
        "cupcaketrapsuccess" => "Trap catches",
        "bolacapturesuccess" => "Bola catches",
        "geysersuccess" => "Geysers landed",
        "minisparksuccess" => "Mini sparks",
        "bloodlustactivations" => "Bloodlusts",
        "bloodlusthealing" => "Bloodlust heal",
        "vaultfollowups" => "Vault follow-ups",
        "foxfirehits" => "Fox-Fire hits",
        "spiritrushhits" => "Spirit Rush hits",
        "damagewithfollowupnormals" => "Follow-up damage",
        "kunaicleanhits" => "Kunai clean hits",
        "kunaidamage" => "Kunai damage",
        "kunaihits" => "Kunai hits",
        "smokespecialdamage" => "Smoke damage",
        "smokespecialuse" => "Smokes used",
        "walljumps" => "Wall jumps",
        "apprehendsuccess" => "Apprehends",
        "bleedsuccess" => "Bleeds applied",
        "opponentslows" => "Slows applied",
        "rewindhits" => "Rewind hits",
        "tentaclesspawned" => "Tentacles spawned",
        "tentaclefollowupdamagedealt" => "Tentacle damage",
        "bulletdamagedealt" => "Bullet damage",
        "hitwithexplosion" => "Explosion hits",
        "daredevilimpulsedamagedealt" => "Daredevil damage",
        "stylegaugegradeincreases" => "Style grade-ups",
        "piercinglightsuccess" => "Piercing Lights",
        "wraithactivations" => "Wraiths raised",
        "hextechblastsuccess" => "Hextech blasts",
        "vaultbreakersuccess" => "Vault Breakers",
        "hitwithcalmattack" => "Calm hits",
        "windwalldamagedealt" => "Wind Wall damage",
        _ => return None,
    })
}

/// "G1-3" for a run, "G4" for one game, parts joined by spaces. Expects ascending numbers.
fn game_label(nums: &[u32]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < nums.len() {
        let mut j = i;
        while j + 1 < nums.len() && nums[j + 1] == nums[j] + 1 {
            j += 1;
        }
        parts.push(if j > i { format!("G{}-{}", nums[i], nums[j]) } else { format!("G{}", nums[i]) });
        i = j + 1;
    }
    parts.join(" ")
}

fn format_value(row: usize, v: u32) -> String {
    match row {
        0 => kilo(v),
        COMBO => combo(v),
        6 => clock(v),
        _ => v.to_string(),
    }
}

/// 4217 reads "4.2k". Rounds half up on tenths.
fn kilo(v: u32) -> String {
    let tenths = (u64::from(v) + 50) / 100;
    format!("{}.{}k", tenths / 10, tenths % 10)
}

/// Riot only counts combos of at least 1/2/3/5/8/13/21/34 hits, so a bucket reads "13+".
fn combo(v: u32) -> String {
    if v == 0 { "0".to_string() } else { format!("{v}+") }
}

fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kilo_has_one_decimal() {
        assert_eq!(kilo(0), "0.0k");
        assert_eq!(kilo(850), "0.9k");
        assert_eq!(kilo(4217), "4.2k");
        assert_eq!(kilo(4250), "4.3k");
        assert_eq!(kilo(12_000), "12.0k");
        assert_eq!(kilo(u32::MAX), "4294967.3k");
    }

    #[test]
    fn a_combo_bucket_gets_a_plus_and_none_reads_zero() {
        assert_eq!(combo(0), "0");
        assert_eq!(combo(13), "13+");
        assert_eq!(combo(34), "34+");
    }

    #[test]
    fn the_clock_pads_seconds() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(9), "0:09");
        assert_eq!(clock(145), "2:25");
        assert_eq!(clock(3600), "60:00");
    }

    #[test]
    fn game_labels_join_runs() {
        assert_eq!(game_label(&[1]), "G1");
        assert_eq!(game_label(&[1, 2]), "G1-2");
        assert_eq!(game_label(&[1, 2, 3]), "G1-3");
        assert_eq!(game_label(&[2, 5, 6, 7]), "G2 G5-7");
        assert_eq!(game_label(&[1, 3, 5]), "G1 G3 G5");
        assert_eq!(game_label(&[]), "");
    }

    #[test]
    fn lbl_named_every_key_in_the_table_has_a_name() {
        let keys = [
            "hooksuccess", "teleportsuccess", "rocketgrabsuccesses", "steamattackslanded", "cupcaketrapsuccess",
            "bolacapturesuccess", "geysersuccess", "minisparksuccess", "bloodlustactivations", "bloodlusthealing",
            "vaultfollowups", "foxfirehits", "spiritrushhits", "damagewithfollowupnormals", "kunaicleanhits",
            "kunaidamage", "kunaihits", "smokespecialdamage", "smokespecialuse", "walljumps", "apprehendsuccess",
            "bleedsuccess", "opponentslows", "rewindhits", "tentaclesspawned", "tentaclefollowupdamagedealt",
            "bulletdamagedealt", "hitwithexplosion", "daredevilimpulsedamagedealt", "stylegaugegradeincreases",
            "piercinglightsuccess", "wraithactivations", "hextechblastsuccess", "vaultbreakersuccess",
            "hitwithcalmattack", "windwalldamagedealt",
        ];
        assert_eq!(keys.len(), 36);
        for key in keys {
            let label = special_label(key).unwrap_or_else(|| panic!("{key} has no name"));
            assert!(label.len() <= 20, "{key}: {label} is longer than 20 characters");
        }
        assert_eq!(special_label("hooksuccess"), Some("Hooks landed"));
        assert_eq!(special_label("kunaihits"), Some("Kunai hits"));
    }

    #[test]
    fn lbl_hidden_an_unnamed_key_has_no_label() {
        assert_eq!(special_label("somethingnew"), None);
        assert_eq!(special_label(""), None);
    }
}
