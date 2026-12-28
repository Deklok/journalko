//! Every screen's data by name: the one place that says which view a name is, whatever shell asks.

use journal_core::ids::LogTime;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use super::{
    CharactersView, HistoryFilter, HistoryPage, HomeView, HomeWindow, LabSessionsPage, Reader, RivalsView, TournamentDetail, TournamentsView,
    TrainingView, TrainingWindow, LAB_PAGE,
};
use crate::{Result, StoreError};

/// What a view needs that neither the journal nor the screen knows.
pub struct ViewCtx<'a> {
    pub now: LogTime,
    /// Sets on one page of the history.
    pub page_size: u32,
    /// An account's stored main team. Asked only for a view that shows it.
    pub main_team: &'a dyn Fn(&str) -> Option<String>,
    /// The journal has every game since then.
    pub games_from: LogTime,
}

struct Args<'a> {
    view: &'a str,
    given: &'a Value,
}

impl Args<'_> {
    /// An argument that was not given reads as `null`, so only an `Option` may be left out.
    fn get<T: DeserializeOwned>(&self, name: &str) -> Result<T> {
        let value = self.given.get(name).cloned().unwrap_or(Value::Null);
        serde_json::from_value(value).map_err(|e| StoreError::Other(format!("{}: bad {name}: {e}", self.view)))
    }
}

fn answer(view: impl Serialize) -> Result<Value> {
    serde_json::to_value(view).map_err(|e| StoreError::Other(e.to_string()))
}

/// The view `name`, read with `args` (the names the UI gives them) on the account `reader` is on. With no reader
/// (no journal yet, or one being rebuilt) every view answers its empty shape.
pub fn dispatch(ctx: &ViewCtx, reader: Option<&Reader>, name: &str, args: &Value) -> Result<Value> {
    let args = Args { view: name, given: args };
    let main_team = |r: &Reader| -> Result<Option<String>> { Ok((ctx.main_team)(&r.account()?)) };
    match name {
        "history_page" => {
            let filter = args.get::<Option<HistoryFilter>>("filter")?.unwrap_or_default();
            let before = args.get("before")?;
            answer(match reader {
                Some(r) => r.history_page(before, ctx.page_size, ctx.now, &filter)?,
                None => HistoryPage::rebuilding(),
            })
        }
        "set_detail" => {
            let series_id: String = args.get("seriesId")?;
            answer(reader.map(|r| r.set_detail(&series_id)).transpose()?.flatten())
        }
        "home_view" => {
            let window: HomeWindow = args.get("window")?;
            answer(match reader {
                Some(r) => r.home(&window, main_team(r)?.as_deref(), ctx.now)?,
                None => HomeView::empty(),
            })
        }
        "team_list" => answer(match reader {
            Some(r) => r.team_list(main_team(r)?.as_deref())?,
            None => Vec::new(),
        }),
        "characters_view" => {
            let (sort, mode): (_, Option<String>) = (args.get("sort")?, args.get("mode")?);
            answer(match reader {
                Some(r) => r.characters(sort, mode.as_deref())?,
                None => CharactersView::empty(),
            })
        }
        "character_detail" => {
            let (slug, range, mode): (String, _, Option<String>) = (args.get("slug")?, args.get("range")?, args.get("mode")?);
            answer(reader.map(|r| r.character_detail(&slug, range, ctx.now, mode.as_deref())).transpose()?.flatten())
        }
        "training_view" => {
            let (range, window): (_, TrainingWindow) = (args.get("range")?, args.get("window")?);
            answer(match reader {
                Some(r) => r.training(range, &window, main_team(r)?.as_deref(), ctx.now, ctx.games_from)?,
                None => TrainingView::empty(&window),
            })
        }
        "lab_sessions_page" => {
            let before = args.get("before")?;
            answer(match reader {
                Some(r) => r.lab_sessions(before, LAB_PAGE)?,
                None => LabSessionsPage { rows: Vec::new(), next_before: None },
            })
        }
        "rivals_view" => {
            let (sort, all): (_, _) = (args.get("sort")?, args.get("all")?);
            let (search, mode): (Option<String>, Option<String>) = (args.get("search")?, args.get("mode")?);
            answer(match reader {
                Some(r) => r.rivals(sort, all, search.as_deref(), mode.as_deref())?,
                None => RivalsView { rivals: Vec::new(), under: 0 },
            })
        }
        "rival_detail" => {
            let (id, range, mode): (String, _, Option<String>) = (args.get("id")?, args.get("range")?, args.get("mode")?);
            answer(reader.map(|r| r.rival_detail(&id, range, ctx.now, mode.as_deref())).transpose()?.flatten())
        }
        "tournaments_view" => {
            let sort = args.get("sort")?;
            answer(match reader {
                Some(r) => r.tournaments(sort)?,
                None => TournamentsView::rebuilding(),
            })
        }
        "tournament_detail" => {
            let (series, bracket): (Option<String>, _) = (args.get("series")?, args.get("bracket")?);
            answer(match reader {
                Some(r) => r.tournament_detail(series.as_deref(), bracket, ctx.now)?,
                None => Some(TournamentDetail::rebuilding()),
            })
        }
        _ => Err(StoreError::Other(format!("unknown view {name}"))),
    }
}
