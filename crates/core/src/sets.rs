//! Sets for games that carry no `SeriesID` (the Riot API's matches): inferred from the lobby, the
//! players and the time between one game's end and the next game's start.

use serde::{Deserialize, Serialize};

/// What inference reads from one game. `players`: every player id in the game, the own one included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetGame {
    pub game: String,
    pub lobby: String,
    pub cabinet: String,
    pub players: Vec<String>,
    pub started_ms: i64,
    pub ended_ms: i64,
}

/// The longest wait, in seconds, from a game's end to the next game's start within one set.
pub const SET_GAP_S: i64 = 600;

/// The set of each game in `games` (one player's games, sorted by start): the id of the set's first game.
/// A game continues the previous game's set when both are in the same lobby and cabinet, with the same
/// players, and it starts at most `gap_s` seconds after the previous one ended. A game that starts before
/// the previous one (input out of order) never continues its set: out of order splits, it never merges.
pub fn infer_sets(games: &[SetGame], gap_s: i64) -> Vec<String> {
    let mut set_ids: Vec<String> = Vec::with_capacity(games.len());
    for (i, game) in games.iter().enumerate() {
        let set_id = if i > 0 && continues(&games[i - 1], game, gap_s) { set_ids[i - 1].clone() } else { game.game.clone() };
        set_ids.push(set_id);
    }
    set_ids
}

/// Whether `game` is of the same set as `previous`, the player's game before it.
pub fn continues(previous: &SetGame, game: &SetGame, gap_s: i64) -> bool {
    game.started_ms >= previous.started_ms
        && same_place(previous, game)
        && game.started_ms - previous.ended_ms <= gap_s * 1000
}

/// Whether two games are of the same players in the same lobby and cabinet: no set goes past that.
pub fn same_place(a: &SetGame, b: &SetGame) -> bool {
    a.lobby == b.lobby && a.cabinet == b.cabinet && same_players(&a.players, &b.players)
}

fn same_players(a: &[String], b: &[String]) -> bool {
    let mut a = a.to_vec();
    let mut b = b.to_vec();
    a.sort();
    b.sort();
    a == b
}

/// Milliseconds since 1970 for a UTC time as `GameStartUtc` writes it: `YYYY-MM-DDTHH:MM:SS`, then
/// nothing, `Z`, or a fraction and `Z`. The fraction is dropped. An offset or anything else is refused.
pub fn utc_ms(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() < 19 || [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')].iter().any(|&(i, c)| b[i] != c) {
        return None;
    }
    let rest = text.get(19..)?;
    let fraction_z = rest.strip_prefix('.').and_then(|r| r.strip_suffix('Z')).is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()));
    if !(rest.is_empty() || rest == "Z" || fraction_z) {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<i64> {
        let part = text.get(from..to)?;
        part.bytes().all(|c| c.is_ascii_digit()).then(|| part.parse().ok()).flatten()
    };
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (hour, min, sec) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&month) || day < 1 || day > crate::log::days_in_month(year, month) || hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    let days = crate::log::days_from_civil(year, month, day);
    Some(((days * 24 + hour) * 60 + min) * 60_000 + sec * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::{BTreeMap, BTreeSet};
    use std::io::Read;

    fn game(id: &str, lobby: &str, opp: &str, started_s: i64, ended_s: i64) -> SetGame {
        SetGame {
            game: id.into(),
            lobby: lobby.into(),
            cabinet: "cabinet1".into(),
            players: vec!["me".into(), opp.into()],
            started_ms: started_s * 1000,
            ended_ms: ended_s * 1000,
        }
    }

    /// A client summary's inference fields and its real `SeriesID`.
    fn from_summary(json: &str) -> (SetGame, String) {
        let v: Value = serde_json::from_str(json).unwrap();
        let text = |path: &str| v.pointer(path).and_then(Value::as_str).unwrap().to_string();
        let started_ms = utc_ms(&text("/Stats/GameStartUtc")).unwrap();
        let frames = v.pointer("/Stats/GameDurationFrames").and_then(Value::as_f64).unwrap();
        let players = v["GameInfo"]["Teams"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|t| t["Players"].as_array().unwrap())
            .map(|p| p["PUUID"].as_str().unwrap().to_lowercase())
            .collect();
        let game = SetGame {
            game: text("/GameInfo/GameID").to_lowercase(),
            lobby: text("/LobbyInfo/LobbyID"),
            cabinet: text("/LobbyInfo/CabinetID"),
            players,
            started_ms,
            ended_ms: started_ms + (frames * 1000.0 / 60.0) as i64,
        };
        (game, text("/SeriesInfo/SeriesID").to_lowercase())
    }

    struct Score {
        sets: usize,
        merged: usize,
        split: usize,
    }

    /// `merged`: inferred sets holding games of more than one real set. `split`: real sets spread over
    /// more than one inferred set. The score is `sets - merged - split`.
    fn score(mut games: Vec<(SetGame, String)>) -> Score {
        games.sort_by(|a, b| (a.0.started_ms, &a.0.game).cmp(&(b.0.started_ms, &b.0.game)));
        let (only, real): (Vec<SetGame>, Vec<String>) = games.into_iter().unzip();
        let inferred = infer_sets(&only, SET_GAP_S);
        let mut by_real: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut by_inferred: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (r, i) in real.iter().zip(&inferred) {
            by_real.entry(r).or_default().insert(i);
            by_inferred.entry(i).or_default().insert(r);
        }
        Score {
            sets: by_real.len(),
            merged: by_inferred.values().filter(|r| r.len() > 1).count(),
            split: by_real.values().filter(|i| i.len() > 1).count(),
        }
    }

    #[test]
    fn web_sets_a_rematch_after_a_short_wait_is_one_set_after_a_long_one_two() {
        let short = [game("a", "l1", "opp", 0, 200), game("b", "l1", "opp", 290, 500)];
        assert_eq!(infer_sets(&short, SET_GAP_S), ["a", "a"]);
        let long = [game("a", "l1", "opp", 0, 200), game("b", "l1", "opp", 200 + 11 * 60, 1100)];
        assert_eq!(infer_sets(&long, SET_GAP_S), ["a", "b"]);
    }

    #[test]
    fn web_sets_games_out_of_order_never_merge() {
        let newest_first = [game("b", "l1", "opp", 1000, 1200), game("a", "l1", "opp", 0, 200)];
        assert_eq!(infer_sets(&newest_first, SET_GAP_S), ["b", "a"]);
    }

    #[test]
    fn web_sets_a_new_opponent_or_lobby_starts_a_new_set() {
        let games = [
            game("a", "l1", "opp", 0, 200),
            game("b", "l1", "other", 260, 400),
            game("c", "l2", "other", 460, 600),
        ];
        assert_eq!(infer_sets(&games, SET_GAP_S), ["a", "b", "c"]);
    }

    #[test]
    fn web_sets_utc_ms_reads_game_start_utc() {
        assert_eq!(utc_ms("1970-01-02T00:00:01Z"), Some(86_401_000));
        assert_eq!(utc_ms("2026-11-08T01:20:25.123Z"), utc_ms("2026-11-08T01:20:25Z"));
        assert_eq!(utc_ms("2026-11-08 01:20:25"), None);
        assert_eq!(utc_ms("2026-13-08T01:20:25Z"), None);
        assert_eq!(utc_ms("2026-02-30T00:00:00Z"), None);
        assert_eq!(utc_ms("2025-02-29T00:00:00Z"), None);
        assert!(utc_ms("2024-02-29T00:00:00Z").is_some());
        assert_eq!(utc_ms("2026-11-08T01:20:25+05:00"), None);
        assert_eq!(utc_ms("2026-11-08T01:20:25garbage"), None);
    }

    #[test]
    fn web_sets_inference_matches_series_id_on_the_fixture_summaries() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/summaries");
        let games: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| from_summary(&std::fs::read_to_string(e.unwrap().path()).unwrap()))
            .collect();
        let s = score(games);
        // The one merge: a rematch in the same lobby against the same opponent, 62 s after the set ended.
        // Nothing in a game tells that boundary apart from the next game of the same set.
        assert_eq!((s.sets, s.merged, s.split), (6, 1, 0));
    }

    /// One player's real summaries (gzip, `.summary`), read only, from the folder `JOURNALKO_SETS_ORACLE`
    /// names: at most 1 set wrongly merged and 1 wrongly split.
    #[test]
    fn web_sets_inference_matches_series_id_on_real_summaries() {
        let Some(dir) = std::env::var_os("JOURNALKO_SETS_ORACLE") else {
            eprintln!("WEB-sets: JOURNALKO_SETS_ORACLE not set, real summaries were not scored");
            return;
        };
        let games: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "summary"))
            .map(|p| {
                let mut text = String::new();
                flate2::read::GzDecoder::new(std::fs::File::open(p).unwrap()).read_to_string(&mut text).unwrap();
                from_summary(&text)
            })
            .collect();
        let count = games.len();
        let s = score(games);
        let scored = s.sets - s.merged - s.split;
        eprintln!("WEB-sets: {count} games, {} sets, {} merged, {} split, score {scored}/{}", s.sets, s.merged, s.split, s.sets);
        assert!(s.merged <= 1 && s.split <= 1, "score {scored}/{}: {} merged, {} split", s.sets, s.merged, s.split);
    }
}
