use journal_core::machine::fetch::{FetchState, GiveUp};
use tempfile::TempDir;

use super::*;
use crate::db::Value;
use crate::pipeline::apply_summary;
use crate::rebuild::rebuild;
use crate::totals::{read_kept, recompute_from_rows};
use crate::views::Reader;

#[path = "../tests/common/past.rs"]
#[allow(clippy::duplicate_mod)]
mod common;

use common::*;

struct Pc {
    data: DataDir,
    state: StateDb,
    /// Last: an open file in it would keep Windows from deleting it.
    _tmp: TempDir,
}

fn pc() -> Pc {
    let tmp = TempDir::new().unwrap();
    let data = DataDir::at(tmp.path());
    data.create().unwrap();
    let mut state = StateDb::open(&data.state_db()).unwrap();
    // A game between the two was played by the first one.
    for (at, me) in [2, ME].into_iter().enumerate() {
        state.add_identity(&player(me), LogTime(at as i64)).unwrap();
    }
    link(&mut state, SEALED);
    Pc { _tmp: tmp, data, state }
}

fn rows(j: &Journal, sql: &str) -> Vec<String> {
    let text = |value: Value| match value {
        Value::Null => "-".to_string(),
        Value::Integer(n) => n.to_string(),
        Value::Text(text) => text,
        other => format!("{other:?}"),
    };
    j.connection().rows(sql, [], |r| Ok(r.0.iter().cloned().map(text).collect::<Vec<_>>().join(" "))).unwrap()
}

/// Everything of a set or a game but the raw record.
fn games(j: &Journal) -> Vec<String> {
    let found = rows(
        j,
        "SELECT substr(g.series_id, -1), substr(g.game_id, -2), g.idx, g.past, g.summary, coalesce(g.won, '-') FROM games g \
         JOIN sets s USING (series_id) ORDER BY s.started_at, g.series_id, g.idx",
    );
    assert_eq!(read_kept(j.connection()).unwrap(), recompute_from_rows(j.connection()).unwrap(), "the kept totals are those of the rows");
    found
}

fn opponents(j: &Journal) -> Vec<String> {
    rows(j, "SELECT substr(game_id, -2), puuid FROM game_opps ORDER BY game_id")
}

impl Pc {
    fn made(&self) -> Journal {
        rebuild(&self.data, &self.state).unwrap()
    }
    fn made_with(&self, site: &Site) -> Journal {
        site.keep(&self.data);
        self.made()
    }
    fn gave_up(&mut self, g: u32) {
        let id = GameId(game(g));
        self.state.add_job(&id, LogTime(NOON), &FetchState::GaveUp(GiveUp::OutOfAttempts), None).unwrap();
    }
}

/// PST-pcwins: a game this PC recorded keeps its own stats, and a run without a clue its own account.
#[test]
fn pst_pcwins_what_the_pc_recorded_is_not_replaced() {
    let pc = pc();
    let (a, b) = (won(1, 0), lost(2, 4));
    log(&pc.data, Some(ME), &[], &[(1, &[a, b])]);
    log(&pc.data, None, &[], &[(2, &[won(3, 1500)])]);
    put_summary(&pc.data, 1, &[a, b]);
    let before = pc.made();
    let tables = ["sets", "games", "game_champs", "game_opps", "set_summary", "team_totals", "char_totals", "runs", "set_tags", "lab_games"];
    let dump = |j: &Journal| tables.map(|table| rows(j, &format!("SELECT * FROM {table} ORDER BY 1, 2")));
    let alone = dump(&before);
    drop(before);

    // The site says another result of both, and knows a set the PC does not.
    let site = Site::new(&player(ME)).with(1, &[lost(1, 0), won(2, 4)]);
    let j = pc.made_with(&site);
    assert_eq!(dump(&j), alone, "the same journal to the last row");
    assert_eq!(j.past_went().unwrap(), Went::default());
}

/// PST-pcwins: the games that come in say nothing of whose the runs of the log are.
#[test]
fn pst_pcwins_a_run_without_a_clue_keeps_the_account_it_had() {
    let pc = pc();
    log(&pc.data, None, &[], &[(1, &[won(1, 0)])]);
    log(&pc.data, Some(2), &[], &[(2, &[won(2, 100)])]);
    log(&pc.data, Some(ME), &[], &[(3, &[won(3, 200)])]);
    let j = pc.made_with(&Site::new(&player(ME)).with(4, &[won(4, 300)]));
    assert_eq!(rows(&j, "SELECT substr(account, -1) FROM runs ORDER BY opened_at > 0, opened_at"), ["1", "2", "2", "1"]);
    assert_eq!(rows(&j, "SELECT substr(series_id, -1), substr(account, -1) FROM sets ORDER BY started_at"), ["1 2", "2 2", "3 1", "4 1"]);
}

/// PST-you: whose games they are is what the link says, not what a shared game looks like.
#[test]
fn pst_you_the_own_player_is_the_one_of_the_link() {
    let pc = pc();
    log(&pc.data, Some(ME), &[], &[(1, &[won(1, 0)])]);
    put_summary(&pc.data, 1, &[won(1, 0)]);
    let mut site = Site::new(&player(ME)).with(1, &[won(1, 0)]).with(2, &[won(2, 60)]);
    // The site lists the shared game from the other side.
    site.past.sets[0].games[0].players.reverse();
    let j = pc.made_with(&site);
    assert_eq!(games(&j), ["1 01 1 0 recorded 1", "2 02 1 1 recorded 1"]);
    assert_eq!(rows(&j, "SELECT DISTINCT account FROM games"), [player(ME)]);
}

/// PST-pair: a rival this PC met is the same player in a past game, and one it never met keeps the site's id.
#[test]
fn pst_pair_a_shared_game_says_who_is_who() {
    let pc = pc();
    let met = won(1, 0);
    let on_the_other_account = Game { me: 2, rival: ME, ..won(2, 60) };
    log(&pc.data, Some(ME), &[], &[(1, &[met])]);
    log(&pc.data, Some(2), &[], &[(2, &[on_the_other_account])]);
    put_summary(&pc.data, 1, &[met]);
    put_summary(&pc.data, 2, &[on_the_other_account]);
    let stranger = Game { rival: 9, ..won(4, 130) };
    let site = Site::new(&player(ME)).with(2, &[on_the_other_account]).with(1, &[met]).with(3, &[won(3, 120)]).with(4, &[stranger]);
    let j = pc.made_with(&site);
    assert_eq!(
        opponents(&j),
        [format!("01 {}", player(7)), format!("02 {}", player(ME)), format!("03 {}", player(7)), format!("04 {}", site_id(&player(9)))]
    );
    assert_eq!(j.past_went().unwrap(), Went { new: 2, filled: 0, clashes: 0 });
}

/// PST-clash: two games that disagree on a player pair nobody with them, and the others still pair.
#[test]
fn pst_clash_a_player_with_two_partners_keeps_the_sites_id() {
    let pc = pc();
    let (a, b, c) = (won(1, 0), won(2, 60), Game { rival: 8, ..won(3, 120) });
    log(&pc.data, Some(ME), &[], &[(1, &[a]), (2, &[b]), (3, &[c])]);
    put_summary(&pc.data, 1, &[a]);
    put_summary(&pc.data, 2, &[b]);
    put_summary(&pc.data, 3, &[c]);
    let mut site = Site::new(&player(ME)).with(1, &[a]).with(2, &[b]).with(3, &[c]);
    site.past.sets[1].games[0].players[1] = site_id(&player(70));
    let site = site.with(4, &[won(4, 200)]).with(5, &[Game { rival: 8, ..won(5, 300) }]);
    let j = pc.made_with(&site);
    assert_eq!(opponents(&j)[3..], [format!("04 {}", site_id(&player(7))), format!("05 {}", player(8))]);
    assert_eq!(j.past_went().unwrap().clashes, 2, "the site's two ids of player 7");
}

/// PST-fill: a game the log showed without stats gets them, and stays a game the PC saw. One still being fetched waits.
#[test]
fn pst_fill_a_game_without_stats_gets_them() {
    let mut pc = pc();
    let set = [won(1, 0), lost(2, 4), won(3, 8)];
    log(&pc.data, Some(ME), &[], &[(1, &set)]);
    put_summary(&pc.data, 1, &set[2..]);
    pc.gave_up(1);
    pc.state.add_job(&GameId(game(2)), LogTime(NOON), &FetchState::WaitingForClient { requests: 1 }, None).unwrap();
    let j = pc.made_with(&Site::new(&player(ME)).with(1, &set));
    assert_eq!(games(&j), ["1 01 1 0 recorded 1", "1 02 2 0 pending -", "1 03 3 0 recorded 1"]);
    assert_eq!(rows(&j, "SELECT wins, losses, end FROM sets"), ["2 0 after_game"]);
    assert_eq!(rows(&j, "SELECT account, self_id FROM games WHERE game_id LIKE '%1'"), [format!("{} -", player(ME))]);
    assert_eq!(j.past_went().unwrap(), Went { new: 0, filled: 1, clashes: 0 });
}

/// PST-fill: the game the PC still asks for gets them once it gave up, with the same list.
#[test]
fn pst_fill_a_game_that_was_waited_for_gets_them_when_the_pc_gives_up() {
    let mut pc = pc();
    let set = [won(1, 0), won(2, 4)];
    log(&pc.data, Some(ME), &[], &[(1, &set)]);
    put_summary(&pc.data, 1, &set[..1]);
    let id = GameId(game(2));
    pc.state.add_job(&id, LogTime(NOON), &FetchState::WaitingForClient { requests: 1 }, None).unwrap();
    let mut j = pc.made_with(&Site::new(&player(ME)).with(1, &set));
    assert!(!settle(&mut j, &pc.data, &pc.state).unwrap().remake, "it is still waited for");
    pc.state.save_job(&id, &FetchState::GaveUp(GiveUp::OutOfAttempts)).unwrap();
    assert!(settle(&mut j, &pc.data, &pc.state).unwrap().remake);
    drop(j);
    let mut j = pc.made();
    assert_eq!(games(&j), ["1 01 1 0 recorded 1", "1 02 2 0 recorded 1"]);
    assert!(!settle(&mut j, &pc.data, &pc.state).unwrap().remake, "once");
}

/// PST-stamp: a list that can't be read for a moment changes nothing; without a link the games go all the same.
#[test]
fn pst_stamp_what_can_not_be_read_now_leaves_the_journal_as_it_is() {
    let mut pc = pc();
    log(&pc.data, Some(ME), &[], &[(1, &[won(1, 0)])]);
    let mut j = pc.made_with(&Site::new(&player(ME)).with(2, &[won(2, 60)]));
    let list = pc.data.past().join(LIST);
    fs::rename(&list, pc.data.past().join("aside")).unwrap();
    // Reading a folder as a file fails, and not with "not found".
    fs::create_dir(&list).unwrap();
    let settled = settle(&mut j, &pc.data, &pc.state).unwrap();
    assert_eq!((settled.remake, settled.left), (false, 1));
    assert!(list.exists());
    // The same of the folder.
    let aside = pc.data.past().with_extension("aside");
    fs::rename(pc.data.past(), &aside).unwrap();
    fs::write(pc.data.past(), "").unwrap();
    let mut settled = |pc: &Pc| settle(&mut j, &pc.data, &pc.state).map(|settled| (settled.remake, settled.left)).unwrap();
    assert_eq!(settled(&pc), (false, 1));
    pc.state.set_link(None, None).unwrap();
    assert_eq!(settled(&pc), (true, 1), "unlinked, with a folder that does not read");
    fs::remove_file(pc.data.past()).unwrap();
    fs::rename(&aside, pc.data.past()).unwrap();
    assert_eq!(settled(&pc), (true, 0));
    assert_eq!(fs::read_dir(pc.data.past()).unwrap().count(), 0);
}

/// PST-late: a summary that arrives later does not cost the set the games that have none of their own.
#[test]
fn pst_late_a_summary_after_the_recount_keeps_the_past_games_of_its_set() {
    let pc = pc();
    let set = [won(1, 0), won(2, 4), won(3, 8)];
    log(&pc.data, Some(ME), &[], &[(1, &set[1..])]);
    put_summary(&pc.data, 1, &set[2..]);
    // The site has no copy of the second one.
    let mut site = Site::new(&player(ME)).with(1, &set);
    site.copies.remove(&game(2));
    let mut j = pc.made_with(&site);
    assert_eq!(rows(&j, "SELECT wins, losses FROM sets"), ["2 0"]);
    put_summary(&pc.data, 1, &set[1..2]);
    apply_summary(&mut j, &pc.data, &GameId(game(2)), &[player(ME)], &Roster::bundled()).unwrap();
    assert_eq!(rows(&j, "SELECT wins, losses FROM sets"), ["3 0"]);
    assert_eq!(games(&j), ["1 01 1 1 recorded 1", "1 02 2 0 recorded 1", "1 03 3 0 recorded 1"]);
}

/// PST-join: a game the PC missed goes into the PC's set, at its place, and the set's start moves.
#[test]
fn pst_join_a_missed_game_takes_its_place_in_the_set_of_the_pc() {
    let mut pc = pc();
    let listed = [won(1, 0), lost(2, 4), won(3, 8)];
    log(&pc.data, Some(ME), &[], &[(5, &listed[1..])]);
    put_summary(&pc.data, 5, &listed[2..]);
    pc.gave_up(2);
    // The worked example, with the same rival months before under the site's id.
    let site = Site::new(&player(ME)).with(3, &[won(9, -9000)]).with(1, &listed);
    let j = pc.made_with(&site);
    assert_eq!(games(&j), ["3 09 1 1 recorded 1", "5 01 1 1 recorded 1", "5 02 2 0 recorded 0", "5 03 3 0 recorded 1"]);
    assert_eq!(
        rows(&j, "SELECT started_at, closed_at, end, wins, losses FROM sets ORDER BY started_at"),
        [format!("{} {} after_game 1 0", NOON - 9000 * MIN, NOON - 8997 * MIN), format!("{NOON} {} after_game 2 1", NOON + 11 * MIN + 5_000)]
    );
    assert_eq!(rows(&j, "SELECT started_at FROM set_summary WHERE series_id LIKE '%5'"), [NOON.to_string()]);
    assert_eq!(opponents(&j).iter().filter(|row| row.ends_with(&player(7))).count(), 4);
    assert_eq!(j.past_went().unwrap(), Went { new: 2, filled: 1, clashes: 0 });
}

/// PST-join: of two sets of the PC, the one closest in time. A set that was training takes nothing, nor does a set of
/// another account.
#[test]
fn pst_join_the_closest_set_takes_it_and_training_stays_out() {
    let pc = pc();
    let (early, late) = (won(1, 0), won(4, 20));
    // The first of these had no bot: its set was dropped with it.
    let lab = [won(5, 100), won(6, 104), won(9, 108)];
    let mine_there = Game { me: 2, rival: ME, ..won(7, 200) };
    log(&pc.data, Some(ME), &[], &[(1, &[early]), (2, &[late])]);
    log(&pc.data, Some(ME), &[6, 9], &[(3, &lab)]);
    log(&pc.data, Some(2), &[], &[(4, &[mine_there])]);
    put_summary(&pc.data, 1, &[early]);
    put_summary(&pc.data, 2, &[late]);
    put_summary(&pc.data, 4, &[mine_there]);
    let site = Site::new(&player(ME))
        .with(8, &[early, won(2, 4), won(3, 15), late])
        .with(3, &lab)
        .with(6, &[mine_there, Game { me: 2, rival: ME, ..won(8, 204) }]);
    let j = pc.made_with(&site);
    assert_eq!(
        games(&j),
        ["1 01 1 0 recorded 1", "1 02 2 1 recorded 1", "2 03 1 1 recorded 1", "2 04 2 0 recorded 1", "4 07 1 0 recorded 1", "6 08 1 1 recorded 0"]
    );
    assert_eq!(rows(&j, "SELECT count(*) FROM lab_games"), ["2"]);
    assert_eq!(rows(&j, "SELECT DISTINCT substr(account, -1) FROM sets WHERE series_id LIKE '%4'"), ["2"]);
}

/// PST-own-set: a set the PC never saw comes in whole, closed at its last game's end, with the site's id.
#[test]
fn pst_own_set_comes_in_closed() {
    let pc = pc();
    log(&pc.data, Some(ME), &[], &[(1, &[won(1, 0)])]);
    put_summary(&pc.data, 1, &[won(1, 0)]);
    let mut site = Site::new(&player(ME)).with(2, &[won(2, 100), lost(3, 104), won(4, 108)]);
    site.copies.insert(game(3), "{}".into());
    let j = pc.made_with(&site);
    assert_eq!(games(&j), ["1 01 1 0 recorded 1", "2 02 1 1 recorded 1", "2 04 2 1 recorded 1"], "one that does not read is left out");
    assert_eq!(
        rows(&j, "SELECT started_at, closed_at, end, wins, losses, run, substr(account, -1) FROM sets WHERE series_id LIKE '%2'"),
        [format!("{} {} after_game 2 0 web 1", NOON + 100 * MIN, NOON + 111 * MIN)]
    );
    assert_eq!(rows(&j, "SELECT result FROM set_summary WHERE series_id LIKE '%2'"), ["w"]);
    let trace = rows(&j, "SELECT run, class, input FROM anomalies");
    assert_eq!(trace.len(), 1);
    assert!(trace[0].starts_with(&format!("match:{} summary ", game(3))) && !trace[0].contains("Site_"), "{trace:?}");
}

/// PST-own-set: the runs of a PC that never read whose they are do not take the linked account's name.
#[test]
fn pst_own_set_a_journal_without_the_account_gets_nothing() {
    let pc = pc();
    log(&pc.data, None, &[], &[(1, &[won(1, 0)])]);
    let j = pc.made_with(&Site::new(&player(ME)).with(2, &[won(2, 100)]));
    assert_eq!(rows(&j, "SELECT DISTINCT account FROM runs"), [""]);
    assert_eq!(j.past_went().unwrap(), Went::default());
}

/// PST-names: the site names only who this PC has no name of, and any name the PC reads later wins.
#[test]
fn pst_names_the_pcs_name_wins() {
    let pc = pc();
    let (a, b) = (won(1, 0), Game { rival: 8, ..won(2, 60) });
    log(&pc.data, Some(ME), &[], &[(1, &[a]), (2, &[b])]);
    put_summary(&pc.data, 1, &[a]);
    put_summary(&pc.data, 2, &[b]);
    std::fs::write(pc.data.names(&GameId(game(1))), serde_json::json!({ player(7): "Read here" }).to_string()).unwrap();
    let forgotten = Game { rival: 8, ..won(3, 120) };
    let mut site = Site::new(&player(ME)).with(1, &[a]).with(2, &[b]).with(3, &[forgotten]).named(7, "Old name").named(8, "Eight").named(9, "Nine");
    let j = pc.made_with(&site);
    let named = |j: &Journal, id: &str| j.latest_name(id).unwrap();
    assert_eq!(named(&j, &player(7)).as_deref(), Some("Read here"));
    assert_eq!(named(&j, &player(8)).as_deref(), Some("Eight"));
    assert_eq!(named(&j, &site_id(&player(9))).as_deref(), Some("Nine"));
    assert_eq!(named(&j, &site_id(&player(7))), None);
    let mut j = j;
    j.put_name(&player(8), "Eight now", LogTime(1)).unwrap();
    assert_eq!(named(&j, &player(8)).as_deref(), Some("Eight now"));
    drop(j);

    // A player the site forgot is nobody: not even the one this PC knows from that game.
    let gone = format!("{DELETED}1");
    for set in [1, 2] {
        site.past.sets[set].games[0].players[1].clone_from(&gone);
    }
    let j = pc.made_with(&site);
    assert_eq!(opponents(&j)[2], format!("03 {gone}"));
}

/// PST-quiet: the past games are nothing the web account is told, and the bug report has their number alone.
#[test]
fn pst_quiet_what_the_pc_sends_and_reports_stays_as_it_was() {
    let mut pc = pc();
    let set = [won(1, 0), lost(2, 4), won(3, 8)];
    // The second run does not say whose it is, and another of the PC's players is in the copy of its game.
    log(&pc.data, Some(ME), &[], &[(1, &set[1..])]);
    log(&pc.data, None, &[], &[(2, &[Game { rival: 2, ..won(4, 100) }])]);
    log(&pc.data, Some(2), &[], &[(5, &[won(8, 400)])]);
    put_summary(&pc.data, 1, &set[1..]);
    pc.gave_up(4);
    let told = |pc: &Pc, j: &Journal| {
        let sets = Reader::open(&pc.data.journal_db()).unwrap().unwrap().grouped_sets().unwrap();
        (sets, j.report(&[]).unwrap())
    };
    let j = pc.made();
    let (sets, report) = told(&pc, &j);
    assert_eq!(sets.iter().map(|set| set.games.len()).collect::<Vec<_>>(), [1, 1, 2]);
    drop(j);

    let site = Site::new(&player(ME)).with(1, &set).with(2, &[Game { rival: 2, ..won(4, 100) }]).with(3, &[won(5, 200), won(6, 204)]);
    let j = pc.made_with(&site);
    assert_eq!(j.past_went().unwrap(), Went { new: 3, filled: 1, clashes: 0 });
    let (sets_now, report_now) = told(&pc, &j);
    assert_eq!(sets_now, sets);
    // A game that got its stats is a recorded one, and a set's score counts what came in.
    let expected = report
        .replace("recorded: 2  pending: 1  log-only: 1", "recorded: 3  pending: 1  log-only: 0")
        .replace("past games: 0", "past games: 3")
        .replace("12:04:00  1-1  2 games", "12:00:00  2-1  2 games")
        .replace("  G1 L", "  G2 L")
        .replace("  G2 W", "  G3 W")
        .replace("13:40:00  0-0  1 games  after_game  -", "13:40:00  1-0  1 games  after_game  private")
        .replace("  G1 - complete log_only", "  G1 W complete recorded");
    assert_ne!(expected, report);
    assert_eq!(report_now, expected);
}

/// PST-stamp: what a list changes in the journal is a game, a player or a name. Of another list only the number is noted.
#[test]
fn pst_stamp_a_newer_list_makes_the_journal_again_only_for_a_change() {
    let mut pc = pc();
    let (a, b) = (won(1, 0), won(2, 60));
    log(&pc.data, Some(ME), &[], &[(1, &[a]), (2, &[b])]);
    put_summary(&pc.data, 1, &[a]);
    let mut site = Site::new(&player(ME)).with(1, &[a]).with(2, &[b]).with(3, &[won(3, 120)]).named(7, "Seven");
    let mut held = Some(pc.made_with(&site));
    let mut settled = |pc: &Pc, site: &mut Site, change: &dyn Fn(&mut Site)| {
        change(site);
        site.past.rev += 1;
        site.keep(&pc.data);
        let remake = settle(held.as_mut().unwrap(), &pc.data, &pc.state).unwrap().remake;
        if remake {
            // The old file must be closed before it is replaced.
            held = None;
            held = Some(pc.made());
        }
        let j = held.as_mut().unwrap();
        assert!(!settle(j, &pc.data, &pc.state).unwrap().remake, "once");
        assert_eq!(j.noted_past().unwrap().unwrap().0, site.past.stamp());
        remake
    };
    assert!(!settled(&pc, &mut site, &|_| ()));
    assert!(!settled(&pc, &mut site, &|site| drop(site.copies.insert(game(90), "{}".into()))), "a file the list does not name");
    assert!(settled(&pc, &mut site, &|site| *site = site.clone().with(4, &[won(4, 180)])), "a game");
    assert!(settled(&pc, &mut site, &|site| *site = site.clone().named(9, "Nine")), "a name");
    assert!(settled(&pc, &mut site, &|site| *site = site.clone().named(7, "Seven two")), "another name");
    assert!(settled(&pc, &mut site, &|site| site.past.sets[2].games[0].players[1] = site_id(&player(70))), "a player");
    assert!(settled(&pc, &mut site, &|site| drop(site.past.sets.remove(2))), "a game less");
    assert!(settled(&pc, &mut site, &|site| *site = site.clone().with(8, &[won(5, 240), won(6, 244)])), "a set");
    let in_two = |site: &mut Site| {
        let mut second = site.past.sets[3].clone();
        second.id = set(9);
        second.games.remove(0);
        site.past.sets[3].games.truncate(1);
        site.past.sets.push(second);
    };
    assert!(settled(&pc, &mut site, &in_two), "the same games in two sets");
    let mut j = held.unwrap();
    // A summary of the PC's own arrived for a game a copy had filled: it was the copy's before.
    put_summary(&pc.data, 2, &[b]);
    apply_summary(&mut j, &pc.data, &GameId(game(2)), &[player(ME)], &Roster::bundled()).unwrap();
    assert!(!settle(&mut j, &pc.data, &pc.state).unwrap().remake);

    link(&mut pc.state, "another");
    assert!(settle(&mut j, &pc.data, &pc.state).unwrap().remake);
    assert!(!pc.data.past().join(&site.past.folder).exists() && !pc.data.past().join(LIST).exists(), "what another link gave is gone");
}
