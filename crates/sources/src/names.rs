//! Player names out of the game's replay file.

use journal_core::ids::GameId;

pub const REPLAY_READ_LIMIT: u64 = 2 * 1024 * 1024;

/// Every `"puuid": "...", "gameName": "..."` pair in `replay`, in order, without repeats.
/// `None` unless the replay names this game (id compared case-insensitively).
pub fn extract_names(replay: &[u8], game: &GameId) -> Option<Vec<(String, String)>> {
    let id = game.0.to_ascii_lowercase();
    let id = id.as_bytes();
    if id.is_empty() || !replay.windows(id.len()).any(|w| w.eq_ignore_ascii_case(id)) {
        return None;
    }
    let mut out: Vec<(String, String)> = Vec::new();
    let mut from = 0;
    while let Some(at) = find(replay, b"\"puuid\"", from) {
        from = at + 1;
        let Some((puuid, rest)) = key_value(replay, at, b"\"puuid\"") else { continue };
        let mut i = skip_ws(replay, rest);
        if replay.get(i) != Some(&b',') {
            continue;
        }
        i = skip_ws(replay, i + 1);
        let Some((name, _)) = key_value(replay, i, b"\"gameName\"") else { continue };
        let pair = (puuid, name);
        if !out.contains(&pair) {
            out.push(pair);
        }
    }
    Some(out)
}

/// `{"<puuid>":"<name>",...}` with keys sorted.
pub fn names_json(names: &[(String, String)]) -> Vec<u8> {
    let sorted: std::collections::BTreeMap<&str, &str> =
        names.iter().map(|(p, n)| (p.as_str(), n.as_str())).collect();
    serde_json::to_vec(&sorted).unwrap_or_else(|_| b"{}".to_vec())
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// At `at` expect `key` `:` string. Returns the decoded string and the index after it.
fn key_value(b: &[u8], at: usize, key: &[u8]) -> Option<(String, usize)> {
    if b.get(at..at + key.len())? != key {
        return None;
    }
    let i = skip_ws(b, at + key.len());
    if b.get(i) != Some(&b':') {
        return None;
    }
    let start = skip_ws(b, i + 1);
    if b.get(start) != Some(&b'"') {
        return None;
    }
    let mut j = start + 1;
    loop {
        match *b.get(j)? {
            b'\\' => j += 2,
            b'"' => break,
            _ => j += 1,
        }
    }
    let raw = std::str::from_utf8(&b[start..=j]).ok()?;
    let value: String = serde_json::from_str(raw).ok()?;
    Some((value, j + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "aaaaaaaa-0000-4000-8000-000000000001";

    fn replay() -> Vec<u8> {
        let mut b: Vec<u8> = vec![0, 159, 146, 150, 0xff, 0x00, 0x7b];
        b.extend_from_slice(b"\"gameID\": \"AAAAAAAA-0000-4000-8000-000000000001\"");
        b.extend_from_slice(&[1, 2, 3, 0xfe]);
        b.extend_from_slice(
            b"\"puuid\":\"00000000-0000-5000-8000-000000000001\",\n\t\"gameName\":\"Fixture One\"",
        );
        b.extend_from_slice(&[0, 0, 9, 9]);
        b.extend_from_slice(
            b"\"puuid\" : \"00000000-0000-5000-8000-000000000002\" ,\r\n \"gameName\" : \"Fixture Two\"",
        );
        b.extend_from_slice(&[0xc3, 0x28, 7]);
        b
    }

    fn pair(p: &str, n: &str) -> (String, String) {
        (p.to_string(), n.to_string())
    }

    #[test]
    fn names_come_out_of_a_replay_that_names_the_game() {
        let got = extract_names(&replay(), &GameId(GAME.to_string()));
        assert_eq!(
            got,
            Some(vec![
                pair("00000000-0000-5000-8000-000000000001", "Fixture One"),
                pair("00000000-0000-5000-8000-000000000002", "Fixture Two"),
            ])
        );
    }

    #[test]
    fn a_replay_of_another_game_gives_nothing() {
        let other = GameId("bbbbbbbb-0000-4000-8000-000000000002".to_string());
        assert_eq!(extract_names(&replay(), &other), None);
    }

    #[test]
    fn a_replay_without_names_gives_an_empty_list() {
        let mut b = vec![0u8, 1, 2];
        b.extend_from_slice(GAME.to_uppercase().as_bytes());
        b.extend_from_slice(&[3, 4]);
        assert_eq!(extract_names(&b, &GameId(GAME.to_string())), Some(vec![]));
    }

    #[test]
    fn names_json_is_sorted_and_escaped() {
        let names = vec![
            pair("00000000-0000-5000-8000-000000000002", "Say \"hi\" \u{e9}"),
            pair("00000000-0000-5000-8000-000000000001", "Fixture One"),
        ];
        let bytes = names_json(&names);
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.find("000000000001").unwrap() < text.find("000000000002").unwrap());
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["00000000-0000-5000-8000-000000000002"], "Say \"hi\" \u{e9}");
        assert_eq!(v["00000000-0000-5000-8000-000000000001"], "Fixture One");
    }
}
