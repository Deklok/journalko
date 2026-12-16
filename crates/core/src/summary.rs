//! Turns the game's JSON result summary into a `GameRecord`.
use crate::ids::{GameId, Guid, SeriesId};
use crate::roster::{Named, Roster};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lobby {
    Casual,
    Private,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub damage: u32,
    pub clean_hits: u32,
    pub punish_hits: u32,
    pub max_combo: u32,
    pub throws: u32,
    pub blocked: u32,
    pub saves: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChampRecord {
    pub champ: Named,
    /// Position of the owning player in the team's `players`.
    pub player: usize,
    pub seconds: u32,
    pub stats: Stats,
    pub special: Vec<(String, i64)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerRecord {
    pub puuid: String,
    pub is_self: bool,
    pub is_duo_partner: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamRecord {
    pub fuse: Named,
    pub rounds_won: u32,
    pub players: Vec<PlayerRecord>,
    pub champs: Vec<ChampRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameRecord {
    pub game: GameId,
    pub series: SeriesId,
    /// `GameStartUtc` exactly as given.
    pub started_at: String,
    pub length_s: u32,
    pub lobby: Lobby,
    pub won: bool,
    pub me: TeamRecord,
    pub them: TeamRecord,
}

/// The key a champion is counted under: its roster slug, or `id:<32 hex>` for one the roster does
/// not know (so an unknown champion is never merged with a known one).
pub fn champ_key(named: &Named) -> String {
    match named {
        Named::Known { slug, .. } => slug.clone(),
        Named::Unknown(id) => format!("id:{}", id.as_str()),
    }
}

/// A team of two: the champion keys in sorted order, joined by `+`. The order played and the fuse do not matter.
/// A Juggernaut player's team is the point's key alone.
pub fn team_key(a: &str, b: &str) -> String {
    if a <= b { format!("{a}+{b}") } else { format!("{b}+{a}") }
}

/// On this fuse a player's first champion plays the whole game and the second never comes in.
pub const JUGGERNAUT: &str = "juggernaut";

impl TeamRecord {
    fn is_juggernaut(&self) -> bool {
        champ_key(&self.fuse) == JUGGERNAUT
    }

    /// The champions that played. Whatever counts, tags, shows or compares champions reads this, never `champs`.
    pub fn played(&self) -> impl Iterator<Item = &ChampRecord> {
        let point_only = self.is_juggernaut();
        self.champs
            .iter()
            .enumerate()
            .filter(move |(i, c)| !point_only || !self.champs[..*i].iter().any(|before| before.player == c.player))
            .map(|(_, c)| c)
    }

    /// Two champions are a team; one is only when a Juggernaut player had no partner. A duo's single champion isn't.
    fn team_of(&self, keys: &[String]) -> Option<String> {
        match keys {
            [a, b] => Some(team_key(a, b)),
            [a] if self.is_juggernaut() && self.players.len() == 1 => Some(a.clone()),
            _ => None,
        }
    }
}

impl GameRecord {
    /// The champions the player played: those of the `is_self` player.
    pub fn my_champs(&self) -> Vec<&ChampRecord> {
        self.me
            .played()
            .filter(|c| self.me.players.get(c.player).is_some_and(|p| p.is_self))
            .collect()
    }

    /// The player's team key; `None` in a duo.
    pub fn my_team(&self) -> Option<String> {
        let keys: Vec<String> = self.my_champs().iter().map(|c| champ_key(&c.champ)).collect();
        self.me.team_of(&keys)
    }

    /// The team key of the whole opposing side, from its distinct champion keys.
    pub fn their_team(&self) -> Option<String> {
        let mut keys: Vec<String> = Vec::new();
        for c in self.them.played() {
            let key = champ_key(&c.champ);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        self.them.team_of(&keys)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NormalizeError {
    #[error("summary is not valid JSON: {0}")]
    Json(String),
    #[error("unsupported summary version: {0}")]
    UnsupportedVersion(String),
    #[error("summary field missing or malformed: {0}")]
    MissingField(&'static str),
    #[error("this player is not in the game")]
    SelfNotInGame,
    #[error("the game never started")]
    NotAGame,
}

pub(crate) type Res<T> = Result<T, NormalizeError>;

pub(crate) fn get<'a>(v: &'a Value, key: &str, name: &'static str) -> Res<&'a Value> {
    v.get(key).ok_or(NormalizeError::MissingField(name))
}

pub(crate) fn get_str<'a>(v: &'a Value, key: &str, name: &'static str) -> Res<&'a str> {
    get(v, key, name)?
        .as_str()
        .ok_or(NormalizeError::MissingField(name))
}

fn get_f64(v: &Value, key: &str, name: &'static str) -> Res<f64> {
    get(v, key, name)?
        .as_f64()
        .ok_or(NormalizeError::MissingField(name))
}

fn get_bool(v: &Value, key: &str, name: &'static str) -> Res<bool> {
    get(v, key, name)?
        .as_bool()
        .ok_or(NormalizeError::MissingField(name))
}

pub(crate) fn get_array<'a>(v: &'a Value, key: &str, name: &'static str) -> Res<&'a Vec<Value>> {
    get(v, key, name)?
        .as_array()
        .ok_or(NormalizeError::MissingField(name))
}

pub(crate) fn get_u64(v: &Value, key: &str, name: &'static str) -> Res<u64> {
    let f = get_f64(v, key, name)?;
    if f >= 0.0 && f.fract() == 0.0 {
        Ok(f as u64)
    } else {
        Err(NormalizeError::MissingField(name))
    }
}

/// Round half away from zero; negatives and NaN become 0, huge values saturate.
/// Tolerant on purpose: one oddly formatted number must not cost the user a whole game's stats.
fn round_u32(f: f64) -> u32 {
    f.round().max(0.0) as u32
}

fn counter(v: &Value, key: &str, name: &'static str) -> Res<u32> {
    Ok(round_u32(get_f64(v, key, name)?))
}

pub(crate) fn guid_field(v: &Value, key: &str, name: &'static str) -> Res<Guid> {
    Guid::parse(get_str(v, key, name)?).ok_or(NormalizeError::MissingField(name))
}

const COMBO_STEPS: [(u32, &str); 8] = [
    (1, "ComboLengthAtLeast1"),
    (2, "ComboLengthAtLeast2"),
    (3, "ComboLengthAtLeast3"),
    (5, "ComboLengthAtLeast5"),
    (8, "ComboLengthAtLeast8"),
    (13, "ComboLengthAtLeast13"),
    (21, "ComboLengthAtLeast21"),
    (34, "ComboLengthAtLeast34"),
];

/// Who wrote the game's result: the game client, or the Riot API. The two hold the same fields under
/// other names; the API has no series, and no mark on a duo partner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Client,
    Api,
}

impl Shape {
    /// The client's name of a field, as this shape spells it.
    pub(crate) fn key(self, client: &'static str) -> Cow<'static, str> {
        match (self, client) {
            (Shape::Client, _) => client.into(),
            (Shape::Api, "PUUID") => "puuid".into(),
            (Shape::Api, _) => {
                let (first, rest) = client.split_at(1);
                (first.to_ascii_lowercase() + rest).into()
            }
        }
    }

    /// The API's player ids are case-sensitive; the client's are not.
    pub(crate) fn same_player(self, a: &str, b: &str) -> bool {
        match self {
            Shape::Client => a.eq_ignore_ascii_case(b),
            Shape::Api => a == b,
        }
    }

    fn player_id(self, id: &str) -> String {
        match self {
            Shape::Client => id.to_string(),
            Shape::Api => crate::api::coded_id(id),
        }
    }
}

struct RawPlayer<'a> {
    value: &'a Value,
    puuid: &'a str,
    team: usize,
}

fn normalize_champ(entry: &Value, player: usize, roster: &Roster) -> Res<ChampRecord> {
    let champ = roster.champion(&guid_field(entry, "ChampionID", "ChampionID")?);
    let cs = get(entry, "CombatStats", "CombatStats")?;
    let mut max_combo = 0;
    for (n, key) in COMBO_STEPS {
        if get_f64(cs, key, "ComboLengthAtLeast")? > 0.0 {
            max_combo = n;
        }
    }
    let stats = Stats {
        damage: counter(cs, "DamageApplied", "DamageApplied")?,
        clean_hits: counter(cs, "CleanHits", "CleanHits")?,
        punish_hits: counter(cs, "PunishHits", "PunishHits")?,
        max_combo,
        throws: counter(cs, "GroundThrowSuccesses", "GroundThrowSuccesses")?
            .saturating_add(counter(cs, "AirThrowSuccesses", "AirThrowSuccesses")?),
        blocked: counter(cs, "BlockedHitsTaken", "BlockedHitsTaken")?,
        saves: counter(cs, "DynamicSaveSuccesses", "DynamicSaveSuccesses")?,
    };
    let seconds = counter(cs, "SecondsPlayed", "SecondsPlayed")?;
    let mut special = Vec::new();
    if let (Named::Known { slug, .. }, Some(list)) = (
        &champ,
        cs.get("AutoGatheredStats").and_then(|a| a.as_array()),
    ) {
        let slug = slug.replace('-', "");
        for item in list {
            let Some(name) = item.get("StatName").and_then(|n| n.as_str()) else {
                continue;
            };
            let Some(rest) = name
                .strip_prefix("lionstats.")
                .and_then(|r| r.strip_prefix(slug.as_str()))
            else {
                continue;
            };
            if rest.is_empty() {
                continue; // an empty stat name is meaningless
            }
            let value = get_f64(item, "StatValue", "StatValue")?;
            special.push((rest.to_string(), value.round() as i64));
        }
    }
    Ok(ChampRecord {
        champ,
        player,
        seconds,
        stats,
        special,
    })
}

fn normalize_team(
    index: usize,
    all: &[RawPlayer<'_>],
    teams: &[Value],
    self_puuid: &str,
    roster: &Roster,
    shape: Shape,
) -> Res<TeamRecord> {
    let modifier = teams
        .get(index)
        .ok_or(NormalizeError::MissingField("GameInfo.Teams"))?;
    let fuse = roster.fuse(&guid_field(modifier, &shape.key("Modifier"), "Modifier")?);
    let members: Vec<&RawPlayer<'_>> = all.iter().filter(|p| p.team == index).collect();
    let first = members
        .first()
        .ok_or(NormalizeError::MissingField("Stats.PlayerData"))?;
    let rounds_won = counter(first.value, &shape.key("RoundsWon"), "RoundsWon")?;
    let is_self = |p: &RawPlayer<'_>| shape.same_player(p.puuid, self_puuid);
    let own_team = members.iter().any(|p| is_self(p));
    let mut players = Vec::new();
    let mut champs = Vec::new();
    for (pos, p) in members.iter().enumerate() {
        players.push(PlayerRecord {
            puuid: shape.player_id(p.puuid),
            is_self: is_self(p),
            is_duo_partner: match shape {
                Shape::Client => get_bool(p.value, "IsLocalDuoPartner", "IsLocalDuoPartner")?,
                Shape::Api => own_team && !is_self(p),
            },
        });
        for entry in get_array(p.value, &shape.key("ChampionData"), "ChampionData")? {
            champs.push(normalize_champ(entry, pos, roster)?);
        }
    }
    Ok(TeamRecord {
        fuse,
        rounds_won,
        players,
        champs,
    })
}

pub fn normalize_summary(
    json: &str,
    self_puuid: &str,
    roster: &Roster,
) -> Result<GameRecord, NormalizeError> {
    let root: Value =
        serde_json::from_str(json).map_err(|e| NormalizeError::Json(e.to_string()))?;
    normalize(&root, self_puuid, roster, Shape::Client)
}

/// The record of a result already parsed. `series` is empty in the API's shape.
pub(crate) fn normalize(root: &Value, self_puuid: &str, roster: &Roster, shape: Shape) -> Res<GameRecord> {
    let frames = root.get(shape.key("Stats").as_ref()).and_then(|stats| stats.get(shape.key("GameDurationFrames").as_ref()));
    if frames.and_then(Value::as_f64) == Some(0.0) {
        return Err(NormalizeError::NotAGame);
    }
    match root.get(shape.key("Version").as_ref()) {
        Some(Value::String(s)) if s == "2" => {}
        Some(Value::String(s)) => {
            return Err(NormalizeError::UnsupportedVersion(
                s.chars().take(32).collect(),
            ))
        }
        Some(other) => {
            let shown: String = other.to_string().chars().take(32).collect();
            return Err(NormalizeError::UnsupportedVersion(shown));
        }
        None => return Err(NormalizeError::UnsupportedVersion("missing".into())),
    }

    let stats = get(root, &shape.key("Stats"), "Stats")?;
    let game_info = get(root, &shape.key("GameInfo"), "GameInfo")?;
    let game = get_str(game_info, &shape.key("GameID"), "GameInfo.GameID")?.to_lowercase();
    let series = match shape {
        Shape::Client => get_str(
            get(root, "SeriesInfo", "SeriesInfo")?,
            "SeriesID",
            "SeriesInfo.SeriesID",
        )?
        .to_lowercase(),
        Shape::Api => String::new(),
    };
    let started_at = get_str(stats, &shape.key("GameStartUtc"), "Stats.GameStartUtc")?.to_string();
    let frames = get_u64(stats, &shape.key("GameDurationFrames"), "Stats.GameDurationFrames")?;
    let length_s = u32::try_from(frames / 60).unwrap_or(u32::MAX);
    let lobby = match get_str(
        get(root, &shape.key("LobbyInfo"), "LobbyInfo")?,
        &shape.key("LobbyType"),
        "LobbyInfo.LobbyType",
    )? {
        "casual" => Lobby::Casual,
        "private" => Lobby::Private,
        other => Lobby::Other(other.to_string()),
    };
    // A missing, negative or fractional winner means the game is unreadable, not a loss.
    let winning = get_u64(
        get(root, &shape.key("Outcome"), "Outcome")?,
        &shape.key("WinningTeam"),
        "Outcome.WinningTeam",
    )?;
    let teams = get_array(game_info, &shape.key("Teams"), "GameInfo.Teams")?;
    if teams.len() != 2 {
        return Err(NormalizeError::MissingField("GameInfo.Teams"));
    }

    let mut players = Vec::new();
    for value in get_array(stats, &shape.key("PlayerData"), "Stats.PlayerData")? {
        let team = get_u64(value, &shape.key("TeamIndex"), "Stats.PlayerData.TeamIndex")?;
        if team > 1 {
            return Err(NormalizeError::MissingField("Stats.PlayerData.TeamIndex"));
        }
        players.push(RawPlayer {
            value,
            puuid: get_str(value, &shape.key("PUUID"), "Stats.PlayerData.PUUID")?,
            team: team as usize,
        });
    }

    let mine = players
        .iter()
        .find(|p| shape.same_player(p.puuid, self_puuid))
        .ok_or(NormalizeError::SelfNotInGame)?
        .team;
    let me = normalize_team(mine, &players, teams, self_puuid, roster, shape)?;
    let them = normalize_team(1 - mine, &players, teams, self_puuid, roster, shape)?;

    Ok(GameRecord {
        game: GameId(game),
        series: SeriesId(series),
        started_at,
        length_s,
        lobby,
        won: winning == mine as u64,
        me,
        them,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn champ(slug: &str, player: usize) -> ChampRecord {
        ChampRecord {
            champ: Named::Known { slug: slug.into(), name: slug.into() },
            player,
            seconds: 0,
            stats: Stats { damage: 0, clean_hits: 0, punish_hits: 0, max_combo: 0, throws: 0, blocked: 0, saves: 0 },
            special: vec![],
        }
    }
    fn player(id: &str, me: bool) -> PlayerRecord {
        PlayerRecord { puuid: id.into(), is_self: me, is_duo_partner: !me }
    }
    fn record(players: Vec<PlayerRecord>, champs: Vec<ChampRecord>) -> GameRecord {
        let unknown_fuse = Named::Unknown(Guid::parse(&"0".repeat(32)).unwrap());
        GameRecord {
            game: GameId("g".into()),
            series: SeriesId("s".into()),
            started_at: String::new(),
            length_s: 0,
            lobby: Lobby::Casual,
            won: true,
            me: TeamRecord { fuse: unknown_fuse.clone(), rounds_won: 2, players, champs },
            them: TeamRecord { fuse: unknown_fuse, rounds_won: 0, players: vec![], champs: vec![] },
        }
    }

    #[test]
    fn keys_for_teams_and_champions() {
        assert_eq!(team_key("thresh", "lux"), "lux+thresh");
        assert_eq!(team_key("lux", "thresh"), "lux+thresh");
        let g = Guid::parse("311B672550B8468BB40E9A33F25323AF").unwrap();
        assert_eq!(champ_key(&Named::Unknown(g)), "id:311b672550b8468bb40e9a33f25323af");
        assert_eq!(champ_key(&Named::Known { slug: "lux".into(), name: "Lux".into() }), "lux");
    }

    #[test]
    fn a_solo_game_has_a_team_of_two() {
        let r = record(vec![player("p1", true)], vec![champ("thresh", 0), champ("lux", 0)]);
        assert_eq!(r.my_champs().len(), 2);
        assert_eq!(r.my_team().as_deref(), Some("lux+thresh"));
    }

    #[test]
    fn a_duo_game_has_no_team() {
        let r = record(vec![player("p1", true), player("p2", false)], vec![champ("lux", 0), champ("thresh", 1)]);
        assert_eq!(r.my_team(), None);
        let mine: Vec<String> = r.my_champs().iter().map(|c| champ_key(&c.champ)).collect();
        assert_eq!(mine, ["lux"]);
    }

    #[test]
    fn their_team_is_the_whole_opposing_side() {
        let mut r = record(vec![player("p1", true)], vec![champ("thresh", 0), champ("lux", 0)]);
        r.them.champs = vec![champ("yasuo", 0), champ("ahri", 1)];
        assert_eq!(r.their_team().as_deref(), Some("ahri+yasuo"));
        r.them.champs = vec![champ("ahri", 0), champ("yasuo", 1)];
        assert_eq!(r.their_team().as_deref(), Some("ahri+yasuo"));
        r.them.champs = vec![champ("ahri", 0)];
        assert_eq!(r.their_team(), None);
        r.them.champs = vec![champ("ahri", 0), champ("ahri", 1)];
        assert_eq!(r.their_team(), None);
        r.them.champs = vec![champ("ahri", 0), champ("yasuo", 0), champ("lux", 1)];
        assert_eq!(r.their_team(), None);
    }

    fn named(slug: &str) -> Named {
        Named::Known { slug: slug.into(), name: slug.into() }
    }
    fn keys(team: &TeamRecord) -> Vec<String> {
        team.played().map(|c| champ_key(&c.champ)).collect()
    }

    /// JUG-count: the fuse decides, not the time played: on another fuse a champion with 0 seconds was on the team.
    #[test]
    fn jug_count_on_juggernaut_only_the_point_played() {
        let mut r = record(vec![player("p1", true)], vec![champ("warwick", 0), champ("sett", 0)]);
        (r.me.champs[0].seconds, r.me.champs[1].seconds) = (207, 0);
        r.me.fuse = named("2x-assist");
        assert_eq!(keys(&r.me), ["warwick", "sett"]);
        assert_eq!(r.my_team().as_deref(), Some("sett+warwick"));
        r.me.fuse = named("juggernaut");
        assert_eq!(keys(&r.me), ["warwick"]);
        assert_eq!(r.my_champs().len(), 1);
        r.me.champs[1].seconds = 3;
        assert_eq!(keys(&r.me), ["warwick"], "a second of play changes nothing");
        assert_eq!(r.me.champs.len(), 2, "the record keeps both");
    }

    #[test]
    fn jug_team_the_points_key_is_the_team_whoever_is_second() {
        for second in ["sett", "ahri"] {
            let mut r = record(vec![player("p1", true)], vec![champ("warwick", 0), champ(second, 0)]);
            r.me.fuse = named("juggernaut");
            r.them = TeamRecord { players: vec![player("p2", false)], ..r.me.clone() };
            assert_eq!((r.my_team().as_deref(), r.their_team().as_deref()), (Some("warwick"), Some("warwick")), "{second}");
        }
    }

    #[test]
    fn jug_them_a_duo_on_juggernaut_keeps_both_and_has_no_team_of_one() {
        let mut r = record(vec![player("p1", true), player("p2", false)], vec![champ("lux", 0), champ("thresh", 1)]);
        r.me.fuse = named("juggernaut");
        r.them = r.me.clone();
        assert_eq!(keys(&r.me), ["lux", "thresh"]);
        assert_eq!(r.my_team(), None, "the player's one champion of a duo");
        assert_eq!(r.their_team().as_deref(), Some("lux+thresh"));
        r.them.champs[1] = champ("lux", 1);
        assert_eq!(r.their_team(), None, "two players on the same champion");
    }

    const FIXTURE_SELF: &str = "00000000-0000-5000-8000-000000000001";
    const GAME1: &str = "fc7aa9a2-0d65-4536-bbec-4c788870747d";
    const LUX: &str = "311b6725-50b8-468b-b40e-9a33f25323af";

    fn fixture(game: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/../../fixtures/summaries/{game}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }
    fn slug(n: &Named) -> &str {
        match n {
            Named::Known { slug, .. } => slug,
            Named::Unknown(_) => "?",
        }
    }

    #[test]
    fn first_captured_game_normalizes_to_known_values() {
        let g = normalize_summary(
            &fixture("fc7aa9a2-0d65-4536-bbec-4c788870747d"),
            FIXTURE_SELF,
            &Roster::bundled(),
        )
        .unwrap();
        assert_eq!(
            g.series,
            SeriesId("a77ea608-c773-4bc5-bf1e-d70f5e8262ed".into())
        );
        assert_eq!(
            (g.started_at.as_str(), g.length_s, &g.lobby, g.won),
            ("2026-11-08T01:20:25Z", 228, &Lobby::Casual, true)
        );
        assert_eq!(
            (
                slug(&g.me.fuse),
                g.me.rounds_won,
                slug(&g.them.fuse),
                g.them.rounds_won
            ),
            ("2x-assist", 2, "freestyle", 0)
        );
        let row = |c: &ChampRecord| {
            (
                slug(&c.champ).to_string(),
                c.stats.damage,
                c.stats.clean_hits,
                c.stats.punish_hits,
                c.stats.max_combo,
                c.stats.throws,
                c.stats.saves,
                c.seconds,
                c.stats.blocked,
            )
        };
        assert_eq!(
            g.me.champs.iter().map(row).collect::<Vec<_>>(),
            vec![
                ("lux".into(), 2741, 96, 2, 21, 0, 0, 145, 20),
                ("thresh".into(), 1838, 78, 0, 34, 0, 2, 116, 1)
            ]
        );
        assert_eq!(
            g.them.champs.iter().map(row).collect::<Vec<_>>(),
            vec![
                ("caitlyn".into(), 1156, 12, 1, 3, 0, 1, 108, 30),
                ("blitzcrank".into(), 1242, 38, 2, 13, 0, 1, 115, 47)
            ]
        );
        assert_eq!(
            g.me.champs[1].special,
            vec![
                ("hooksuccess".to_string(), 3),
                ("teleportsuccess".to_string(), 1)
            ]
        );
        assert_eq!(
            g.them.champs[1].special,
            vec![
                ("steamattackslanded".to_string(), 0),
                ("rocketgrabsuccesses".to_string(), 3)
            ]
        );
        assert!(g.me.players[0].is_self && !g.them.players[0].is_self);
        assert_eq!((g.me.champs[0].player, g.me.champs[1].player), (0, 0));
    }

    #[test]
    fn all_60_fixture_summaries_normalize() {
        let dir = format!("{}/../../fixtures/summaries", env!("CARGO_MANIFEST_DIR"));
        let roster = Roster::bundled();
        let (mut count, mut private, mut casual) = (0, 0, 0);
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let g = normalize_summary(&text, FIXTURE_SELF, &roster)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            count += 1;
            match g.lobby {
                Lobby::Private => private += 1,
                Lobby::Casual => casual += 1,
                Lobby::Other(_) => {}
            }
            for team in [&g.me, &g.them] {
                assert!(
                    matches!(team.fuse, Named::Known { .. }),
                    "{}",
                    path.display()
                );
                for c in &team.champs {
                    assert!(matches!(c.champ, Named::Known { .. }), "{}", path.display());
                }
            }
        }
        assert_eq!((count, private, casual), (60, 49, 11));
    }

    #[test]
    fn unknown_guid_is_not_an_error() {
        let all_f = "ffffffff-ffff-ffff-ffff-ffffffffffff";
        let text = fixture(GAME1);
        assert!(text.contains(LUX));
        let roster = Roster::bundled();
        let base = normalize_summary(&text, FIXTURE_SELF, &roster).unwrap();
        let g = normalize_summary(&text.replace(LUX, all_f), FIXTURE_SELF, &roster).unwrap();
        let expected = crate::ids::Guid::parse(all_f).unwrap();
        assert_eq!(g.me.champs[0].champ, Named::Unknown(expected));
        assert!(g.me.champs[0].special.is_empty());
        assert_eq!(g.me.champs[1..], base.me.champs[1..]);
        assert_eq!(g.them.champs, base.them.champs);
    }

    #[test]
    fn bad_summaries_return_errors() {
        let f = fixture("fc7aa9a2-0d65-4536-bbec-4c788870747d");
        let r = Roster::bundled();
        assert!(matches!(
            normalize_summary(&f[..f.len() / 2], FIXTURE_SELF, &r),
            Err(NormalizeError::Json(_))
        ));
        assert!(matches!(
            normalize_summary(
                &f.replacen("\"Version\":\"2\"", "\"Version\":\"3\"", 1),
                FIXTURE_SELF,
                &r
            ),
            Err(NormalizeError::UnsupportedVersion(_))
        ));
        assert!(matches!(
            normalize_summary(&f, "11111111-1111-5111-8111-111111111111", &r),
            Err(NormalizeError::SelfNotInGame)
        ));
        assert!(matches!(
            normalize_summary("{\"Version\":\"2\"}", FIXTURE_SELF, &r),
            Err(NormalizeError::MissingField(_))
        ));
    }

    #[test]
    fn missing_version_is_unsupported() {
        let r = Roster::bundled();
        assert_eq!(
            normalize_summary("{}", FIXTURE_SELF, &r),
            Err(NormalizeError::UnsupportedVersion("missing".into()))
        );
    }

    #[test]
    fn bundled_roster_parses() {
        let r = Roster::bundled();
        assert_eq!(r.champion_count(), 18);
        assert_eq!(r.fuse_count(), 6);
    }

    #[test]
    fn upper_case_self_puuid_still_matches() {
        let g = normalize_summary(
            &fixture(GAME1),
            &FIXTURE_SELF.to_uppercase(),
            &Roster::bundled(),
        )
        .unwrap();
        assert!(g.me.players[0].is_self);
        assert!(g.won);
    }

    #[test]
    fn three_teams_is_missing_field() {
        let mut v: serde_json::Value = serde_json::from_str(&fixture(GAME1)).unwrap();
        let teams = v["GameInfo"]["Teams"].as_array_mut().unwrap();
        let extra = teams[0].clone();
        teams.push(extra);
        let r = normalize_summary(&v.to_string(), FIXTURE_SELF, &Roster::bundled());
        assert_eq!(r, Err(NormalizeError::MissingField("GameInfo.Teams")));
    }

    #[test]
    fn fractional_stat_value_is_rounded() {
        let mut v: serde_json::Value = serde_json::from_str(&fixture(GAME1)).unwrap();
        let mut changed = 0;
        for p in v["Stats"]["PlayerData"].as_array_mut().unwrap() {
            for c in p["ChampionData"].as_array_mut().unwrap() {
                for s in c["CombatStats"]["AutoGatheredStats"]
                    .as_array_mut()
                    .unwrap()
                {
                    match s["StatName"].as_str().unwrap() {
                        "lionstats.threshhooksuccess" => {
                            s["StatValue"] = serde_json::json!(2.5);
                            changed += 1;
                        }
                        "lionstats.threshteleportsuccess" => {
                            s["StatValue"] = serde_json::json!(1.4);
                            changed += 1;
                        }
                        _ => {}
                    }
                }
            }
        }
        assert_eq!(changed, 8); // 2 stats x 4 champions (every champion lists all stats)
        let g = normalize_summary(&v.to_string(), FIXTURE_SELF, &Roster::bundled()).unwrap();
        assert_eq!(
            g.me.champs[1].special,
            vec![
                ("hooksuccess".to_string(), 3),
                ("teleportsuccess".to_string(), 1)
            ]
        );
    }

    fn base() -> serde_json::Value {
        serde_json::from_str(&fixture(GAME1)).unwrap()
    }
    fn norm(v: &serde_json::Value) -> Result<GameRecord, NormalizeError> {
        normalize_summary(&v.to_string(), FIXTURE_SELF, &Roster::bundled())
    }
    /// Mutable CombatStats of self's (team 1) first champion (Lux).
    fn self_lux_stats(v: &mut serde_json::Value) -> &mut serde_json::Value {
        &mut v["Stats"]["PlayerData"][1]["ChampionData"][0]["CombatStats"]
    }

    /// BLK-read: the champ's own BlockedHitsTaken (the other side's hits it blocked) is its blocked count.
    #[test]
    fn blocked_is_read_from_blocked_hits_taken() {
        let mut v = base();
        self_lux_stats(&mut v)["BlockedHitsTaken"] = serde_json::json!(19);
        self_lux_stats(&mut v)["BlockedHits"] = serde_json::json!(4);
        assert_eq!(norm(&v).unwrap().me.champs[0].stats.blocked, 19);
    }

    /// BLK-missing: a champ without BlockedHitsTaken, or with a string there, fails the game like any counter.
    #[test]
    fn a_missing_or_string_blocked_hits_taken_fails_the_game() {
        let mut v = base();
        self_lux_stats(&mut v).as_object_mut().unwrap().remove("BlockedHitsTaken");
        assert_eq!(norm(&v), Err(NormalizeError::MissingField("BlockedHitsTaken")));
        self_lux_stats(&mut v)["BlockedHitsTaken"] = serde_json::json!("12");
        assert_eq!(norm(&v), Err(NormalizeError::MissingField("BlockedHitsTaken")));
    }

    #[test]
    fn counters_are_tolerant_but_strings_are_rejected() {
        let mut v = base();
        self_lux_stats(&mut v)["CleanHits"] = serde_json::json!(2.5);
        assert_eq!(norm(&v).unwrap().me.champs[0].stats.clean_hits, 3);
        self_lux_stats(&mut v)["CleanHits"] = serde_json::json!(-1);
        assert_eq!(norm(&v).unwrap().me.champs[0].stats.clean_hits, 0);
        self_lux_stats(&mut v)["DamageApplied"] = serde_json::json!(-5.0);
        assert_eq!(norm(&v).unwrap().me.champs[0].stats.damage, 0);
        self_lux_stats(&mut v)["CleanHits"] = serde_json::json!("12");
        assert_eq!(norm(&v), Err(NormalizeError::MissingField("CleanHits")));
    }

    #[test]
    fn duo_team_keeps_player_order_and_positions() {
        let mut v = base();
        let mut extra = v["Stats"]["PlayerData"][1].clone();
        extra["PUUID"] = serde_json::json!("00000000-0000-5000-8000-0000000001ff");
        extra["IsLocalDuoPartner"] = serde_json::json!(true);
        extra["RoundsWon"] = serde_json::json!(9);
        extra["ChampionData"].as_array_mut().unwrap().reverse();
        v["Stats"]["PlayerData"].as_array_mut().unwrap().push(extra);
        let mut player = v["GameInfo"]["Teams"][1]["Players"][0].clone();
        player["PUUID"] = serde_json::json!("00000000-0000-5000-8000-0000000001ff");
        player["IsLocalDuoPartner"] = serde_json::json!(true);
        v["GameInfo"]["Teams"][1]["Players"]
            .as_array_mut()
            .unwrap()
            .push(player);
        let g = norm(&v).unwrap();
        let b = norm(&base()).unwrap();
        assert_eq!(g.me.players.len(), 2);
        assert_eq!(g.me.players[0].puuid, FIXTURE_SELF);
        assert_eq!(
            g.me.players[1].puuid,
            "00000000-0000-5000-8000-0000000001ff"
        );
        assert_eq!(g.me.players.iter().filter(|p| p.is_self).count(), 1);
        assert!(g.me.players[0].is_self && !g.me.players[1].is_self);
        assert!(!g.me.players[0].is_duo_partner && g.me.players[1].is_duo_partner);
        assert_eq!(g.me.champs.len(), 4);
        assert_eq!(
            g.me.champs.iter().map(|c| c.player).collect::<Vec<_>>(),
            vec![0, 0, 1, 1]
        );
        assert_eq!(g.me.champs[..2], b.me.champs[..]);
        assert_eq!(slug(&g.me.champs[2].champ), "thresh");
        assert_eq!(slug(&g.me.champs[3].champ), "lux");
        assert_eq!(g.me.rounds_won, b.me.rounds_won);
        assert_eq!(g.them, b.them);
        assert_eq!((g.won, g.length_s), (b.won, b.length_s));
    }

    #[test]
    fn special_matching_edge_cases() {
        let mut v = base();
        let stats = self_lux_stats(&mut v)["AutoGatheredStats"]
            .as_array_mut()
            .unwrap();
        stats.push(serde_json::json!({"StatName": "lionstats.lux", "StatValue": 7}));
        stats.push(serde_json::json!({"StatName": "luxgeysersuccess", "StatValue": 8}));
        stats.push(serde_json::json!({"StatName": "lionstats.luxextra", "StatValue": 4}));
        let g = norm(&v).unwrap();
        let special = &g.me.champs[0].special;
        assert!(special.iter().all(|(n, _)| !n.is_empty()));
        let mut expected = norm(&base()).unwrap().me.champs[0].special.clone();
        expected.push(("extra".to_string(), 4));
        assert_eq!(special, &expected);
    }

    #[test]
    fn negative_winning_team_is_unreadable() {
        let mut v = base();
        v["Outcome"]["WinningTeam"] = serde_json::json!(-1);
        assert_eq!(
            norm(&v),
            Err(NormalizeError::MissingField("Outcome.WinningTeam"))
        );
    }

    #[test]
    fn echoed_version_is_capped() {
        for version in ["x".repeat(500), "é".repeat(40)] {
            let mut v = base();
            v["Version"] = serde_json::json!(version);
            match norm(&v) {
                Err(NormalizeError::UnsupportedVersion(shown)) => {
                    assert!(shown.chars().count() <= 32)
                }
                other => panic!("unexpected {other:?}"),
            }
        }
    }
}
