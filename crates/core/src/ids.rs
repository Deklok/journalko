use serde::{Deserialize, Serialize};

/// A 128-bit id (champion, modifier), always stored as 32 lowercase hex characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Guid(String);

impl Guid {
    /// Accepts 32 hex characters or the dashed 8-4-4-4-12 form, in any case.
    pub fn parse(s: &str) -> Option<Guid> {
        let b = s.as_bytes();
        let dashed = match b.len() {
            32 => false,
            36 => true,
            _ => return None,
        };
        let mut out = String::with_capacity(32);
        for (i, &c) in b.iter().enumerate() {
            if dashed && matches!(i, 8 | 13 | 18 | 23) {
                if c != b'-' {
                    return None;
                }
            } else if c.is_ascii_hexdigit() {
                out.push(c.to_ascii_lowercase() as char);
            } else {
                return None;
            }
        }
        Some(Guid(out))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Lowercase, dashed game id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GameId(pub String);

/// Lowercase series id as logged (online: dashed uuid, offline: 8 hex).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SeriesId(pub String);

/// Unix milliseconds, UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LogTime(pub i64);
