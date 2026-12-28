//! What is asked of start.gg, and what its answers mean.

use journal_core::tourney::{folded, series_of, BracketSet, Theirs, ONLY_A_WINNER, PICTURES};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::host::Host;
use crate::pace::{GateAsk, Kind};

/// 2XKO, as start.gg numbers games.
const GAME: i64 = 64423;

/// How long to leave it alone once it says "too many calls".
const BUSY_MS: i64 = 60_000;

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// Too many calls: how long until asking again.
    Busy(i64),
    Down(String),
}

/// Nothing to be read in an answer. Never the same as an answer with no sets.
fn no_answer() -> Said {
    Said::Down("an answer that is none".into())
}

async fn ask(host: &impl Host, kind: Kind, query: &str, variables: Value) -> Result<Value, Said> {
    let gate = host.gate(GateAsk::Startgg { kind }).await.map_err(|e| Said::Down(e.to_string()))?;
    if gate.granted == 0 {
        return Err(Said::Busy(gate.wait_ms));
    }
    match host.startgg(query, variables).await {
        Ok((200, body)) => data(&body),
        Ok((429, _)) => Err(Said::Busy(BUSY_MS)),
        Ok((status, _)) => Err(Said::Down(format!("it answered {status}"))),
        Err(e) => Err(Said::Down(e.to_string())),
    }
}

/// The player of a profile; `None` when there is no such profile.
pub async fn player_of(host: &impl Host, kind: Kind, code: &str) -> Result<Option<i64>, Said> {
    let query = "query($slug: String) { user(slug: $slug) { player { id } } }";
    let data = ask(host, kind, query, json!({ "slug": format!("user/{code}") })).await?;
    Ok(data["user"]["player"]["id"].as_i64())
}

/// One page of `player`'s sets reported after `since_s`, newest first, and how many pages there are. More sets a page
/// would pass what start.gg gives in one answer.
pub async fn sets_since(host: &impl Host, kind: Kind, player: i64, since_s: i64, page: i64) -> Result<(Vec<BracketSet>, i64), Said> {
    let data = ask(host, kind, SETS_QUERY, json!({ "player": player, "since": since_s, "page": page })).await?;
    read_sets(&data, player)
}

const SETS_QUERY: &str = "query($player: ID!, $since: Timestamp, $page: Int) { player(id: $player) { \
    sets(page: $page, perPage: 12, filters: { updatedAfter: $since, state: [3] }) { pageInfo { totalPages } \
    nodes { id winnerId startedAt completedAt fullRoundText round phaseGroup { id } \
    slots { entrant { id participants { gamerTag player { id } connectedAccounts } standing { placement isFinal } } \
    standing { stats { score { value } } } } \
    event { id name slug state numEntrants videogame { id } tournament { id name images { type url } } } } } } }";

/// An answer's `data`, when it is one.
pub fn data(body: &str) -> Result<Value, Said> {
    let mut answer: Value = serde_json::from_str(body).map_err(|_| no_answer())?;
    let data = answer["data"].take();
    if answer.get("errors").is_some() || !data.is_object() { Err(no_answer()) } else { Ok(data) }
}

/// One page of `player`'s sets: those that can be a set of 2XKO played to a score, and how many pages there are.
pub fn read_sets(data: &Value, player: i64) -> Result<(Vec<BracketSet>, i64), Said> {
    let page = Page::deserialize(&data["player"]["sets"]).map_err(|_| no_answer())?;
    // One of another game, or with someone who left start.gg, can lack what a set of 2XKO has.
    let nodes: Vec<Node> = page.nodes.iter().filter_map(|node| Node::deserialize(node).ok()).collect();
    if nodes.is_empty() && !page.nodes.is_empty() {
        return Err(no_answer());
    }
    Ok((nodes.into_iter().filter_map(|node| bracket_set(node, player)).collect(), page.page_info.total_pages))
}

fn bracket_set(node: Node, player: i64) -> Option<BracketSet> {
    let id = node.id.as_i64()?;
    let event = node.event.filter(|event| event.videogame.id == GAME)?;
    let is_own = |slot: &Slot| slot.people().any(|person| person.player.as_ref().is_some_and(|p| p.id == player));
    let (own, others): (Vec<&Slot>, Vec<&Slot>) = node.slots.iter().partition(|slot| is_own(slot));
    let ([own], [other]) = (&own[..], &others[..]) else { return None };
    // A linked Riot ID can be one the opponent has since renamed; the gamer tag is often the name they play under.
    let riot_ids = other.people().filter_map(|person| person.connected_accounts.as_ref()?["riot"]["value"].as_str());
    let tags = other.people().filter_map(|person| person.gamer_tag.as_deref());
    let opponents: std::collections::BTreeSet<String> = riot_ids.chain(tags).map(folded).filter(|name| !name.is_empty()).collect();
    if opponents.is_empty() {
        return None;
    }
    let (won, lost, winner) = match (own.score(), other.score()) {
        (Some(won), Some(lost)) => (won, lost, None),
        _ => (ONLY_A_WINNER, ONLY_A_WINNER, Some(player_won(node.winner_id.as_ref(), own, other)?)),
    };
    let set = Theirs {
        id,
        called: node.started_at,
        reported: node.completed_at?,
        won,
        lost,
        opponents,
        tourney: event.tournament.id,
        round_no: node.round.as_ref().and_then(Value::as_i64),
        phase_group: node.phase_group.as_ref().and_then(|group| group["id"].as_i64()),
        winner,
    };
    let (placement, place_final) = own.placed(event.state.as_ref());
    Some(BracketSet {
        set,
        placement,
        entrants: event.num_entrants.as_ref().and_then(Value::as_i64).filter(|n| *n >= 1),
        place_final,
        icon: event.tournament.images.as_ref().and_then(icon),
        series: series_of(&event.tournament.name),
        tourney: event.tournament.name,
        round: node.full_round_text.unwrap_or_default(),
        url: format!("https://www.start.gg/{}/set/{}", event.slug, id),
        event: event.name,
        event_id: event.id.as_ref().and_then(Value::as_i64),
    })
}

/// The tournament's own picture, or its banner.
fn icon(images: &Value) -> Option<String> {
    let of = |kind: &str| {
        let mut urls = images.as_array()?.iter().filter(|image| image["type"] == kind).filter_map(|image| image["url"].as_str());
        urls.find(|url| url.starts_with(PICTURES)).map(str::to_string)
    };
    of("profile").or_else(|| of("banner"))
}

/// A set reported as a win or a loss: neither side has a score written, and start.gg names one of them the winner.
fn player_won(winner_id: Option<&Value>, own: &Slot, other: &Slot) -> Option<bool> {
    if !own.score_unwritten() || !other.score_unwritten() {
        return None;
    }
    let winner = winner_id.and_then(Value::as_i64)?;
    let is_winner = |slot: &Slot| slot.entrant.as_ref().and_then(|entrant| entrant.id.as_ref()?.as_i64()) == Some(winner);
    (is_winner(own) != is_winner(other)).then_some(is_winner(own))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    page_info: PageInfo,
    nodes: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    total_pages: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    /// A number once the bracket is published.
    id: Value,
    winner_id: Option<Value>,
    started_at: Option<i64>,
    completed_at: Option<i64>,
    full_round_text: Option<String>,
    // Values, not numbers: one of an odd shape must not drop the whole set.
    round: Option<Value>,
    phase_group: Option<Value>,
    slots: Vec<Slot>,
    event: Option<Event>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    id: Option<Value>,
    name: Option<String>,
    slug: String,
    state: Option<Value>,
    num_entrants: Option<Value>,
    videogame: Numbered,
    tournament: Tournament,
}

#[derive(Deserialize)]
struct Numbered {
    id: i64,
}

#[derive(Deserialize)]
struct Tournament {
    id: i64,
    name: String,
    images: Option<Value>,
}

#[derive(Deserialize)]
struct Slot {
    entrant: Option<Entrant>,
    standing: Option<Value>,
}

#[derive(Deserialize)]
struct Entrant {
    id: Option<Value>,
    participants: Vec<Person>,
    /// Its place in the event. A slot's `standing` is another thing: its score in the set.
    standing: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Person {
    gamer_tag: Option<String>,
    player: Option<Numbered>,
    connected_accounts: Option<Value>,
}

impl Slot {
    fn people(&self) -> impl Iterator<Item = &Person> {
        self.entrant.iter().flat_map(|entrant| &entrant.participants)
    }

    /// Its place in the event, and whether that is for good. An event that is over (`event_state`) can leave `isFinal` false.
    fn placed(&self, event_state: Option<&Value>) -> (Option<i64>, Option<bool>) {
        let standing = self.entrant.as_ref().and_then(|entrant| entrant.standing.as_ref());
        let is_final = standing.and_then(|standing| standing["isFinal"].as_bool());
        let state = event_state.and_then(Value::as_str);
        let known = is_final.is_some() || state.is_some();
        let placement = standing.and_then(|standing| standing["placement"].as_i64()).filter(|place| *place >= 1);
        (placement, known.then_some(is_final == Some(true) || state == Some("COMPLETED")))
    }

    /// The games this side won. Below 0 is how start.gg writes a disqualification.
    fn score(&self) -> Option<i64> {
        self.standing.as_ref()?["stats"]["score"]["value"].as_i64().filter(|score| *score >= 0)
    }

    /// A standing whose score is there as `null`: what a set reported as a win or a loss has on both sides.
    fn score_unwritten(&self) -> bool {
        self.standing.as_ref().and_then(|standing| standing["stats"]["score"].get("value")).is_some_and(Value::is_null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ANA: i64 = 11;

    fn side(player: Value, riot_id: Value, score: Value) -> Value {
        let accounts = if riot_id.is_null() { Value::Null } else { json!({ "riot": { "value": riot_id } }) };
        json!({
            "entrant": { "participants": [{ "player": { "id": player }, "connectedAccounts": accounts }] },
            "standing": { "stats": { "score": { "value": score } } },
        })
    }

    fn node(change: impl FnOnce(&mut Value)) -> Value {
        let mut node = json!({
            "id": 900, "startedAt": 1_000, "completedAt": 2_000, "fullRoundText": "Losers Round 3",
            "slots": [side(json!(22), json!("Bo Bo#LAN"), json!(1)), side(json!(ANA), json!("Ana#LAN"), json!(2))],
            "event": {
                "slug": "tournament/made-up-cup-7/event/main", "videogame": { "id": GAME },
                "tournament": { "id": 70, "name": "Made Up Cup #7" },
            },
        });
        change(&mut node);
        node
    }

    fn read(nodes: Vec<Value>) -> Vec<BracketSet> {
        let body = json!({ "data": { "player": { "sets": { "pageInfo": { "totalPages": 3 }, "nodes": nodes } } } }).to_string();
        let (sets, pages) = read_sets(&data(&body).unwrap(), ANA).unwrap();
        assert_eq!(pages, 3);
        sets
    }

    #[test]
    fn sgg_rule_a_bracket_set_is_read_from_the_players_side() {
        let set = read(vec![node(|_| ())]).pop().unwrap();
        let opponents = ["bobo".to_string()].into();
        let theirs = Theirs { id: 900, called: Some(1_000), reported: 2_000, won: 2, lost: 1, opponents, tourney: 70, round_no: None, phase_group: None, winner: None };
        assert_eq!(set.set, theirs);
        assert_eq!((set.tourney.as_str(), set.series.name.as_str(), set.round.as_str()), ("Made Up Cup #7", "Made Up Cup", "Losers Round 3"));
        assert_eq!(set.url, "https://www.start.gg/tournament/made-up-cup-7/event/main/set/900");
        assert_eq!(read(vec![node(|n| n["startedAt"] = Value::Null)])[0].set.called, None);
    }

    #[test]
    fn brk_event_the_event_round_number_and_phase_group_are_read_and_a_page_without_them_parses() {
        let full = node(|n| {
            n["round"] = json!(4);
            n["phaseGroup"] = json!({ "id": 7 });
            n["event"]["id"] = json!(3);
            n["event"]["name"] = json!("Redemption Bracket");
        });
        let set = read(vec![full]).pop().expect("BRK-event: a set with the new fields was dropped");
        assert_eq!((set.set.round_no, set.set.phase_group), (Some(4), Some(7)), "BRK-event: round number or phase group not read");
        assert_eq!((set.event.as_deref(), set.event_id), (Some("Redemption Bracket"), Some(3)), "BRK-event: event not read");
        let odd = node(|n| n["phaseGroup"] = json!({ "id": "preview_1" }));
        assert_eq!(read(vec![odd]).len(), 1, "BRK-event: an odd phase group dropped the set");
        let old = read(vec![node(|_| ())]).pop().expect("BRK-event: a page without the new fields was dropped");
        assert_eq!((old.set.round_no, old.set.phase_group, old.event, old.event_id), (None, None, None, None), "BRK-event: a missing field is not None");
        for field in ["event { id name", "round", "phaseGroup { id }"] {
            assert!(SETS_QUERY.contains(field), "BRK-event: the query does not ask for {field}");
        }
    }

    /// A set whose player came 2nd of 8 in an event that is over, and whose opponent came 5th.
    fn placed(change: impl FnOnce(&mut Value)) -> Value {
        node(|n| {
            n["slots"][1]["entrant"]["standing"] = json!({ "placement": 2, "isFinal": false });
            n["slots"][0]["entrant"]["standing"] = json!({ "placement": 5, "isFinal": true });
            n["event"]["state"] = json!("COMPLETED");
            n["event"]["numEntrants"] = json!(8);
            n["event"]["tournament"]["images"] = json!([
                { "type": "banner", "url": "https://images.start.gg/images/tournament/70/image-b.png" },
                { "type": "profile", "url": "https://images.start.gg/images/tournament/70/image-a.png" },
            ]);
            change(n);
        })
    }

    #[test]
    fn tour_read_the_placement_the_entrants_whether_it_is_final_and_the_picture() {
        let read = |change: &dyn Fn(&mut Value)| {
            let set = read(vec![placed(change)]).pop().expect("TOUR-read: an odd field dropped the set");
            (set.placement, set.entrants, set.place_final, set.icon.map(|icon| icon.replace("https://images.start.gg/images/tournament/70/image-", "")))
        };
        let a = || Some("a.png".to_string());
        assert_eq!(read(&|_| ()), (Some(2), Some(8), Some(true), a()), "TOUR-read: not the player's own standing, or an event that is over is not final");
        let own = |standing: Value| read(&move |n| {
            n["slots"][1]["entrant"]["standing"] = standing.clone();
            n["event"]["state"] = json!("ACTIVE");
        });
        assert_eq!(own(json!({ "placement": 9, "isFinal": false })), (Some(9), Some(8), Some(false), a()), "TOUR-read: so far");
        assert_eq!(own(json!({ "placement": 9, "isFinal": true })), (Some(9), Some(8), Some(true), a()), "TOUR-read: final before the event is over");
        assert_eq!(own(Value::Null), (None, Some(8), Some(false), a()), "TOUR-read: no standing yet");
        for placement in [json!(0), json!("9"), json!(null), json!([1])] {
            assert_eq!(own(json!({ "placement": placement, "isFinal": false })).0, None, "TOUR-read: {placement} is no placement");
        }
        assert_eq!(own(json!("odd")), (None, Some(8), Some(false), a()));
        let nobody_says = read(&|n| {
            n["slots"][1]["entrant"]["standing"] = json!({ "placement": 9, "isFinal": "no" });
            n["event"]["state"] = json!(3);
            n["event"]["numEntrants"] = json!("8");
        });
        assert_eq!(nobody_says, (Some(9), None, None, a()), "TOUR-read: nobody said whether it is final");
        let images = |images: Value| read(&move |n| n["event"]["tournament"]["images"] = images.clone()).3;
        let picture = |kind: &str, url: &str| json!({ "type": kind, "url": url });
        let banner = picture("banner", "https://images.start.gg/images/tournament/70/image-b.png");
        assert_eq!(images(json!([banner])), Some("b.png".into()), "TOUR-read: the banner does not stand in");
        for other_host in ["https://example.com/a.png", "https://images.start.gg.example.com/a.png", "http://images.start.gg/a.png"] {
            assert_eq!(images(json!([picture("profile", other_host), banner])), Some("b.png".into()), "TOUR-read: a picture of {other_host}");
            assert_eq!(images(json!([picture("profile", other_host)])), None, "TOUR-read: a picture of {other_host}");
        }
        for odd in [json!([]), json!(null), json!({}), json!(["x"]), json!([picture("other", "https://images.start.gg/images/x.png")])] {
            assert_eq!(images(odd.clone()), None, "TOUR-read: {odd}");
        }
        for field in ["connectedAccounts } standing { placement isFinal }", "state numEntrants", "images { type url }"] {
            assert!(SETS_QUERY.contains(field), "TOUR-read: the query does not ask for {field}");
        }
    }

    #[test]
    fn tour_read_an_answer_without_them_sends_what_it_sent_before() {
        let sent = json!(read(vec![node(|_| ())])[0]);
        for field in ["placement", "entrants", "place_final", "icon"] {
            assert_eq!(sent.get(field), None, "TOUR-read: {field} is sent without a value");
        }
    }

    #[test]
    fn sgg_none_what_is_no_set_of_2xko_played_to_a_score_is_left_out() {
        let score = |side: usize, score: Value| move |n: &mut Value| n["slots"][side]["standing"]["stats"]["score"]["value"] = score;
        let left_out = [
            ("a DQ of the opponent", node(score(0, json!(-1)))),
            ("a DQ of the player", node(score(1, json!(-1)))),
            ("no score", node(score(0, Value::Null))),
            ("no standing", node(|n| n["slots"][0]["standing"] = Value::Null)),
            ("another game", node(|n| n["event"]["videogame"]["id"] = json!(1))),
            ("no time", node(|n| n["completedAt"] = Value::Null)),
            ("no Riot ID and no gamer tag", node(|n| n["slots"][0] = side(json!(22), Value::Null, json!(1)))),
            ("nobody there", node(|n| n["slots"][0]["entrant"] = Value::Null)),
            ("the player on no side", node(|n| n["slots"][1] = side(json!(33), json!("Cy#LAN"), json!(2)))),
            ("the player on both sides", node(|n| n["slots"][0] = side(json!(ANA), json!("Ana#LAN"), json!(1)))),
        ];
        for (what, node) in left_out {
            assert_eq!(read(vec![node]), [], "{what}");
        }
    }

    /// As start.gg sends a set reported as a win or a loss: both scores `null`, `winnerId` one of the two entrants.
    fn win_or_loss(winner: Value) -> Value {
        node(|n| {
            n["winnerId"] = winner;
            for (side, entrant) in [(0, 25_239_734), (1, 25_237_042)] {
                n["slots"][side]["entrant"]["id"] = json!(entrant);
                n["slots"][side]["standing"]["stats"]["score"]["value"] = Value::Null;
            }
        })
    }

    #[test]
    fn sgg_wl_read_a_set_reported_as_a_win_or_a_loss_is_read_with_its_winner() {
        let won = read(vec![win_or_loss(json!(25_237_042))]).pop().expect("SGG-wl-read: a set the player won was left out");
        assert_eq!((won.set.won, won.set.lost, won.set.winner), (ONLY_A_WINNER, ONLY_A_WINNER, Some(true)), "SGG-wl-read: the player's win");
        let lost = read(vec![win_or_loss(json!(25_239_734))]).pop().expect("SGG-wl-read: a set the player lost was left out");
        assert_eq!((lost.set.won, lost.set.lost, lost.set.winner), (ONLY_A_WINNER, ONLY_A_WINNER, Some(false)), "SGG-wl-read: the player's loss");
        assert_eq!(read(vec![node(|_| ())])[0].set.winner, None, "SGG-wl-read: a scored set has a winner");
        for field in ["winnerId", "entrant { id participants"] {
            assert!(SETS_QUERY.contains(field), "SGG-wl-read: the query does not ask for {field}");
        }
    }

    #[test]
    fn sgg_wl_dq_what_is_not_a_win_or_a_loss_is_left_out() {
        let edited = |winner: Value, edit: &dyn Fn(&mut Value)| {
            let mut node = win_or_loss(winner);
            edit(&mut node);
            node
        };
        let won = json!(25_237_042);
        let score_of = |side: usize, n: &mut Value| n["slots"][side]["standing"]["stats"]["score"]["value"] = json!(-1);
        let left_out = [
            ("a DQ of the opponent", edited(won.clone(), &|n| score_of(0, n))),
            ("a DQ of the player", edited(json!(25_239_734), &|n| score_of(1, n))),
            ("no standing", edited(won.clone(), &|n| n["slots"][0]["standing"] = Value::Null)),
            ("no score in the standing", edited(won.clone(), &|n| n["slots"][0]["standing"]["stats"]["score"] = json!({}))),
            ("a winner who is no entrant", win_or_loss(json!(1))),
            ("no winner", edited(Value::Null, &|_| ())),
            ("ids that are not numbers", edited(json!("25237042"), &|n| {
                n["slots"][0]["entrant"]["id"] = json!("25239734");
                n["slots"][1]["entrant"]["id"] = json!("25237042");
            })),
        ];
        for (what, node) in left_out {
            assert_eq!(read(vec![node]), [], "SGG-wl-dq: {what} was read");
        }
    }

    /// `Theirs` as apps that do not know `winner` read it.
    #[allow(dead_code)]
    #[derive(Deserialize)]
    struct OldTheirs {
        id: i64,
        called: Option<i64>,
        reported: i64,
        won: i64,
        lost: i64,
        opponents: std::collections::BTreeSet<String>,
        tourney: i64,
        #[serde(default)]
        round_no: Option<i64>,
        #[serde(default)]
        phase_group: Option<i64>,
    }

    #[test]
    fn sgg_wl_json_a_scored_set_is_sent_as_before_and_a_1_5_0_app_parses_a_win_or_a_loss() {
        let sets = read(vec![node(|_| ()), win_or_loss(json!(25_237_042))]);
        let answer = json!({ "sets": sets, "pages": 1 });
        assert_eq!(answer["sets"][0]["set"].get("winner"), None, "SGG-wl-json: a scored set gained a winner key");
        assert_eq!(answer["sets"][1]["set"]["winner"], json!(true), "SGG-wl-json: a W/L set lost its winner");
        let old = |at: usize| serde_json::from_value::<OldTheirs>(answer["sets"][at]["set"].clone()).expect("SGG-wl-json: a 1.5.0 app drops the page");
        assert_eq!([0, 1].map(|at| (old(at).won, old(at).lost)), [(2, 1), (ONLY_A_WINNER, ONLY_A_WINNER)], "SGG-wl-json: a 1.5.0 app reads other scores");
    }

    #[test]
    fn sgg_tag_the_gamer_tag_is_a_name_beside_an_old_riot_id() {
        let tagged = node(|n| {
            n["slots"][0] = side(json!(22), json!("Mewoine#moon"), json!(1));
            n["slots"][0]["entrant"]["participants"][0]["gamerTag"] = json!("Me Wo");
        });
        let names: std::collections::BTreeSet<String> = ["mewoine".to_string(), "mewo".to_string()].into();
        assert_eq!(read(vec![tagged])[0].set.opponents, names, "SGG-tag: the gamer tag is not one of the opponent's names");
    }

    #[test]
    fn sgg_tagonly_a_gamer_tag_without_a_riot_id_is_read() {
        let tagged = node(|n| {
            n["slots"][0] = side(json!(22), Value::Null, json!(1));
            n["slots"][0]["entrant"]["participants"][0]["gamerTag"] = json!("OWOSEVEN");
        });
        let sets = read(vec![tagged]);
        assert_eq!(sets.len(), 1, "SGG-tagonly: an opponent with only a gamer tag was left out");
        assert_eq!(sets[0].set.opponents, ["owoseven".to_string()].into());
    }

    #[test]
    fn sgg_none_a_set_that_cannot_be_read_does_not_hide_the_others() {
        let nobody = || node(|n| n["slots"][0]["entrant"]["participants"] = Value::Null);
        assert_eq!(read(vec![nobody(), node(|_| ())]).len(), 1);
        let only = json!({ "player": { "sets": { "pageInfo": { "totalPages": 1 }, "nodes": [nobody()] } } });
        assert_eq!(read_sets(&only, ANA), Err(no_answer()));
    }

    #[test]
    fn sgg_down_an_error_is_never_an_empty_list() {
        let no_sets = json!({ "player": { "sets": { "pageInfo": { "totalPages": 0 }, "nodes": [] } } });
        assert_eq!(read_sets(&data(&json!({ "data": no_sets }).to_string()).unwrap(), ANA), Ok((Vec::new(), 0)));
        for body in [json!({ "data": no_sets, "errors": [{ "message": "too complex" }] }), json!({ "data": null }), json!({ "success": false })] {
            assert_eq!(data(&body.to_string()), Err(no_answer()), "{body}");
        }
        assert_eq!(data("<html>"), Err(no_answer()));
        for data in [json!({ "player": null }), json!({ "player": { "sets": null } })] {
            assert_eq!(read_sets(&data, ANA), Err(no_answer()), "{data}");
        }
    }
}
