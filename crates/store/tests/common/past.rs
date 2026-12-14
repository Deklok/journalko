//! Made-up sets as the game's log shows them, as the PC's own summaries tell them, and as the linked web account gives
//! them. Included by path from the store's and the app's tests.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::Path;

use journal_core::api::coded_id;
use journal_core::ids::{GameId, LogTime};
use journal_store::past::{folder_of, keep_copy, keep_list, Past, PastGame, PastSet};
use journal_store::paths::DataDir;
use journal_store::runlog::{RunHeader, RunLog, RunSink};
use journal_store::state::StateDb;
use serde_json::{json, Value};

pub const MIN: i64 = 60_000;
/// 2026-11-08T12:00:00Z.
pub const NOON: i64 = 1_794_139_200_000;
/// The linked player, as this PC knows them.
pub const ME: u32 = 1;
pub const SEALED: &str = "c2VhbGVk";
pub const EDITION: &str = "13-1-1";

pub fn game(n: u32) -> String {
    format!("00000000-0000-6000-8000-{n:012}")
}
pub fn set(n: u32) -> String {
    format!("00000000-0000-7000-8000-{n:012}")
}
pub fn player(n: u32) -> String {
    format!("00000000-0000-5000-8000-{n:012}")
}

/// Riot's id of a player for the website: another one, where capitals count.
pub fn riot_id(here: &str) -> String {
    format!("Site_{here}X")
}
/// The same as the site writes it.
pub fn site_id(here: &str) -> String {
    coded_id(&riot_id(here))
}

/// One game of three minutes. `start`: minutes after `NOON`.
#[derive(Debug, Clone, Copy)]
pub struct Game {
    pub id: u32,
    pub start: i64,
    pub won: bool,
    pub me: u32,
    pub rival: u32,
}

pub fn won(id: u32, start: i64) -> Game {
    Game { id, start, won: true, me: ME, rival: 7 }
}
pub fn lost(id: u32, start: i64) -> Game {
    Game { won: false, ..won(id, start) }
}

fn iso(ms: i64) -> String {
    let minutes = (ms - NOON) / MIN;
    let (day, minute) = (8 + minutes.div_euclid(1440) , 720 + minutes.rem_euclid(1440));
    let (day, minute) = (day + minute / 1440, minute % 1440);
    format!("2026-11-{day:02}T{:02}:{:02}:00Z", minute / 60, minute % 60)
}
fn line(ms: i64, text: &str) -> String {
    let iso = iso(ms - ms.rem_euclid(MIN));
    let rest = ms.rem_euclid(MIN);
    format!("[{}.{:02}:{:03}][  1]{text}", iso[..16].replace('T', "-").replacen('-', ".", 2).replace(':', "."), rest / 1000, rest % 1000)
}

/// The log of the sets, one run of the game each time it is called. `me`: whose player line opens it. `in_lab`: the
/// games that turn out to be training.
pub fn log(data: &DataDir, me: Option<u32>, in_lab: &[u32], sets: &[(u32, &[Game])]) {
    const SERIES: &str = "LogLionSeriesManager:";
    let opened = NOON + sets[0].1[0].start * MIN - 5 * MIN;
    let photo = "LionRGIFriendsPlayerIconGenerator: RGIFriends Icon Generator taking photo";
    let mut lines: Vec<(i64, String)> = me.iter().map(|me| (opened, format!("{photo} [{}X=150.000 Y=150.000]", player(*me)))).collect();
    for (id, games) in sets {
        let begun = NOON + games[0].start * MIN - 10_000;
        let pod = "203.0.113.1:7777 [pod scope: lionriot.aws-dfw2-prod.prod]";
        lines.push((begun, format!("{SERIES} starting new online series {} from {pod}", set(*id))));
        for g in *games {
            let (start, end) = (NOON + g.start * MIN, NOON + (g.start + 3) * MIN);
            lines.push((start - 5_000, format!("{SERIES} Update state [State:ELionSeriesState::InGame]")));
            lines.push((start, format!("{SERIES} game started [game-id: {}]", game(g.id))));
            let result = "Result:ELionMegaPacketOutcomeResult::complete";
            lines.push((end, format!("LogLionGameMode: Completed ProcessEndOfGame for {}: {result}", game(g.id))));
            lines.push((end + 1, format!("{SERIES} Update state [State:ELionSeriesState::PostMatch]")));
            if in_lab.contains(&g.id) {
                lines.push((end + 100, "LogLionGameMode: Destroy BotController".into()));
                lines.push((end + 101, "LogLionGameMode: Destroy MLBotController".into()));
            }
        }
        let over = NOON + (games[games.len() - 1].start + 3) * MIN + 5_000;
        lines.push((over, format!("{SERIES} Update state [State:ELionSeriesState::Idle]")));
    }
    let mut run = RunLog::open(&data.logs()).unwrap();
    run.start(RunHeader { file_id: 1, start: 0, opened_at: LogTime(opened) }).unwrap();
    for (i, (at, text)) in lines.iter().enumerate() {
        run.append((i as u64 + 1) * 100, &line(*at, text)).unwrap();
    }
    run.sync().unwrap();
    run.close(LogTime(lines[lines.len() - 1].0 + 1), true).unwrap();
}

/// The summary the game's client gives of it.
pub fn summary(of_set: u32, g: &Game) -> Value {
    let template = "../../fixtures/summaries/0388aecd-c80d-4663-aebe-07b4607b78fb.json";
    let template = Path::new(env!("CARGO_MANIFEST_DIR")).join(template);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(template).unwrap()).unwrap();
    let start = iso(NOON + g.start * MIN);
    v["SeriesInfo"]["SeriesID"] = json!(set(of_set));
    v["GameInfo"]["GameID"] = json!(game(g.id));
    v["Stats"]["GameID"] = json!(game(g.id));
    v["GameInfo"]["StartTime"] = json!(start);
    v["Stats"]["GameStartUtc"] = json!(start);
    v["Stats"]["GameDurationFrames"] = json!(3 * 60 * 60);
    v["Outcome"]["WinningTeam"] = json!(u32::from(!g.won));
    for (team, n) in [g.me, g.rival].into_iter().enumerate() {
        v["Stats"]["PlayerData"][team]["PUUID"] = json!(player(n));
        v["GameInfo"]["Teams"][team]["Players"][0]["PUUID"] = json!(player(n));
    }
    v
}

pub fn put_summary(data: &DataDir, of_set: u32, games: &[Game]) {
    for g in games {
        std::fs::write(data.summary(&GameId(game(g.id))), summary(of_set, g).to_string()).unwrap();
    }
}

/// The same game as the Riot API tells it, every player by the id `rename` gives.
pub fn as_copy(summary: &Value, rename: &dyn Fn(&str) -> String) -> Value {
    fn told(v: &Value, rename: &dyn Fn(&str) -> String) -> Value {
        match v {
            Value::Array(items) => Value::Array(items.iter().map(|item| told(item, rename)).collect()),
            Value::Object(fields) => fields
                .iter()
                .filter(|(key, _)| !["SeriesInfo", "IsLocalDuoPartner", "GameName", "RankInfo"].contains(&key.as_str()))
                .map(|(key, value)| match key.as_str() {
                    "PUUID" => ("puuid".to_string(), json!(rename(value.as_str().unwrap()))),
                    // The API keeps the client's names below these two.
                    "ChampionData" | "Champions" => (key[..1].to_lowercase() + &key[1..], value.clone()),
                    _ => (key[..1].to_lowercase() + &key[1..], told(value, rename)),
                })
                .collect(),
            other => other.clone(),
        }
    }
    json!({ "metadata": {}, "info": told(summary, rename) })
}

/// The linked account's games as the site answers them.
#[derive(Debug, Clone)]
pub struct Site {
    pub past: Past,
    /// By game.
    pub copies: BTreeMap<String, String>,
}

impl Site {
    pub fn new(account: &str) -> Site {
        let you = site_id(account);
        let past = Past {
            folder: folder_of(SEALED, &you, EDITION),
            account: account.into(),
            you,
            edition: EDITION.into(),
            rev: 1,
            imported: true,
            sets: Vec::new(),
            names: BTreeMap::new(),
        };
        Site { past, copies: BTreeMap::new() }
    }

    pub fn with(mut self, of_set: u32, games: &[Game]) -> Site {
        let account = self.past.account.clone();
        let games = games.iter().map(|g| {
            // Own side first.
            let (own, other) = if player(g.me) == account { (g.me, g.rival) } else { (g.rival, g.me) };
            let players = [own, other].map(|n| site_id(&player(n))).to_vec();
            self.copies.insert(game(g.id), as_copy(&summary(of_set, g), &riot_id).to_string());
            PastGame { id: game(g.id), players }
        });
        let games = games.collect();
        self.past.sets.push(PastSet { id: set(of_set), games });
        self
    }

    pub fn named(mut self, n: u32, name: &str) -> Site {
        self.past.names.insert(site_id(&player(n)), name.into());
        self
    }

    /// The whole download, kept.
    pub fn keep(&self, data: &DataDir) {
        std::fs::create_dir_all(data.past().join(&self.past.folder)).unwrap();
        for (game, json) in &self.copies {
            keep_copy(data, &self.past.folder, game, json).unwrap();
        }
        keep_list(data, &self.past).unwrap();
    }
}

pub fn link(state: &mut StateDb, sealed: &str) {
    assert!(state.set_link(Some(&json!({ "riotId": "Yo#LAN", "key": sealed }).to_string()), None).unwrap());
}
