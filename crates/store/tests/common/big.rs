//! A generated large data folder: raw run files, summaries and names files for many made-up sets,
//! to check that every screen holds up at the size of a long-time player's journal. Deterministic for a
//! seed. Only made-up player ids (`big-opp-0001`) and names (`Rival0001`, or with a showcase made-up gamer
//! tags and the player name it is given) are written.
//!
//! Included by path from `tests/big.rs` and from the `big_data_dir` and `time_views` examples.
#![allow(dead_code)]

use std::path::Path;

use journal_core::ids::{GameId, LogTime};
use journal_store::paths::DataDir;
use journal_store::runlog::{RunHeader, RunLog, RunSink};
use serde_json::Value;

/// The player's id in the generated data; the same as the fixtures', so their state.db identity works.
pub const BIG_SELF: &str = "00000000-0000-5000-8000-000000000001";
/// A second made-up own player id, for a journal played by two accounts.
pub const BIG_SECOND: &str = "00000000-0000-5000-8000-0000000000aa";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BigSpec {
    pub sets: u32,
    pub games: u32,
    pub teams: u32,
    /// Training sessions (one game each), in the mornings of the days that have sets.
    pub lab_sessions: u32,
    pub seed: u64,
    /// `Some(n)`: from the n-th day that has sets (counting from 0) everything is played by
    /// `BIG_SECOND`; before it, and with `None`, by `BIG_SELF`.
    pub second_account_from_day: Option<u32>,
    /// `Some`: the journal for the download page's screenshots. `None` keeps the pinned output the budget
    /// tests measure.
    pub showcase: Option<Showcase>,
    /// The demo's journal (`journalko.com/demo`): played by `DEMO_SELF` against 25 regulars and a few one-time
    /// opponents, more sets toward the last day, every name tagged `#DEMO`. Needs a showcase.
    pub demo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Showcase {
    /// A UTC midnight: the 90 days of sets end there.
    pub until_ms: i64,
    /// The player's shown name. A real one comes from the command line: no tracked file names a real player.
    pub player: &'static str,
}

pub const FULL: BigSpec = BigSpec {
    sets: 1_500,
    games: 5_000,
    teams: 40,
    lab_sessions: 500,
    seed: 7,
    second_account_from_day: None,
    showcase: None,
    demo: false,
};
/// About 120 sets and 40 training sessions: the public demo, opened without a login.
pub const DEMO: BigSpec = BigSpec { sets: 120, games: 400, teams: 8, lab_sessions: 40, seed: 11, second_account_from_day: None, showcase: None, demo: true };
/// The journal of a demo player who shares a profile.
pub const DEMO_OTHER: BigSpec = BigSpec { sets: 30, games: 95, teams: 3, seed: 12, ..DEMO };
/// The demo player's own id: no fixture's.
pub const DEMO_SELF: &str = "demo-player-0000";
/// `FULL` with its last third of days played by a second account (about 1,000 and 500 sets).
pub const FULL_SPLIT: BigSpec = BigSpec { second_account_from_day: Some(60), ..FULL };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BigCounts {
    pub sets: u32,
    pub games: u32,
    /// Games of the last day left without a summary, so the screens show "pending".
    pub pending: u32,
    pub last_set_at: i64,
}

/// 2026-11-21T00:00:00Z: the generated sets fill the 90 days before it.
pub const BIG_END_MS: i64 = 1_795_219_200_000;
pub const DAY_MS: i64 = 86_400_000;
const DAYS: i64 = 90;

/// xorshift64*: small, deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn uuid(&mut self) -> String {
        let a = self.next();
        let b = self.next();
        format!(
            "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
            a >> 32,
            (a >> 16) & 0xffff,
            a & 0xfff,
            (b >> 48) & 0xfff,
            b & 0xffff_ffff_ffff
        )
    }
}

/// The year, month and day that are `days` days after 1970-01-01.
pub fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// `[2026.11.08-15.30.13:321][  1]`, the game's own log prefix (UTC).
fn stamp(ms: i64) -> String {
    let (y, m, d) = civil(ms.div_euclid(DAY_MS));
    let rest = ms.rem_euclid(DAY_MS);
    let s = rest / 1000;
    format!("[{y:04}.{m:02}.{d:02}-{:02}.{:02}.{:02}:{:03}][  1]", s / 3600, s % 3600 / 60, s % 60, rest % 1000)
}

/// `2026-11-08T05:17:28Z`, the summary's `GameStartUtc`.
fn iso(ms: i64) -> String {
    let (y, m, d) = civil(ms.div_euclid(DAY_MS));
    let s = ms.rem_euclid(DAY_MS) / 1000;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s % 3600 / 60, s % 60)
}

fn manifest_path(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join(rel)
}

struct Roster {
    champs: Vec<(String, String)>, // (guid, slug)
    fuses: Vec<String>,
}

fn roster() -> Roster {
    let text = std::fs::read_to_string(manifest_path("crates/core/roster.json")).unwrap();
    let root: Value = serde_json::from_str(&text).unwrap();
    let mut champs: Vec<(String, String)> = root["champions"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, e)| (id.clone(), e["slug"].as_str().unwrap().to_string()))
        .collect();
    champs.sort_by(|a, b| a.1.cmp(&b.1));
    let mut fuses: Vec<(String, String)> = root["fuses"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, e)| (id.clone(), e["slug"].as_str().unwrap().to_string()))
        .collect();
    fuses.sort_by(|a, b| a.1.cmp(&b.1));
    Roster { champs, fuses: fuses.into_iter().map(|(id, _)| id).collect() }
}

/// A fixture summary used as the template for every generated one.
const TEMPLATE: &str = "fixtures/summaries/0388aecd-c80d-4663-aebe-07b4607b78fb.json";

struct Game {
    id: String,
    start: i64,
    length_s: i64,
    won: bool,
    mine: (usize, usize),
    my_fuse: usize,
}

struct Set {
    series: String,
    start: i64,
    opponent: u32,
    theirs: (usize, usize),
    their_fuse: usize,
    lobby: &'static str,
    games: Vec<Game>,
}

/// The player's teams: `n` fixed pairs of roster champions, the first one Lux + Thresh.
fn team_pairs(roster: &Roster, n: u32, rng: &mut Rng) -> Vec<(usize, usize)> {
    let slug = |s: &str| roster.champs.iter().position(|c| c.1 == s).unwrap();
    let mut pairs = vec![(slug("lux"), slug("thresh"))];
    let count = roster.champs.len();
    while pairs.len() < n as usize && pairs.len() < count * (count - 1) / 2 {
        let a = rng.below(count as u64) as usize;
        let b = rng.below(count as u64) as usize;
        if a != b && !pairs.iter().any(|&(x, y)| (x, y) == (a, b) || (x, y) == (b, a)) {
            pairs.push((a, b));
        }
    }
    pairs
}

/// Each planned set's opponent number, in order (planning only, nothing is written).
pub fn opponents_of(spec: &BigSpec) -> Vec<u32> {
    plan(spec, &roster()).iter().map(|s| s.opponent).collect()
}

fn plan(spec: &BigSpec, roster: &Roster) -> Vec<Set> {
    let mut rng = Rng::new(spec.seed);
    let teams = team_pairs(roster, spec.teams, &mut rng);
    // Opponents come from their own generator, so the main sequence does not depend on them: a few dozen regulars (1..=44), most opponents met once (1000 and up), a handful met many times.
    let mut opp = Rng::new(spec.seed ^ 0x5249_5641_4c53);
    let mut fresh = 0u32;
    // Games per set: one each, then the rest spread at random with a cap of 9.
    let mut sizes = vec![1u32; spec.sets as usize];
    let mut left = spec.games.saturating_sub(spec.sets);
    while left > 0 {
        let i = rng.below(u64::from(spec.sets)) as usize;
        if sizes[i] < 9 {
            sizes[i] += 1;
            left -= 1;
        }
    }
    // A showcase's newest set is a long one, so History opens on a set worth a look.
    if spec.showcase.is_some() {
        if let Some(newest) = sizes.last_mut() {
            *newest = SHOWCASE_NEWEST.len() as u32;
        }
    }
    // Sets per day: spread evenly over the 90 days, newest last.
    let first_day = spec.showcase.map_or(BIG_END_MS, |s| s.until_ms) - DAYS * DAY_MS;
    let mut sets = Vec::with_capacity(sizes.len());
    let mut clock = 0i64;
    let mut day = -1i64;
    for (i, size) in sizes.iter().enumerate() {
        let this_day = if spec.demo {
            // Thicker toward the last day, so today and this week have sets.
            (DAYS as f64 * (i as f64 / f64::from(spec.sets)).sqrt()) as i64
        } else {
            i as i64 * DAYS / i64::from(spec.sets.max(1))
        };
        if this_day != day {
            day = this_day;
            // Evenings: 16:00 UTC plus up to two hours.
            clock = first_day + day * DAY_MS + 16 * 3_600_000 + rng.below(7_200_000) as i64;
        }
        let pick_team = |rng: &mut Rng| -> usize {
            if rng.chance(34) { 0 } else { rng.below(teams.len() as u64) as usize }
        };
        let mut team = pick_team(&mut rng);
        let swap_at = if *size >= 2 && rng.chance(10) { Some(1 + rng.below(u64::from(*size - 1)) as u32) } else { None };
        let my_fuse = rng.below(roster.fuses.len() as u64) as usize;
        let theirs = loop {
            let a = rng.below(roster.champs.len() as u64) as usize;
            let b = rng.below(roster.champs.len() as u64) as usize;
            if a != b {
                break (a, b);
            }
        };
        let start = clock;
        let mut games = Vec::new();
        for g in 0..*size {
            if Some(g) == swap_at {
                team = (team + 1 + rng.below(teams.len() as u64 - 1) as usize) % teams.len();
            }
            clock += 20_000 + rng.below(40_000) as i64;
            let length_s = 60 + rng.below(180) as i64;
            games.push(Game {
                id: rng.uuid(),
                start: clock,
                length_s,
                won: rng.chance(52),
                mine: teams[team],
                my_fuse,
            });
            clock += length_s * 1000;
        }
        clock += 60_000 + rng.below(600_000) as i64;
        let series = rng.uuid();
        // An unused draw: removing it would move every later draw, and with them the pinned totals.
        let _ = rng.below(400);
        let r = opp.below(100);
        let opponent = if spec.demo && r < 80 {
            1 + opp.below(25) as u32
        } else if spec.demo {
            fresh += 1;
            999 + fresh
        } else if r < 8 {
            1 + opp.below(4) as u32
        } else if r < 30 {
            5 + opp.below(40) as u32
        } else {
            fresh += 1;
            999 + fresh
        };
        sets.push(Set {
            series,
            start,
            opponent,
            theirs,
            their_fuse: rng.below(roster.fuses.len() as u64) as usize,
            lobby: if rng.chance(70) { "casual" } else { "private" },
            games,
        });
    }
    if let (Some(_), Some(newest)) = (spec.showcase, sets.last_mut()) {
        for (game, won) in newest.games.iter_mut().zip(SHOWCASE_NEWEST) {
            game.won = won;
        }
    }
    // The demo's last Saturday: three sets of two brackets.
    if spec.demo {
        let saturday = sets.len() - 5..sets.len() - 2;
        sets[saturday].iter_mut().for_each(|set| set.lobby = "private");
        let newest = sets.len() - 3;
        for (game, won) in sets[newest].games.iter_mut().zip([false, true, true, true]) {
            game.won = won;
        }
    }
    sets
}

/// The showcase's newest set, game by game: a 3-2 won from behind.
const SHOWCASE_NEWEST: [bool; 5] = [true, false, false, true, true];

/// Made-up gamer tags, none a known player's. Opponents 1..=59 (the regulars among them) get one each.
const SHOWCASE_TAGS: [&str; 60] = [
    "ZeroScope", "Kairo", "mochibun", "TideTurner", "nopecat", "Bramblewick", "xVoltx", "Pancake", "Sir Blocksalot",
    "quietstorm", "Ruka", "DashCancelDan", "velvetfox", "Nimbus", "softlaunch", "ByteSized", "Grimble", "tofu_enjoyer",
    "Marrow", "Juno", "PlusFrames", "lilsprout", "Cobalt", "TechChase", "Zephyrine", "WakeupReversal", "HollowPip",
    "saltlamp", "Orbit", "Mirelle", "GrabBag", "crumbs", "Okto", "FrameTrap", "Bonfire", "yuzu", "RedLantern", "skippy",
    "Tessellate", "coldbrew", "Moth", "Sable", "Thunderbun", "Inkwell", "papaya", "RollbackRita", "Gravel",
    "dreamstatic", "Kestrel", "Quill", "meatball", "Nova Pilot", "Rustle", "Pebbles", "counterhit", "Lumen", "Tako",
    "Wisp", "Fernweh", "halfpipe",
];

/// Endings for the opponents past the first 60, so one-time opponents read like varied tags.
const SHOWCASE_ENDINGS: [&str; 40] = [
    "_", "x", "GG", "TV", "77", "99", "jr", "Main", "2", "_xo", "OTG", "7", "Prime", "Lab", "_mx", "Neo", "42", "88",
    "Zero", "_ttv", "One", "13", "21", "XD", "Max", "Kid", "Pro", "ish", "s", "o", "_v2", "404", "Kun", "Sol", "3", "Alt",
    "Jr", "5", "_gg", "Ace",
];

/// Unique per opponent: tag and round fix the name, the ending index `(round - 1 + 7 * tag) % 40` differs for
/// each round of a tag up to 40, and a later round adds `_<round>`, which no ending is.
fn opponent_name(spec: &BigSpec, opponent: u32) -> String {
    if spec.showcase.is_none() {
        return format!("Rival{opponent:04}");
    }
    let name = showcase_name(opponent);
    if spec.demo { format!("{name}#DEMO") } else { name }
}

fn showcase_name(opponent: u32) -> String {
    let index = opponent as usize % SHOWCASE_TAGS.len();
    let tag = SHOWCASE_TAGS[index];
    match opponent as usize / SHOWCASE_TAGS.len() {
        0 => tag.to_string(),
        round if round <= SHOWCASE_ENDINGS.len() => {
            format!("{tag}{}", SHOWCASE_ENDINGS[(round - 1 + 7 * index) % SHOWCASE_ENDINGS.len()])
        }
        round => format!("{tag}_{round}"),
    }
}

fn pick(slot: &str, guid: &str) -> String {
    format!("LogLionSeriesManager: Processing PlayerSelectedChampion [slot: ELionPregameSlot::{slot}, champion: {}]", guid.to_uppercase())
}

fn set_lines(set: &Set, roster: &Roster) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    let mut at = set.start;
    let mut line = |at: i64, text: String| out.push((at, format!("{}{text}", stamp(at))));
    line(at, format!("LogLionSeriesManager: starting new online series {} from 203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]", set.series));
    line(at + 1_000, "LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]".into());
    for (n, game) in set.games.iter().enumerate() {
        let swapped = n > 0 && game.mine != set.games[n - 1].mine;
        if n == 0 || swapped {
            if swapped {
                line(at + 1, "LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]".into());
            }
            line(at + 2_000, pick("LeftPoint", &roster.champs[game.mine.0].0));
            line(at + 2_500, pick("LeftAssist", &roster.champs[game.mine.1].0));
            line(at + 3_000, pick("RightPoint", &roster.champs[set.theirs.0].0));
            line(at + 3_500, pick("RightAssist", &roster.champs[set.theirs.1].0));
        }
        line(game.start - 5_000, "LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]".into());
        line(game.start, format!("LogLionSeriesManager: game started [game-id: {}]", game.id));
        let end = game.start + game.length_s * 1000;
        line(end, format!("LogLionGameMode: Completed ProcessEndOfGame for {}: Result:ELionMegaPacketOutcomeResult::complete", game.id));
        line(end + 1, "LogLionSeriesManager: Update state [State:ELionSeriesState::PostMatch]".into());
        let last = n + 1 == set.games.len();
        let next_swaps = !last && set.games[n + 1].mine != game.mine;
        let choice = if last { "Rejected" } else if next_swaps { "AcceptedChangeOptions" } else { "Accepted" };
        line(end + 2_000, format!("LogLionSeriesManager: Processing PlayerSelectedRunbackChoice [slot: ELionPregameSlot::LeftPoint, choice ELionPostsetRunbackChoice::{choice}]"));
        at = end + 2_000;
    }
    line(at + 10, "LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]".into());
    out
}

/// The kept lines of one offline training session with one game, in the fixtures' shapes: picks, the
/// fuse, the game with a few pauses, its end, Idle, then the bot lines the game writes after Idle.
fn lab_lines(start: i64, pair: (usize, usize), fuse: usize, roster: &Roster, rng: &mut Rng) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    let mut line = |at: i64, text: String| out.push((at, format!("{}{text}", stamp(at))));
    line(start, format!("LogLionSeriesManager: starting new offline series from ruleset DA_LionTrainingRuleset (series id = {})", rng.uuid().to_uppercase()));
    line(start + 1, "LogLionSeriesManager: Update state [State:ELionSeriesState::Pregame]".into());
    line(start + 4_000, pick("LeftPoint", &roster.champs[pair.0].0));
    line(start + 6_000, pick("LeftAssist", &roster.champs[pair.1].0));
    line(start + 8_000, format!("LogLionSeriesManager: Processing PlayerSelectedModifier [slot: ELionPregameSlot::LeftPoint, modifier: {}]", roster.fuses[fuse].to_uppercase()));
    line(start + 10_000, "LogLionSeriesManager: Update state [State:ELionSeriesState::InGame]".into());
    let game = rng.uuid();
    let begin = start + 15_000;
    line(begin, format!("LogLionSeriesManager: game started [game-id: {game}]"));
    let mut at = begin;
    for _ in 0..rng.below(4) {
        at += 60_000 + rng.below(300_000) as i64;
        line(at, "LogLionPauseManager: Pause state changed event: PAUSE [current-frame:1 target-frame:1 player-index:0 menu-tag:None]".into());
        at += 5_000 + rng.below(90_000) as i64;
        line(at, "LogLionPauseManager: Pause state changed event: UNPAUSE [current-frame:2 target-frame:2 player-index:0 menu-tag:None]".into());
    }
    let end = at + 60_000 + rng.below(240_000) as i64;
    line(end, format!("LogLionGameMode: Completed ProcessEndOfGame for {game}: Result:ELionMegaPacketOutcomeResult::end_requested"));
    line(end + 500, "LogLionSeriesManager: Update state [State:ELionSeriesState::Idle]".into());
    line(end + 600, "LogLionGameMode: Destroy BotController".into());
    line(end + 601, "LogLionGameMode: Destroy MLBotController".into());
    out
}

/// The training sessions of each day that has sets: one `(pair, fuse)` per session, about a fifth of them on pairs the player never plays in a match. Drawn from their own generator, so the sets do not change with it.
fn lab_plan(spec: &BigSpec, roster: &Roster, days: usize) -> Vec<Vec<((usize, usize), usize)>> {
    let teams = team_pairs(roster, spec.teams, &mut Rng::new(spec.seed));
    let mut rng = Rng::new(spec.seed ^ 0x01AB_71E0);
    let mut per_day = vec![Vec::new(); days];
    let count = roster.champs.len();
    for i in 0..spec.lab_sessions as usize {
        let day = i * days / (spec.lab_sessions as usize).max(1);
        let pair = if rng.chance(20) {
            loop {
                let a = rng.below(count as u64) as usize;
                let b = rng.below(count as u64) as usize;
                if a != b && !teams.iter().any(|&(x, y)| (x, y) == (a, b) || (x, y) == (b, a)) {
                    break (a, b);
                }
            }
        } else if rng.chance(40) {
            teams[0]
        } else {
            teams[rng.below(teams.len() as u64) as usize]
        };
        per_day[day].push((pair, rng.below(roster.fuses.len() as u64) as usize));
    }
    per_day
}

fn dashed(guid32: &str) -> String {
    format!("{}-{}-{}-{}-{}", &guid32[0..8], &guid32[8..12], &guid32[12..16], &guid32[16..20], &guid32[20..32])
}

fn summary(template: &Value, self_id: &str, set: &Set, game: &Game, roster: &Roster, rng: &mut Rng) -> Vec<u8> {
    let mut v = template.clone();
    let opp = format!("big-opp-{:04}", set.opponent);
    v["SeriesInfo"]["SeriesID"] = Value::from(set.series.clone());
    v["GameInfo"]["GameID"] = Value::from(game.id.clone());
    v["GameInfo"]["StartTime"] = Value::from(iso(game.start));
    v["Stats"]["GameID"] = Value::from(game.id.clone());
    v["Stats"]["MatchID"] = Value::from(rng.uuid());
    v["Stats"]["GameStartUtc"] = Value::from(iso(game.start));
    v["Stats"]["GameDurationFrames"] = Value::from(game.length_s * 60);
    v["LobbyInfo"]["LobbyType"] = Value::from(set.lobby);
    v["LobbyInfo"]["LobbyID"] = Value::from(rng.uuid());
    v["Outcome"]["WinningTeam"] = Value::from(if game.won { 0 } else { 1 });
    let sides = [
        (self_id.to_string(), game.mine, game.my_fuse, game.won),
        (opp, set.theirs, set.their_fuse, !game.won),
    ];
    for (team, (puuid, champs, fuse, won)) in sides.iter().enumerate() {
        let guids = [dashed(&roster.champs[champs.0].0), dashed(&roster.champs[champs.1].0)];
        v["GameInfo"]["Teams"][team]["Modifier"] = Value::from(dashed(&roster.fuses[*fuse]));
        let info = &mut v["GameInfo"]["Teams"][team]["Players"][0];
        info["PUUID"] = Value::from(puuid.clone());
        for (i, g) in guids.iter().enumerate() {
            info["Champions"][i]["ChampionGUID"] = Value::from(g.clone());
        }
        let player = &mut v["Stats"]["PlayerData"][team];
        player["PUUID"] = Value::from(puuid.clone());
        player["TeamIndex"] = Value::from(team);
        player["IsWinner"] = Value::from(*won);
        player["RoundsWon"] = Value::from(if *won { 2 } else { rng.below(2) });
        for (i, g) in guids.iter().enumerate() {
            let champ = &mut player["ChampionData"][i];
            champ["ChampionID"] = Value::from(g.clone());
            let cs = &mut champ["CombatStats"];
            cs["DamageApplied"] = Value::from(4_000 + rng.below(16_000));
            cs["CleanHits"] = Value::from(100 + rng.below(500));
            cs["PunishHits"] = Value::from(rng.below(30));
            cs["GroundThrowSuccesses"] = Value::from(rng.below(6));
            cs["AirThrowSuccesses"] = Value::from(rng.below(3));
            cs["BlockedHitsTaken"] = Value::from(rng.below(30));
            cs["DynamicSaveSuccesses"] = Value::from(rng.below(12));
            cs["SecondsPlayed"] = Value::from(game.length_s / 2 + rng.below(30) as i64);
            let longest = [1, 2, 3, 5, 8, 13, 21, 34][rng.below(8) as usize];
            for step in [1, 2, 3, 5, 8, 13, 21, 34] {
                cs[format!("ComboLengthAtLeast{step}")] = Value::from(if step <= longest { 1 + rng.below(20) } else { 0 });
            }
            if let Some(list) = cs["AutoGatheredStats"].as_array_mut() {
                for item in list {
                    item["StatValue"] = Value::from(rng.below(6));
                }
            }
        }
    }
    serde_json::to_vec(&v).unwrap()
}

/// The live set's opponent: one of the regulars, so Rivals has a history with them.
const LIVE_OPPONENT: u32 = 1;

/// A showcase's live set, for Home's picture of a set still being played: one online set against a regular, the
/// player on Lux + Thresh, games 1 and 2 finished (1-1) and game 3 started two and a half minutes before `now_ms`.
/// Written into the folder `side`: the game's log as `Lion.log` (UTF-8 with a BOM, CRLF, as the game writes it, region
/// line first), and laid out as a DataDir, the summaries and names files of games 1 and 2.
pub fn write_live_set(side: &Path, spec: &BigSpec, now_ms: i64) {
    let player = spec.showcase.expect("a live set belongs to a showcase").player;
    let data = DataDir::at(side);
    data.create().unwrap();
    let roster = roster();
    let slug = |s: &str| roster.champs.iter().position(|c| c.1 == s).unwrap();
    let mut rng = Rng::new(spec.seed ^ 0x11FE_5E70);
    let start = now_ms - 12 * 60_000;
    let mut clock = start + 30_000;
    let mut games = Vec::new();
    for (length_s, won) in [(190, true), (230, false), (0, false)] {
        games.push(Game { id: rng.uuid(), start: clock, length_s, won, mine: (slug("lux"), slug("thresh")), my_fuse: 0 });
        clock += length_s * 1000 + 60_000;
    }
    let set = Set { series: rng.uuid(), start, opponent: LIVE_OPPONENT, theirs: (slug("ahri"), slug("darius")), their_fuse: 1, lobby: "casual", games };

    let playing = format!("game started [game-id: {}]", set.games[2].id);
    let mut lines = set_lines(&set, &roster);
    let cut = lines.iter().position(|(_, l)| l.ends_with(&playing)).unwrap();
    lines.truncate(cut + 1);
    let opened = start - 30_000;
    let mut text = format!("\u{feff}{}LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity \"am\" in client config\r\n", stamp(opened));
    for (_, line) in &lines {
        text.push_str(line);
        text.push_str("\r\n");
    }
    std::fs::write(side.join("Lion.log"), text).unwrap();

    let template: Value = serde_json::from_str(&std::fs::read_to_string(manifest_path(TEMPLATE)).unwrap()).unwrap();
    for game in &set.games[..2] {
        let id = GameId(game.id.clone());
        std::fs::write(data.summary(&id), summary(&template, BIG_SELF, &set, game, &roster, &mut rng)).unwrap();
        let names = serde_json::json!({ format!("big-opp-{LIVE_OPPONENT:04}"): opponent_name(spec, LIVE_OPPONENT), BIG_SELF: player });
        std::fs::write(data.names(&id), serde_json::to_vec(&names).unwrap()).unwrap();
    }
}

pub fn write_big(data: &DataDir, spec: &BigSpec) -> BigCounts {
    data.create().unwrap();
    let roster = roster();
    let template: Value = serde_json::from_str(&std::fs::read_to_string(manifest_path(TEMPLATE)).unwrap()).unwrap();
    let sets = plan(spec, &roster);
    let mut rng = Rng::new(spec.seed ^ 0xA5A5);
    let last_day = sets.last().map_or(0, |s| s.start.div_euclid(DAY_MS));
    let mut counts = BigCounts { sets: 0, games: 0, pending: 0, last_set_at: sets.last().map_or(0, |s| s.start) };

    let mut by_day: Vec<Vec<&Set>> = Vec::new();
    for set in &sets {
        let day = set.start.div_euclid(DAY_MS);
        match by_day.last_mut() {
            Some(list) if list[0].start.div_euclid(DAY_MS) == day => list.push(set),
            _ => by_day.push(vec![set]),
        }
    }
    let labs = lab_plan(spec, &roster, by_day.len());
    let mut lab_rng = Rng::new(spec.seed ^ 0x7AB0_0001);
    for (file, day_sets) in by_day.iter().enumerate() {
        // Training in the morning (from 10:00 UTC, one session every 30 minutes), sets in the evening.
        let morning = day_sets[0].start.div_euclid(DAY_MS) * DAY_MS + 10 * 3_600_000;
        let mut lines: Vec<(i64, String)> = Vec::new();
        for (k, (pair, fuse)) in labs[file].iter().enumerate() {
            let start = morning + k as i64 * 1_800_000 + lab_rng.below(60_000) as i64;
            lines.extend(lab_lines(start, *pair, *fuse, &roster, &mut lab_rng));
        }
        lines.extend(day_sets.iter().flat_map(|s| set_lines(s, &roster)));
        // Every run opens with its region line, as the game writes it: the first account plays in
        // the Americas, the second in Europe.
        let second = spec.second_account_from_day.is_some_and(|from| file as u32 >= from);
        let opened = lines[0].0 - 30_000;
        let region = if second { "eu" } else { "am" };
        lines.insert(
            0,
            (opened, format!("{}LogLionOnlinePlatformSubsystem: Warning: Looking For Affinity \"{region}\" in client config", stamp(opened))),
        );
        let mut log = RunLog::open(&data.logs()).unwrap();
        log.start(RunHeader { file_id: file as u64 + 1, start: 0, opened_at: LogTime(lines[0].0 - 60_000) }).unwrap();
        for (i, (_, text)) in lines.iter().enumerate() {
            log.append((i as u64 + 1) * 100, text).unwrap();
        }
        log.sync().unwrap();
        log.close(LogTime(lines[lines.len() - 1].0 + 60_000), true).unwrap();
    }
    // Which account played each day: the days are numbered as the run files are.
    let day_index = |set: &Set| by_day.iter().position(|day| day[0].start.div_euclid(DAY_MS) == set.start.div_euclid(DAY_MS)).unwrap_or(0);
    let player_of = |set: &Set| match spec.second_account_from_day {
        // The second account has no name yet: the picker labels it by its region.
        Some(from) if day_index(set) as u32 >= from => (BIG_SECOND, None),
        _ => (if spec.demo { DEMO_SELF } else { BIG_SELF }, Some(spec.showcase.map_or("Owner", |s| s.player))),
    };
    for set in &sets {
        counts.sets += 1;
        let on_last_day = set.start.div_euclid(DAY_MS) == last_day;
        let (self_id, self_name) = player_of(set);
        for (n, game) in set.games.iter().enumerate() {
            counts.games += 1;
            let id = GameId(game.id.clone());
            // On the last day the last game of every other set has no summary yet.
            // A showcase has every summary: History opens on the newest set, and it must show stats.
            if spec.showcase.is_none() && on_last_day && n + 1 == set.games.len() && counts.sets.is_multiple_of(2) {
                counts.pending += 1;
                continue;
            }
            std::fs::write(data.summary(&id), summary(&template, self_id, set, game, &roster, &mut rng)).unwrap();
            let mut names = serde_json::json!({ format!("big-opp-{:04}", set.opponent): opponent_name(spec, set.opponent) });
            if let Some(name) = self_name {
                names[self_id] = serde_json::Value::from(name);
            }
            std::fs::write(data.names(&id), serde_json::to_vec(&names).unwrap()).unwrap();
        }
    }
    counts
}
