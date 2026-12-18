//! What the PC and the site tell each other of merges and splits, and what each keeps.

use std::cell::{Cell, RefCell};

use journal_sources::feedback::SendError;
use journal_sources::server::Reply;
use journal_store::merges::Kind;
use journal_store::state::StateDb;
use journal_store::views::{GroupedGame, GroupedSet};
use serde_json::Value;

use super::*;
use crate::link::{link, Sending, MINUTE_MS};

const NOW: i64 = 1_800_000_000_000;

/// The site, where ana's games are the link's, and the choices it keeps.
#[derive(Default)]
struct Site {
    kept: RefCell<Vec<Choice>>,
    /// What it answers about choices, if not 200.
    status: Cell<u16>,
    /// What each call about choices told it.
    told: RefCell<Vec<Vec<Choice>>>,
}

impl Server for &Site {
    fn ask(&self, path: &str, _: Option<&str>, body: &Value) -> Result<Reply, SendError> {
        let body = match path {
            "link" => json!({ "key": "k", "riotId": "Ana#LAN" }),
            "lab" => json!({ "sure": true }),
            "main-team" => json!({ "team": null }),
            "choices" if self.status.get() != 0 => return Ok(Reply { status: self.status.get(), body: json!({ "error": "not found" }) }),
            "choices" => {
                let told: Vec<Choice> = serde_json::from_value(body["choices"].clone()).unwrap();
                let mut kept = self.kept.borrow_mut();
                for choice in &told {
                    if !kept.contains(choice) {
                        kept.push(choice.clone());
                    }
                }
                self.told.borrow_mut().push(told);
                json!({ "choices": *kept })
            }
            _ => json!({ "whose": "yours", "riotId": "Ana#LAN" }),
        };
        Ok(Reply { status: 200, body })
    }
}

impl Site {
    /// The `at` of what each call told since this was last asked.
    fn told(&self) -> Vec<Vec<i64>> {
        self.told.take().into_iter().map(|told| told.into_iter().map(|choice| choice.at).collect()).collect()
    }
}

struct Pc<'a> {
    state: StateDb,
    sending: Sending<&'a Site>,
    /// Last: an open file in it would keep Windows from deleting it.
    _dir: tempfile::TempDir,
}

fn linked(site: &Site) -> Pc<'_> {
    let dir = tempfile::tempdir().unwrap();
    let mut state = StateDb::open(&dir.path().join("state.db")).unwrap();
    link(&mut state, &site, "ABCD2345", "the secret", "PC").unwrap();
    Pc { _dir: dir, state, sending: Sending::new(site) }
}

impl Pc<'_> {
    /// `still_linked`: the window was opened.
    fn look(&mut self, now: i64, still_linked: bool) -> Option<i64> {
        let (start, end) = (NOW - 60 * MINUTE_MS, NOW - 59 * MINUTE_MS);
        let games = vec![GroupedGame { id: "a-1".into(), started_at: start, ended_at: Some(end) }];
        let set = GroupedSet { id: "a".into(), account: "ana".into(), sure: true, with_another: false, closed_at: Some(end), end: Some("after_game".into()), games };
        self.sending.look(&mut self.state, &[set], &|_| Ok(Some(Vec::new())), &|_, _| Ok(Some(false)), now, still_linked)
    }

    fn keep(&self, choice: &Choice, sent: bool) {
        merges::add(self.state.db(), choice, sent).unwrap();
    }

    fn kept(&self) -> Vec<i64> {
        merges::all(self.state.db()).unwrap().into_iter().map(|choice| choice.at).collect()
    }

    fn taken(&mut self) -> bool {
        std::mem::take(&mut self.sending.choices.taken)
    }
}

fn choice(at: i64, by: By) -> Choice {
    let groups = vec![vec![format!("g{at}-0")], vec![format!("g{at}-1")]];
    Choice { at, kind: Kind::Merge, by, groups }
}

#[test]
fn sync_merge_a_choice_made_here_goes_out_once_and_one_made_there_is_kept() {
    let site = Site::default();
    let mut pc = linked(&site);
    pc.keep(&choice(1, By::Hand), false);
    pc.keep(&choice(2, By::Startgg), false);
    assert_eq!(pc.look(NOW, false), None);
    assert_eq!(site.told(), [vec![1]], "SYNC-merge: not what was chosen by hand here, once");
    pc.look(NOW + 1, false);
    assert_eq!(site.told(), Vec::<Vec<i64>>::new(), "SYNC-merge: told again with nothing new");
    assert!(!pc.taken());

    site.kept.borrow_mut().push(choice(3, By::Hand));
    site.kept.borrow_mut().push(choice(4, By::Startgg));
    pc.look(NOW + 2, true);
    assert_eq!((pc.kept(), pc.taken()), (vec![1, 2, 3], true), "SYNC-merge: the site's choice by hand is not kept here");
    pc.keep(&choice(5, By::Hand), false);
    pc.look(NOW + 3, false);
    assert_eq!(site.told(), [vec![], vec![5]], "SYNC-merge: a new one is not told at the next contact");
}

#[test]
fn sync_merge_at_the_first_contact_of_a_link_every_choice_goes() {
    let site = Site::default();
    let mut pc = linked(&site);
    // Told to the link before this one.
    pc.keep(&choice(1, By::Hand), true);
    pc.look(NOW, false);
    assert_eq!(site.told(), [vec![1]], "SYNC-merge: a new link does not get every choice");
    assert_eq!(site.kept.borrow().len(), 1);
}

#[test]
fn sync_merge_a_site_without_choices_gets_them_at_a_later_try() {
    let site = Site::default();
    let mut pc = linked(&site);
    pc.look(NOW, false);
    pc.keep(&choice(1, By::Hand), false);
    site.status.set(404);
    assert_eq!(pc.look(NOW + 1, false), Some(NOW + 1 + TRY_AGAIN_MS));
    assert_eq!(pc.look(NOW + 2, false), Some(NOW + 1 + TRY_AGAIN_MS), "SYNC-merge: asked again at every look");
    site.status.set(0);
    assert_eq!(pc.look(NOW + 1 + TRY_AGAIN_MS, false), None);
    assert_eq!(site.told(), [vec![], vec![1]], "SYNC-merge: what an older site did not take is not told later");
}
