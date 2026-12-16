//! The stat board of one game or of a whole set: cards, totals and the formatting of both.
use super::build::{face, fuse_text, lobby_kind, lobby_text, name_of, team_faces};
use super::words::{self, special_label, stat_labels, view_word, Lang, ViewWord, STAT_ROWS as ROWS};
use super::{Board, Card, Cell, GameFacts, HeaderPlayer, Lead, Names, StatRow};
use journal_core::roster::Named;
use journal_core::summary::{GameRecord, TeamRecord};

pub(super) type Scope<'a> = [(&'a GameFacts, &'a GameRecord)];

const COMBO: usize = 3;
const CLOCK: usize = ROWS - 1;

struct Total {
    player: usize,
    champ: Named,
    games: Vec<u32>,
    values: [u32; ROWS],
    special: Vec<(String, i64)>,
}

pub(super) fn board(scope: &Scope, whole: bool, set_games: usize, marked: bool, names: &Names, lang: Lang) -> Board {
    let (_, last) = scope[scope.len() - 1];
    let mine = totals(scope, |r| &r.me);
    let theirs = totals(scope, |r| &r.them);
    let score = if whole {
        let wins = scope.iter().filter(|(_, r)| r.won).count() as u32;
        (wins, scope.len() as u32 - wins)
    } else {
        (last.me.rounds_won, last.them.rounds_won)
    };
    let kind = lobby_kind(last, marked);
    let meta = if whole {
        let n = scope.len();
        let count = words::games(n as u64, &n.to_string(), lang);
        match lobby_text(kind, lang) {
            Some(lobby) => format!("{lobby} · {count}"),
            None => count,
        }
    } else {
        let (game, _) = scope[0];
        words::game_of(game.idx, set_games, &clock(last.length_s), lang)
    };
    let side_sum = |side: &[Total]| -> [u32; ROWS] {
        let mut sum = [0u32; ROWS];
        for t in side {
            for (i, v) in t.values.iter().enumerate() {
                sum[i] = join(i, sum[i], *v);
            }
        }
        sum
    };
    let (my_sum, their_sum) = (side_sum(&mine), side_sum(&theirs));
    let rows = stat_labels(lang)
        .iter()
        .enumerate()
        .map(|(i, label)| StatRow {
            label: label.to_string(),
            mine: format_value(i, my_sum[i]),
            theirs: format_value(i, their_sum[i]),
            lead: match my_sum[i].cmp(&their_sum[i]) {
                std::cmp::Ordering::Greater => Lead::Me,
                std::cmp::Ordering::Less => Lead::Them,
                std::cmp::Ordering::Equal => Lead::None,
            },
        })
        .collect();
    let mut left = cards(&mine, &last.me, scope.len(), whole, names, lang);
    left.reverse();
    Board {
        score,
        meta,
        lobby_kind: kind,
        me: header(&last.me, names, false, lang),
        them: header(&last.them, names, true, lang),
        my_total_label: total_label(&last.me, lang),
        their_total_label: total_label(&last.them, lang),
        left,
        right: cards(&theirs, &last.them, scope.len(), whole, names, lang),
        rows,
    }
}

fn total_label(team: &TeamRecord, lang: Lang) -> String {
    view_word(if team.players.len() > 1 { ViewWord::TeamLabel } else { ViewWord::TotalLabel }, lang).to_string()
}

fn header(team: &TeamRecord, names: &Names, opposing: bool, lang: Lang) -> Vec<HeaderPlayer> {
    team.players
        .iter()
        .enumerate()
        .map(|(i, p)| HeaderPlayer {
            name: name_of(names, &p.puuid, lang),
            id: opposing.then(|| p.puuid.to_lowercase()),
            fuse: (i == 0).then(|| fuse_text(&team.fuse, lang)),
            faces: team_faces(team, Some(i), lang),
        })
        .collect()
}

/// Champions in order of first appearance across the games.
fn totals(scope: &Scope, team: fn(&GameRecord) -> &TeamRecord) -> Vec<Total> {
    let mut out: Vec<Total> = Vec::new();
    for (game, record) in scope {
        for c in team(record).played() {
            let at = match out.iter().position(|t| t.player == c.player && t.champ == c.champ) {
                Some(at) => at,
                None => {
                    out.push(Total {
                        player: c.player,
                        champ: c.champ.clone(),
                        games: Vec::new(),
                        values: [0; ROWS],
                        special: Vec::new(),
                    });
                    out.len() - 1
                }
            };
            let t = &mut out[at];
            t.games.push(game.idx);
            let s = &c.stats;
            let values = [s.damage, s.clean_hits, s.punish_hits, s.max_combo, s.throws, s.blocked, s.saves, c.seconds];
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

fn cards(side: &[Total], team: &TeamRecord, games_in_scope: usize, whole: bool, names: &Names, lang: Lang) -> Vec<Card> {
    // A best cell needs a rival on the same side and a single leader.
    let best = |row: usize, value: u32| -> bool {
        side.len() >= 2 && side.iter().filter(|t| t.values[row] >= value).count() == 1
    };
    let duo = team.players.len() > 1;
    side.iter()
        .map(|t| Card {
            face: face(&t.champ, lang),
            player: duo.then(|| name_of(names, team.players.get(t.player).map_or("", |p| &p.puuid), lang)),
            games: (whole && t.games.len() < games_in_scope).then(|| game_label(&t.games, lang)),
            cells: t
                .values
                .iter()
                .enumerate()
                .map(|(i, v)| Cell { text: format_value(i, *v), best: best(i, *v) })
                .collect(),
            special: t
                .special
                .iter()
                .filter_map(|(k, v)| special_label(k, lang).map(|label| (label.to_string(), v.to_string())))
                .collect(),
            seat: t.player,
        })
        .collect()
}

/// "G1-3" for a run, "G4" for one game ("P" in Spanish), parts joined by spaces. Expects ascending numbers.
pub(super) fn game_label(nums: &[u32], lang: Lang) -> String {
    let g = view_word(ViewWord::GameLetter, lang);
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < nums.len() {
        let mut j = i;
        while j + 1 < nums.len() && nums[j + 1] == nums[j] + 1 {
            j += 1;
        }
        parts.push(if j > i { format!("{g}{}-{}", nums[i], nums[j]) } else { format!("{g}{}", nums[i]) });
        i = j + 1;
    }
    parts.join(" ")
}

fn format_value(row: usize, v: u32) -> String {
    match row {
        0 => kilo(v),
        COMBO => combo(v),
        CLOCK => clock(v),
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
        assert_eq!(game_label(&[1], Lang::En), "G1");
        assert_eq!(game_label(&[1, 2], Lang::En), "G1-2");
        assert_eq!(game_label(&[1, 2, 3], Lang::En), "G1-3");
        assert_eq!(game_label(&[2, 5, 6, 7], Lang::En), "G2 G5-7");
        assert_eq!(game_label(&[1, 3, 5], Lang::En), "G1 G3 G5");
        assert_eq!(game_label(&[], Lang::En), "");
        assert_eq!(game_label(&[2, 5, 6, 7], Lang::Es), "P2 P5-7");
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
            let label = special_label(key, Lang::En).unwrap_or_else(|| panic!("{key} has no name"));
            assert!(label.len() <= 20, "{key}: {label} is longer than 20 characters");
            assert!(special_label(key, Lang::Es).is_some(), "{key} has no Spanish name");
        }
        assert_eq!(special_label("hooksuccess", Lang::En), Some("Hooks landed"));
        assert_eq!(special_label("kunaihits", Lang::En), Some("Kunai hits"));
        assert_eq!(special_label("kunaihits", Lang::Es), Some("Golpes de kunai"));
    }

    #[test]
    fn lbl_hidden_an_unnamed_key_has_no_label() {
        assert_eq!(special_label("somethingnew", Lang::En), None);
        assert_eq!(special_label("", Lang::Es), None);
    }
}
