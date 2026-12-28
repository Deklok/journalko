//! ONE-dispatch: a view asked for by name answers what the reader's own function answers.

mod common;

use common::{fixture_data_dir, fixtures_home_window, fixtures_training_window, DAY, FIXTURE_SELF, NOV_1, SUNDAY};
use journal_core::ids::LogTime;
use journal_store::feed::put_tourneys;
use journal_store::journal::{Journal, TourneyRow};
use journal_store::paths::DataDir;
use journal_store::rebuild::rebuild;
use journal_store::state::StateDb;
use journal_store::views::{
    dispatch, CharSort, HistoryFilter, HistoryPage, HomeView, Range, Reader, ResultFilter, RivalSort, TourneySort, TrainingView,
    ViewCtx, LAB_PAGE,
};
use serde_json::{json, to_value, Value};

const NOW: LogTime = LogTime(SUNDAY + DAY);
const PAGE: u32 = 5;
/// A team only ever trained with: no view leads with it by itself.
const MAIN: &str = "?+sett";

fn fixture_reader(data: &DataDir) -> Reader {
    let mut state = StateDb::open(&data.state_db()).unwrap();
    state.add_identity(FIXTURE_SELF, LogTime(0)).unwrap();
    drop(rebuild(data, &state).unwrap());
    let reader = Reader::open(&data.journal_db()).unwrap().unwrap();
    // The newest set was a bracket set.
    let games = reader.grouped_sets().unwrap()[0].games.iter().map(|game| game.id.clone()).collect();
    let mark = TourneyRow { bracket_set: 1, games, series_key: "cup".into(), series_name: "Cup".into(), tourney: "Cup #1".into(), ..TourneyRow::default() };
    assert!(put_tourneys(&mut Journal::open(&data.journal_db()).unwrap().unwrap(), &[mark]).unwrap().is_empty());
    reader
}

fn ask(reader: Option<&Reader>, name: &str, args: &Value) -> Result<Value, String> {
    let main_team = |account: &str| (account == FIXTURE_SELF).then(|| MAIN.to_string());
    dispatch(&ViewCtx { now: NOW, page_size: PAGE, main_team: &main_team, games_from: LogTime(0) }, reader, name, args).map_err(|e| e.to_string())
}

/// Every view, its arguments as the UI gives them, and what the reader answers to the same question.
fn every_view(r: &Reader) -> Vec<(&'static str, Value, Value)> {
    let (home, training) = (fixtures_home_window(), fixtures_training_window());
    let home_args = json!({ "account": null, "window": { "today": home.today, "week": home.week } });
    let training_args = json!({ "account": null, "range": "all", "window": { "week": training.week, "month": training.month } });
    let wins = HistoryFilter { result: Some(ResultFilter::Win), ..HistoryFilter::default() };
    let first = r.history_page(None, PAGE, NOW, &HistoryFilter::default()).unwrap();
    let (set, before) = (first.rows[0].series_id.clone(), first.next_before.expect("a second page"));
    let rival = r.rivals(RivalSort::Games, true, None, None).unwrap().rivals[0].id.clone();
    vec![
        ("history_page", json!({ "account": null, "before": null, "filter": null }), to_value(&first).unwrap()),
        (
            "history_page",
            json!({ "before": before, "filter": { "result": "win" } }),
            to_value(r.history_page(Some(before), PAGE, NOW, &wins).unwrap()).unwrap(),
        ),
        ("set_detail", json!({ "seriesId": set }), to_value(r.set_detail(&set).unwrap()).unwrap()),
        ("home_view", home_args, to_value(r.home(&home, Some(MAIN), NOW).unwrap()).unwrap()),
        ("team_list", json!({ "account": null }), to_value(r.team_list(Some(MAIN)).unwrap()).unwrap()),
        ("characters_view", json!({ "sort": "recent" }), to_value(r.characters(CharSort::Recent, None).unwrap()).unwrap()),
        (
            "character_detail",
            json!({ "slug": "lux", "range": "30d" }),
            to_value(r.character_detail("lux", Range::Days30, NOW, None).unwrap()).unwrap(),
        ),
        ("training_view", training_args, to_value(r.training(Range::All, &training, Some(MAIN), NOW, LogTime(0)).unwrap()).unwrap()),
        ("lab_sessions_page", json!({ "before": NOV_1 + 7 * DAY }), to_value(r.lab_sessions(Some(NOV_1 + 7 * DAY), LAB_PAGE).unwrap()).unwrap()),
        (
            "rivals_view",
            json!({ "sort": "games", "all": true, "search": null }),
            to_value(r.rivals(RivalSort::Games, true, None, None).unwrap()).unwrap(),
        ),
        ("rival_detail", json!({ "id": rival, "range": "all" }), to_value(r.rival_detail(&rival, Range::All, NOW, None).unwrap()).unwrap()),
        ("characters_view", json!({ "sort": "games", "mode": "private" }), to_value(r.characters(CharSort::Games, Some("private")).unwrap()).unwrap()),
        (
            "character_detail",
            json!({ "slug": "lux", "range": "all", "mode": "private" }),
            to_value(r.character_detail("lux", Range::All, NOW, Some("private")).unwrap()).unwrap(),
        ),
        (
            "rivals_view",
            json!({ "sort": "games", "all": true, "search": null, "mode": "private" }),
            to_value(r.rivals(RivalSort::Games, true, None, Some("private")).unwrap()).unwrap(),
        ),
        (
            "rival_detail",
            json!({ "id": rival, "range": "all", "mode": "private" }),
            to_value(r.rival_detail(&rival, Range::All, NOW, Some("private")).unwrap()).unwrap(),
        ),
        ("tournaments_view", json!({ "sort": "recent" }), to_value(r.tournaments(TourneySort::Recent).unwrap()).unwrap()),
        (
            "tournament_detail",
            json!({ "series": "cup", "bracket": null }),
            to_value(r.tournament_detail(Some("cup"), None, NOW).unwrap()).unwrap(),
        ),
        ("tournament_detail", json!({ "series": null, "bracket": "main" }), to_value(r.tournament_detail(None, None, NOW).unwrap()).unwrap()),
    ]
}

#[test]
fn one_dispatch_every_view_answers_what_the_reader_does() {
    let (_tmp, data) = fixture_data_dir();
    let reader = fixture_reader(&data);
    for (name, args, expected) in every_view(&reader) {
        assert_eq!(ask(Some(&reader), name, &args).unwrap(), expected, "{name} {args}");
        assert_ne!(ask(None, name, &args).unwrap(), expected, "{name}: the fixtures have something to show");
    }
}

#[test]
fn one_dispatch_with_no_journal_every_view_is_empty() {
    let (_tmp, data) = fixture_data_dir();
    for (name, args, _) in every_view(&fixture_reader(&data)) {
        let empty = ask(None, name, &args).unwrap();
        match name {
            "history_page" => assert_eq!(empty, to_value(HistoryPage::rebuilding()).unwrap()),
            "home_view" => assert_eq!(empty, to_value(HomeView::empty()).unwrap()),
            "training_view" => {
                let window = serde_json::from_value(args["window"].clone()).unwrap();
                assert_eq!(empty, to_value(TrainingView::empty(&window)).unwrap());
            }
            "team_list" => assert_eq!(empty, json!([])),
            "characters_view" => {
                let roster = empty["roster"].as_array().unwrap();
                assert_eq!(roster.len(), 18);
                assert!(roster.iter().all(|c| c["played"] == false && c["badge"].is_null()));
            }
            "lab_sessions_page" => assert_eq!(empty, json!({ "rows": [], "nextBefore": null })),
            "rivals_view" => assert_eq!(empty, json!({ "rivals": [], "under": 0 })),
            "tournaments_view" => assert_eq!(empty, json!({ "rebuilding": true, "all": null, "series": [] }), "TOUR-empty"),
            "tournament_detail" => assert_eq!((&empty["rebuilding"], &empty["cards"], &empty["key"]), (&json!(true), &json!([]), &Value::Null), "TOUR-empty"),
            "set_detail" | "character_detail" | "rival_detail" => assert_eq!(empty, Value::Null),
            other => panic!("{other} has no empty shape here"),
        }
    }
}

#[test]
fn one_dispatch_an_unknown_view_or_a_bad_argument_is_an_error() {
    let no_args = json!({});
    assert_eq!(ask(None, "set_main_team", &no_args), Err("unknown view set_main_team".to_string()));
    assert_eq!(ask(None, "", &no_args), Err("unknown view ".to_string()));
    for (name, args, bad) in [
        ("rivals_view", json!({ "sort": "name", "all": false }), "sort"),
        ("rivals_view", json!({ "sort": "games" }), "all"),
        ("set_detail", json!({ "series_id": "x" }), "seriesId"),
        ("tournaments_view", json!({ "sort": "games" }), "sort"),
        ("tournament_detail", json!({ "series": null, "bracket": "redemption" }), "bracket"),
        ("history_page", json!({ "before": "yesterday" }), "before"),
    ] {
        let error = ask(None, name, &args).unwrap_err();
        assert!(error.starts_with(&format!("{name}: bad {bad}: ")), "{error}");
    }
}
