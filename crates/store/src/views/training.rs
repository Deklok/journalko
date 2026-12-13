//! Training: lab time by team, the latest sessions, a month calendar and three totals.
//! A session is every training game of one series with one team (online training starts a new game on every
//! reset); active time is the only lab number shown.
//! All time reads the kept lab tables; 7 and 30 days group `lab_games` by start.

use super::words::{lab_note, Lang, LabNote};
use std::collections::{BTreeMap, HashMap};

use journal_core::ids::LogTime;
use crate::db::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::characters::Range;
use super::read::Reader;
use super::text::{duration, thousands};
use super::Face;
use crate::Result;

const DAY_MS: i64 = 86_400_000;
const MINUTE_MS: i64 = 60_000;
/// The lab sessions as a table `s(key, start, point, assist, fuse, active, team)`: one row per series and team.
const SESSIONS: &str = "WITH s AS (SELECT series_id || '/' || team AS key, min(started_at) AS start, point, assist, \
    fuse, sum(active_ms) AS active, team FROM lab_games GROUP BY series_id, team)";

pub const LAB_PAGE: u32 = 50;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabTeamCard {
    pub team: String,
    pub faces: Vec<Face>,
    pub fuse: Option<String>,
    pub main: bool,
    pub lab: String,
    pub matches: String,
    pub sessions: String,
    /// The newest lab game's start in the range ("last labbed").
    pub last_ms: i64,
    /// `labbed 1.5× more than played`; the main team's starts with `Main · `. Empty when the journal lacks games of the
    /// range.
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabTeamRow {
    pub team: String,
    pub faces: Vec<Face>,
    pub fuse: Option<String>,
    pub main: bool,
    pub sessions: String,
    pub last_ms: i64,
    pub lab: String,
    pub matches: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabSession {
    /// `<series id>/<team>`: one series of training with one team is one session.
    pub key: String,
    pub started_at_ms: i64,
    /// Point, then assist; a missing pick is the unknown face.
    pub faces: Vec<Face>,
    pub fuse: Option<String>,
    pub active: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDay {
    pub active: Option<String>,
    /// 0 for no lab, then 1 under 15 minutes, 2 under 45, 3 under 90, 4 from 90.
    pub level: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainingView {
    /// The two most-labbed teams in the range.
    pub cards: Vec<LabTeamCard>,
    pub rows: Vec<LabTeamRow>,
    /// The two newest sessions, whatever the range.
    pub latest: Vec<LabSession>,
    pub sessions_total: u32,
    pub calendar: Vec<CalendarDay>,
    pub week: String,
    pub month: String,
    pub all_time: String,
    pub empty: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabSessionsPage {
    pub rows: Vec<LabSession>,
    /// Pass back as `before` for the next page; `None` on the last page.
    pub next_before: Option<i64>,
}

/// From the UI: this week `[Monday 00:00, next Monday 00:00)` and the shown month's local day
/// boundaries (days + 1), as UTC ms.
#[derive(Debug, Clone, Deserialize)]
pub struct TrainingWindow {
    pub week: (i64, i64),
    pub month: Vec<i64>,
}

impl TrainingView {
    pub fn empty(window: &TrainingWindow) -> TrainingView {
        TrainingView {
            cards: Vec::new(),
            rows: Vec::new(),
            latest: Vec::new(),
            sessions_total: 0,
            calendar: (1..window.month.len()).map(|_| CalendarDay { active: None, level: 0 }).collect(),
            week: lab_text(0),
            month: lab_text(0),
            all_time: lab_text(0),
            empty: true,
        }
    }
}

pub(crate) fn lab_text(ms: i64) -> String {
    duration(u64::try_from(ms / 1000).unwrap_or(0))
}

fn level(ms: i64) -> u8 {
    match ms {
        m if m <= 0 => 0,
        m if m < 15 * MINUTE_MS => 1,
        m if m < 45 * MINUTE_MS => 2,
        m if m < 90 * MINUTE_MS => 3,
        _ => 4,
    }
}

fn range_from(range: Range, now: LogTime) -> Option<i64> {
    match range {
        Range::All => None,
        Range::Days7 => Some(now.0 - 7 * DAY_MS),
        Range::Days30 => Some(now.0 - 30 * DAY_MS),
    }
}

fn note(lab_ms: i64, match_ms: i64, played_ever: bool, range: Range, lang: Lang) -> String {
    let note = if match_ms <= 0 {
        match (range, played_ever) {
            (Range::Days7, true) => LabNote::NotPlayedIn7Days,
            (Range::Days30, true) => LabNote::NotPlayedIn30Days,
            (Range::All | Range::Days7 | Range::Days30, _) => LabNote::NeverPlayed,
        }
    // Ratios on whole milliseconds: 1.1× is the line on either side.
    } else if lab_ms * 10 >= match_ms * 11 {
        LabNote::LabbedMore(lab_ms as f64 / match_ms as f64)
    } else if match_ms * 10 >= lab_ms * 11 {
        LabNote::PlayedMore(match_ms as f64 / lab_ms.max(1) as f64)
    } else {
        LabNote::AboutTheSame
    };
    lab_note(note, lang)
}

struct LabTeam {
    team: String,
    active_ms: i64,
    sessions: i64,
    last_at: i64,
}

impl Reader {
    /// Every team labbed in the range, the most lab time first (ties: the key that sorts first).
    fn lab_teams(&self, from: Option<i64>) -> Result<Vec<LabTeam>> {
        let map = |r: &Row| {
            Ok(LabTeam { team: r.get(0)?, active_ms: r.get(1)?, sessions: r.get(2)?, last_at: r.get(3)? })
        };
        let mut teams = match from {
            None => {
                let mut stmt = self.conn.prepare("SELECT team, active_ms, sessions, last_at FROM lab_team_totals")?;
                let rows = stmt.query_map([], map)?;
                rows.collect::<Result<Vec<_>>>()?
            }
            Some(from) => {
                let mut stmt = self.conn.prepare(
                    "SELECT team, sum(active_ms), count(DISTINCT series_id), max(started_at) FROM lab_games \
                     WHERE started_at >= ?1 GROUP BY team",
                )?;
                let rows = stmt.query_map([from], map)?;
                rows.collect::<Result<Vec<_>>>()?
            }
        };
        teams.sort_by(|a, b| b.active_ms.cmp(&a.active_ms).then_with(|| a.team.cmp(&b.team)));
        Ok(teams)
    }

    /// The fuse used most in the lab with each team in the range, by display name (ties: the name
    /// that sorts first).
    fn lab_fuses(&self, from: Option<i64>) -> Result<BTreeMap<String, String>> {
        let rows: Vec<(String, String, i64)> = match from {
            None => {
                let mut stmt = self.conn.prepare("SELECT team, fuse, sessions FROM lab_team_fuses")?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                rows.collect::<Result<Vec<_>>>()?
            }
            Some(from) => {
                let mut stmt = self.conn.prepare(
                    "SELECT team, fuse, count(DISTINCT series_id) FROM lab_games WHERE fuse IS NOT NULL \
                     AND started_at >= ?1 GROUP BY team, fuse",
                )?;
                let rows = stmt.query_map([from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                rows.collect::<Result<Vec<_>>>()?
            }
        };
        let mut best: BTreeMap<String, (i64, String)> = BTreeMap::new();
        for (team, fuse, sessions) in rows {
            let name = self.fuse_name(&fuse);
            let better = match best.get(&team) {
                None => true,
                Some((s, n)) => sessions > *s || (sessions == *s && name < *n),
            };
            if better {
                best.insert(team, (sessions, name));
            }
        }
        Ok(best.into_iter().map(|(team, (_, name))| (team, name)).collect())
    }

    /// Match seconds per team in the range. A team's game has a row per champion in `game_champs`,
    /// so its length is counted once per game.
    pub(super) fn match_seconds_by_team(&self, from: Option<i64>) -> Result<HashMap<String, i64>> {
        let rows: Vec<(String, i64)> = match from {
            None => {
                let mut stmt = self.conn.prepare("SELECT team, length_s FROM team_totals")?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<Result<Vec<_>>>()?
            }
            Some(from) => {
                let mut stmt = self.conn.prepare(
                    "SELECT team, sum(length_s) FROM (SELECT DISTINCT game_id, team, length_s FROM game_champs \
                       WHERE team IS NOT NULL AND started_at >= ?1) GROUP BY team",
                )?;
                let rows = stmt.query_map([from], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<Result<Vec<_>>>()?
            }
        };
        Ok(rows.into_iter().collect())
    }

    pub(super) fn lab_ms_between(&self, from: i64, to: i64) -> Result<i64> {
        self.conn.query_row(
            "SELECT coalesce(sum(active_ms), 0) FROM lab_games WHERE started_at >= ?1 AND started_at < ?2",
            params![from, to],
            |r| r.get(0),
        )
    }

    /// Active lab milliseconds per day, for consecutive day boundaries (`bounds.len() - 1` days).
    pub(super) fn lab_ms_by_day(&self, bounds: &[i64]) -> Result<Vec<i64>> {
        let days = bounds.len().saturating_sub(1);
        let mut out = vec![0i64; days];
        let (Some(&first), Some(&last)) = (bounds.first(), bounds.last()) else { return Ok(out) };
        let mut stmt = self.conn.prepare(
            "SELECT started_at, active_ms FROM lab_games WHERE started_at >= ?1 AND started_at < ?2",
        )?;
        let rows = stmt.query_map(params![first, last], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (at, ms) = row?;
            let day = bounds.partition_point(|b| *b <= at).saturating_sub(1);
            if let Some(slot) = out.get_mut(day) {
                *slot += ms;
            }
        }
        Ok(out)
    }

    fn session_of(&self, r: &Row) -> Result<LabSession> {
        let point: Option<String> = r.get(2)?;
        let assist: Option<String> = r.get(3)?;
        let fuse: Option<String> = r.get(4)?;
        let active: i64 = r.get(5)?;
        // A team of one (Juggernaut) is its point.
        let team: String = r.get(6)?;
        let picks = if team.contains('+') { vec![point, assist] } else { vec![point] };
        Ok(LabSession {
            key: r.get(0)?,
            started_at_ms: r.get(1)?,
            faces: picks.iter().map(|k| self.face_of_key(k.as_deref().unwrap_or("?"))).collect(),
            fuse: fuse.map(|f| self.fuse_name(&f)),
            active: lab_text(active),
        })
    }

    /// Sessions newest first (by their first game's start), `limit` at a time; `before` is the previous page's
    /// `next_before`. A session is every game of one series with one team (online training starts a new game
    /// on every reset); its picks are its first game's. Sessions that start in the same millisecond are never
    /// split across two pages.
    pub fn lab_sessions(&self, before: Option<i64>, limit: u32) -> Result<LabSessionsPage> {
        let before = before.unwrap_or(i64::MAX);
        // SQLite takes the bare columns (point, assist, fuse) from the row that holds min(started_at).
        let mut stmt = self.conn.prepare(&format!(
            "{SESSIONS} SELECT key, start, point, assist, fuse, active, team FROM s WHERE start < ?1 \
             ORDER BY start DESC, key DESC LIMIT ?2"
        ))?;
        let mut rows = stmt
            .query_map(params![before, i64::from(limit.max(1))], |r| self.session_of(r))?
            .collect::<Result<Vec<_>>>()?;
        let Some(last) = rows.last().map(|s| (s.started_at_ms, s.key.clone())) else {
            return Ok(LabSessionsPage { rows, next_before: None });
        };
        // The rest of the last row's millisecond, so the next page can start below it.
        let mut tie = self.conn.prepare(&format!(
            "{SESSIONS} SELECT key, start, point, assist, fuse, active, team FROM s WHERE start = ?1 AND key < ?2 \
             ORDER BY key DESC"
        ))?;
        let more_of_last = tie.query_map(params![last.0, last.1], |r| self.session_of(r))?;
        rows.extend(more_of_last.collect::<Result<Vec<_>>>()?);
        // A game that started earlier belongs to a session that started earlier: none of these rows.
        let older: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM lab_games WHERE started_at < ?1)",
            [last.0],
            |r| r.get(0),
        )?;
        Ok(LabSessionsPage { rows, next_before: older.then_some(last.0) })
    }

    /// `games_from`: the journal has every game since then.
    pub fn training(&self, range: Range, window: &TrainingWindow, main_team: Option<&str>, now: LogTime, games_from: LogTime) -> Result<TrainingView> {
        let mut view = TrainingView::empty(window);
        let total: i64 = self.conn.query_row(&format!("{SESSIONS} SELECT count(*) FROM s"), [], |r| r.get(0))?;
        view.sessions_total = u32::try_from(total).unwrap_or(u32::MAX);
        view.empty = total == 0;

        let from = range_from(range, now);
        let main = self.resolve_main(main_team)?;
        let fuses = self.lab_fuses(from)?;
        let matches = self.match_seconds_by_team(from)?;
        let ever = if from.is_some() { self.match_seconds_by_team(None)? } else { matches.clone() };
        // Without every game, "never" is not known.
        let played_ever = |team: &str| games_from.0 > 0 || ever.get(team).is_some_and(|s| *s > 0);
        let comparable = from.unwrap_or(0) >= games_from.0;
        for (i, t) in self.lab_teams(from)?.into_iter().enumerate() {
            let match_s = matches.get(&t.team).copied().unwrap_or(0);
            let is_main = main.as_deref() == Some(t.team.as_str());
            let faces = self.team_faces(&t.team);
            let fuse = fuses.get(&t.team).cloned();
            let lab = lab_text(t.active_ms);
            let match_text = duration(u64::try_from(match_s).unwrap_or(0));
            if i < 2 {
                let mut text = String::new();
                if comparable {
                    text = note(t.active_ms, match_s * 1000, played_ever(&t.team), range, self.lang);
                    if is_main {
                        text = format!("Main · {text}");
                    }
                }
                view.cards.push(LabTeamCard {
                    team: t.team,
                    faces,
                    fuse,
                    main: is_main,
                    lab,
                    matches: match_text,
                    sessions: thousands(u64::try_from(t.sessions).unwrap_or(0)),
                    last_ms: t.last_at,
                    note: text,
                });
            } else {
                view.rows.push(LabTeamRow {
                    team: t.team,
                    faces,
                    fuse,
                    main: is_main,
                    sessions: thousands(u64::try_from(t.sessions).unwrap_or(0)),
                    last_ms: t.last_at,
                    lab,
                    matches: match_text,
                });
            }
        }

        view.latest = self.lab_sessions(None, 2)?.rows.into_iter().take(2).collect();
        view.calendar = self
            .lab_ms_by_day(&window.month)?
            .into_iter()
            .map(|ms| CalendarDay { active: (ms > 0).then(|| lab_text(ms)), level: level(ms) })
            .collect();
        view.week = lab_text(self.lab_ms_between(window.week.0, window.week.1)?);
        if let (Some(&first), Some(&last)) = (window.month.first(), window.month.last()) {
            view.month = lab_text(self.lab_ms_between(first, last)?);
        }
        let all: Option<i64> =
            self.conn.query_row("SELECT sum(active_ms) FROM lab_team_totals", [], |r| r.get(0)).optional()?.flatten();
        view.all_time = lab_text(all.unwrap_or(0));
        Ok(view)
    }

    pub(super) fn lab_ms_by_team(&self) -> Result<HashMap<String, i64>> {
        let mut stmt = self.conn.prepare("SELECT team, active_ms FROM lab_team_totals")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        rows.collect::<Result<HashMap<_, _>>>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;
    use crate::testdata::*;

    const HOUR: i64 = 3_600_000;
    /// Monday 2026-11-16 00:00 at UTC-6.
    const MON: i64 = 1_794_787_200_000 + 6 * HOUR;
    const NOW: i64 = MON + 3 * DAY + 20 * HOUR;
    const OPP: [&str; 2] = ["akali", "yasuo"];

    fn reader(tmp: &tempfile::TempDir) -> Reader {
        Reader::open(&tmp.path().join("journal.db")).unwrap().unwrap()
    }
    /// The week of MON and the 30 days of November 2026 at UTC-6 (no clock change in it).
    fn window() -> TrainingWindow {
        let nov1 = MON - 15 * DAY;
        TrainingWindow { week: (MON, MON + 7 * DAY), month: (0..=30).map(|i| nov1 + i * DAY).collect() }
    }
    fn view(tmp: &tempfile::TempDir, range: Range) -> TrainingView {
        reader(tmp).training(range, &window(), None, LogTime(NOW), LogTime(0)).unwrap()
    }
    /// A closed set of one game per entry of `lengths` (seconds), all won, for `team`.
    fn matches(j: &mut Journal, series: &str, at: i64, team: [&str; 2], lengths: &[u32]) {
        let records: Vec<_> = lengths.iter().enumerate().map(|(i, s)| rec(&format!("{series}-{i}"), series, team, OPP, true, *s)).collect();
        play_set(j, series, at, &records, true);
    }
    const MIN: i64 = 60_000;

    #[test]
    fn cards_are_the_two_most_labbed_teams_in_range() {
        let (tmp, mut j) = fresh();
        lab(&mut j, "a", Some("lux"), Some("thresh"), Some("2x-assist"), MON, 50 * MIN);
        lab(&mut j, "b", Some("jinx"), Some("blitzcrank"), Some("double-down"), MON + HOUR, 30 * MIN);
        lab(&mut j, "c", Some("ahri"), Some("vi"), None, MON + 2 * HOUR, 20 * MIN);
        lab(&mut j, "d", Some("sett"), None, None, MON + 3 * HOUR, 10 * MIN);
        lab(&mut j, "e", Some("ekko"), Some("vi"), None, MON - 20 * DAY, 90 * MIN);
        let all = view(&tmp, Range::All);
        let cards: Vec<&str> = all.cards.iter().map(|c| c.team.as_str()).collect();
        assert_eq!(cards, ["ekko+vi", "lux+thresh"]);
        let rows: Vec<&str> = all.rows.iter().map(|r| r.team.as_str()).collect();
        assert_eq!(rows, ["blitzcrank+jinx", "ahri+vi", "?+sett"]);
        assert_eq!(all.cards[1].lab, "50m");
        assert_eq!(all.cards[1].sessions, "1");
        assert_eq!(all.cards[1].fuse.as_deref(), Some("2X Assist"));
        assert_eq!(all.cards[1].faces.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Lux", "Thresh"]);
        assert_eq!(all.cards[1].last_ms, MON);
        let week = view(&tmp, Range::Days7);
        let cards: Vec<&str> = week.cards.iter().map(|c| c.team.as_str()).collect();
        assert_eq!(cards, ["lux+thresh", "blitzcrank+jinx"], "ekko+vi was labbed 20 days ago");
        assert_eq!(week.rows.len(), 2);
        assert_eq!(view(&tmp, Range::Days30).cards[0].team, "ekko+vi");
    }

    #[test]
    fn the_note_compares_lab_and_match_time() {
        let (tmp, mut j) = fresh();
        // lux+thresh: 30 min lab, 20 min matches → 1.5×.
        lab(&mut j, "a", Some("lux"), Some("thresh"), None, MON, 30 * MIN);
        matches(&mut j, "s1", MON + HOUR, ["lux", "thresh"], &[600, 600]);
        // jinx+blitzcrank: 10 min lab, 20 min matches → played 2.0×.
        lab(&mut j, "b", Some("jinx"), Some("blitzcrank"), None, MON, 10 * MIN);
        matches(&mut j, "s2", MON + 2 * HOUR, ["jinx", "blitzcrank"], &[1200]);
        // ahri+vi: 10 min lab, 10.5 min matches → about as much.
        lab(&mut j, "c", Some("ahri"), Some("vi"), None, MON, 10 * MIN);
        matches(&mut j, "s3", MON + 3 * HOUR, ["ahri", "vi"], &[630]);
        // sett alone: never in a match.
        lab(&mut j, "d", Some("sett"), None, None, MON, 40 * MIN);
        let r = reader(&tmp);
        let notes = |range: Range, main: Option<&str>| -> Vec<(String, String)> {
            let v = r.training(range, &window(), main, LogTime(NOW), LogTime(0)).unwrap();
            v.cards.into_iter().map(|c| (c.team, c.note)).collect()
        };
        assert_eq!(
            notes(Range::All, Some("blitzcrank+jinx")),
            [("?+sett".to_string(), "never taken into a match".to_string()), ("lux+thresh".to_string(), "labbed 1.5× more than played".to_string())]
        );
        assert_eq!(notes(Range::All, Some("lux+thresh"))[1].1, "Main · labbed 1.5× more than played");
        // The other two teams' notes, as cards of their own once the first two are older than a week.
        let (tmp2, mut j2) = fresh();
        lab(&mut j2, "b", Some("jinx"), Some("blitzcrank"), None, MON, 10 * MIN);
        matches(&mut j2, "s2", MON + 2 * HOUR, ["jinx", "blitzcrank"], &[1200]);
        lab(&mut j2, "c", Some("ahri"), Some("vi"), None, MON, 10 * MIN);
        matches(&mut j2, "s3", MON + 3 * HOUR, ["ahri", "vi"], &[630]);
        let v = reader(&tmp2).training(Range::All, &window(), None, LogTime(NOW), LogTime(0)).unwrap();
        let got: Vec<(&str, &str)> = v.cards.iter().map(|c| (c.team.as_str(), c.note.as_str())).collect();
        // ahri+vi is the main team picked on its own (one game each, the key that sorts first).
        assert_eq!(got, [("ahri+vi", "Main · labbed about as much as played"), ("blitzcrank+jinx", "played 2.0× more than labbed")]);
    }

    #[test]
    fn a_team_played_before_the_range_is_not_called_never_played() {
        let (tmp, mut j) = fresh();
        matches(&mut j, "old", MON - 20 * DAY, ["lux", "thresh"], &[600]);
        lab(&mut j, "a", Some("lux"), Some("thresh"), None, MON, 30 * MIN);
        // lux+thresh is also the main team (the most played, picked on its own).
        assert_eq!(view(&tmp, Range::Days7).cards[0].note, "Main · not taken into a match in 7 days");
        assert_eq!(view(&tmp, Range::Days30).cards[0].note, "Main · labbed 3.0× more than played");
    }

    /// LAB-view: the rows a journal sends, put into another one with the same sets, give the same two views.
    #[test]
    fn lab_view_another_journal_with_the_same_rows_shows_the_same() {
        let sets = |j: &mut Journal| {
            matches(j, "s1", MON + HOUR, ["lux", "thresh"], &[600, 600]);
            matches(j, "s2", MON - 20 * DAY, ["ahri", "vi"], &[630]);
        };
        let (tmp, mut j) = fresh();
        sets(&mut j);
        for (i, game) in ["a", "b", "c"].iter().enumerate() {
            lab_in(&mut j, "online", game, [Some("lux"), Some("thresh"), Some("2x-assist")], MON + i as i64 * HOUR, 20 * MIN);
        }
        lab(&mut j, "d", Some("vi"), Some("ahri"), Some("sidekick"), MON - 9 * DAY, 47 * MIN);
        lab(&mut j, "e", Some("sett"), None, None, MON + DAY, 5 * MIN);
        let account = reader(&tmp).account().unwrap();
        let sent = reader(&tmp).training_of(&account).unwrap();
        assert_eq!(sent.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["d", "a", "b", "c", "e"], "the oldest first");
        assert!(reader(&tmp).training_of("someone else").unwrap().is_empty());

        let (web, mut there) = fresh();
        sets(&mut there);
        crate::feed::put_lab(&mut there, &sent, &[]).unwrap();
        for range in [Range::All, Range::Days7, Range::Days30] {
            assert_eq!(view(&web, range), view(&tmp, range), "{range:?}");
        }
        assert_eq!((r_sessions(&web), r_sessions(&web).rows.len()), (r_sessions(&tmp), 3));
    }

    /// LAB-compare: no line where games of the range may be missing, also not for the main team.
    #[test]
    fn lab_compare_the_line_is_only_there_when_every_game_of_the_range_is() {
        let (tmp, mut j) = fresh();
        lab(&mut j, "a", Some("lux"), Some("thresh"), None, MON, 30 * MIN);
        matches(&mut j, "s1", MON + HOUR, ["lux", "thresh"], &[1200]);
        lab(&mut j, "b", Some("sett"), None, None, MON, 20 * MIN);
        let cards = |from: i64| -> Vec<[String; 2]> {
            let of = |range| reader(&tmp).training(range, &window(), None, LogTime(NOW), LogTime(from)).unwrap().cards;
            let ranges = [Range::Days7, Range::Days30, Range::All].map(of);
            ranges.into_iter().map(|cards| [cards[0].note.clone(), cards[1].note.clone()]).collect()
        };
        let line = "Main · labbed 1.5× more than played";
        let none = || [String::new(), String::new()];
        assert_eq!(cards(NOW - 7 * DAY), [[line.to_string(), "not taken into a match in 7 days".to_string()], none(), none()]);
        assert_eq!(cards(NOW - 7 * DAY + 1), [none(), none(), none()]);
        assert_eq!(cards(0)[2], [line, "never taken into a match"]);
    }

    #[test]
    fn match_time_counts_each_game_once() {
        let (tmp, mut j) = fresh();
        lab(&mut j, "a", Some("lux"), Some("thresh"), None, MON, 10 * MIN);
        matches(&mut j, "s1", MON + HOUR, ["lux", "thresh"], &[300, 300]);
        for range in [Range::All, Range::Days7] {
            assert_eq!(view(&tmp, range).cards[0].matches, "10m", "{range:?}");
        }
    }

    #[test]
    fn the_calendar_levels() {
        let (tmp, mut j) = fresh();
        let nov1 = MON - 15 * DAY;
        for (day, minutes) in [(0, 14), (1, 15), (2, 44), (3, 45), (4, 89), (5, 90), (6, 200)] {
            lab(&mut j, &format!("d{day}"), Some("lux"), Some("thresh"), None, nov1 + day * DAY + HOUR, minutes * MIN);
        }
        let v = view(&tmp, Range::All);
        assert_eq!(v.calendar.len(), 30);
        let levels: Vec<u8> = v.calendar.iter().take(8).map(|d| d.level).collect();
        assert_eq!(levels, [1, 2, 2, 3, 3, 4, 4, 0]);
        assert_eq!(v.calendar[0].active.as_deref(), Some("14m"));
        assert_eq!(v.calendar[6].active.as_deref(), Some("3h 20m"));
        assert_eq!(v.calendar[7].active, None);
    }

    #[test]
    fn week_month_and_all_time_totals() {
        let (tmp, mut j) = fresh();
        lab(&mut j, "w", Some("lux"), Some("thresh"), None, MON + HOUR, 25 * MIN);
        lab(&mut j, "m", Some("lux"), Some("thresh"), None, MON - 10 * DAY, 35 * MIN);
        lab(&mut j, "o", Some("lux"), Some("thresh"), None, MON - 40 * DAY, 60 * MIN);
        let v = view(&tmp, Range::All);
        assert_eq!((v.week.as_str(), v.month.as_str(), v.all_time.as_str()), ("25m", "1h 00m", "2h 00m"));
    }

    #[test]
    fn the_range_changes_cards_and_rows_only() {
        let (tmp, mut j) = fresh();
        lab(&mut j, "w", Some("lux"), Some("thresh"), None, MON + HOUR, 25 * MIN);
        lab(&mut j, "o", Some("ahri"), Some("vi"), None, MON - 40 * DAY, 60 * MIN);
        let all = view(&tmp, Range::All);
        for range in [Range::Days7, Range::Days30] {
            let v = view(&tmp, range);
            assert_eq!(
                (&v.calendar, &v.week, &v.month, &v.all_time, &v.latest, v.sessions_total),
                (&all.calendar, &all.week, &all.month, &all.all_time, &all.latest, all.sessions_total)
            );
            assert_ne!((&v.cards, &v.rows), (&all.cards, &all.rows));
        }
    }

    #[test]
    fn latest_is_two_newest_sessions() {
        let (tmp, mut j) = fresh();
        for i in 0..5 {
            lab(&mut j, &format!("g{i}"), Some("lux"), if i == 4 { None } else { Some("thresh") }, Some("2x-assist"), MON + i * HOUR, 5 * MIN);
        }
        let v = view(&tmp, Range::Days7);
        let ids: Vec<&str> = v.latest.iter().map(|s| game_of(&s.key)).collect();
        assert_eq!(ids, ["g4", "g3"]);
        assert_eq!(v.sessions_total, 5);
        assert_eq!(v.latest[0].faces.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Lux", "Unknown fighter"]);
        assert_eq!(v.latest[0].fuse.as_deref(), Some("2X Assist"));
        assert_eq!(v.latest[0].active, "5m");
    }

    /// The test helper `lab` makes one series per game, `lab-<game>`: its session key names the game.
    fn game_of(key: &str) -> &str {
        key.trim_start_matches("lab-").split('/').next().unwrap()
    }

    #[test]
    fn jug_lab_a_juggernaut_session_has_one_face() {
        let (tmp, mut j) = fresh();
        lab(&mut j, "a", Some("warwick"), Some("sett"), Some("juggernaut"), MON, 10 * MIN);
        lab(&mut j, "b", Some("warwick"), Some("sett"), Some("2x-assist"), MON - DAY, 10 * MIN);
        let faces: Vec<Vec<String>> =
            r_sessions(&tmp).rows.iter().map(|s| s.faces.iter().map(|f| f.slug.clone()).collect()).collect();
        assert_eq!(faces, [vec!["warwick"], vec!["warwick", "sett"]]);
    }

    /// Online training: the resets of one series are one session, from its first game's start, with the
    /// games' active times added up; the team cards count it once, in every range.
    #[test]
    fn the_resets_of_one_series_are_one_session() {
        let (tmp, mut j) = fresh();
        let picks = [Some("lux"), Some("thresh"), Some("2x-assist")];
        lab_in(&mut j, "online", "r1", picks, MON + HOUR, 50_000);
        lab_in(&mut j, "online", "r2", picks, MON + HOUR + 52_000, 2_000);
        lab_in(&mut j, "online", "r3", picks, MON + HOUR + 56_000, 3 * MIN);
        lab(&mut j, "offline", Some("lux"), Some("thresh"), None, MON, 5 * MIN);
        let v = view(&tmp, Range::Days7);
        assert_eq!(v.sessions_total, 2);
        let keys: Vec<&str> = v.latest.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, ["online/lux+thresh", "lab-offline/lux+thresh"]);
        assert_eq!(v.latest[0].started_at_ms, MON + HOUR);
        assert_eq!(v.latest[0].active, "3m", "50 s + 2 s + 3 min, floored");
        assert_eq!(v.latest[0].fuse.as_deref(), Some("2X Assist"));
        for range in [Range::Days7, Range::Days30, Range::All] {
            assert_eq!(view(&tmp, range).cards[0].sessions, "2");
        }
        let page = reader(&tmp).lab_sessions(None, LAB_PAGE).unwrap();
        assert_eq!(page.rows.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), keys);
    }

    /// A series whose resets started before another session is still one row, placed at its first game.
    #[test]
    fn a_session_is_never_split_across_pages() {
        let (tmp, mut j) = fresh();
        let picks = [Some("lux"), Some("thresh"), None];
        for i in 0..5 {
            lab_in(&mut j, "online", &format!("r{i}"), picks, MON + i * MIN, 30_000);
        }
        lab(&mut j, "later", Some("lux"), Some("thresh"), None, MON + 2 * MIN + 10_000, 30_000);
        lab(&mut j, "older", Some("lux"), Some("thresh"), None, MON - HOUR, 30_000);
        let r = reader(&tmp);
        let first = r.lab_sessions(None, 2).unwrap();
        assert_eq!(first.rows.iter().map(|s| game_of(&s.key)).collect::<Vec<_>>(), ["later", "online"]);
        let second = r.lab_sessions(first.next_before, 2).unwrap();
        assert_eq!(second.rows.iter().map(|s| game_of(&s.key)).collect::<Vec<_>>(), ["older"]);
        assert_eq!(second.next_before, None);
    }

    #[test]
    fn lab_sessions_pages_fifty_at_a_time() {
        let (tmp, mut j) = fresh();
        for i in 0..120 {
            lab(&mut j, &format!("g{i:03}"), Some("lux"), Some("thresh"), None, MON + i * MIN, 30_000);
        }
        let r = reader(&tmp);
        let mut seen = Vec::new();
        let mut before = None;
        let mut pages = 0;
        loop {
            let page = r.lab_sessions(before, LAB_PAGE).unwrap();
            pages += 1;
            seen.extend(page.rows.iter().map(|s| game_of(&s.key).to_string()));
            match page.next_before {
                Some(b) => before = Some(b),
                None => break,
            }
        }
        assert_eq!(pages, 3);
        assert_eq!(seen.len(), 120);
        assert_eq!(seen.first().map(String::as_str), Some("g119"));
        assert_eq!(seen.last().map(String::as_str), Some("g000"));
    }

    #[test]
    fn sessions_that_start_together_are_never_split_across_pages() {
        let (tmp, mut j) = fresh();
        for i in 0..4 {
            lab(&mut j, &format!("t{i}"), Some("lux"), Some("thresh"), None, MON, 30_000);
        }
        lab(&mut j, "old", Some("lux"), Some("thresh"), None, MON - HOUR, 30_000);
        let r = reader(&tmp);
        let first = r.lab_sessions(None, 2).unwrap();
        assert_eq!(first.rows.len(), 4);
        let second = r.lab_sessions(first.next_before, 2).unwrap();
        assert_eq!(second.rows.iter().map(|s| game_of(&s.key)).collect::<Vec<_>>(), ["old"]);
        assert_eq!(second.next_before, None);
    }

    #[test]
    fn training_on_an_empty_journal() {
        let (tmp, _j) = fresh();
        let v = view(&tmp, Range::All);
        assert!(v.empty);
        assert!(v.cards.is_empty() && v.rows.is_empty() && v.latest.is_empty());
        assert_eq!(v.calendar.len(), 30);
        assert!(v.calendar.iter().all(|d| d.level == 0 && d.active.is_none()));
        assert_eq!((v.week.as_str(), v.month.as_str(), v.all_time.as_str()), ("0m", "0m", "0m"));
        assert_eq!(v, TrainingView::empty(&window()));
        assert_eq!(r_sessions(&tmp), LabSessionsPage { rows: vec![], next_before: None });
    }
    fn r_sessions(tmp: &tempfile::TempDir) -> LabSessionsPage {
        reader(tmp).lab_sessions(None, LAB_PAGE).unwrap()
    }

    #[test]
    fn the_shape_reaches_the_ui_in_camel_case() {
        let v = serde_json::to_value(TrainingView::empty(&window())).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["allTime", "calendar", "cards", "empty", "latest", "month", "rows", "sessionsTotal", "week"]);
        let w: TrainingWindow = serde_json::from_str(r#"{"week":[1,2],"month":[1,2,3]}"#).unwrap();
        assert_eq!((w.week, w.month.len()), ((1, 2), 3));
    }
}
