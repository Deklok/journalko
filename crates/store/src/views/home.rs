//! Home: the live set, the main team, today and this week by set, the teams and the recent sets.
//! Every number is read from the kept totals or counted from `sets` by start time.

use std::collections::BTreeMap;

use journal_core::ids::LogTime;
use crate::db::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::text::{duration, pct, record, thousands, win_share};
use super::training::lab_text;
use super::{Face, HistoryRow, Outcome};
use super::read::Reader;
use crate::Result;

pub const TODAY_CHIPS: usize = 12;
pub const WEEK_BLOCKS: usize = 8;
pub const HOME_TEAMS: usize = 5;
pub const RECENT_SETS: usize = 6;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamRow {
    /// The team key, `lux+thresh` or `warwick`: what a star sends back.
    pub team: String,
    pub faces: Vec<Face>,
    /// The fuse used most with this team (ties: the name that sorts first).
    pub fuse: Option<String>,
    pub main: bool,
    /// Sets record, `96-81`.
    pub sets: String,
    pub sets_pct: Option<String>,
    /// Games count, `589`.
    pub games: String,
    pub games_record: String,
    pub games_pct: Option<String>,
    /// The win shares (0 to 100) the rings fill; the `_pct` texts are their hover text.
    pub sets_win: Option<u8>,
    pub games_win: Option<u8>,
    /// Match time, `41h`.
    pub played: String,
    /// Active time in the lab, all time; `None` when the team was never labbed.
    pub lab: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MainCard {
    pub row: TeamRow,
    /// `589 of your 1,204 games`.
    pub share: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetChip {
    pub series_id: String,
    pub outcome: Outcome,
    pub score: Option<(u32, u32)>,
    pub their_faces: Vec<Face>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    /// The newest sets of today, oldest of them first.
    pub chips: Vec<SetChip>,
    pub more: u32,
    pub totals: DayTotals,
}

/// A sets record with its halves apart, so the UI can colour wins and losses: `{won: "4", lost: "2"}`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WonLost {
    pub won: String,
    pub lost: String,
}

/// Today's or this week's numbers, each apart so the UI can colour and word them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayTotals {
    /// Closed sets won and lost; `None` with no sets at all.
    pub sets: Option<WonLost>,
    pub live: u32,
    /// Match time, `1h 52m`; `None` with no sets.
    pub matches: Option<String>,
    /// Active lab time, `25m`; `None` with none.
    pub lab: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeekDay {
    /// One per set, oldest first; the newest ones when there are more than fit.
    pub outcomes: Vec<Outcome>,
    pub more: u32,
    pub record: Option<WonLost>,
    pub lab: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Week {
    pub days: Vec<WeekDay>,
    pub totals: DayTotals,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeView {
    pub live: Option<String>,
    pub main: Option<MainCard>,
    pub today: Today,
    pub week: Week,
    /// The main team first, then the most played; five at most.
    pub teams: Vec<TeamRow>,
    pub teams_total: u32,
    /// The newest sets, newest first; six at most.
    pub recent: Vec<HistoryRow>,
    pub sets_total: u32,
}

/// Local day boundaries from the UI (UTC ms): `today = [start, end)`, `week` = 8 boundaries, Monday
/// 00:00 first. The UI is the one place that knows the PC's time zone and its clock changes.
#[derive(Debug, Clone, Deserialize)]
pub struct HomeWindow {
    pub today: (i64, i64),
    pub week: Vec<i64>,
}

impl HomeView {
    /// What Home shows while the journal is being rebuilt, or before there is one.
    pub fn empty() -> HomeView {
        HomeView {
            live: None,
            main: None,
            today: Today { chips: Vec::new(), more: 0, totals: no_sets() },
            week: Week { days: (0..7).map(|_| empty_day()).collect(), totals: no_sets() },
            teams: Vec::new(),
            teams_total: 0,
            recent: Vec::new(),
            sets_total: 0,
        }
    }
}

fn no_sets() -> DayTotals {
    DayTotals { sets: None, live: 0, matches: None, lab: None }
}

fn empty_day() -> WeekDay {
    WeekDay { outcomes: Vec::new(), more: 0, record: None, lab: None }
}

struct SetLine {
    series_id: String,
    started_at: i64,
    closed: bool,
    wins: u32,
    losses: u32,
}

impl SetLine {
    fn outcome(&self) -> Outcome {
        match (self.closed, self.wins.cmp(&self.losses)) {
            (false, _) => Outcome::Open,
            (true, std::cmp::Ordering::Greater) => Outcome::Win,
            (true, std::cmp::Ordering::Less) => Outcome::Loss,
            (true, std::cmp::Ordering::Equal) if self.wins == 0 => Outcome::None,
            (true, std::cmp::Ordering::Equal) => Outcome::Even,
        }
    }
}

fn day_totals(sets: &[SetLine], match_s: u64) -> DayTotals {
    let live = sets.iter().filter(|s| !s.closed).count();
    DayTotals {
        sets: Some(day_record(sets)),
        live: u32::try_from(live).unwrap_or(u32::MAX),
        matches: Some(duration(match_s)),
        lab: None,
    }
}

fn lab_part(ms: i64) -> Option<String> {
    (ms > 0).then(|| lab_text(ms))
}

fn day_record(sets: &[SetLine]) -> WonLost {
    let won = sets.iter().filter(|s| s.outcome() == Outcome::Win).count() as u64;
    let lost = sets.iter().filter(|s| s.outcome() == Outcome::Loss).count() as u64;
    WonLost { won: thousands(won), lost: thousands(lost) }
}

struct TeamTotals {
    team: String,
    sets_won: u64,
    sets_lost: u64,
    games_won: u64,
    games_lost: u64,
    length_s: u64,
}

impl TeamTotals {
    fn games(&self) -> u64 {
        self.games_won + self.games_lost
    }
}

fn unsigned(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

impl Reader {
    /// Every team with its kept totals, the most played first (ties: the key that sorts first).
    fn team_totals(&self) -> Result<Vec<TeamTotals>> {
        let mut stmt = self.conn.prepare(
            "SELECT team, sets_won, sets_lost, games_won, games_lost, length_s FROM team_totals \
             ORDER BY games_won + games_lost DESC, team",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TeamTotals {
                team: r.get(0)?,
                sets_won: unsigned(r.get(1)?),
                sets_lost: unsigned(r.get(2)?),
                games_won: unsigned(r.get(3)?),
                games_lost: unsigned(r.get(4)?),
                length_s: unsigned(r.get(5)?),
            })
        })?;
        rows.collect::<Result<Vec<_>>>()
    }

    /// The fuse used most with each team, by display name (ties: the name that sorts first).
    fn team_fuses(&self) -> Result<BTreeMap<String, String>> {
        let mut stmt = self.conn.prepare("SELECT team, fuse, games FROM team_fuses")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?;
        let mut best: BTreeMap<String, (i64, String)> = BTreeMap::new();
        for row in rows {
            let (team, fuse, games) = row?;
            let name = self.fuse_name(&fuse);
            let better = match best.get(&team) {
                None => true,
                Some((g, n)) => games > *g || (games == *g && name < *n),
            };
            if better {
                best.insert(team, (games, name));
            }
        }
        Ok(best.into_iter().map(|(team, (_, name))| (team, name)).collect())
    }

    fn team_row(&self, t: &TeamTotals, fuses: &BTreeMap<String, String>, labs: &std::collections::HashMap<String, i64>, main: Option<&str>) -> TeamRow {
        TeamRow {
            team: t.team.clone(),
            faces: self.team_faces(&t.team),
            fuse: fuses.get(&t.team).cloned(),
            main: main == Some(t.team.as_str()),
            sets: record(t.sets_won, t.sets_lost),
            sets_pct: pct(t.sets_won, t.sets_lost),
            games: thousands(t.games()),
            games_record: record(t.games_won, t.games_lost),
            games_pct: pct(t.games_won, t.games_lost),
            sets_win: win_share(t.sets_won, t.sets_lost),
            games_win: win_share(t.games_won, t.games_lost),
            played: duration(t.length_s),
            lab: labs.get(&t.team).map(|ms| lab_text(*ms)),
        }
    }

    /// The stored choice when it still names a team with games or lab time, else the most played team.
    pub fn resolve_main(&self, stored: Option<&str>) -> Result<Option<String>> {
        match stored {
            Some(team) if self.has_team(team)? => Ok(Some(team.to_string())),
            _ => Ok(self.team_totals()?.into_iter().next().map(|t| t.team)),
        }
    }

    /// Whether a team has games or lab time, which a main team needs.
    pub fn has_team(&self, team: &str) -> Result<bool> {
        let known: Option<i64> = self
            .conn
            .query_row("SELECT games_won + games_lost FROM team_totals WHERE team = ?1", [team], |r| r.get(0))
            .optional()?;
        let labbed: bool =
            self.conn.query_row("SELECT EXISTS(SELECT 1 FROM lab_team_totals WHERE team = ?1)", [team], |r| r.get(0))?;
        Ok(known.is_some_and(|games| games > 0) || labbed)
    }

    /// Every team played in a match: the main one first (even when it was only labbed), then the
    /// most played.
    pub fn team_list(&self, main_team: Option<&str>) -> Result<Vec<TeamRow>> {
        let main = self.resolve_main(main_team)?;
        let fuses = self.team_fuses()?;
        let labs = self.lab_ms_by_team()?;
        let mut teams = self.team_totals()?;
        if let Some(main) = &main {
            let first = match teams.iter().position(|t| t.team == *main) {
                Some(i) => teams.remove(i),
                // A lab-only main team: no match numbers yet.
                None => TeamTotals { team: main.clone(), sets_won: 0, sets_lost: 0, games_won: 0, games_lost: 0, length_s: 0 },
            };
            teams.insert(0, first);
        }
        Ok(teams.iter().map(|t| self.team_row(t, &fuses, &labs, main.as_deref())).collect())
    }

    fn sets_between(&self, from: i64, to: i64) -> Result<Vec<SetLine>> {
        let mut stmt = self.conn.prepare(
            "SELECT series_id, started_at, closed_at IS NOT NULL, wins, losses FROM sets \
             WHERE started_at >= ?1 AND started_at < ?2 ORDER BY started_at, series_id",
        )?;
        let rows = stmt.query_map(params![from, to], |r| {
            Ok(SetLine {
                series_id: r.get(0)?,
                started_at: r.get(1)?,
                closed: r.get(2)?,
                wins: r.get(3)?,
                losses: r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>>>()
    }

    fn match_seconds(&self, from: i64, to: i64) -> Result<u64> {
        let s: i64 = self.conn.query_row(
            "SELECT coalesce(sum(length_s), 0) FROM games WHERE started_at >= ?1 AND started_at < ?2",
            params![from, to],
            |r| r.get(0),
        )?;
        Ok(unsigned(s))
    }

    /// History rows of these sets, in the order given.
    fn rows_of(&self, sets: &[&SetLine]) -> Result<Vec<HistoryRow>> {
        let found: Vec<(String, i64, bool)> = sets.iter().map(|s| (s.series_id.clone(), s.started_at, s.closed)).collect();
        let facts = self.facts(&found)?;
        let names = self.names_of(&facts)?;
        Ok(facts.iter().map(|s| super::history_row(s, &names, &self.roster, self.lang)).collect())
    }

    pub fn home(&self, window: &HomeWindow, main_team: Option<&str>, _now: LogTime) -> Result<HomeView> {
        let mut view = HomeView::empty();
        view.live = self
            .conn
            .query_row(
                "SELECT series_id FROM sets WHERE closed_at IS NULL ORDER BY started_at DESC, series_id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;

        let (from, to) = window.today;
        let today = self.sets_between(from, to)?;
        if !today.is_empty() {
            let shown: Vec<&SetLine> = today.iter().skip(today.len().saturating_sub(TODAY_CHIPS)).collect();
            view.today.chips = self
                .rows_of(&shown)?
                .into_iter()
                .map(|r| SetChip { series_id: r.series_id, outcome: r.outcome, score: r.score, their_faces: r.their_faces })
                .collect();
            view.today.more = u32::try_from(today.len() - shown.len()).unwrap_or(u32::MAX);
            view.today.totals = day_totals(&today, self.match_seconds(from, to)?);
        }
        view.today.totals.lab = lab_part(self.lab_ms_between(from, to)?);

        let mut week_sets = Vec::new();
        let day_labs = self.lab_ms_by_day(&window.week)?;
        for (i, day) in view.week.days.iter_mut().enumerate() {
            let (Some(&from), Some(&to)) = (window.week.get(i), window.week.get(i + 1)) else { break };
            let lab_ms = day_labs.get(i).copied().unwrap_or(0);
            day.lab = lab_part(lab_ms);
            let sets = self.sets_between(from, to)?;
            if sets.is_empty() {
                continue;
            }
            let skip = sets.len().saturating_sub(WEEK_BLOCKS);
            day.outcomes = sets.iter().skip(skip).map(SetLine::outcome).collect();
            day.more = u32::try_from(skip).unwrap_or(u32::MAX);
            day.record = Some(day_record(&sets));
            week_sets.extend(sets);
        }
        if let (Some(&from), Some(&to)) = (window.week.first(), window.week.get(7)) {
            if !week_sets.is_empty() {
                view.week.totals = day_totals(&week_sets, self.match_seconds(from, to)?);
            }
            view.week.totals.lab = lab_part(self.lab_ms_between(from, to)?);
        }

        let teams = self.team_list(main_team)?;
        view.teams_total = u32::try_from(teams.len()).unwrap_or(u32::MAX);
        if let Some(row) = teams.iter().find(|t| t.main).cloned() {
            // A lab-only main team has no row: zero games.
            let games: i64 = self
                .conn
                .query_row("SELECT games_won + games_lost FROM team_totals WHERE team = ?1", [&row.team], |r| r.get(0))
                .optional()?
                .unwrap_or(0);
            let recorded: i64 =
                self.conn.query_row("SELECT count(*) FROM games WHERE summary = 'recorded'", [], |r| r.get(0))?;
            let share = super::words::share_of_games(&thousands(unsigned(games)), &thousands(unsigned(recorded)), self.lang);
            view.main = Some(MainCard { row, share });
        }
        view.teams = teams.into_iter().take(HOME_TEAMS).collect();

        let newest: Vec<SetLine> = {
            let mut stmt = self.conn.prepare(
                "SELECT series_id, started_at, closed_at IS NOT NULL, wins, losses FROM sets \
                 ORDER BY started_at DESC, series_id LIMIT ?1",
            )?;
            let rows = stmt.query_map([RECENT_SETS as i64], |r| {
                Ok(SetLine { series_id: r.get(0)?, started_at: r.get(1)?, closed: r.get(2)?, wins: r.get(3)?, losses: r.get(4)? })
            })?;
            rows.collect::<Result<Vec<_>>>()?
        };
        view.recent = self.rows_of(&newest.iter().collect::<Vec<_>>())?;
        let total: i64 = self.conn.query_row("SELECT count(*) FROM sets", [], |r| r.get(0))?;
        view.sets_total = u32::try_from(total).unwrap_or(u32::MAX);
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;
    use crate::testdata::*;
    use journal_core::ids::SeriesId;

    fn won_lost(won: u64, lost: u64) -> WonLost {
        WonLost { won: won.to_string(), lost: lost.to_string() }
    }

    fn totals(sets: (u64, u64), live: u32, matches: &str, lab: Option<&str>) -> DayTotals {
        DayTotals { sets: Some(won_lost(sets.0, sets.1)), live, matches: Some(matches.into()), lab: lab.map(Into::into) }
    }

    const HOUR: i64 = 3_600_000;
    const MINUTE: i64 = 60_000;
    /// Monday 2026-11-16 00:00 at UTC-6 (no clock change that week).
    const MON: i64 = 1_794_787_200_000 + 6 * HOUR;
    const LT: [&str; 2] = ["lux", "thresh"];
    const OPP: [&str; 2] = ["akali", "yasuo"];

    fn window(today: i64) -> HomeWindow {
        HomeWindow { today: (today, today + DAY), week: (0..8).map(|i| MON + i * DAY).collect() }
    }
    fn reader(tmp: &tempfile::TempDir) -> Reader {
        Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap()
    }
    /// A set of one game, closed with the given score (no summary: the score is written as
    /// refresh_set would).
    fn scored_set(j: &mut Journal, series: &str, at: i64, wins: u32, losses: u32) {
        log_set(j, series, &[&format!("{series}-g")], at, true);
        j.set_score(&SeriesId(series.into()), wins, losses, Some("casual")).unwrap();
    }
    fn team_set(j: &mut Journal, series: &str, at: i64, team: [&str; 2], games: usize) {
        let ids: Vec<String> = (0..games).map(|i| format!("{series}-{i}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        log_set(j, series, &refs, at, true);
        let records: Vec<_> = ids.iter().map(|g| rec(g, series, team, OPP, true, 100)).collect();
        for r in &records {
            j.mark_recorded(&r.game, r, "me").unwrap();
        }
        // what refresh_set writes beside the totals
        j.set_score(&SeriesId(series.into()), games as u32, 0, Some("casual")).unwrap();
        put(j, series, at, &records);
    }

    #[test]
    fn the_most_played_team_is_main_until_one_is_chosen() {
        let (tmp, mut j) = fresh();
        team_set(&mut j, "s1", MON, LT, 3);
        team_set(&mut j, "s2", MON + HOUR, ["ahri", "akali"], 1);
        team_set(&mut j, "s3", MON + 2 * HOUR, ["braum", "vi"], 3);
        let r = reader(&tmp);
        assert_eq!(r.resolve_main(None).unwrap().as_deref(), Some("braum+vi"), "a tie goes to the key that sorts first");
        assert_eq!(r.resolve_main(Some("ahri+akali")).unwrap().as_deref(), Some("ahri+akali"));
        assert_eq!(r.resolve_main(Some("ekko+jinx")).unwrap().as_deref(), Some("braum+vi"), "a team with no games falls back");
        drop(r);
        let (tmp2, _j2) = fresh();
        assert_eq!(reader(&tmp2).resolve_main(None).unwrap(), None);
    }

    #[test]
    fn teams_list_main_first_then_most_played_five_at_most() {
        let (tmp, mut j) = fresh();
        let teams = [["ahri", "akali"], ["braum", "vi"], ["ekko", "jinx"], ["lux", "thresh"], ["sett", "teemo"], ["darius", "illaoi"], ["samira", "senna"]];
        for (i, t) in teams.iter().enumerate() {
            team_set(&mut j, &format!("s{i}"), MON + i as i64 * HOUR, *t, i + 1);
        }
        let home = reader(&tmp).home(&window(MON), Some("braum+vi"), LogTime(MON)).unwrap();
        let keys: Vec<&str> = home.teams.iter().map(|t| t.team.as_str()).collect();
        assert_eq!(keys, ["braum+vi", "samira+senna", "darius+illaoi", "sett+teemo", "lux+thresh"]);
        assert!(home.teams[0].main && home.teams.iter().skip(1).all(|t| !t.main));
        assert_eq!(home.teams_total, 7);
        assert_eq!(home.main.as_ref().map(|m| m.row.team.as_str()), Some("braum+vi"));
        assert_eq!(home.main.as_ref().map(|m| m.share.as_str()), Some("2 of your 28 games"));
        assert_eq!(reader(&tmp).team_list(None).unwrap().len(), 7);
    }

    #[test]
    fn a_team_row_reads_its_numbers() {
        let (tmp, j) = fresh();
        j.connection()
            .execute_batch(
                "INSERT INTO team_totals VALUES ('', 'lux+thresh', 96, 81, 318, 271, 147600, 1);
                 INSERT INTO team_fuses VALUES ('', 'lux+thresh', 'freestyle', 200), ('', 'lux+thresh', '2x-assist', 200),
                   ('', 'lux+thresh', 'juggernaut', 189);",
            )
            .unwrap();
        let rows = reader(&tmp).team_list(None).unwrap();
        let row = &rows[0];
        assert_eq!(row.sets, "96-81");
        assert_eq!(row.sets_pct.as_deref(), Some("54%"));
        assert_eq!(row.games, "589");
        assert_eq!(row.games_record, "318-271");
        assert_eq!(row.games_pct.as_deref(), Some("54%"));
        assert_eq!((row.sets_win, row.games_win), (Some(54), Some(54)));
        assert_eq!(row.played, "41h 00m");
        assert_eq!(row.fuse.as_deref(), Some("2X Assist"), "a tie goes to the name that sorts first");
        assert_eq!(row.faces.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Lux", "Thresh"]);
        assert!(row.main);
        assert_eq!(row.lab, None);
    }

    #[test]
    fn a_team_row_has_its_lab_time() {
        let (tmp, mut j) = fresh();
        team_set(&mut j, "s1", MON, LT, 2);
        team_set(&mut j, "s2", MON + HOUR, ["braum", "vi"], 1);
        lab(&mut j, "l1", Some("thresh"), Some("lux"), None, MON - 40 * DAY, 25 * MINUTE);
        lab(&mut j, "l2", Some("lux"), Some("thresh"), None, MON + 2 * HOUR, 5 * MINUTE);
        let rows = reader(&tmp).team_list(None).unwrap();
        let lab = |team: &str| rows.iter().find(|t| t.team == team).unwrap().lab.clone();
        assert_eq!(lab("lux+thresh").as_deref(), Some("30m"), "all time, whatever the order picked");
        assert_eq!(lab("braum+vi"), None, "never labbed");
    }

    #[test]
    fn the_day_lines_end_with_the_lab_time() {
        let (tmp, mut j) = fresh();
        scored_set(&mut j, "mon", MON + 10 * HOUR, 2, 0);
        lab(&mut j, "l1", Some("lux"), Some("thresh"), None, MON + 8 * HOUR, 25 * MINUTE);
        lab(&mut j, "l2", Some("lux"), Some("thresh"), None, MON + 2 * DAY + HOUR, 10 * MINUTE);
        let home = reader(&tmp).home(&window(MON), None, LogTime(MON + 12 * HOUR)).unwrap();
        assert_eq!(home.today.totals, totals((1, 0), 0, "0m", Some("25m")));
        assert_eq!(home.week.totals, totals((1, 0), 0, "0m", Some("35m")));
        let labs: Vec<Option<&str>> = home.week.days.iter().map(|d| d.lab.as_deref()).collect();
        assert_eq!(labs, [Some("25m"), None, Some("10m"), None, None, None, None]);
        assert_eq!(home.week.days[2].record, None, "a lab-only day has no sets record");
        let wed = reader(&tmp).home(&window(MON + 2 * DAY), None, LogTime(MON + 2 * DAY + 5 * HOUR)).unwrap();
        assert_eq!(wed.today.totals, DayTotals { lab: Some("10m".into()), ..no_sets() }, "no sets, still the lab time");
        let thu = reader(&tmp).home(&window(MON + 3 * DAY), None, LogTime(MON + 3 * DAY + 5 * HOUR)).unwrap();
        assert_eq!(thu.today.totals, no_sets(), "no lab time today, no lab part");
    }

    #[test]
    fn a_lab_only_team_can_be_main() {
        let (tmp, mut j) = fresh();
        team_set(&mut j, "s1", MON, LT, 2);
        lab(&mut j, "l1", Some("sett"), None, None, MON + HOUR, 40 * MINUTE);
        let r = reader(&tmp);
        assert_eq!(r.resolve_main(Some("?+sett")).unwrap().as_deref(), Some("?+sett"));
        assert_eq!(r.resolve_main(Some("ahri+akali")).unwrap().as_deref(), Some("lux+thresh"), "neither played nor labbed");
        let home = r.home(&window(MON), Some("?+sett"), LogTime(MON + 2 * HOUR)).unwrap();
        let main = home.main.expect("never a blank card");
        assert_eq!(main.row.team, "?+sett");
        assert!(main.row.main);
        assert_eq!((main.row.games.as_str(), main.row.games_record.as_str(), main.row.sets.as_str()), ("0", "0-0", "0-0"));
        assert_eq!(main.row.lab.as_deref(), Some("40m"));
        assert_eq!(main.share, "0 of your 2 games");
        assert_eq!(home.teams.iter().map(|t| t.team.as_str()).collect::<Vec<_>>(), ["?+sett", "lux+thresh"]);
        assert_eq!(home.teams_total, 2);
    }

    #[test]
    fn jug_team_and_jug_main_the_point_is_one_team_with_one_face() {
        let (tmp, mut j) = fresh();
        team_set(&mut j, "s1", MON, LT, 3);
        for (i, second) in ["sett", "ahri"].into_iter().enumerate() {
            let (series, game) = (format!("j{i}"), format!("j{i}-0"));
            play_set(&mut j, &series, MON + (i as i64 + 1) * HOUR, &[juggernaut(&game, &series, ["warwick", second], OPP, true)], true);
        }
        team_set(&mut j, "s2", MON + 4 * HOUR, ["warwick", "sett"], 1);
        let home = reader(&tmp).home(&window(MON), Some("warwick"), LogTime(MON)).unwrap();
        let teams: Vec<(&str, &str)> = home.teams.iter().map(|t| (t.team.as_str(), t.games.as_str())).collect();
        assert_eq!(teams, [("warwick", "2"), ("lux+thresh", "3"), ("sett+warwick", "1")]);
        let main = home.main.unwrap();
        assert_eq!(main.row.faces.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Warwick"]);
        assert_eq!((main.row.fuse.as_deref(), main.row.sets.as_str()), (Some("Juggernaut"), "2-0"));
        assert_eq!(reader(&tmp).resolve_main(Some("ahri+warwick")).unwrap().as_deref(), Some("lux+thresh"), "JUG-past: a starred team that is gone");
    }

    #[test]
    fn a_team_with_an_unknown_champion_has_a_plain_face() {
        let (tmp, j) = fresh();
        let key = format!("id:{}+lux", "ab".repeat(16));
        j.connection()
            .execute("INSERT INTO team_totals VALUES ('', ?1, 0, 0, 1, 0, 60, 1)", [&key])
            .unwrap();
        let rows = reader(&tmp).team_list(None).unwrap();
        let names: Vec<&str> = rows[0].faces.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Unknown fighter", "Lux"]);
        assert_eq!(rows[0].faces[0].slug, "unknown");
        assert_eq!(rows[0].fuse, None);
    }

    #[test]
    fn today_and_this_week_count_by_set() {
        let (tmp, mut j) = fresh();
        scored_set(&mut j, "mon", MON + 10 * HOUR, 2, 0);
        scored_set(&mut j, "wed", MON + 2 * DAY + 23 * HOUR + 59 * MINUTE, 0, 2);
        scored_set(&mut j, "thu", MON + 3 * DAY + MINUTE, 1, 1);
        let home = reader(&tmp).home(&window(MON + 3 * DAY), None, LogTime(MON + 3 * DAY)).unwrap();
        let counts: Vec<usize> = home.week.days.iter().map(|d| d.outcomes.len()).collect();
        assert_eq!(counts, [1, 0, 1, 1, 0, 0, 0]);
        assert_eq!(home.week.days[0].outcomes, [Outcome::Win]);
        assert_eq!(home.week.days[2].outcomes, [Outcome::Loss]);
        assert_eq!(home.week.days[3].outcomes, [Outcome::Even]);
        assert_eq!(home.week.days[0].record, Some(won_lost(1, 0)));
        assert_eq!(home.week.days[1].record, None);
        assert_eq!(home.week.totals, totals((1, 1), 0, "0m", None));
        assert_eq!(home.today.chips.len(), 1, "Wednesday 23:59 is not today (Thursday)");
        assert_eq!(home.today.chips[0].series_id, "thu");
        assert_eq!(home.today.totals, totals((0, 0), 0, "0m", None));
    }

    #[test]
    fn a_full_day_and_a_full_today_keep_their_newest_sets() {
        let (tmp, mut j) = fresh();
        let fri = MON + 4 * DAY;
        for i in 0..11 {
            scored_set(&mut j, &format!("fri{i:02}"), fri + 10 * HOUR + i * 10 * MINUTE, 2, 1);
        }
        let sat = MON + 5 * DAY;
        for i in 0..13 {
            scored_set(&mut j, &format!("sat{i:02}"), sat + 10 * HOUR + i * 10 * MINUTE, 0, 2);
        }
        log_set(&mut j, "sat-live", &["live-g1"], sat + 20 * HOUR, false);
        let home = reader(&tmp).home(&window(sat), None, LogTime(sat + 21 * HOUR)).unwrap();
        let friday = &home.week.days[4];
        assert_eq!((friday.outcomes.len(), friday.more), (8, 3));
        assert_eq!(friday.record, Some(won_lost(11, 0)));
        assert_eq!((home.today.chips.len(), home.today.more), (12, 2));
        assert_eq!(home.today.chips[0].series_id, "sat02", "the newest twelve, oldest of them first");
        assert_eq!(home.today.chips.last().map(|c| (c.series_id.as_str(), c.outcome)), Some(("sat-live", Outcome::Open)));
        assert_eq!(home.today.totals, totals((0, 13), 1, "0m", None));
        assert_eq!(home.live.as_deref(), Some("sat-live"));
        assert_eq!(home.week.days[5].outcomes.last(), Some(&Outcome::Open));
    }

    #[test]
    fn match_time_counts_the_games_of_the_day() {
        let (tmp, mut j) = fresh();
        team_set(&mut j, "s1", MON + HOUR, LT, 3);
        let home = reader(&tmp).home(&window(MON), None, LogTime(MON)).unwrap();
        assert_eq!(home.today.totals, totals((1, 0), 0, "5m", None));
        assert_eq!(home.week.totals, totals((1, 0), 0, "5m", None));
    }

    #[test]
    fn home_on_an_empty_journal() {
        let (tmp, _j) = fresh();
        let home = reader(&tmp).home(&window(MON), None, LogTime(MON)).unwrap();
        assert_eq!(home.live, None);
        assert!(home.main.is_none());
        assert!(home.today.chips.is_empty());
        assert_eq!(home.today.totals, no_sets());
        assert_eq!(home.week.days.len(), 7);
        assert!(home.week.days.iter().all(|d| d.outcomes.is_empty() && d.record.is_none() && d.more == 0));
        assert_eq!(home.week.totals, no_sets());
        assert!(home.recent.is_empty() && home.teams.is_empty());
        assert_eq!((home.teams_total, home.sets_total), (0, 0));
        assert_eq!(home, HomeView::empty());
    }

    #[test]
    fn the_live_set_is_named() {
        let (tmp, mut j) = fresh();
        scored_set(&mut j, "old", MON, 2, 0);
        log_set(&mut j, "now", &["n1"], MON + HOUR, false);
        let home = reader(&tmp).home(&window(MON), None, LogTime(MON + 2 * HOUR)).unwrap();
        assert_eq!(home.live.as_deref(), Some("now"));
        assert_eq!(home.recent.first().map(|r| r.live), Some(true));
    }

    #[test]
    fn a_pending_game_counts_in_no_total() {
        let (tmp, mut j) = fresh();
        log_set(&mut j, "s1", &["g1", "g2"], MON, false);
        put(&mut j, "s1", MON, &[rec("g1", "s1", LT, OPP, true, 100)]);
        let home = reader(&tmp).home(&window(MON), None, LogTime(MON)).unwrap();
        let main = home.main.unwrap();
        assert_eq!((main.row.games.as_str(), main.row.games_record.as_str(), main.row.sets.as_str()), ("1", "1-0", "0-0"));
        assert_eq!(home.recent[0].line, "nn", "no summary applied through the pipeline here: both read pending");
    }

    #[test]
    fn recent_sets_are_six_at_most() {
        let (tmp, mut j) = fresh();
        for i in 0..9 {
            scored_set(&mut j, &format!("s{i}"), MON + i * HOUR, 1, 0);
        }
        let home = reader(&tmp).home(&window(MON), None, LogTime(MON + DAY)).unwrap();
        let ids: Vec<&str> = home.recent.iter().map(|r| r.series_id.as_str()).collect();
        assert_eq!(ids, ["s8", "s7", "s6", "s5", "s4", "s3"]);
        assert_eq!(home.sets_total, 9);
    }

    #[test]
    fn the_shape_reaches_the_ui_in_camel_case() {
        let v = serde_json::to_value(HomeView::empty()).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["live", "main", "recent", "setsTotal", "teams", "teamsTotal", "today", "week"]);
        let w: HomeWindow = serde_json::from_str(r#"{"today":[1,2],"week":[1,2,3,4,5,6,7,8]}"#).unwrap();
        assert_eq!((w.today, w.week.len()), ((1, 2), 8));
    }
}
