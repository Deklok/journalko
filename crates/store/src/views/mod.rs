//! What the two screens show, already added up and written out as display text.
//! The UI mirrors these shapes in `ui/src/lib/types.ts`: field names are camelCase and enums are
//! lower-case words, so renaming anything here is a change to the UI contract.
mod account;
mod board;
pub mod characters;
mod dispatch;
pub mod home;
pub mod rivals;
pub mod text;
pub mod training;
pub mod build;
pub mod public;
mod read;
pub mod tourneys;
pub mod words;

use std::cmp::Ordering;

use crate::journal::SummaryState;
use journal_core::machine::series::Picks;
use journal_core::summary::GameRecord;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub use build::{history_row, set_detail};
#[cfg(feature = "files")]
pub(crate) use words::special_label;
pub use dispatch::{dispatch, ViewCtx};
pub use characters::{CharSort, CharacterDetail, CharactersView, PartnerRow, Range, RosterEntry, Stat, VersusRow};
pub use home::{HomeView, HomeWindow, MainCard, SetChip, TeamRow, Today, Week, WeekDay};
pub use account::AccountRow;
pub use read::{GroupedGame, GroupedSet, Reader};
pub use rivals::{RivalDetail, RivalEntry, RivalSort, RivalStep, RivalsView, TeamVsRow, RIVAL_LINE_MAX, RIVAL_MIN_GAMES, RIVAL_SETS_SHOWN};
pub use tourneys::{Bracket, TournamentDetail, TournamentsView, TourneySort};
pub use training::{CalendarDay, LabSession, LabSessionsPage, LabTeamCard, LabTeamRow, TrainingView, TrainingWindow, LAB_PAGE};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Face {
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LobbyKind {
    Casual,
    Private,
    /// Private, and a bracket set on start.gg.
    Tournament,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Win,
    Loss,
    Even,
    Open,
    /// The set is closed and no game of it has a score.
    None,
}

impl Outcome {
    pub(crate) fn of(closed: bool, wins: u32, losses: u32) -> Outcome {
        match wins.cmp(&losses) {
            _ if !closed => Outcome::Open,
            Ordering::Greater => Outcome::Win,
            Ordering::Less => Outcome::Loss,
            Ordering::Equal if wins == 0 => Outcome::None,
            Ordering::Equal => Outcome::Even,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TileState {
    Running,
    Pending,
    Recorded,
    LogOnly,
    Unreadable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lead {
    Me,
    Them,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRow {
    pub series_id: String,
    pub started_at_ms: i64,
    /// `None` when no game is scored.
    pub score: Option<(u32, u32)>,
    pub outcome: Outcome,
    pub live: bool,
    pub games: u32,
    pub unscored: u32,
    /// The kind of set, worded.
    pub lobby: Option<String>,
    /// The lobby itself, for what the UI decides by it (the private icon).
    pub lobby_kind: Option<LobbyKind>,
    pub their_faces: Vec<Face>,
    pub their_names: Vec<String>,
    /// Player ids of `their_names`, same order and length, lower case.
    pub their_ids: Vec<String>,
    pub my_faces: Vec<Face>,
    /// Our own duo only; an enemy duo sets nothing.
    pub duo_partner: Option<String>,
    pub swap: bool,
    /// One letter per game, in order: `w` won, `l` lost, `n` no known winner (pending, log only,
    /// unreadable, running).
    pub line: String,
    /// The bracket sets it was, as they were reported.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tourneys: Vec<SetTourney>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetTourney {
    pub bracket_set: i64,
    /// The tournament's.
    pub name: String,
    pub series: String,
    pub series_key: String,
    pub round: String,
    pub url: String,
    /// Only where the account played two or more events of this tournament: elsewhere it tells nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
}

/// A tournament series the player has sets of, by the name most of its tournaments carry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeriesName {
    pub key: String,
    pub name: String,
}

/// What the history list is narrowed to. Every field is optional; an empty filter is no filter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryFilter {
    /// Plain text, case-insensitive, part of an opponent's last-seen name. Blank means no filter.
    pub opponent: Option<String>,
    /// One opponent's player id (any case). When set it replaces `opponent`. The UI also sends
    /// `opponentName` for its chip; it is not read here.
    pub opponent_id: Option<String>,
    pub result: Option<ResultFilter>,
    /// A mode, as `read::in_mode` takes it.
    pub lobby: Option<String>,
    pub character: Option<String>,
    /// With `character`: only sets where the player played it (set_tags kind `mine`).
    pub mine: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResultFilter {
    /// Closed and more wins than losses.
    Win,
    /// Closed and more losses than wins.
    Loss,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellFacts {
    /// The player's last-seen name, from the newest recorded game. `None` until one is known.
    pub player: Option<String>,
    pub since_ms: Option<i64>,
    pub sets: u32,
    pub roster: Vec<Face>,
    /// The series played, the newest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<SeriesName>,
    /// Another number when the bracket sets are others, and 0 with none. One can land on a set of any day.
    #[serde(skip_serializing_if = "is_none_marked")]
    pub marks: u32,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_none_marked(marks: &u32) -> bool {
    *marks == 0
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Banner {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage {
    pub rows: Vec<HistoryRow>,
    pub next_before: Option<i64>,
    pub banner: Option<Banner>,
    pub rebuilding: bool,
    /// Of every set the filter leaves, whatever result it asks for. Only on the first page.
    pub total: Option<SetTotal>,
}

/// Sets and games counted. Numbers, not text: the demo recounts them when a mark is taken off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetTotal {
    /// Tied and unfinished ones too, which are neither won nor lost.
    pub sets: u32,
    pub won: u32,
    pub lost: u32,
    pub games_won: u32,
    pub games_lost: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    /// "G1".
    pub label: String,
    pub state: TileState,
    pub won: Option<bool>,
    /// "2-1".
    pub rounds: Option<String>,
    pub swap: bool,
    pub my_faces: Vec<Face>,
    pub their_faces: Vec<Face>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeaderPlayer {
    pub name: String,
    /// The player id, lower case; on the opposing side only.
    pub id: Option<String>,
    /// On the first player of each side only.
    pub fuse: Option<String>,
    pub faces: Vec<Face>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub text: String,
    pub best: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub face: Face,
    /// Only when that team is a duo.
    pub player: Option<String>,
    /// "G1-3" or "G2 G5-7": the whole-set board only, and only when the champion
    /// was not in every game.
    pub games: Option<String>,
    /// One per stat row, same order as `Board::rows`.
    pub cells: Vec<Cell>,
    pub special: Vec<(String, String)>,
    /// Which of its side's players it is of, for what is worked out from the board here.
    #[serde(skip)]
    pub seat: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatRow {
    pub label: String,
    pub mine: String,
    pub theirs: String,
    pub lead: Lead,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub score: (u32, u32),
    pub meta: String,
    pub lobby_kind: Option<LobbyKind>,
    pub me: Vec<HeaderPlayer>,
    pub them: Vec<HeaderPlayer>,
    /// "TOTAL" for one player, "TEAM" for a duo.
    pub my_total_label: String,
    pub their_total_label: String,
    /// Our side in reverse order, so our point champion sits next to the totals.
    pub left: Vec<Card>,
    pub right: Vec<Card>,
    pub rows: Vec<StatRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetDetail {
    pub series_id: String,
    /// The account the set belongs to, which need not be the one on screen.
    pub account: String,
    pub started_at_ms: i64,
    pub live: bool,
    pub tiles: Vec<Tile>,
    /// Index 0 is the whole set, index n is game n; `None` where there is nothing to show.
    pub boards: Vec<Option<Board>>,
    /// Same indexes: the message shown when the board is `None`.
    pub notes: Vec<Option<String>>,
    /// Of a long set only; together they hold every game, in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub match_ups: Vec<MatchUp>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tourneys: Vec<SetTourney>,
    /// The sets right before and after that Merge may join to this one (`merges::neighbour`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_before: Option<MergeOffer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_after: Option<MergeOffer>,
    /// How many sets the game logged a merged set as; Split is offered with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub played_as: Option<u32>,
}

/// The games of a set between two team changes, on either side.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchUp {
    /// Its first and last game, by the same numbers as `SetDetail::boards`.
    pub from: u32,
    pub to: u32,
    /// `None` when it is the set's only one: its board is the whole set's.
    pub board: Option<Board>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeOffer {
    pub series_id: String,
    pub score: (u32, u32),
}

#[derive(Debug, Clone)]
pub struct GameFacts {
    pub idx: u32,
    pub state: SummaryState,
    pub ended: bool,
    pub swap: bool,
    pub picks: Picks,
    pub record: Option<GameRecord>,
}

#[derive(Debug, Clone)]
pub struct SetFacts {
    pub series_id: String,
    pub started_at_ms: i64,
    pub closed: bool,
    pub games: Vec<GameFacts>,
    pub tourneys: Vec<SetTourney>,
}

pub type Names = HashMap<String, String>;

/// The `Name` of a `Name#TAG`, or of a typed `Name #TAG`. One without a tag stays as it is.
fn untagged(name: &str) -> &str {
    name.rsplit_once('#').map(|(before, _)| before.trim_end()).filter(|before| !before.is_empty()).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_reads_the_ui_shape() {
        let f: HistoryFilter =
            serde_json::from_str(r#"{"opponent":"x","result":"loss","lobby":"private","character":"lux"}"#).unwrap();
        assert_eq!(f.opponent.as_deref(), Some("x"));
        assert_eq!(f.result, Some(ResultFilter::Loss));
        assert_eq!(f.lobby.as_deref(), Some("private"));
        assert_eq!(f.character.as_deref(), Some("lux"));
        let empty: HistoryFilter = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, HistoryFilter::default());
        let win: HistoryFilter = serde_json::from_str(r#"{"result":"win"}"#).unwrap();
        assert_eq!(win.result, Some(ResultFilter::Win));
    }

    #[test]
    fn the_filter_takes_an_id_and_ignores_the_chip_name() {
        let f: HistoryFilter = serde_json::from_str(r#"{"opponentId":"Abc","opponentName":"Rival0001"}"#).unwrap();
        assert_eq!(f.opponent_id.as_deref(), Some("Abc"));
        assert_eq!(f.opponent, None);
    }

    #[test]
    fn the_shell_facts_reach_the_ui_in_camel_case() {
        let facts = ShellFacts { player: None, since_ms: Some(3), sets: 2, roster: vec![], series: vec![], marks: 0 };
        let v = serde_json::to_value(&facts).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["player", "roster", "sets", "sinceMs"]);
    }

    #[test]
    fn the_json_shape_is_the_ui_contract() {
        let row = HistoryRow {
            series_id: "s".into(),
            started_at_ms: 5,
            score: Some((2, 1)),
            outcome: Outcome::Even,
            live: false,
            games: 3,
            unscored: 0,
            lobby: Some("Casual".into()),
            lobby_kind: Some(LobbyKind::Casual),
            their_faces: vec![Face { slug: "lux".into(), name: "Lux".into() }],
            their_names: vec!["A".into()],
            their_ids: vec!["a-id".into()],
            my_faces: vec![],
            duo_partner: Some("B".into()),
            swap: true,
            line: "wlw".into(),
            tourneys: vec![],
        };
        let v = serde_json::to_value(&row).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "duoPartner", "games", "line", "live", "lobby", "lobbyKind", "myFaces", "outcome", "score", "seriesId",
                "startedAtMs", "swap", "theirFaces", "theirIds", "theirNames", "unscored"
            ]
        );
        assert_eq!(v["outcome"], "even");
        assert_eq!(v["line"], "wlw");
        assert_eq!(v["lobbyKind"], "casual");
        assert_eq!(v["score"], serde_json::json!([2, 1]));
        assert_eq!(v["theirFaces"][0]["slug"], "lux");

        let tile = Tile {
            label: "G1".into(),
            state: TileState::LogOnly,
            won: None,
            rounds: None,
            swap: false,
            my_faces: vec![],
            their_faces: vec![],
        };
        let v = serde_json::to_value(&tile).unwrap();
        assert_eq!(v["state"], "logonly");
        assert!(v.get("myFaces").is_some() && v.get("theirFaces").is_some());
        for (state, word) in [
            (TileState::Running, "running"),
            (TileState::Pending, "pending"),
            (TileState::Recorded, "recorded"),
            (TileState::Unreadable, "unreadable"),
        ] {
            assert_eq!(serde_json::to_value(state).unwrap(), word);
        }
        for (lead, word) in [(Lead::Me, "me"), (Lead::Them, "them"), (Lead::None, "none")] {
            assert_eq!(serde_json::to_value(lead).unwrap(), word);
        }
        for (o, word) in [(Outcome::Win, "win"), (Outcome::Loss, "loss"), (Outcome::Open, "open"), (Outcome::None, "none")] {
            assert_eq!(serde_json::to_value(o).unwrap(), word);
        }
    }
}
