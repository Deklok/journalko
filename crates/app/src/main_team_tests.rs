//! What the PC and the site tell each other of the main team, and what each keeps.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use journal_sources::feedback::SendError;
use journal_sources::server::Reply;
use journal_store::paths::DataDir;
use journal_store::views::{GroupedGame, GroupedSet};

use super::*;
use crate::link::{info, link, turn, unlink, LinkState, Sending};

const NOW: i64 = 1_800_000_000_000;
const ANAS: &str = "main_team:ana";
const LUX: &str = "lux+thresh";
const AHRI: &str = "ahri+vi";

/// The site, where ana's games are the link's, and the main team it holds.
#[derive(Default)]
struct Site {
    team: RefCell<Option<String>>,
    offline: Cell<bool>,
    /// What it answers about the main team, if not 200.
    status: Cell<u16>,
    /// What it was told of the main team; `None` when only asked.
    told: RefCell<Vec<Option<String>>>,
    /// Sets and training that arrived.
    others: Cell<usize>,
    /// Runs once, while the next call about the main team waits for its answer.
    meanwhile: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl Server for &Site {
    fn ask(&self, path: &str, _: Option<&str>, body: &Value) -> Result<Reply, SendError> {
        if self.offline.get() {
            return Err(SendError::NoConnection);
        }
        let mut status = 200;
        let body = match path {
            "link" => json!({ "key": "k", "riotId": "Ana#LAN" }),
            "lab" => json!({ "sure": true }),
            "choices" => json!({ "choices": [] }),
            "main-team" => {
                let told = body.get("team").map(|team| team.as_str().unwrap().to_string());
                if self.status.get() == 0 && told.is_some() {
                    self.team.replace(told.clone());
                }
                self.told.borrow_mut().push(told);
                let holds = json!({ "team": *self.team.borrow() });
                if let Some(meanwhile) = self.meanwhile.take() {
                    meanwhile();
                }
                status = if self.status.get() == 0 { 200 } else { self.status.get() };
                holds
            }
            _ => {
                self.others.set(self.others.get() + body["sets"].as_array().map_or(0, Vec::len));
                json!({ "whose": if body["sets"][0]["id"] == "bo" { "not-yours" } else { "yours" }, "riotId": "Ana#LAN" })
            }
        };
        Ok(Reply { status, body })
    }
}

impl Site {
    /// What it was told since this was last asked: the teams, and `?` where it was only asked.
    fn told(&self) -> Vec<String> {
        self.told.take().into_iter().map(|told| told.unwrap_or_else(|| "?".into())).collect()
    }

    fn has(&self) -> Option<String> {
        self.team.borrow().clone()
    }
}

struct Pc<'a> {
    state: StateDb,
    sending: Sending<&'a Site>,
    sets: Vec<GroupedSet>,
    /// The teams each account has played or trained.
    played: HashMap<&'static str, Vec<&'static str>>,
    /// Last: an open file in it would keep Windows from deleting it.
    dir: tempfile::TempDir,
}

fn set_of(id: &str, account: &str, ago_min: i64, over: bool) -> GroupedSet {
    let (start, end) = (NOW - ago_min * MINUTE_MS, over.then_some(NOW - (ago_min - 1) * MINUTE_MS));
    let games = vec![GroupedGame { id: format!("{id}-1"), started_at: start, ended_at: end }];
    GroupedSet { id: id.into(), account: account.into(), sure: true, with_another: false, closed_at: end, end: Some("after_game".into()), games }
}

/// Linked to ana's account, with the team picked on each side.
fn linked<'a>(site: &'a Site, here: Option<&str>, there: Option<&str>) -> Pc<'a> {
    let dir = tempfile::tempdir().unwrap();
    let mut state = StateDb::open(&dir.path().join("state.db")).unwrap();
    if let Some(team) = here {
        state.set_setting(ANAS, team).unwrap();
    }
    site.team.replace(there.map(str::to_string));
    link(&mut state, &site, "ABCD2345", "the secret", "PC").unwrap();
    Pc { dir, state, sending: Sending::new(site), sets: vec![set_of("a", "ana", 60, true)], played: HashMap::new() }
}

impl Pc<'_> {
    fn look(&mut self, now: i64) -> Option<i64> {
        self.look_as(now, false)
    }

    /// The window was opened.
    fn looks(&mut self, now: i64) -> Option<i64> {
        self.look_as(now, true)
    }

    fn look_as(&mut self, now: i64, still_linked: bool) -> Option<i64> {
        let played = |account: &str, team: &str| Ok(Some(self.played.get(account).is_some_and(|teams| teams.contains(&team))));
        self.sending.look(&mut self.state, &self.sets, &|_| Ok(Some(Vec::new())), &played, now, still_linked)
    }

    fn pick(&self, key: &str, team: &str) {
        self.state.set_setting(key, team).unwrap();
    }

    fn has(&self) -> Option<String> {
        self.state.setting(ANAS).unwrap()
    }

    /// Whether the window is to be told, since this was last asked.
    fn taken(&mut self) -> bool {
        std::mem::take(&mut self.sending.main_team.taken)
    }
}

fn is(team: &str) -> Option<String> {
    Some(team.to_string())
}

#[test]
fn one_first_both_have_one_team_after_it_and_the_pcs_stays_when_they_differ() {
    for (here, there, then, told) in [
        (Some(LUX), Some(AHRI), is(LUX), LUX),
        (Some(LUX), None, is(LUX), LUX),
        (Some(LUX), Some(LUX), is(LUX), LUX),
        (None, Some(AHRI), is(AHRI), "?"),
        (None, None, None, "?"),
    ] {
        let site = Site::default();
        let mut pc = linked(&site, here, there);
        assert_eq!(pc.look(NOW), None);
        assert_eq!((pc.has(), site.has(), site.told()), (then.clone(), then, vec![told.to_string()]), "{here:?} and {there:?}");
        assert_eq!(pc.taken(), here.is_none() && there.is_some(), "{here:?} and {there:?}");
        pc.look(NOW);
        assert_eq!(site.told().len(), 0, "{here:?} and {there:?}");
    }
}

#[test]
fn one_tell_a_pick_goes_out_once_after_the_game_and_once_there_is_internet() {
    let site = Site::default();
    let mut pc = linked(&site, Some(AHRI), None);
    pc.look(NOW);
    site.told();
    pc.sets.insert(0, set_of("b", "ana", 1, false));
    pc.pick(ANAS, LUX);
    let over = NOW + 14 * MINUTE_MS;
    assert_eq!((pc.look(NOW), site.told().len()), (Some(over), 0), "a game is being played");
    pc.sets[0] = set_of("b", "ana", 1, true);
    pc.look(NOW);
    assert_eq!((site.told(), site.has()), (vec![LUX.to_string()], is(LUX)));

    site.offline.set(true);
    pc.pick(ANAS, AHRI);
    assert_eq!(pc.look(NOW), Some(NOW + TRY_AGAIN_MS));
    site.offline.set(false);
    assert_eq!((pc.look(NOW + MINUTE_MS), site.told().len()), (Some(NOW + TRY_AGAIN_MS), 0), "not at every change");
    pc.look(NOW + TRY_AGAIN_MS);
    assert_eq!((site.told(), site.has()), (vec![AHRI.to_string()], is(AHRI)));
    pc.look(NOW + 2 * TRY_AGAIN_MS);
    assert_eq!((site.told().len(), pc.taken()), (0, false));
}

#[test]
fn one_tell_after_a_failure_a_new_pick_and_the_window_do_not_wait() {
    let site = Site::default();
    let mut pc = linked(&site, Some(AHRI), None);
    site.offline.set(true);
    // Not the first thing that failed: the sets did.
    pc.look(NOW);
    site.offline.set(false);
    site.status.set(404);
    pc.look(NOW);
    assert_eq!((site.told().len(), site.others.take()), (1, 1), "the set went out");
    pc.pick(ANAS, LUX);
    assert_eq!((pc.look(NOW + 1), site.told()), (Some(NOW + 1 + TRY_AGAIN_MS), vec![LUX.to_string()]));
    pc.sets.push(set_of("c", "ana", 30, true));
    assert_eq!((pc.look(NOW + 2), site.told().len(), site.others.take()), (Some(NOW + 1 + TRY_AGAIN_MS), 0, 1), "sets go on going out");
    site.status.set(0);
    assert_eq!((pc.looks(NOW + 3), site.told(), site.has()), (None, vec![LUX.to_string()], is(LUX)));
}

#[test]
fn one_tell_a_key_the_site_refuses_is_noted_as_for_sets() {
    let site = Site::default();
    let mut pc = linked(&site, Some(LUX), None);
    site.status.set(401);
    assert_eq!(pc.look(NOW), None);
    assert_eq!(info(Some(&pc.state), true).state, LinkState::Refused);
    pc.look(NOW);
    assert_eq!((site.told().len(), pc.has()), (1, is(LUX)));
}

#[test]
fn one_take_a_pick_on_the_web_is_here_once_the_window_is_back_or_a_set_went_out() {
    let site = Site::default();
    let mut pc = linked(&site, Some(LUX), None);
    pc.look(NOW);
    site.told();
    site.team.replace(is(AHRI));
    pc.look(NOW);
    assert_eq!((site.told().len(), pc.has()), (0, is(LUX)), "nothing asks by itself");
    pc.looks(NOW);
    assert_eq!((site.told(), pc.has(), pc.taken()), (vec!["?".to_string()], is(AHRI), true));
    pc.looks(NOW);
    assert_eq!((site.told(), pc.taken()), (vec!["?".to_string()], false), "the same team");

    // The window is back while the journal is being made: asked once there is one.
    turn(&mut pc.sending, &DataDir::at(pc.dir.path()), NOW, true).unwrap();
    pc.look(NOW);
    assert_eq!(site.told(), vec!["?".to_string()]);

    site.team.replace(is(LUX));
    pc.sets.insert(0, set_of("b", "ana", 1, false));
    pc.looks(NOW);
    assert_eq!((site.told().len(), pc.has()), (0, is(AHRI)), "a game is being played");
    pc.sets[0] = set_of("b", "ana", 1, true);
    pc.look(NOW);
    assert_eq!((site.told(), pc.has(), pc.taken()), (vec!["?".to_string()], is(LUX), true));

    site.team.replace(is(AHRI));
    pc.sending = Sending::new(&site);
    pc.look(NOW);
    assert_eq!((site.told(), pc.has()), (vec!["?".to_string()], is(AHRI)), "the app started");
}

#[test]
fn one_race_a_pick_made_while_the_site_answers_stays_and_goes_out_next() {
    for here in [Some(LUX), None] {
        let site = Site::default();
        let mut pc = linked(&site, here, Some(AHRI));
        let other = StateDb::open(&pc.dir.path().join("state.db")).unwrap();
        site.meanwhile.replace(Some(Box::new(move || other.set_setting(ANAS, "jinx+vi").unwrap())));
        assert_eq!(pc.look(NOW), None);
        let first = here.unwrap_or("?").to_string();
        assert_eq!((pc.has(), site.has(), site.told(), pc.taken()), (is("jinx+vi"), is("jinx+vi"), vec![first, "jinx+vi".into()], false));
    }
}

#[test]
fn one_race_an_answer_that_comes_after_the_unlink_changes_nothing() {
    let site = Site::default();
    let mut pc = linked(&site, None, Some(AHRI));
    let mut other = StateDb::open(&pc.dir.path().join("state.db")).unwrap();
    site.meanwhile.replace(Some(Box::new(move || unlink(&mut other, None::<&&Site>).unwrap())));
    assert_eq!(pc.look(NOW), None);
    assert_eq!((pc.has(), pc.state.setting(AGREED).unwrap(), pc.taken()), (None, None, false));
}

#[test]
fn one_nogames_the_sites_team_is_kept_here_without_games() {
    let site = Site::default();
    let mut pc = linked(&site, None, Some("sett+yasuo"));
    pc.look(NOW);
    assert_eq!((pc.has(), stored(&pc.state, "ana").unwrap()), (is("sett+yasuo"), is("sett+yasuo")));
    pc.look(NOW);
    assert_eq!(site.told(), ["?"], "and not told back");
}

#[test]
fn one_nogames_a_team_the_site_does_not_take_is_not_told_again() {
    let site = Site::default();
    let mut pc = linked(&site, Some("not a team"), Some(AHRI));
    site.status.set(400);
    assert_eq!((pc.look(NOW), site.told().len()), (None, 1));
    assert_eq!((pc.look(NOW + TRY_AGAIN_MS), site.told().len(), pc.has()), (None, 0, is("not a team")));
    site.status.set(0);
    pc.pick(ANAS, LUX);
    pc.look(NOW + TRY_AGAIN_MS);
    assert_eq!((site.told(), site.has()), (vec![LUX.to_string()], is(LUX)));
}

#[test]
fn one_account_only_the_linked_accounts_team_goes_out_or_changes() {
    let site = Site::default();
    let mut pc = linked(&site, Some(LUX), None);
    pc.sets.insert(0, set_of("bo", "bo", 50, true));
    pc.pick("main_team:bo", "jinx+vi");
    pc.look(NOW);
    assert_eq!(site.told(), [LUX]);
    pc.pick("main_team:bo", "sett+yasuo");
    pc.look(NOW);
    assert_eq!(site.told().len(), 0);
    site.team.replace(is(AHRI));
    pc.looks(NOW);
    let teams = ["main_team:ana", "main_team:bo", "main_team"].map(|key| pc.state.setting(key).unwrap());
    assert_eq!(teams, [is(AHRI), is("sett+yasuo"), None]);
}

#[test]
fn one_account_a_pick_from_before_accounts_goes_out_only_once_the_account_has_the_team() {
    let site = Site::default();
    let mut pc = linked(&site, None, None);
    pc.pick(MAIN_TEAM, LUX);
    pc.played.insert("bo", vec![LUX]);
    pc.look(NOW);
    assert_eq!((site.told(), site.has()), (vec!["?".to_string()], None), "it may be bo's");
    pc.played.insert("ana", vec![LUX]);
    pc.look(NOW);
    assert_eq!((site.told(), site.has(), pc.has()), (vec![LUX.to_string()], is(LUX), None));
    site.team.replace(is(AHRI));
    pc.looks(NOW);
    assert_eq!((pc.has(), pc.state.setting(MAIN_TEAM).unwrap()), (is(AHRI), is(LUX)), "the other accounts keep the old one");

    let mut pc = linked(&site, None, Some(AHRI));
    pc.pick(MAIN_TEAM, LUX);
    pc.look(NOW);
    assert_eq!((pc.has(), site.has()), (is(AHRI), is(AHRI)));
}

#[test]
fn one_again_a_link_after_an_unlink_is_a_first_contact() {
    let site = Site::default();
    let mut pc = linked(&site, Some(LUX), None);
    pc.look(NOW);
    unlink(&mut pc.state, Some(&&site)).unwrap();
    assert_eq!((pc.has(), pc.state.setting(AGREED).unwrap()), (is(LUX), None), "it keeps its team and nothing of the link");
    site.team.replace(is(AHRI));
    pc.look(NOW);
    assert_eq!(pc.has(), is(LUX));
    for unlinked in [true, false] {
        site.told();
        site.team.replace(is(AHRI));
        if unlinked {
            unlink(&mut pc.state, Some(&&site)).unwrap();
        }
        link(&mut pc.state, &&site, "ABCD2345", "the secret", "PC").unwrap();
        pc.look(NOW);
        assert_eq!((site.told(), site.has(), pc.has()), (vec![LUX.to_string()], is(LUX), is(LUX)), "the PC's stays");
    }
}
