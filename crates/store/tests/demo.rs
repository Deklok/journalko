//! DEMO-made-up: the demo's games hold only invented ids and names, and enough of them to show every screen.

#[path = "common/big.rs"]
mod big;
#[path = "common/brackets.rs"]
mod brackets;
#[path = "common/demo.rs"]
mod demo;

use std::collections::HashSet;
use std::io::Write;

use demo::{demo_now, Demo, SHARER, SHARERS_OPPONENT, YOU};
use journal_store::views::words::Lang;
use serde_json::Value;

/// Sunday 2026-12-06 22:00 UTC.
const SUNDAY_22: i64 = 1_796_594_400_000;

/// Every UUID in the recorded fixtures: real games' ids, made fake, but a fixture's all the same.
fn fixture_ids() -> HashSet<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut ids = HashSet::new();
    for dir in ["api", "summaries"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap().to_lowercase();
            let bytes = text.as_bytes();
            for start in 0..bytes.len().saturating_sub(35) {
                let window = &bytes[start..start + 36];
                let dash = |i: usize| matches!(i, 8 | 13 | 18 | 23);
                if window.iter().enumerate().all(|(i, b)| if dash(i) { *b == b'-' } else { b.is_ascii_hexdigit() }) {
                    ids.insert(text[start..start + 36].to_string());
                }
            }
        }
    }
    ids
}

#[test]
fn demo_made_up_the_demos_clock_is_the_last_sunday_evening() {
    assert_eq!(demo_now(SUNDAY_22), SUNDAY_22);
    assert_eq!(demo_now(SUNDAY_22 - 1), SUNDAY_22 - 7 * big::DAY_MS);
    assert_eq!(demo_now(SUNDAY_22 + 3 * big::DAY_MS), SUNDAY_22);
}

#[test]
fn demo_made_up_only_invented_ids_and_names() {
    let demo = Demo::new(demo_now(SUNDAY_22 + 3 * big::DAY_MS));
    let fixtures = fixture_ids();
    assert!(fixtures.len() > 100, "{} fixture ids", fixtures.len());
    for lang in [Lang::En, Lang::Es] {
        let file = demo.file(lang);
        // The editions of the two made-up tournaments have a # of their own.
        let without_editions = |part: &Value| part.to_string().replace("Midnight Ladle #", "").replace("Teapot Open #", "");
        let text = without_editions(&file);
        let fixture: Vec<&String> = fixtures.iter().filter(|id| text.contains(id.as_str())).collect();
        assert!(fixture.is_empty(), "a fixture's id: {fixture:?}");
        // Only Riot IDs have a tag, always #DEMO, and no name is one the fixtures' journals use.
        let untagged: Vec<&str> =
            text.match_indices('#').filter(|(i, _)| !text[i + 1..].starts_with("DEMO")).map(|(i, _)| text.get(i..i + 8).unwrap_or("#")).collect();
        assert!(untagged.is_empty(), "a tag that isn't #DEMO: {untagged:?}");
        for fixture_name in ["Owner", "Rival0", "Rival One", "ÑandúMágico"] {
            assert!(!text.contains(fixture_name), "a fixture's name: {fixture_name}");
        }
        assert_eq!(file["shell"]["player"], YOU);

        let views = &file["views"];
        let rows = views["history_page"]["rows"].as_array().unwrap();
        assert!((100..=140).contains(&rows.len()), "{} sets", rows.len());
        let names: Vec<&str> = rows.iter().flat_map(|row| row["theirNames"].as_array().unwrap()).filter_map(Value::as_str).collect();
        assert!(names.len() >= rows.len() && !without_editions(views).contains('#'), "NAME-tag: a name with its tag");
        for shared in file["public"].as_object().unwrap().values() {
            assert!(!shared["page"]["sets"].to_string().contains('#') && shared["page"]["riotId"].as_str().unwrap().ends_with("#DEMO"));
        }
        assert!(rows.iter().all(|row| row["live"] == false), "a set still open at the demo's now");
        let week_ago = demo.now_ms - 7 * big::DAY_MS;
        let last_week = rows.iter().filter(|row| row["startedAtMs"].as_i64().unwrap() >= week_ago).count();
        assert!(last_week >= 15, "{last_week} sets in the last 7 days");
        // Over the 5-game cut, and met often: one long set is enough for the cut.
        let rivals = views["rivals_view"][""]["games"]["top"]["rivals"].as_array().unwrap();
        let sets_of = |rival: &Value| rival["sets"].as_str().unwrap().split(' ').next().unwrap().parse::<u32>().unwrap();
        let regulars = rivals.iter().filter(|rival| sets_of(rival) >= 3).count();
        assert!(regulars >= 15, "{regulars} rivals over the 5-game cut met 3 times or more");
        let home = &views["home_view"][""];
        assert!(!home["today"]["chips"].as_array().unwrap().is_empty(), "today has sets");
        let days = home["week"]["days"].as_array().unwrap().iter().filter(|d| !d["outcomes"].as_array().unwrap().is_empty()).count();
        assert!(days >= 4, "{days} days of this week have sets");
    }
}

/// LAB-demo: training for every team that can be starred, also one never taken into a match, and for every month.
#[test]
fn lab_demo_the_training_screen_has_every_star_every_range_and_every_month() {
    let demo = Demo::new(demo_now(SUNDAY_22));
    let mut lines = Vec::new();
    for lang in [Lang::En, Lang::Es] {
        let file = demo.file(lang);
        let views = &file["views"];
        let text = |value: &Value| value.as_str().unwrap().to_string();
        let sessions = views["lab_sessions_page"]["rows"].as_array().unwrap();
        assert_eq!((sessions.len(), &views["lab_sessions_page"]["nextBefore"]), (40, &Value::Null));
        let teams = views["training_view"]["teams"].as_object().unwrap();
        let all = &teams[""]["all"];
        let labbed: Vec<String> = ["cards", "rows"].iter().flat_map(|part| all[part].as_array().unwrap()).map(|team| text(&team["team"])).collect();
        let played: Vec<String> = views["team_list"][""].as_array().unwrap().iter().map(|team| text(&team["team"])).collect();
        let only_labbed: Vec<&String> = labbed.iter().filter(|team| !played.contains(team)).collect();
        assert!(labbed.len() > 4 && !only_labbed.is_empty(), "{labbed:?}");
        for team in played.iter().chain(&labbed) {
            for range in ["7d", "30d", "all"] {
                assert!(teams[team][range]["cards"].is_array(), "{team} {range}");
            }
            assert!(views["home_view"].get(team).is_some() && views["team_list"].get(team).is_some(), "{team}");
            assert!(file["public"][YOU]["teams"][team]["faces"].is_array(), "{team}: its page shows a team that was played");
        }
        let star = &views["home_view"][only_labbed[0]]["main"]["row"];
        assert_eq!((text(&star["team"]), text(&star["sets"])), (only_labbed[0].clone(), "0-0".to_string()));
        assert!(all.get("calendar").is_none() && all.get("month").is_none(), "the months hold those");
        let months = views["training_view"]["months"].as_object().unwrap();
        assert!(months.len() >= 3, "{:?}", months.keys());
        let lit: usize = months.values().flat_map(|month| month["calendar"].as_array().unwrap()).filter(|day| day["level"] != 0).count();
        assert!(lit >= 30, "{lit} days with training");
        assert_eq!(months["2026-11"]["calendar"].as_array().unwrap().len(), 30);
        assert_eq!(months["2026-12"]["calendar"].as_array().unwrap().len(), 31);
        lines.push(text(&all["cards"][1]["note"]));
        assert_eq!(file["empty"]["views"]["training_view"]["empty"], true);
        assert_eq!(file["empty"]["views"]["lab_sessions_page"]["rows"], Value::Array(vec![]));
    }
    assert!(lines.iter().all(|line| !line.is_empty()) && lines[0] != lines[1], "each in its language: {lines:?}");
}

/// TRN-demo: every mode, sort and range has its answer, and each counts only its own sets.
#[test]
fn trn_demo_every_mode_sort_and_range_has_an_answer() {
    let demo = Demo::new(demo_now(SUNDAY_22));
    let series = ["series:midnight ladle", "series:teapot open"];
    for (lang, word) in [(Lang::En, "Tournament"), (Lang::Es, "Torneo")] {
        let file = demo.file(lang);
        let views = &file["views"];
        let menu: Vec<String> = file["shell"]["series"].as_array().unwrap().iter().map(|s| format!("series:{}", s["key"].as_str().unwrap())).collect();
        assert_eq!(menu, series);
        let rows = views["history_page"]["rows"].as_array().unwrap();
        let marks = |row: &Value| row["tourneys"].as_array().cloned().unwrap_or_default();
        let shows = |mode: &str| -> Vec<&Value> {
            let has = |row: &Value| marks(row).iter().any(|t| format!("series:{}", t["seriesKey"].as_str().unwrap()) == mode);
            rows.iter().filter(|row| mode.is_empty() || row["lobbyKind"] == mode || has(row)).collect()
        };
        assert!(shows("tournament").iter().all(|row| row["lobby"] == word && !marks(row).is_empty()));
        assert_eq!(shows("tournament").iter().filter(|row| marks(row).len() == 2).count(), 1, "one set was two bracket sets");
        // Yesterday the two took turns.
        let yesterday = demo.now_ms - demo.now_ms.rem_euclid(big::DAY_MS) - big::DAY_MS;
        let names: Vec<String> = shows("tournament")
            .iter()
            .filter(|row| (0..big::DAY_MS).contains(&(row["startedAtMs"].as_i64().unwrap() - yesterday)))
            .map(|row| marks(row)[0]["series"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(names, ["Midnight Ladle", "Teapot Open", "Midnight Ladle"]);
        // Who won each is settled.
        assert!(shows("tournament").iter().all(|row| ["win", "loss"].contains(&row["outcome"].as_str().unwrap()) && row["games"].as_u64().unwrap() > 1));

        let count = |text: &Value| text.as_str().unwrap().split(' ').next().unwrap().parse::<usize>().unwrap();
        for mode in ["", "casual", "private", "tournament"].into_iter().chain(series) {
            let sets = shows(mode);
            assert!(sets.len() >= 4, "{mode}: {}", sets.len());
            for sort in ["games", "sets", "winrate", "time", "recent"] {
                assert!(!views["characters_view"][mode][sort]["roster"].as_array().unwrap().is_empty(), "{mode} {sort}");
            }
            for sort in ["games", "sets", "winrate", "recent"] {
                assert!(views["rivals_view"][mode][sort]["top"]["rivals"].is_array(), "{mode} {sort}");
                // One opponent a set: together they were met in every set of the mode.
                let met: usize = views["rivals_view"][mode][sort]["all"]["rivals"].as_array().unwrap().iter().map(|rival| count(&rival["sets"])).sum();
                assert_eq!(met, sets.len(), "{mode} {sort}");
            }
            for (view, list, key) in [("character_detail", &views["characters_view"][mode]["games"]["roster"], "key"), ("rival_detail", &views["rivals_view"][mode]["games"]["all"]["rivals"], "id")] {
                for one in list.as_array().unwrap() {
                    for range in ["7d", "30d", "all"] {
                        assert!(views[view][mode][one[key].as_str().unwrap()][range].is_object(), "{view} {mode} {one} {range}");
                    }
                }
            }
        }
        let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        zip.write_all(file.to_string().as_bytes()).unwrap();
        let bytes = zip.finish().unwrap().len();
        assert!(bytes < 442_000, "{bytes} bytes to download");
    }
}

/// TOUR-demo: every page of the Tournaments screen is there, and the demo has one of everything it can show.
#[test]
fn tour_demo_every_page_and_split_is_there() {
    let file = Demo::new(demo_now(SUNDAY_22)).file(Lang::En);
    let list = &file["views"]["tournaments_view"];
    let (cards, pages) = (file["views"]["tournament_detail"]["cards"].as_array().unwrap(), &file["views"]["tournament_detail"]["pages"]);
    for sort in ["recent", "sets", "winrate"] {
        assert_eq!(list[sort]["series"].as_array().unwrap().len(), 2, "{sort}");
    }
    for series in ["", "midnight ladle", "teapot open"] {
        let whole = &pages[series][""];
        let parts: Vec<&String> = pages[series].as_object().unwrap().keys().collect();
        assert_eq!(parts, if whole["split"].is_null() { vec![""] } else { vec!["", "main", "side"] }, "TOUR-demo: {series:?}");
        for part in ["main", "side"].into_iter().filter(|_| !whole["split"].is_null()) {
            assert_eq!(pages[series][part]["total"], whole["split"][part], "TOUR-demo: {series:?} {part}");
        }
        assert!(whole["best"].is_i64() && !whole["faces"].as_array().unwrap().is_empty(), "{series:?}");
        assert!(whole["cards"].as_array().unwrap().is_empty(), "the cards are there once");
    }
    assert!(pages[""][""]["split"].is_object() && pages["teapot open"][""]["split"].is_null());
    assert_eq!(cards.len(), 9);
    assert!(cards.iter().any(|card| card["side"] == true));
    assert!(cards.iter().any(|card| card["side"] == false && card["placement"].as_i64().unwrap() <= 3));
    assert!(cards.iter().all(|card| card["icon"].is_null()), "the demo asks start.gg for nothing");
}

#[test]
fn name_all_the_demo_names_every_opponent_and_shows_the_numbers_of_the_one_who_shares() {
    let file = Demo::new(demo_now(SUNDAY_22)).file(Lang::En);
    for (who, sharing) in [(YOU, SHARER), (SHARER, SHARERS_OPPONENT)] {
        let shared = &file["public"][who];
        let (mut with, mut without) = (0, 0);
        for row in shared["page"]["sets"]["rows"].as_array().unwrap() {
            let names = row["theirNames"].as_array().unwrap();
            assert_eq!(names.len(), 1, "{who}: {row}");
            let board = &shared["sets"][row["id"].as_str().unwrap()]["boards"][0];
            let shows = board["rows"].as_array().unwrap().iter().all(|row| row["theirs"].is_string());
            assert_eq!(shows, format!("{}#DEMO", names[0].as_str().unwrap()) == sharing, "{who}: {names:?}");
            if shows { with += 1 } else { without += 1 }
        }
        assert!(with > 0 && without > with, "{who}: {with} with numbers, {without} without");
    }
}
