//! Facts about a whole run of the game, read from single log lines. They are not tracker events:
//! `parse_line` never returns them.

use crate::region::RegionKey;

use super::parse::split_timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunFact {
    /// The region the run is signed in to.
    Region(RegionKey),
    /// The player id an icon-generator "taking photo" line carries, dashed and lower case. Only
    /// the first such line of a run names the signed-in player; later ones name other people.
    Player(String),
}

const REGION_BEFORE: &str = "LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity \"";
const REGION_AFTER: &str = "\" in client config";
const PLAYER_BEFORE: &str = "LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo [";

/// The run fact a line states. The line must match whole: a valid `[stamp][frame]`, then exactly
/// the known text with nothing before or after it.
pub fn run_fact(line: &str) -> Option<RunFact> {
    // Nearly every line of the game's log is not a fact: look at how its text starts before the
    // time stamp is parsed.
    let text = after_brackets(line)?;
    if !(text.starts_with(REGION_BEFORE) || text.starts_with(PLAYER_BEFORE)) {
        return None;
    }
    let (_at, rest) = split_timestamp(line)?;
    if let Some(tail) = rest.strip_prefix(REGION_BEFORE) {
        return RegionKey::parse(tail.strip_suffix(REGION_AFTER)?).map(RunFact::Region);
    }
    photo_id(rest.strip_prefix(PLAYER_BEFORE)?).map(RunFact::Player)
}

/// The text after `[stamp][frame]`, without checking either.
fn after_brackets(line: &str) -> Option<&str> {
    let rest = &line[line.find(']')? + 1..];
    Some(&rest[rest.find(']')? + 1..])
}

/// `<id>X=<n> Y=<n>]`: the id, when the rest is exactly that.
fn photo_id(tail: &str) -> Option<String> {
    let inside = tail.strip_suffix(']')?;
    if inside.len() < 36 || !inside.is_char_boundary(36) {
        return None;
    }
    let (id, position) = inside.split_at(36);
    let (x, y) = position.strip_prefix("X=")?.split_once(" Y=")?;
    (is_player_id(id) && is_number(x) && is_number(y)).then(|| id.to_ascii_lowercase())
}

/// Hex in the dashed 8-4-4-4-12 form.
fn is_player_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// 1 to 12 characters of digits, `.` or `-`.
fn is_number(s: &str) -> bool {
    (1..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "[2026.11.07-19.43.20:064][127]";
    fn aff(key: &str) -> String {
        format!(r#"{T}LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "{key}" in client config"#)
    }
    fn region(line: &str) -> Option<String> {
        match run_fact(line)? {
            RunFact::Region(k) => Some(k.as_str().to_string()),
            RunFact::Player(_) => None,
        }
    }

    const ID: &str = "00000000-0000-5000-8000-000000000001";
    fn photo(inside: &str) -> String {
        format!("{T}LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo [{inside}]")
    }

    #[test]
    fn reads_the_player_of_a_run() {
        assert_eq!(run_fact(&photo(&format!("{ID}X=150.000 Y=150.000"))), Some(RunFact::Player(ID.to_string())));
        let upper = ID.replace("5000", "5ABC");
        assert_eq!(
            run_fact(&photo(&format!("{upper}X=-3.5 Y=0"))),
            Some(RunFact::Player("00000000-0000-5abc-8000-000000000001".to_string()))
        );
    }
    #[test]
    fn other_lines_of_that_category_are_not_facts() {
        let ok = format!("{ID}X=150.000 Y=150.000");
        for line in [
            format!("{T}LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator CaptureSuccess [{ok}]"),
            format!("{T}LionRGIFriendsPlayerIconGenerator: UnbindPlayerIcon [{ok}]"),
            format!("{} and more", photo(&ok)),
            photo(&format!("{ID} X=150.000 Y=150.000")), // a space between the id and X=
            photo(&format!("{}X=150.000 Y=150.000", &ID[..35])),
            photo(&format!("{ID}X=150.000")),
            photo(&format!("{ID}X= Y=150.000")),
            photo(&format!("{ID}X=1e5 Y=150.000")),
            photo(&format!("{ID}X=1234567890123 Y=1")), // 13 characters
            photo(&format!("{}X=150.000 Y=150.000", ID.replace('-', "_"))),
            format!("LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo [{ok}]"),
            format!("{T}LogLionSeries: RGIFriends Icon Generator taking photo [{ok}]"),
        ] {
            assert_eq!(run_fact(&line), None, "{line}");
        }
    }

    #[test]
    fn reads_the_region_of_a_run() {
        for (key, want) in [("am", "am"), ("eu", "eu"), ("apac", "apac"), ("kr", "kr"), ("EU", "eu")] {
            assert_eq!(region(&aff(key)).as_deref(), Some(want), "{key}");
        }
    }
    #[test]
    fn the_line_as_the_game_writes_it() {
        let line = r#"[2026.11.07-19.43.20:064][127]LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "am" in client config"#;
        assert_eq!(region(line).as_deref(), Some("am"));
    }
    #[test]
    fn anything_else_is_not_a_fact() {
        for line in [
            format!("{T}LogLionOnlinePlatformSubsystem: Warning: Something else \"am\" in client config"),
            format!("{} and more", aff("am")), // text after the line
            aff(""),
            aff("abcdefghi"),
            aff("a m"),
            aff("a\"m"),
            aff("am-1"),
            format!(r#"{T}LogLionOnlineLobby: Warning: Looking For Affinity "am" in client config"#),
            r#"LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "am" in client config"#.to_string(),
            r#"[2026.13.07-19.43.20:064][127]LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "am" in client config"#.to_string(),
            format!(r#"{T} LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity "am" in client config"#),
            String::new(),
        ] {
            assert_eq!(run_fact(&line), None, "{line}");
        }
    }
}
