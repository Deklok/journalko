//! What is asked of the Riot API, and what its answers mean.

use journal_core::api::exact_id;
use serde::Deserialize;

use crate::host::{Host, RiotKey};
use crate::pace::GateAsk;

/// A match list comes at most this many at a time.
pub const PAGE: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Found(String),
    /// Riot knows no such thing, or not yet.
    Missing,
    /// Too many calls: the gate has been told.
    Busy,
    /// The key is not accepted.
    Refused(u16),
    /// An answer no later try would change.
    Wrong(u16),
    /// No answer, or Riot's own error.
    Down(String),
}

pub async fn ask(host: &impl Host, path: &str) -> Said {
    ask_with(host, path, RiotKey::Current).await
}

pub async fn ask_with(host: &impl Host, path: &str, key: RiotKey) -> Said {
    let answer = match host.riot(path, key).await {
        Ok(answer) => answer,
        Err(e) => return Said::Down(e.to_string()),
    };
    match answer.status {
        200 => Said::Found(answer.body),
        404 => Said::Missing,
        429 => {
            let for_ms = answer.retry_after_s.map(|s| s * 1000);
            match host.gate(GateAsk::Blocked { for_ms }).await {
                Ok(_) => Said::Busy,
                Err(e) => Said::Down(e.to_string()),
            }
        }
        401 | 403 => Said::Refused(answer.status),
        status @ 400..=499 => Said::Wrong(status),
        status => Said::Down(format!("Riot answered {status}")),
    }
}

/// A player as the account API names them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// As Riot gives it, capitals and all.
    pub puuid: String,
    pub game_name: Option<String>,
    pub tag_line: Option<String>,
}

impl Account {
    pub fn riot_id(&self) -> Option<String> {
        Some(format!("{}#{}", self.game_name.as_ref()?, self.tag_line.as_ref()?))
    }
}

/// `None` for a Riot ID with no `#`.
pub fn account_by_riot_id(riot_id: &str) -> Option<String> {
    let (name, tag) = riot_id.split_once('#')?;
    Some(format!("/riot/account/v1/accounts/by-riot-id/{}/{}", escaped(name), escaped(tag)))
}

pub fn account_by_id(player: &str) -> String {
    format!("/riot/account/v1/accounts/by-puuid/{}", escaped(&exact_id(player)))
}

pub fn one_match(id: &str) -> String {
    format!("/2xko/match/v1/matches/{}", escaped(id))
}

/// A page of a player's match ids, the newest first. `since_s`: only those that started later.
pub fn match_ids(player: &str, start: usize, since_s: Option<i64>) -> String {
    let since = since_s.map(|s| format!("&startTime={s}")).unwrap_or_default();
    format!("/2xko/match/v1/matches/by-puuid/{}/ids?start={start}&count={PAGE}{since}", escaped(&exact_id(player)))
}

pub(crate) fn escaped(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_riot_id_is_escaped() {
        let path = account_by_riot_id("Ñandú Mágico#LAN 1").unwrap();
        assert_eq!(path, "/riot/account/v1/accounts/by-riot-id/%C3%91and%C3%BA%20M%C3%A1gico/LAN%201");
        assert_eq!(account_by_riot_id("no tag"), None);
    }

    #[test]
    fn web_names_the_path_holds_the_exact_id() {
        assert!(account_by_id("^abc-^d_").ends_with("/by-puuid/Abc-D_"));
        assert!(match_ids("^ab", 100, Some(7)).ends_with("/by-puuid/Ab/ids?start=100&count=100&startTime=7"));
    }
}
