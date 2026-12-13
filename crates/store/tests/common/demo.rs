//! The demo's games (`journalko.com/demo`): two made-up journals, read the way the web reads them, one JSON per
//! language. The demo page answers every request from it, so it holds every answer its screens can ask for.
//! Included by path from the `export_demo` example and from `tests/demo.rs`, beside `big.rs`.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet};

use journal_core::ids::LogTime;
use journal_store::feed::put_tourneys;
use journal_store::journal::TourneyRow;
use journal_store::paths::DataDir;
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::views::public::{Choices, PublicNames, PublicPage, PublicSets, Shown};
use journal_store::views::words::Lang;
use journal_store::views::{dispatch, Reader, ViewCtx};
use serde_json::{json, Value};
use tempfile::TempDir;

use crate::big::{civil, write_big, BigSpec, Showcase, DAY_MS, DEMO, DEMO_OTHER, DEMO_SELF};

pub const YOU: &str = "YourName#DEMO";
/// Shares a profile, and is the demo player's opponent `big-opp-0001`, so their numbers show on the demo player's sets.
pub const SHARER: &str = "Kairo#DEMO";
/// Shares a profile too: their numbers show on the sharer's sets, as their opponent `big-opp-0001`.
pub const SHARERS_OPPONENT: &str = "Vexa#DEMO";
const FIRST_OPPONENT: &str = "big-opp-0001";
const HOUR_MS: i64 = 3_600_000;

const RANGES: [&str; 3] = ["7d", "30d", "all"];
const CHAR_SORTS: [&str; 5] = ["games", "sets", "winrate", "time", "recent"];
const RIVAL_SORTS: [&str; 4] = ["games", "sets", "winrate", "recent"];

/// A series' key and its name. None is a real tournament's.
type Series = (&'static str, &'static str);
const LADLE: Series = ("midnight ladle", "Midnight Ladle");
const TEAPOT: Series = ("teapot open", "Teapot Open");
/// The demo player's bracket sets: how many sets are newer, the series, its edition, and the rounds.
const BRACKETS: [(usize, Series, u32, &[&str]); 10] = [
    (2, LADLE, 41, &["Losers Quarter-Final"]),
    (3, TEAPOT, 12, &["Winners Round 1"]),
    (4, LADLE, 41, &["Winners Round 2"]),
    (16, TEAPOT, 11, &["Grand Final", "Grand Final Reset"]),
    (20, LADLE, 40, &["Winners Round 1"]),
    (37, LADLE, 39, &["Grand Final"]),
    (49, TEAPOT, 9, &["Losers Final"]),
    (50, TEAPOT, 9, &["Losers Semi-Final"]),
    (85, TEAPOT, 6, &["Winners Round 2"]),
    (103, LADLE, 33, &["Winners Semi-Final"]),
];

/// The last Sunday 22:00 UTC at or before `ms`: the demo's now. Its sets end that Sunday evening.
pub fn demo_now(ms: i64) -> i64 {
    let day = (ms - 22 * HOUR_MS).div_euclid(DAY_MS);
    // 1970-01-01 was a Thursday: (day + 4) mod 7 counts from Sunday.
    (day - (day + 4).rem_euclid(7)) * DAY_MS + 22 * HOUR_MS
}

/// A rebuilt journal in a folder that lasts as long as the `TempDir`; with `None`, one with no games yet.
pub fn journal(spec: Option<BigSpec>, player: &'static str, now_ms: i64) -> (TempDir, DataDir) {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::at(tmp.path());
    let until_ms = now_ms.div_euclid(DAY_MS) * DAY_MS + DAY_MS;
    match spec {
        Some(spec) => drop(write_big(&data, &BigSpec { showcase: Some(Showcase { until_ms, player }), ..spec })),
        None => data.create().unwrap(),
    }
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(DEMO_SELF, LogTime(0)).unwrap();
    let mut journal = rebuild(&data, &state).unwrap();
    if spec == Some(DEMO) {
        let marks = bracket_sets(&data);
        assert_eq!(put_tourneys(&mut journal, &marks).unwrap(), Vec::<i64>::new());
    }
    drop(journal);
    (tmp, data)
}

fn bracket_sets(data: &DataDir) -> Vec<TourneyRow> {
    let db = rusqlite::Connection::open(data.journal_db()).unwrap();
    let newest_first = "SELECT group_concat(game_id), max(started_at) FROM games GROUP BY series_id ORDER BY 2 DESC";
    let sets: Vec<(String, i64)> = db.prepare(newest_first).unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
    let mut marks = Vec::new();
    for (newer, (key, name), edition, rounds) in BRACKETS {
        for round in rounds {
            marks.push(TourneyRow {
                bracket_set: marks.len() as i64 + 1,
                games: sets[newer].0.split(',').map(str::to_string).collect(),
                series_key: key.into(),
                series_name: name.into(),
                tourney: format!("{name} #{edition}"),
                round: round.to_string(),
                url: "https://www.start.gg/".into(),
                at: sets[newer].1,
            });
        }
    }
    marks
}

pub struct Demo {
    you: (TempDir, DataDir),
    sharer: (TempDir, DataDir),
    /// The demo player's journal before the import.
    new: (TempDir, DataDir),
    pub now_ms: i64,
}

impl Demo {
    pub fn new(now_ms: i64) -> Demo {
        Demo { you: journal(Some(DEMO), YOU, now_ms), sharer: journal(Some(DEMO_OTHER), SHARER, now_ms), new: journal(None, YOU, now_ms), now_ms }
    }

    /// Everything the demo page answers, in `lang`.
    pub fn file(&self, lang: Lang) -> Value {
        let (you, new) = (reader(&self.you.1, lang), reader(&self.new.1, lang));
        let now = self.now_ms;
        let ask_on = |reader: &Reader, main: Option<&str>, name: &str, args: Value| -> Value {
            let main_team = |_: &str| main.map(str::to_string);
            let ctx = ViewCtx { now: LogTime(now), page_size: u32::MAX - 1, main_team: &main_team, games_from: LogTime(0) };
            dispatch(&ctx, Some(reader), name, &args).unwrap()
        };
        let ask = |main: Option<&str>, name: &str, args: Value| ask_on(&you, main, name, args);
        let today = now.div_euclid(DAY_MS) * DAY_MS;
        // Monday first, as the page's own week: (day + 3) mod 7 is days since Monday.
        let monday = today - (today / DAY_MS + 3).rem_euclid(7) * DAY_MS;
        let window = json!({ "today": [today, today + DAY_MS], "week": (0..8).map(|i| monday + i * DAY_MS).collect::<Vec<_>>() });

        let sessions = ask(None, "lab_sessions_page", json!({ "before": null }));
        let labbed_on = |reader: &Reader, range: &str, main: Option<&str>, month: &[i64]| {
            ask_on(reader, main, "training_view", json!({ "range": range, "window": { "week": [monday, monday + 7 * DAY_MS], "month": month } }))
        };
        let labbed = |range: &str, main: Option<&str>, month: &[i64]| labbed_on(&you, range, main, month);

        // A team can be starred where it was played, and where it was only trained with.
        let mut teams: Vec<String> = you.team_list(None).unwrap().into_iter().map(|t| t.team).collect();
        let all = labbed("all", None, &[]);
        for team in [&all["cards"], &all["rows"]].into_iter().flat_map(|list| list.as_array().unwrap()) {
            let team = team["team"].as_str().unwrap();
            if !teams.iter().any(|t| t == team) {
                teams.push(team.to_string());
            }
        }
        let per_main = |name: &str, args: &Value| -> BTreeMap<&str, Value> {
            mains(&teams).map(|(key, main)| (key, ask(main, name, args.clone()))).collect()
        };

        let history = ask(None, "history_page", json!({ "before": null, "filter": null }));
        let rows = history["rows"].as_array().unwrap();
        let sets: BTreeMap<&str, Value> = rows
            .iter()
            .map(|row| row["seriesId"].as_str().unwrap())
            .map(|id| (id, ask(None, "set_detail", json!({ "seriesId": id }))))
            .collect();
        let shell = you.shell_facts().unwrap();
        // Each mode the menu has, "" for all of them.
        let mut modes: Vec<String> = ["", "casual", "private", "tournament"].map(String::from).into();
        modes.extend(shell.series.iter().map(|series| format!("series:{}", series.key)));
        let in_mode = |mode: &str, name: &str, mut args: Value| {
            if !mode.is_empty() {
                args["mode"] = json!(mode);
            }
            ask(None, name, args)
        };
        let characters = by(&modes, |mode| by(&CHAR_SORTS, |sort| in_mode(mode, "characters_view", json!({ "sort": sort }))));
        let details = by(&modes, |mode| {
            let played: Vec<&str> = characters[mode]["games"]["roster"].as_array().unwrap().iter().map(|entry| entry["key"].as_str().unwrap()).collect();
            by(&played, |slug| by(&RANGES, |range| in_mode(mode, "character_detail", json!({ "slug": slug, "range": range }))))
        });
        // Only the full list: a search is the page's, by the store's rule (`rows.ts`).
        let rivals = by(&modes, |mode| {
            by(&RIVAL_SORTS, |sort| by(&["all", "top"], |list| in_mode(mode, "rivals_view", json!({ "sort": sort, "all": list == "all", "search": null }))))
        });
        let rival_details = by(&modes, |mode| {
            let met: Vec<&str> = rivals[mode]["games"]["all"]["rivals"].as_array().unwrap().iter().map(|rival| rival["id"].as_str().unwrap()).collect();
            by(&met, |id| by(&RANGES, |range| in_mode(mode, "rival_detail", json!({ "id": id, "range": range }))))
        });

        // Each month that has something, and what the star and the range change: the page puts a view together from both.
        let started = [rows, sessions["rows"].as_array().unwrap()].into_iter().flatten().map(|row| row["startedAtMs"].as_i64().unwrap());
        let months: BTreeMap<String, Value> = month_days(started)
            .into_iter()
            .map(|(month, days)| {
                let view = labbed("all", None, &days);
                (month, json!({ "calendar": view["calendar"], "month": view["month"] }))
            })
            .collect();
        let training: BTreeMap<&str, BTreeMap<&str, Value>> = mains(&teams)
            .map(|(key, main)| (key, RANGES.iter().map(|&range| (range, without_month(labbed(range, main, &[])))).collect()))
            .collect();

        let views = json!({
            "history_page": history,
            "set_detail": sets,
            "home_view": per_main("home_view", &json!({ "window": window })),
            "team_list": per_main("team_list", &json!({})),
            "characters_view": characters,
            "character_detail": details,
            "training_view": { "teams": training, "months": months },
            "lab_sessions_page": sessions,
            "rivals_view": rivals,
            "rival_detail": rival_details,
        });
        let args = json!({ "window": window, "sort": "games", "range": "all", "all": false, "seriesId": "", "slug": "", "id": "" });
        let empty_of = |name: &str| match name {
            "training_view" => labbed_on(&new, "all", None, &[]),
            _ => ask_on(&new, None, name, args.clone()),
        };
        let empty: BTreeMap<&String, Value> = views.as_object().unwrap().keys().map(|name| (name, empty_of(name))).collect();

        let sharer = reader(&self.sharer.1, lang);
        json!({
            "nowMs": now,
            "shell": shell,
            "views": views,
            "empty": { "shell": new.shell_facts().unwrap(), "views": empty, "public": public(&new, YOU, &[], SHARER) },
            "public": {
                YOU: public(&you, YOU, &teams, SHARER),
                SHARER: public(&sharer, SHARER, &[], SHARERS_OPPONENT),
            },
        })
    }
}

fn by<K: AsRef<str>, V>(keys: &[K], of: impl Fn(&str) -> V) -> BTreeMap<String, V> {
    keys.iter().map(|key| (key.as_ref().to_string(), of(key.as_ref()))).collect()
}

/// The day boundaries of each month some of `times` are in, by `2026-11`.
fn month_days(times: impl Iterator<Item = i64>) -> BTreeMap<String, Vec<i64>> {
    let mut months = BTreeMap::new();
    for time in times {
        let day = time.div_euclid(DAY_MS);
        let (year, month, of_month) = civil(day);
        months.entry(format!("{year}-{month:02}")).or_insert_with(|| {
            let first = day - of_month + 1;
            let mut days: Vec<i64> = (first..first + 31).take_while(|&day| civil(day).1 == month).map(|day| day * DAY_MS).collect();
            days.push(days[days.len() - 1] + DAY_MS);
            days
        });
    }
    months
}

fn without_month(mut view: Value) -> Value {
    let parts = view.as_object_mut().unwrap();
    parts.remove("calendar");
    parts.remove("month");
    view
}

/// Each choice of main team the star can make, keyed as the page asks for it: "" before any.
fn mains(teams: &[String]) -> impl Iterator<Item = (&str, Option<&str>)> {
    std::iter::once(("", None)).chain(teams.iter().map(|t| (t.as_str(), Some(t.as_str()))))
}

fn reader(data: &DataDir, lang: Lang) -> Reader {
    let mut reader = Reader::open(&data.journal_db()).unwrap().expect("the rebuilt journal opens");
    reader.use_lang(lang);
    reader
}

/// A sharing player's page with everything on and all their sets, their main team for each choice of it, and every
/// set. The page takes parts out for other choices.
fn public(reader: &Reader, own: &str, teams: &[String], sharing_opponent: &str) -> Value {
    let sharing = HashMap::from([(FIRST_OPPONENT.to_string(), sharing_opponent.to_string())]);
    let who = PublicNames { own: own.to_string(), sharing, left: HashSet::new() };
    let all = Choices { sets: Shown::All, ..Choices::default() };
    let team_only = Choices { overall: false, characters: false, sets: Shown::Off, ..Choices::default() };
    let mut page: PublicPage = reader.public_page(&all, &who, None, None).unwrap();
    let mut rows = Vec::new();
    while let Some(sets) = page.sets.take() {
        rows.extend(sets.rows);
        let Some(before) = sets.next_before else { break };
        page.sets = reader.public_page(&all, &who, None, Some(before)).unwrap().sets;
    }
    let set_of = |id: &str| reader.public_set(&all, &who, id).unwrap().expect("every closed set is shown with all on");
    let sets: BTreeMap<String, Value> = rows.iter().map(|row| (row.id.clone(), serde_json::to_value(set_of(&row.id)).unwrap())).collect();
    page.sets = Some(PublicSets { rows, next_before: None });
    let team_of: BTreeMap<&str, Value> =
        mains(teams).map(|(key, main)| (key, serde_json::to_value(reader.public_page(&team_only, &who, main, None).unwrap().main_team).unwrap())).collect();
    json!({ "page": page, "teams": team_of, "sets": sets })
}
