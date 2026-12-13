//! One match as the Riot API answers it: the same game the client's summary tells, without its set.

use serde_json::Value;

use crate::ids::Guid;
use crate::log::{GameResult, Slot};
use crate::machine::series::Picks;
use crate::roster::Roster;
use crate::sets::{utc_ms, SetGame};
use crate::summary::{get, get_array, get_str, get_u64, guid_field, normalize, GameRecord, NormalizeError, Shape};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiMatch {
    /// Its `series` is empty: the API names no set.
    pub record: GameRecord,
    pub set_game: SetGame,
    /// The player's own champions and fuse.
    pub picks: Picks,
    pub started_ms: i64,
    pub ended_ms: i64,
    pub result: GameResult,
}

/// `self_puuid` is the id as Riot gives it; every id in the answer is coded.
pub fn read_match(json: &str, self_puuid: &str, roster: &Roster) -> Result<ApiMatch, NormalizeError> {
    let root: Value = serde_json::from_str(json).map_err(|e| NormalizeError::Json(e.to_string()))?;
    let info = get(&root, "info", "info")?;
    let record = normalize(info, self_puuid, roster, Shape::Api)?;

    let stats = get(info, "stats", "Stats")?;
    let frames = get_u64(stats, "gameDurationFrames", "Stats.GameDurationFrames")?;
    let started_ms = utc_ms(&record.started_at).ok_or(NormalizeError::MissingField("Stats.GameStartUtc"))?;
    let ended_ms = started_ms.saturating_add(i64::try_from(frames.saturating_mul(1000) / 60).unwrap_or(i64::MAX));
    let result = GameResult::named(get_str(get(info, "outcome", "Outcome")?, "result", "Outcome.Result")?);

    let lobby = get(info, "lobbyInfo", "LobbyInfo")?;
    // A match with no lobby or cabinet is still a game: its players and its time then decide its set alone.
    let place = |key: &str| lobby.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let set_game = SetGame {
        game: record.game.0.clone(),
        lobby: place("lobbyID"),
        cabinet: place("cabinetID"),
        players: record.me.players.iter().chain(&record.them.players).map(|p| p.puuid.clone()).collect(),
        started_ms,
        ended_ms,
    };
    let picks = own_picks(info, self_puuid)?;
    Ok(ApiMatch { record, set_game, picks, started_ms, ended_ms, result })
}

fn own_picks(info: &Value, self_puuid: &str) -> Result<Picks, NormalizeError> {
    let players = get_array(get(info, "stats", "Stats")?, "playerData", "Stats.PlayerData")?;
    let own = players
        .iter()
        .find(|p| p.get("puuid").and_then(Value::as_str) == Some(self_puuid))
        .ok_or(NormalizeError::SelfNotInGame)?;
    let mut picks = Picks::default();
    let champions = get_array(own, "championData", "ChampionData")?;
    for (slot, champion) in [Slot::LeftPoint, Slot::LeftAssist].into_iter().zip(champions) {
        picks.champions.insert(slot, guid_field(champion, "ChampionID", "ChampionID")?);
    }
    let team = get_u64(own, "teamIndex", "Stats.PlayerData.TeamIndex")? as usize;
    let teams = get_array(get(info, "gameInfo", "GameInfo")?, "teams", "GameInfo.Teams")?;
    let fuse: Option<Guid> = teams.get(team).map(|t| guid_field(t, "modifier", "Modifier")).transpose()?;
    picks.modifiers.extend(fuse.map(|fuse| (Slot::LeftPoint, fuse)));
    Ok(picks)
}

/// How the id of a player who asked to be forgotten begins, in place of their own.
pub const DELETED: &str = "deleted-";

/// A player id in a form that survives lower-casing: each capital becomes `^` and its lower case. Riot's
/// encrypted ids tell players apart by case, and the journal lower-cases every id it stores.
pub fn coded_id(exact: &str) -> String {
    let mut coded = String::with_capacity(exact.len() * 2);
    for c in exact.chars() {
        if c.is_ascii_uppercase() {
            coded.push('^');
        }
        coded.push(c.to_ascii_lowercase());
    }
    coded
}

/// The id Riot knows, from its coded form.
pub fn exact_id(coded: &str) -> String {
    let mut exact = String::with_capacity(coded.len());
    let mut capital = false;
    for c in coded.chars() {
        if c == '^' {
            capital = true;
        } else {
            exact.push(if capital { c.to_ascii_uppercase() } else { c });
            capital = false;
        }
    }
    exact
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::summary::normalize_summary;

    const SELF: &str = "00000000-0000-5000-8000-000000000001";

    fn fixture(folder: &str, name: &str) -> String {
        std::fs::read_to_string(format!("{}/../../fixtures/{folder}/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    fn api_fixture(n: u32) -> String {
        fixture("api", &format!("00000000-0000-6000-8000-{n:012}.json"))
    }

    /// A client summary under the API's names, less what the API leaves out.
    fn as_api(summary: &Value) -> Value {
        fn renamed(v: &Value) -> Value {
            match v {
                Value::Array(items) => Value::Array(items.iter().map(renamed).collect()),
                Value::Object(fields) => fields
                    .iter()
                    .filter(|(key, _)| !["SeriesInfo", "IsLocalDuoPartner", "GameName", "RankInfo"].contains(&key.as_str()))
                    .map(|(key, value)| {
                        let name = if key == "PUUID" { "puuid".to_string() } else { key[..1].to_lowercase() + &key[1..] };
                        // The API keeps the client's names below these two.
                        let value = if key == "ChampionData" || key == "Champions" { value.clone() } else { renamed(value) };
                        (name, value)
                    })
                    .collect(),
                Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => v.clone(),
            }
        }
        serde_json::json!({ "metadata": {}, "info": renamed(summary) })
    }

    #[test]
    fn web_adapt_a_match_gives_the_record_its_client_summary_gives() {
        let roster = Roster::bundled();
        let dir = format!("{}/../../fixtures/summaries", env!("CARGO_MANIFEST_DIR"));
        let mut checked = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            let json = fixture("summaries", &name);
            let mut expected = normalize_summary(&json, SELF, &roster).unwrap();
            let api = as_api(&serde_json::from_str(&json).unwrap());
            let got = read_match(&api.to_string(), SELF, &roster).unwrap_or_else(|e| panic!("{name}: {e}"));
            expected.series.0.clear();
            assert_eq!(got.record, expected, "{name}");
            assert_eq!(Some(got.started_ms), utc_ms(&expected.started_at), "{name}");
            assert_eq!((got.ended_ms - got.started_ms) / 1000, i64::from(expected.length_s), "{name}");
            assert_eq!(got.set_game.players.len(), 2, "{name}");
            checked += 1;
        }
        assert_eq!(checked, 60);
    }

    #[test]
    fn web_adapt_a_two_on_two_has_a_duo_partner() {
        let roster = Roster::bundled();
        let m = read_match(&api_fixture(2), SELF, &roster).unwrap();
        let marks = |t: &crate::summary::TeamRecord| t.players.iter().map(|p| (p.is_self, p.is_duo_partner)).collect::<Vec<_>>();
        assert_eq!(marks(&m.record.me), [(true, false), (false, true)], "the teammate is the duo partner");
        assert_eq!(marks(&m.record.them), [(false, false), (false, false)], "an opponent never is");
        assert_eq!(m.record.my_team(), None);
        assert!(m.record.won);
        assert_eq!((m.started_ms, m.ended_ms), (utc_ms("2026-11-26T04:12:43Z").unwrap(), utc_ms("2026-11-26T04:12:43Z").unwrap() + 320_566));
        assert_eq!(m.result, GameResult::Complete);
        let (me, pal) = (&m.record.me.players[0].puuid, &m.record.me.players[1].puuid);
        assert!(m.set_game.players.len() == 4 && m.set_game.players.contains(me) && m.set_game.players.contains(pal));
        assert_eq!((m.set_game.lobby.as_str(), m.set_game.cabinet.as_str()), ("d2812d5b-064e-4554-bbb8-9e70ff4e1fb0", "cabinet2"));
        assert_eq!((m.picks.champions.len(), m.picks.modifiers.len()), (1, 1), "only the player's own picks");
    }

    #[test]
    fn web_adapt_a_game_that_never_started_is_not_a_game() {
        assert_eq!(read_match(&api_fixture(11), SELF, &Roster::bundled()), Err(NormalizeError::NotAGame));
    }

    #[test]
    fn web_adapt_ids_that_differ_only_by_case_stay_apart() {
        let (me, other) = ("AbC_d-1", "aBC_d-1");
        let json = api_fixture(2).replace(SELF, me).replace("00000000-0000-5000-8000-000000000205", other);
        let m = read_match(&json, me, &Roster::bundled()).unwrap();
        let own: Vec<_> = m.record.me.players.iter().filter(|p| p.is_self).map(|p| p.puuid.as_str()).collect();
        assert_eq!(own, ["^ab^c_d-1"]);
        assert!(m.record.them.players.iter().any(|p| p.puuid == "a^b^c_d-1" && !p.is_self));
        for id in [me, other, SELF] {
            let coded = coded_id(id);
            assert_eq!(coded, coded.to_lowercase());
            assert_eq!(exact_id(&coded), id);
        }
        assert!(read_match(&json, &me.to_lowercase(), &Roster::bundled()).is_err(), "another player's id never reads as this one");
    }

    #[test]
    fn web_adapt_a_match_that_cannot_be_read_is_an_error() {
        let roster = Roster::bundled();
        assert!(matches!(read_match("{", SELF, &roster), Err(NormalizeError::Json(_))));
        assert_eq!(read_match("{}", SELF, &roster), Err(NormalizeError::MissingField("info")));
        let newer = api_fixture(2).replacen("\"version\":\"2\"", "\"version\":\"3\"", 1);
        assert_eq!(read_match(&newer, SELF, &roster), Err(NormalizeError::UnsupportedVersion("3".into())));
        assert_eq!(read_match(&api_fixture(2), "someone-else", &roster), Err(NormalizeError::SelfNotInGame));
    }
}
