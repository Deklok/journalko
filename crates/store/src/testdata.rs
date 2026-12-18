//! Test helpers shared by the store's unit tests: made-up game records and journals filled
//! through the same calls the app makes.
#![cfg(test)]

use journal_core::ids::{GameId, LogTime, SeriesId};
use journal_core::machine::series::Picks;
use journal_core::machine::set::{ClosedSet, SetEnd};
use journal_core::machine::tracker::{Story, StoryKind};
use journal_core::roster::Named;
use journal_core::summary::{ChampRecord, GameRecord, Lobby, PlayerRecord, Stats, TeamRecord};
use tempfile::TempDir;

use crate::journal::{AnomalyClass, Journal, TourneyRow};
use crate::totals::put_set_totals;

pub(crate) const DAY: i64 = 86_400_000;

pub(crate) fn named(slug: &str) -> Named {
    Named::Known { slug: slug.into(), name: slug.into() }
}
pub(crate) fn champ(slug: &str, player: usize, combo: u32) -> ChampRecord {
    ChampRecord {
        champ: named(slug),
        player,
        seconds: 60,
        stats: Stats { damage: 1000, clean_hits: 10, punish_hits: 2, max_combo: combo, throws: 1, blocked: 3, saves: 1 },
        special: if slug == "thresh" { vec![("hooksuccess".into(), 3)] } else { vec![] },
    }
}
pub(crate) fn team(fuse: &str, players: Vec<PlayerRecord>, champs: Vec<ChampRecord>) -> TeamRecord {
    TeamRecord { fuse: named(fuse), rounds_won: 0, players, champs }
}
pub(crate) fn me_player() -> PlayerRecord {
    PlayerRecord { puuid: "me".into(), is_self: true, is_duo_partner: false }
}
pub(crate) fn opp_player(n: usize) -> PlayerRecord {
    PlayerRecord { puuid: format!("opp{n}"), is_self: false, is_duo_partner: false }
}

/// A solo game: the player plays both `mine`, one opponent plays both `theirs`.
pub(crate) fn rec(game: &str, series: &str, mine: [&str; 2], theirs: [&str; 2], won: bool, length_s: u32) -> GameRecord {
    GameRecord {
        game: GameId(game.into()),
        series: SeriesId(series.into()),
        started_at: String::new(),
        length_s,
        lobby: Lobby::Casual,
        won,
        me: team("2x-assist", vec![me_player()], vec![champ(mine[0], 0, 5), champ(mine[1], 0, 8)]),
        them: team("freestyle", vec![opp_player(1)], vec![champ(theirs[0], 0, 3), champ(theirs[1], 0, 3)]),
    }
}

/// `rec` with both sides on Juggernaut, where the second champion never played.
pub(crate) fn juggernaut(game: &str, series: &str, mine: [&str; 2], theirs: [&str; 2], won: bool) -> GameRecord {
    let mut r = rec(game, series, mine, theirs, won, 100);
    for team in [&mut r.me, &mut r.them] {
        team.fuse = named("juggernaut");
        team.champs[1].seconds = 0;
    }
    r
}

/// A duo game: the player plays `mine`, a partner plays another champion.
pub(crate) fn duo(game: &str, series: &str, mine: &str, won: bool) -> GameRecord {
    let partner = PlayerRecord { puuid: "pal".into(), is_self: false, is_duo_partner: true };
    GameRecord {
        game: GameId(game.into()),
        series: SeriesId(series.into()),
        started_at: String::new(),
        length_s: 100,
        lobby: Lobby::Casual,
        won,
        me: team("sidekick", vec![me_player(), partner], vec![champ(mine, 0, 2), champ("ekko", 1, 2)]),
        them: team("freestyle", vec![opp_player(1), opp_player(2)], vec![champ("akali", 0, 1), champ("vi", 1, 1)]),
    }
}

pub(crate) fn fresh() -> (TempDir, Journal) {
    let tmp = TempDir::new().unwrap();
    let j = Journal::create(&tmp.path().join("journal.db")).unwrap();
    (tmp, j)
}

/// The log side of a set: its games started at `start + i` minutes, then (when `closed`) its end.
pub(crate) fn log_set(j: &mut Journal, series: &str, games: &[&str], start: i64, closed: bool) {
    for (i, g) in games.iter().enumerate() {
        let story = Story {
            at: LogTime(start + i as i64 * 60_000),
            kind: StoryKind::GameStarted {
                series: SeriesId(series.into()),
                game: GameId((*g).into()),
                index: i as u32 + 1,
                picks: Picks::default(),
            },
        };
        j.apply("r", start + i as i64, 0, &story, AnomalyClass::Tracking).unwrap();
    }
    if closed {
        close(j, series, start + 3_600_000);
    }
}
pub(crate) fn close(j: &mut Journal, series: &str, at: i64) {
    let story = Story {
        at: LogTime(at),
        kind: StoryKind::SetClosed(ClosedSet { series: SeriesId(series.into()), end: SetEnd::AfterGame, games: vec![] }),
    };
    j.apply("r", at, 1, &story, AnomalyClass::Tracking).unwrap();
}
pub(crate) fn put(j: &mut Journal, series: &str, start: i64, records: &[GameRecord]) {
    j.batch(|j| put_set_totals(j, &SeriesId(series.into()), LogTime(start), records)).unwrap();
}

/// A whole set as the pipeline leaves it: its log side, every game recorded and tagged, the score,
/// and its kept totals. Game `i` starts `i` minutes after `start`.
pub(crate) fn play_set(j: &mut Journal, series: &str, start: i64, records: &[GameRecord], closed: bool) {
    let ids: Vec<&str> = records.iter().map(|r| r.game.0.as_str()).collect();
    log_set(j, series, &ids, start, closed);
    let sid = SeriesId(series.into());
    for r in records {
        j.mark_recorded(&r.game, r, "me").unwrap();
        j.put_tags(&sid, r).unwrap();
    }
    let (w, l) = journal_core::derive::score(records);
    let lobby = if records[0].lobby == Lobby::Private { "private" } else { "casual" };
    j.set_score(&sid, w, l, Some(lobby)).unwrap();
    put(j, series, start, records);
}

/// `records`, played in a private lobby.
pub(crate) fn private(mut records: Vec<GameRecord>) -> Vec<GameRecord> {
    records.iter_mut().for_each(|r| r.lobby = Lobby::Private);
    records
}

/// Bracket set `bracket_set` of `tourney`, of the series `key`, over `games`.
pub(crate) fn mark(bracket_set: i64, key: &str, tourney: &str, games: &[&str], at: i64) -> TourneyRow {
    TourneyRow {
        bracket_set,
        games: games.iter().map(|g| g.to_string()).collect(),
        series_key: key.into(),
        series_name: key.to_uppercase(),
        tourney: tourney.into(),
        round: "Losers Round 3".into(),
        url: format!("https://www.start.gg/{bracket_set}"),
        at,
        event: None,
        event_id: None,
    }
}

/// The roster guid of a champion or fuse slug (`champions` or `fuses`).
pub(crate) fn roster_guid(table: &str, slug: &str) -> journal_core::ids::Guid {
    let root: serde_json::Value = serde_json::from_str(include_str!("../../core/roster.json")).unwrap();
    let id = root[table]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, e)| e["slug"] == slug)
        .map(|(id, _)| id.clone())
        .unwrap_or_else(|| panic!("no {slug} in the roster's {table}"));
    journal_core::ids::Guid::parse(&id).unwrap()
}

/// One finished training game applied as the tracker tells it: `point` / `assist` / `fuse` are roster
/// slugs (`None`: not picked), the game starts at `start` and lasts `active_ms` plus a 1 s pause.
pub(crate) fn lab(j: &mut Journal, game: &str, point: Option<&str>, assist: Option<&str>, fuse: Option<&str>, start: i64, active_ms: i64) {
    lab_in(j, &format!("lab-{game}"), game, [point, assist, fuse], start, active_ms);
}

/// One finished training game of `series` (online training: every reset is a new game of the same series).
/// `picks`: point, assist, fuse.
pub(crate) fn lab_in(j: &mut Journal, series: &str, game: &str, picks: [Option<&str>; 3], start: i64, active_ms: i64) {
    use journal_core::machine::lab::LabGame;
    let [point, assist, fuse] = picks;
    let story = Story {
        at: LogTime(start + active_ms + 1000),
        kind: StoryKind::LabGame(LabGame {
            series: SeriesId(series.into()),
            game: GameId(game.into()),
            started_at: LogTime(start),
            ended_at: LogTime(start + active_ms + 1000),
            wall_ms: active_ms + 1000,
            active_ms,
            point: point.map(|s| roster_guid("champions", s)),
            assist: assist.map(|s| roster_guid("champions", s)),
            fuse: fuse.map(|s| roster_guid("fuses", s)),
        }),
    };
    j.apply("r", start, 2, &story, AnomalyClass::Tracking).unwrap();
}

/// Days 60 to 99 of sets in every mode, against `foe` in all of them and `once` in a single casual set, with lab
/// time beside them. `only`: the sets of that mode alone, and no lab time.
pub(crate) fn every_mode(only: Option<&str>) -> (TempDir, Journal) {
    const LT: [&str; 2] = ["lux", "thresh"];
    const LS: [&str; 2] = ["sett", "lux"];
    const AY: [&str; 2] = ["akali", "yasuo"];
    const EV: [&str; 2] = ["ekko", "vi"];
    let cup = ("cup", "Cup #1");
    let sets = [
        ("c1", 60, LT, AY, "foe", [true, true, true].as_slice(), None),
        ("p1", 62, LS, AY, "foe", &[false, true, false], Some(&[] as &[(&str, &str)])),
        ("t1", 64, LT, EV, "foe", &[true, false, true], Some(&[cup])),
        ("t2", 80, LS, EV, "foe", &[false, false], Some(&[("cup", "Cup #2"), ("open", "Open #7")])),
        ("c2", 82, ["ahri", "lux"], EV, "once", &[true, true, false, true, true], None),
        ("p2", 84, LT, EV, "other", &[true, false, false, true, true, true], Some(&[])),
        ("t3", 97, ["lux", "vi"], AY, "other", &[true, true], Some(&[("open", "Open #8")])),
        ("c3", 98, LS, AY, "foe", &[false, true], None),
    ];
    let (tmp, mut j) = fresh();
    let mut marks = Vec::new();
    for (n, (id, day, mine, theirs, opp, results, marked)) in (0i64..).zip(sets) {
        let modes: Vec<String> = match marked {
            None => vec!["casual".into()],
            Some([]) => vec!["private".into()],
            Some(marked) => std::iter::once("tournament".into()).chain(marked.iter().map(|(key, _)| format!("series:{key}"))).collect(),
        };
        if only.is_some_and(|mode| !modes.iter().any(|m| m == mode)) {
            continue;
        }
        let mut records: Vec<GameRecord> =
            results.iter().enumerate().map(|(i, won)| rec(&format!("{id}-{i}"), id, mine, theirs, *won, 100)).collect();
        for r in &mut records {
            r.them.players[0].puuid = opp.into();
        }
        let games: Vec<String> = records.iter().map(|r| r.game.0.clone()).collect();
        let games: Vec<&str> = games.iter().map(String::as_str).collect();
        for ((key, tourney), i) in marked.unwrap_or_default().iter().zip(0i64..) {
            marks.push(mark(n * 10 + i, key, tourney, &games, n * 10 + i));
        }
        play_set(&mut j, id, day * DAY, &if marked.is_some() { private(records) } else { records }, true);
    }
    assert!(crate::feed::put_tourneys(&mut j, &marks).unwrap().is_empty());
    if only.is_none() {
        lab(&mut j, "l1", Some("lux"), Some("thresh"), None, 99 * DAY, 30 * 60_000);
    }
    (tmp, j)
}

pub(crate) const EVERY_MODE: [&str; 5] = ["casual", "private", "tournament", "series:cup", "series:open"];
