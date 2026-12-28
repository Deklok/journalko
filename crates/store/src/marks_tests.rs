//! When a set is looked for, which mark it gets, and what becomes of the mark.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use journal_core::ids::SeriesId;
use journal_core::tourney::{BracketSet, Series, Theirs};
use rusqlite::Connection;

use crate::db::Db;
use crate::journal::{Journal, TourneyRow};
use crate::marks::{self, Homeless, Marks, Over, Place, Sets, Step, UNCLOSED_MS};
use crate::testdata::*;
use crate::Result;

const MIN: i64 = 60_000;
/// When the first set of a test starts.
const T: i64 = 400 * DAY;

/// A journal beside its marks.
struct Here {
    now: Cell<i64>,
    db: Rc<Connection>,
    notes: RefCell<BTreeMap<String, String>>,
    seen: RefCell<Sets>,
}

impl Place for Here {
    fn now_ms(&self) -> i64 {
        self.now.get()
    }
    fn db(&self) -> &dyn Db {
        &*self.db
    }
    fn note(&self, key: &str) -> Result<Option<String>> {
        Ok(self.notes.borrow().get(key).cloned())
    }
    fn set_note(&self, key: &str, value: &str) -> Result<()> {
        self.notes.borrow_mut().insert(key.into(), value.into());
        Ok(())
    }
    fn unset_note(&self, key: &str) -> Result<()> {
        self.notes.borrow_mut().remove(key);
        Ok(())
    }
    fn over_since(&self, from: i64) -> Result<Vec<Over>> {
        marks::over_since(&*self.db, "(SELECT puuid AS player, name, 0 AS asked_at FROM names)", from, self.now.get() - UNCLOSED_MS)
    }
    fn put(&self, marks: &[TourneyRow]) -> Result<Vec<Homeless>> {
        marks::put_in(&mut self.journal(), marks, &crate::merges::all(&*self.db)?)
    }
}

impl Here {
    /// Connected at `now`, in a journal with no sets.
    fn new(now: i64) -> Here {
        let db = Rc::new(Connection::open_in_memory().unwrap());
        let mut j = Journal::create_over(Rc::clone(&db) as Rc<dyn Db>).unwrap();
        j.put_name("opp1", "Bo#LAN", journal_core::ids::LogTime(0)).unwrap();
        db.execute_batch(marks::TABLE).unwrap();
        db.execute_batch(crate::merges::TABLE).unwrap();
        let here = Here { now: Cell::new(now), db, notes: RefCell::default(), seen: RefCell::default() };
        Marks(&here).connect("a1b2c3d4", 77).unwrap();
        here
    }

    fn journal(&self) -> Journal {
        Journal::over(Rc::clone(&self.db) as Rc<dyn Db>).unwrap()
    }

    /// A private set against Bo, `w` and `l` for each game, a minute apart.
    fn plays(&self, id: &str, start: i64, won: &str, closed: bool) {
        let games = won.chars().enumerate().map(|(i, c)| rec(&format!("{id}{i}"), id, ["lux", "thresh"], ["vi", "ekko"], c == 'w', 50));
        play_set(&mut self.journal(), id, start, &private(games.collect()), closed);
    }

    /// Something in the journal changed.
    fn changed(&self) {
        let now = marks::seen(&*self.db, self.now.get() - UNCLOSED_MS).unwrap();
        let before = self.seen.replace(now.clone());
        Marks(self).sets_changed(&before, &now, &marks::marked(&*self.db).unwrap()).unwrap();
    }

    /// Looks as long as something is due. `theirs`: what start.gg has. Answers how many pages were asked for.
    fn look(&self, theirs: &[BracketSet]) -> usize {
        let mut asked = 0;
        loop {
            match Marks(self).step().unwrap() {
                Step::Wait(_) => return asked,
                Step::Page { began, player, since_s, page } => {
                    assert_eq!((player, page), (77, 1));
                    asked += 1;
                    let sets = theirs.iter().filter(|b| b.set.reported > since_s).cloned().collect();
                    Marks(self).took_page(began, sets, 1).unwrap();
                }
                Step::Profile { .. } => panic!("it knows whose the profile is"),
                Step::Names { began, .. } => Marks(self).decide(began).unwrap(),
            }
        }
    }

    fn marked(&self) -> Vec<String> {
        let db: &dyn Db = &*self.db;
        db.rows("SELECT series_id || ' ' || bracket_set FROM set_tourney ORDER BY 1", [], |r| r.get(0)).unwrap()
    }

    /// In minutes from now.
    fn next(&self) -> Option<i64> {
        Marks(self).next_look().unwrap().map(|at| (at - self.now.get()) / MIN)
    }
}

/// A bracket set against `rival` reported at `at`.
fn theirs(id: i64, at: i64, (won, lost): (i64, i64), rival: &str) -> BracketSet {
    let opponents: BTreeSet<String> = [rival.to_string()].into();
    BracketSet {
        set: Theirs { id, called: Some(at / 1000 - 900), reported: at / 1000, won, lost, opponents, tourney: 7, round_no: None, phase_group: None, winner: None },
        series: Series { key: "cup".into(), name: "Cup".into() },
        tourney: "Cup #7".into(),
        round: "Winners Round 1".into(),
        url: format!("https://www.start.gg/tournament/cup-7/event/main/set/{id}"),
        event: None,
        event_id: None,
        placement: Some(5),
        entrants: Some(16),
        place_final: Some(true),
        icon: None,
    }
}

#[test]
fn wsg_mark_the_set_that_fits_gets_the_bracket_set() {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "wlw", true);
    here.plays("b", T + DAY, "ww", true);
    assert_eq!(here.look(&[theirs(1, T + 3 * MIN, (2, 1), "bo"), theirs(2, T + DAY + 2 * MIN, (2, 0), "someone")]), 1);
    assert_eq!(here.marked(), ["a 1"], "another opponent's is no set of hers");
    let shown = Marks(&here).shown().unwrap().unwrap();
    assert_eq!((shown.profile.as_str(), shown.sets, shown.tourneys, shown.looking, shown.trouble), ("start.gg/user/a1b2c3d4", 1, 1, false, false));
}

#[test]
fn tour_rule_tournaments_are_counted_by_their_number_and_by_name_without_one() {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "ww", true);
    here.plays("b", T + DAY, "ww", true);
    let other = |b: BracketSet| BracketSet { set: Theirs { tourney: 8, ..b.set.clone() }, ..b };
    here.look(&[theirs(1, T + 3 * MIN, (2, 0), "bo"), other(theirs(2, T + DAY + 3 * MIN, (2, 0), "bo"))]);
    let tourneys = || Marks(&here).shown().unwrap().unwrap().tourneys;
    assert_eq!((here.marked().len(), tourneys()), (2, 2), "TOUR-rule: two tournaments of one name");
    here.db.execute_batch("UPDATE web_tourney SET tourney_id = NULL").unwrap();
    assert_eq!(tourneys(), 1, "TOUR-rule: a mark with no number is not told by its tournament's name");
}

/// A week after a set, which is looked for.
fn a_week_later() -> Here {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "ww", true);
    here
}

#[test]
fn brk_event_kept_a_kept_mark_whose_opponent_was_renamed_takes_the_event() {
    let here = a_week_later();
    here.look(&[theirs(1, T + 3 * MIN, (2, 0), "bo")]);
    assert_eq!(here.marked(), ["a 1"]);
    let renamed = BracketSet { event: Some("Redemption Bracket".into()), event_id: Some(3), ..theirs(1, T + 3 * MIN, (2, 0), "someone") };
    here.notes.borrow_mut().remove("startgg_rule");
    here.look(&[renamed]);
    assert_eq!(here.marked(), ["a 1"], "the renamed opponent's mark is kept");
    let db: &dyn Db = &*here.db;
    let event: (Option<String>, Option<i64>) = db.query_row("SELECT event, event_id FROM set_tourney", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(event, (Some("Redemption Bracket".into()), Some(3)), "BRK-event-kept: the kept mark did not take the event");
}

#[test]
fn sgg_relook_a_journal_from_before_a_rule_change_looks_at_everything_once() {
    let here = a_week_later();
    here.look(&[]);
    assert_eq!(here.next(), None, "SGG-relook: the whole history is looked at again on every start, though already noted");
    here.notes.borrow_mut().remove("startgg_rule");
    assert_eq!(here.next(), Some(0), "SGG-relook: a journal from before the change does not look at its whole history");
    assert_eq!(here.look(&[theirs(1, T + 3 * MIN, (2, 0), "bo")]), 1);
    assert_eq!(here.marked(), ["a 1"]);
    assert_eq!(here.next(), None, "SGG-relook: the whole history is looked at again on every start");
}

#[test]
fn tour_rule_sgg_rule4_a_journal_noted_with_an_older_rule_looks_at_its_whole_history_once() {
    let here = a_week_later();
    here.look(&[]);
    for older in ["3", "4"] {
        here.notes.borrow_mut().insert("startgg_rule".into(), older.into());
        assert_eq!(here.next(), Some(0), "TOUR-rule: a journal noted {older} does not look at its whole history");
        here.look(&[]);
        assert_eq!(here.next(), None, "TOUR-rule: the whole history is looked at again");
    }
}

/// `b`, of event 3, in which the player stands or finished `placement`th.
fn placed(b: BracketSet, placement: i64, place_final: bool) -> BracketSet {
    BracketSet { event: Some("2XKO".into()), event_id: Some(3), placement: Some(placement), place_final: Some(place_final), ..b }
}

/// A mark's number, placement, whether that is final, and the picture.
type Placement = (i64, Option<i64>, Option<bool>, Option<String>);

/// Every mark kept, taken off or not.
fn placements(here: &Here) -> Vec<Placement> {
    let db: &dyn Db = &*here.db;
    let sql = "SELECT bracket_set, placement, place_final, icon FROM web_tourney ORDER BY 1";
    db.rows(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap()
}

#[test]
fn tour_stamp_what_a_look_says_of_an_event_goes_on_every_mark_of_it() {
    let here = Here::new(T + 2 * DAY);
    for (i, id) in (0..).zip(["a", "b", "c", "d"]) {
        here.plays(id, T + i * 8 * 60 * MIN, "ww", true);
    }
    let picture = Some("https://images.start.gg/images/tournament/7/a.png".to_string());
    let set = |id: i64| BracketSet { icon: picture.clone(), ..placed(theirs(id, T + (id - 1) * 8 * 60 * MIN + 3 * MIN, (2, 0), "bo"), 9, false) };
    here.look(&[set(1), set(2), set(3), set(4)]);
    Marks(&here).remove(2).unwrap();
    assert_eq!(placements(&here), [1, 2, 3, 4].map(|id| (id, Some(9), Some(false), picture.clone())));

    let last = T + 3 * 8 * 60 * MIN;
    let now = [BracketSet { icon: None, ..placed(set(4), 5, true) }];
    Marks(&here).look_now(last).unwrap();
    assert_eq!(here.look(&now), 1);
    let fifth = |id| (id, Some(5), Some(true), picture.clone());
    let after = [fifth(1), (2, None, None, None), fifth(3), fifth(4)];
    assert_eq!(placements(&here), after, "TOUR-stamp: not every mark of the event has the new placement and the picture it had");
    let db: &dyn Db = &*here.db;
    let journal: Vec<Option<i64>> = db.rows("SELECT placement FROM set_tourney", [], |r| r.get(0)).unwrap();
    assert_eq!(journal, [Some(5); 3], "TOUR-stamp: the journal was not told");

    let writes = || -> i64 { db.query_row("SELECT total_changes()", [], |r| r.get(0)).unwrap() };
    let before = writes();
    here.now.set(here.now.get() + MIN);
    Marks(&here).look_now(last).unwrap();
    assert_eq!((here.look(&now), writes() - before), (1, 0), "TOUR-stamp: the same answer was written again");
}

#[test]
fn tour_stamp_a_renamed_event_is_renamed_on_every_mark_of_it() {
    let here = Here::new(T + 2 * DAY);
    let last = T + 8 * 60 * MIN;
    here.plays("a", T, "ww", true);
    here.plays("b", last, "ww", true);
    let (a, b) = (placed(theirs(1, T + 3 * MIN, (2, 0), "bo"), 9, false), placed(theirs(2, last + 3 * MIN, (2, 0), "bo"), 9, false));
    here.look(&[a, b.clone()]);
    Marks(&here).look_now(last).unwrap();
    here.look(&[BracketSet { event: Some("2XKO Redemption".into()), ..b }]);
    let db: &dyn Db = &*here.db;
    let events: Vec<Option<String>> = db.rows("SELECT event FROM web_tourney", [], |r| r.get(0)).unwrap();
    assert_eq!(events, [Some("2XKO Redemption".into()), Some("2XKO Redemption".into())], "TOUR-stamp: half of a bracket is left under its old name");
}

#[test]
fn tour_stamp_a_mark_from_before_events_takes_the_event_and_its_placement() {
    let here = Here::new(T + 2 * DAY);
    here.plays("a", T, "ww", true);
    here.plays("b", T + 70 * MIN, "ww", true);
    let bare = |id: i64, at: i64| BracketSet { placement: None, entrants: None, place_final: None, ..theirs(id, at, (2, 0), "bo") };
    let (a, b) = (bare(1, T + 15 * MIN), bare(2, T + 73 * MIN));
    here.look(&[a.clone(), b.clone()]);
    assert_eq!(placements(&here), [(1, None, None, None), (2, None, None, None)]);
    // It asks from an hour before the set it is for: the other one's report is in it.
    Marks(&here).look_now(T + 70 * MIN).unwrap();
    here.look(&[placed(a, 2, true), placed(b, 2, true)]);
    assert_eq!(placements(&here), [(1, Some(2), Some(true), None), (2, Some(2), Some(true), None)], "TOUR-stamp: an older mark did not take its event");
}

#[test]
fn sgg_soon_late_right_set_an_early_mark_stays_when_a_second_set_in_time_comes() {
    let here = Here::new(T + 41 * MIN);
    here.plays("a", T, "ww", true);
    here.plays("b", T + 30 * MIN, "wlw", true);
    let night = [theirs(1, T + 3 * MIN, (2, 0), "bo"), theirs(2, T + 36 * MIN, (2, 1), "someone")];
    here.look(&night);
    assert_eq!(here.marked(), ["a 1", "b 2"], "SGG-soon-late-right-set: no early mark at the first look");
    here.now.set(T + 50 * MIN);
    here.plays("c", T + 20 * MIN, "ww", true);
    here.notes.borrow_mut().remove("startgg_rule");
    here.look(&night);
    assert_eq!(here.marked(), ["a 1", "b 2"], "SGG-soon-late-right-set: the early mark did not stay");
}

/// Reads pages until it has to wait: which ones, and for how many minutes it then waits.
fn read_on(here: &Here, pages: i64) -> (Vec<i64>, Option<i64>) {
    let mut read = Vec::new();
    loop {
        match Marks(here).step().unwrap() {
            Step::Page { began, page, .. } => {
                read.push(page);
                Marks(here).took_page(began, Vec::new(), pages).unwrap();
            }
            Step::Names { began, .. } => Marks(here).decide(began).unwrap(),
            Step::Wait(at) => return (read, at.map(|at| (at - here.now.get()) / MIN)),
            Step::Profile { .. } => panic!("it knows whose the profile is"),
        }
    }
}

#[test]
fn sgg_rest_twenty_pages_are_read_before_a_minutes_rest() {
    for pages in [19, 20] {
        assert_eq!(read_on(&a_week_later(), pages), ((1..=pages).collect(), None));
    }
    let here = a_week_later();
    assert_eq!(read_on(&here, 41), ((1..=20).collect(), Some(1)));
    here.now.set(T + 7 * DAY + MIN);
    assert_eq!(read_on(&here, 41), ((21..=40).collect(), Some(1)));
    here.now.set(T + 7 * DAY + 2 * MIN);
    assert_eq!(read_on(&here, 41), (vec![41], None));
}

#[test]
fn sgg_busy_a_look_told_to_wait_goes_on_from_its_page() {
    let here = a_week_later();
    for page in 1..=6 {
        let Step::Page { began, page: asked, .. } = Marks(&here).step().unwrap() else { panic!("it asks") };
        assert_eq!(asked, page);
        Marks(&here).took_page(began, Vec::new(), 9).unwrap();
    }
    assert!(Marks(&here).put_off(3 * MIN, false).unwrap());
    assert_eq!(read_on(&here, 9), (vec![], Some(3)));
    here.now.set(T + 7 * DAY + 3 * MIN);
    assert_eq!(read_on(&here, 9), (vec![7, 8, 9], None));
}

#[test]
fn wsg_mark_an_answer_for_a_look_that_is_over_is_thrown_away() {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "ww", true);
    let Step::Page { began, .. } = Marks(&here).step().unwrap() else { panic!("it asks") };
    Marks(&here).leave().unwrap();
    Marks(&here).took_page(began, vec![theirs(1, T + 2 * MIN, (2, 0), "bo")], 1).unwrap();
    Marks(&here).decide(began).unwrap();
    assert_eq!((here.marked().len(), Marks(&here).step().unwrap(), here.notes.borrow().len()), (0, Step::Wait(None), 0));
    here.now.set(here.now.get() + 1);
    Marks(&here).connect("ffff", 88).unwrap();
    assert!(matches!(Marks(&here).step().unwrap(), Step::Page { player: 88, .. }));
    Marks(&here).took_page(began, vec![theirs(1, T + 2 * MIN, (2, 0), "bo")], 1).unwrap();
    assert!(matches!(Marks(&here).step().unwrap(), Step::Page { player: 88, page: 1, .. }), "the other profile's page is still to come");
}

#[test]
fn wsg_down_a_player_that_comes_for_another_profile_is_thrown_away() {
    let here = Here::new(T);
    Marks(&here).connect_later("aaaa").unwrap();
    assert_eq!(Marks(&here).step().unwrap(), Step::Profile { code: "aaaa".into() });
    Marks(&here).connect_later("bbbb").unwrap();
    Marks(&here).took_profile("aaaa", Some(5)).unwrap();
    assert_eq!(Marks(&here).step().unwrap(), Step::Profile { code: "bbbb".into() });
    Marks(&here).leave().unwrap();
    Marks(&here).took_profile("bbbb", None).unwrap();
    assert_eq!(Marks(&here).shown().unwrap(), None);
}

#[test]
fn wsg_when_a_score_that_comes_after_both_looks_is_looked_for_at_once() {
    let here = Here::new(T + 30 * MIN);
    here.look(&[]);
    // Closed, with no summaries yet: no mode and no score.
    log_set(&mut here.journal(), "a", &["a0", "a1", "a2"], T, true);
    here.changed();
    assert_eq!(here.next(), None, "it may be any kind of set");
    here.now.set(T + 3 * DAY);
    here.journal().set_score(&SeriesId("a".into()), 0, 0, Some("private")).unwrap();
    here.changed();
    assert_eq!(here.next(), Some(0), "its mode came");
    let report = [theirs(1, T + 3 * MIN, (2, 1), "bo")];
    here.look(&report);
    assert_eq!(here.marked(), [""; 0], "nobody won in it");
    here.plays("a", T, "wlw", true);
    here.changed();
    assert_eq!(here.next(), Some(0), "its score came");
    assert_eq!((here.look(&report), here.marked()), (1, vec!["a 1".to_string()]));
    here.changed();
    assert_eq!(here.next(), None, "nothing changed since");
}

#[test]
fn wsg_when_a_score_that_comes_right_after_the_set_waits_for_the_report() {
    let here = Here::new(T + 3 * MIN);
    here.look(&[]);
    log_set(&mut here.journal(), "a", &["a0", "a1"], T, true);
    here.changed();
    here.plays("a", T, "ww", true);
    here.changed();
    assert_eq!(here.next(), Some(5));
}

#[test]
fn wsg_when_a_set_is_looked_for_five_minutes_and_a_day_after_it_closed() {
    let here = Here::new(T + 60 * MIN);
    here.look(&[]);
    here.plays("a", T, "ww", true);
    here.changed();
    assert_eq!(here.next(), Some(5));
    here.now.set(here.now.get() + 5 * MIN);
    assert_eq!((here.look(&[]), here.next()), (1, Some(24 * 60)));
    here.now.set(here.now.get() + 2 * DAY);
    assert_eq!((here.look(&[]), here.next()), (1, None), "due while nobody was there");
}

#[test]
fn wsg_when_a_set_the_game_never_closed_is_over_after_fifteen_minutes() {
    let here = Here::new(T + 5 * MIN);
    here.look(&[]);
    here.plays("a", T, "ww", false);
    here.changed();
    assert_eq!(here.next(), None, "it may go on");
    // The last game began a minute after the first.
    here.now.set(T + 16 * MIN - 1);
    here.changed();
    assert_eq!(here.next(), None);
    here.now.set(T + 16 * MIN);
    here.changed();
    assert_eq!(here.next(), Some(5));
    here.now.set(T + 31 * MIN);
    here.look(&[theirs(1, T + 3 * MIN, (2, 0), "bo")]);
    assert_eq!(here.marked(), ["a 1"]);
}

/// A set that closed at `T + 2 * MIN`, a minute and a bit after its last game, looked for once with no report.
fn closed_and_looked_for() -> Here {
    let here = Here::new(T + 2 * MIN);
    here.look(&[]);
    here.plays("a", T, "ww", true);
    here.changed();
    here.now.set(T + 7 * MIN);
    assert_eq!(here.look(&[]), 1);
    here
}

#[test]
fn wsg_retry_a_set_with_no_mark_is_looked_for_again_five_minutes_later() {
    let here = closed_and_looked_for();
    assert_eq!(here.next(), Some(5), "the report may not be in yet");
    here.now.set(T + 12 * MIN);
    assert_eq!((here.look(&[]), here.next()), (1, Some(5)));
}

#[test]
fn wsg_retry_cap_no_look_again_once_fifteen_minutes_have_passed_since_the_set() {
    let here = closed_and_looked_for();
    here.now.set(T + 12 * MIN);
    here.look(&[]);
    here.now.set(T + 17 * MIN);
    assert_eq!((here.look(&[]), here.next()), (1, Some(24 * 60 - 10)), "only the look a day later");
}

#[test]
fn wsg_retry_found_a_set_that_got_its_mark_is_not_looked_for_again() {
    let here = Here::new(T + 2 * MIN);
    here.look(&[]);
    here.plays("a", T, "ww", true);
    here.changed();
    here.now.set(T + 7 * MIN);
    assert_eq!(here.look(&[theirs(1, T + 3 * MIN, (2, 0), "bo")]), 1);
    assert_eq!((here.marked(), here.next()), (vec!["a 1".to_string()], Some(24 * 60)));
}

/// The set "a" that just ended and is looked for, and when that was.
fn just_ended() -> (Here, i64) {
    let ended = T + 2 * MIN;
    let here = Here::new(ended);
    here.look(&[]);
    here.plays("a", T, "ww", true);
    here.changed();
    (here, ended)
}

/// The minutes after `since` at which it looks, until no look is due; `says`: what start.gg answers that long after.
fn looks_at(here: &Here, since: i64, says: impl Fn(i64) -> BracketSet) -> Vec<i64> {
    let mut at = Vec::new();
    while let Some(next) = Marks(here).next_look().unwrap() {
        here.now.set(next);
        at.push((next - since) / MIN);
        here.look(&[says((next - since) / MIN)]);
        assert!(at.len() < 50, "TOUR-again: it never stops: {at:?}");
    }
    at
}

const A_DAY: i64 = 24 * 60;

#[test]
fn tour_again_a_placement_that_is_not_final_is_asked_for_every_hour_then_every_day_for_fourteen_days() {
    let (here, ended) = just_ended();
    let set = |final_from: i64| move |min: i64| placed(theirs(1, T + 3 * MIN, (2, 0), "bo"), 9, min >= final_from);
    let daily: Vec<i64> = (1..=14).map(|day| day * A_DAY + 5).collect();
    let hourly = [5, 65, 125, 185, 245, 305, 365];
    assert_eq!(looks_at(&here, ended, set(i64::MAX)), [&hourly[..], &daily].concat(), "TOUR-again: never final");
    let (here, ended) = just_ended();
    assert_eq!(looks_at(&here, ended, set(125)), [5, 65, 125, A_DAY + 5], "TOUR-again: final after two hours");
}

#[test]
fn tour_again_an_event_with_no_placement_is_asked_for_too_and_a_finished_one_is_not() {
    let bare = BracketSet { placement: None, ..theirs(1, T + 3 * MIN, (2, 0), "bo") };
    let (here, ended) = just_ended();
    assert_eq!(looks_at(&here, ended, |_| bare.clone())[..3], [5, 65, 125], "TOUR-again: no placement yet");
    let (here, ended) = just_ended();
    assert_eq!(looks_at(&here, ended, |_| theirs(1, T + 3 * MIN, (2, 0), "bo")), [5, A_DAY + 5], "TOUR-again: a finished one");
}

#[test]
fn tour_again_the_look_a_day_later_is_not_left_out_for_one_that_waits_already() {
    let here = Here::new(T + 2 * DAY);
    here.plays("a", T, "ww", true);
    let a = placed(theirs(1, T + 3 * MIN, (2, 0), "bo"), 9, false);
    here.look(std::slice::from_ref(&a));
    assert_eq!(here.next(), Some(A_DAY), "TOUR-again: two days later it is asked for every day");
    // Another set, in the journal and at start.gg, that no look of its own was asked for.
    here.plays("b", T + 2 * DAY - 60 * MIN, "ww", true);
    Marks(&here).look_now(0).unwrap();
    here.look(&[a, placed(theirs(2, T + 2 * DAY - 57 * MIN, (2, 0), "bo"), 9, false)]);
    let looks: serde_json::Value = serde_json::from_str(&here.notes.borrow()["startgg_looks"]).unwrap();
    let due: Vec<i64> = looks.as_array().unwrap().iter().map(|look| (look["at"].as_i64().unwrap() - here.now.get()) / MIN).collect();
    assert!(due.contains(&(A_DAY + 5)), "TOUR-again: no look for the new set a day later: {due:?}");
    assert!(due.contains(&60), "TOUR-again: the event is not asked for in an hour: {due:?}");
}

#[test]
fn wsg_remove_a_bracket_set_with_no_mark_yet_never_gets_one() {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "ww", true);
    Marks(&here).remove(1).unwrap();
    let report = [theirs(1, T + 2 * MIN, (2, 0), "bo")];
    assert_eq!((here.look(&report), here.marked().len()), (1, 0));
    Marks(&here).undo(1).unwrap();
    assert_eq!((here.look(&report), here.marked()), (1, vec!["a 1".to_string()]));
    Marks(&here).leave().unwrap();
    Marks(&here).remove(1).unwrap();
    let kept: i64 = (&*here.db as &dyn Db).query_row("SELECT count(*) FROM web_tourney", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, 0, "nothing of start.gg stays without a profile");
}

#[test]
fn wsg_again_a_mark_whose_games_are_no_longer_one_set_is_looked_for_again() {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "ww", true);
    here.look(&[theirs(1, T + 2 * MIN, (2, 0), "bo")]);
    here.changed();
    assert_eq!(here.marked(), ["a 1"]);
    // One more game of that set.
    here.plays("a", T, "wwl", true);
    here.changed();
    assert_eq!((here.marked().len(), here.next()), (0, Some(0)));
    here.look(&[theirs(2, T + 4 * MIN, (2, 1), "bo")]);
    assert_eq!(here.marked(), ["a 2"]);
}

// --- one bracket set over two lobbies ---------------------------------------------------------------------------------

/// Two lobbies against Bo, 2-1 then 1-1, that start.gg reports as one 3-2, after a look.
fn two_lobbies() -> Here {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "wlw", true);
    here.plays("b", T + 4 * MIN, "wl", true);
    here.look(&[theirs(1, T + 8 * MIN, (3, 2), "bo")]);
    here
}

/// Every set's id and games, and every choice kept: by whom, what, and its groups.
fn sets_and_choices(here: &Here) -> (Vec<String>, Vec<String>) {
    let db: &dyn Db = &*here.db;
    let sets = db.rows("SELECT series_id || ':' || (SELECT count(*) FROM games g WHERE g.series_id = s.series_id) FROM sets s ORDER BY started_at", [], |r| r.get(0)).unwrap();
    let choices = crate::merges::all(db).unwrap().iter().map(|c| format!("{:?} {:?} {:?}", c.by, c.kind, c.groups)).collect();
    (sets, choices)
}

#[test]
fn mrg_before_mark_a_look_merges_the_lobbies_one_bracket_set_covers_and_marks_the_set() {
    let here = two_lobbies();
    assert_eq!(here.marked(), ["a 1"], "MRG-before-mark: the bracket set over both lobbies is not on the merged set");
    let merge = r#"Startgg Merge [["a0", "a1", "a2"], ["b0", "b1"]]"#;
    assert_eq!(sets_and_choices(&here), (vec!["a:5".to_string()], vec![merge.to_string()]), "MRG-before-mark: not one set by start.gg's merge");
    here.notes.borrow_mut().remove("startgg_rule");
    here.look(&[theirs(1, T + 8 * MIN, (3, 2), "bo")]);
    assert_eq!((here.marked(), sets_and_choices(&here).1.len()), (vec!["a 1".to_string()], 1), "a look again changes nothing");
}

#[test]
fn mrg_split_sticks_a_split_start_gg_merge_is_not_made_again() {
    let here = two_lobbies();
    let db: &dyn Db = &*here.db;
    let groups = vec![vec!["a0".into(), "a1".into(), "a2".into()], vec!["b0".into(), "b1".into()]];
    let at = crate::merges::press_at(db, here.now.get()).unwrap();
    let split = crate::merges::Choice { at, kind: crate::merges::Kind::Split, by: crate::merges::By::Hand, groups };
    crate::merges::add(db, &split, false).unwrap();
    Marks(&here).put_back().unwrap();
    here.notes.borrow_mut().remove("startgg_rule");
    here.look(&[theirs(1, T + 8 * MIN, (3, 2), "bo")]);
    let (sets, choices) = sets_and_choices(&here);
    assert_eq!((here.marked(), sets, choices.len()), (vec![], vec!["a:3".to_string(), "b:2".to_string()], 2), "MRG-split-sticks: the split lobbies are merged or marked again");
}

#[test]
fn mrg_before_mark_a_set_merged_by_hand_is_not_merged_again_by_start_gg() {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "w", true);
    here.plays("b", T + 3 * MIN, "wl", true);
    here.plays("c", T + 7 * MIN, "w", true);
    let db: &dyn Db = &*here.db;
    let groups = vec![vec!["a0".into()], vec!["b0".into(), "b1".into()]];
    crate::merges::add(db, &crate::merges::Choice { at: 1, kind: crate::merges::Kind::Merge, by: crate::merges::By::Hand, groups }, false).unwrap();
    Marks(&here).put_back().unwrap();
    // One bracket set over all three lobbies: the merged 2-1 and the 1-0 after it add up.
    here.look(&[theirs(1, T + 10 * MIN, (3, 1), "bo")]);
    let (sets, choices) = sets_and_choices(&here);
    assert_eq!((here.marked(), sets, choices.len()), (vec![], vec!["a:3".to_string(), "c:1".to_string()], 1), "MRG-before-mark: start.gg undid the merge by hand");
}

#[test]
fn mrg_before_mark_two_accounts_lobbies_are_never_merged_by_start_gg() {
    let here = Here::new(T + 7 * DAY);
    here.plays("a", T, "wlw", true);
    here.plays("b", T + 4 * MIN, "wl", true);
    let db: &dyn Db = &*here.db;
    db.execute("UPDATE sets SET account = 'smurf' WHERE series_id = 'b'", []).unwrap();
    here.look(&[theirs(1, T + 8 * MIN, (3, 2), "bo")]);
    assert_eq!(sets_and_choices(&here).1, Vec::<String>::new(), "MRG-before-mark: start.gg merged two accounts' sets");
}
