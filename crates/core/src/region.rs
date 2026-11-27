//! A region key as the game's log writes it (`am`, `eu`, `apac`).

use serde::{Deserialize, Serialize};

/// The key of a region: 1 to 8 ASCII letters or digits, always lower case.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RegionKey(String);

impl RegionKey {
    /// Accepts any case; anything that is not 1 to 8 ASCII letters or digits is refused.
    pub fn parse(s: &str) -> Option<RegionKey> {
        if (1..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()) {
            Some(RegionKey(s.to_ascii_lowercase()))
        } else {
            None
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_one_to_eight_letters_or_digits_stored_lower_case() {
        assert_eq!(RegionKey::parse("am").unwrap().as_str(), "am");
        assert_eq!(RegionKey::parse("APAC").unwrap().as_str(), "apac");
        assert_eq!(RegionKey::parse("a1").unwrap().as_str(), "a1");
        assert_eq!(RegionKey::parse("abcdefgh").unwrap().as_str(), "abcdefgh");
    }
    #[test]
    fn anything_else_is_not_a_key() {
        for bad in ["", "abcdefghi", "a-m", "a m", "\u{e9}", "am\n"] {
            assert_eq!(RegionKey::parse(bad), None, "{bad:?}");
        }
    }
}
