//! Every call to Riot and to start.gg asks here first: a key's limits are shared by every player. And how often one
//! address may ask what needs no login.

use serde::{Deserialize, Serialize};

struct Window {
    length_ms: i64,
    /// Below what the key allows.
    most: usize,
    /// How many of them everything else leaves for visits.
    for_visits: usize,
}

/// Riot allows 100 and 20. The key's short limit is for one second. Two here, because a call reaches Riot up to a second after it was
/// let out: with one, the end of one batch and the start of the next arrive together.
const RIOT: [Window; 2] =
    [Window { length_ms: 120_000, most: 80, for_visits: 10 }, Window { length_ms: 2_000, most: 15, for_visits: 5 }];
/// start.gg allows 80.
const STARTGG: [Window; 1] = [Window { length_ms: 60_000, most: 60, for_visits: 20 }];
/// The longest anyone is told to wait before asking again.
const ASK_AGAIN_MS: i64 = 15_000;
/// When Riot says "too many calls" and not for how long.
const BLOCKED_MS: i64 = 10_000;

/// What calls are for, the most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// New games, a first connection, a few names.
    Visit,
    /// Past games, and the names asked for between them.
    Import,
    /// The names left to ask for once an import's games are in.
    Names,
    /// What an installed app asks through here.
    App,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "kebab-case")]
pub enum GateAsk {
    Calls { player: String, kind: Kind, count: usize },
    /// The player has nothing more to ask for.
    Leave { player: String },
    /// Riot said "too many calls".
    Blocked { for_ms: Option<i64> },
    /// One question to start.gg, now or not at all: nobody waits in line for it.
    Startgg { kind: Kind },
}

impl GateAsk {
    /// Each key has a `Pace` of its own, under this name.
    pub fn door(&self) -> &'static str {
        if matches!(self, GateAsk::Startgg { .. }) { "startgg" } else { "gate" }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateAnswer {
    /// How many calls may go out now.
    pub granted: usize,
    /// When none may: how long until asking again.
    pub wait_ms: i64,
    /// Players whose imports go first.
    pub ahead: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    player: String,
    kind: Kind,
    since: i64,
    seen: i64,
}

impl Place {
    /// Gone quiet this long, a place is lost.
    fn patience_ms(&self) -> i64 {
        if self.kind == Kind::Visit { 30_000 } else { 6 * 60_000 }
    }
}

/// The calls of the last minutes and who is waiting to make some.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Pace {
    calls: Vec<i64>,
    blocked_until: i64,
    line: Vec<Place>,
}

impl Pace {
    pub fn ask(&mut self, now: i64, ask: &GateAsk) -> GateAnswer {
        match ask {
            GateAsk::Calls { player, kind, count } => return self.calls(now, player, *kind, *count),
            GateAsk::Startgg { kind } => {
                self.calls.retain(|at| now - at < STARTGG[0].length_ms);
                let wait_ms = self.wait_ms(now, *kind, &STARTGG);
                if wait_ms == 0 {
                    self.calls.push(now);
                }
                return GateAnswer { granted: usize::from(wait_ms == 0), wait_ms, ahead: 0 };
            }
            GateAsk::Leave { player } => self.line.retain(|p| p.player != *player),
            GateAsk::Blocked { for_ms } => self.blocked_until = self.blocked_until.max(now + for_ms.unwrap_or(BLOCKED_MS)),
        }
        GateAnswer::default()
    }

    fn calls(&mut self, now: i64, player: &str, kind: Kind, count: usize) -> GateAnswer {
        self.calls.retain(|at| now - at < RIOT[0].length_ms);
        self.line.retain(|p| now - p.seen < p.patience_ms());
        // A player has one place for visits and one for an import, names included.
        let mine = |p: &Place| p.player == player && (p.kind == Kind::Visit) == (kind == Kind::Visit);
        match self.line.iter_mut().find(|p| mine(p)) {
            Some(place) => (place.kind, place.seen) = (kind, now),
            None => self.line.push(Place { player: player.to_string(), kind, since: now, seen: now }),
        }
        self.line.sort_by_key(|p| (p.kind, p.since));
        let at = self.line.iter().position(mine).unwrap_or_default();
        let ahead = self.line[..at].iter().filter(|p| p.kind != Kind::Visit && p.player != player).count();

        let wait_ms = self.wait_ms(now, kind, &RIOT);
        if at > 0 || wait_ms > 0 {
            let wait_ms = if at > 0 { ASK_AGAIN_MS } else { wait_ms.min(ASK_AGAIN_MS) };
            return GateAnswer { granted: 0, wait_ms, ahead };
        }
        let granted = count.min(RIOT.iter().map(|window| self.free(now, kind, window)).min().unwrap_or(0));
        self.calls.extend(std::iter::repeat_n(now, granted));
        if kind == Kind::Visit && granted == count {
            self.line.remove(at);
        }
        GateAnswer { granted, wait_ms: 0, ahead }
    }

    fn most(kind: Kind, window: &Window) -> usize {
        if kind == Kind::Visit { window.most } else { window.most - window.for_visits }
    }

    fn free(&self, now: i64, kind: Kind, window: &Window) -> usize {
        let used = self.calls.iter().filter(|at| now - **at < window.length_ms).count();
        Pace::most(kind, window).saturating_sub(used)
    }

    /// Until one call may go out.
    fn wait_ms(&self, now: i64, kind: Kind, windows: &[Window]) -> i64 {
        let until_free = |window: &Window| {
            let used: Vec<i64> = self.calls.iter().copied().filter(|at| now - at < window.length_ms).collect();
            // `calls` is in order: this many must leave the window.
            let over = (used.len() + 1).saturating_sub(Pace::most(kind, window));
            over.checked_sub(1).map_or(0, |last| used[last] + window.length_ms - now)
        };
        windows.iter().map(until_free).max().unwrap_or(0).max(self.blocked_until - now)
    }
}

/// How far back an address' questions count.
pub const TRIES_LAST_MS: i64 = 60_000;

/// When one address asked one thing.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Tries(Vec<i64>);

impl Tries {
    /// `None`: it may ask, and that counts. Else how long until it may.
    pub fn ask(&mut self, now: i64, most: usize) -> Option<i64> {
        self.0.retain(|at| now - at < TRIES_LAST_MS);
        if self.0.len() >= most {
            return Some(self.0[0] + TRIES_LAST_MS - now);
        }
        self.0.push(now);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calls(pace: &mut Pace, now: i64, player: &str, kind: Kind, count: usize) -> GateAnswer {
        pace.ask(now, &GateAsk::Calls { player: player.into(), kind, count })
    }

    /// Every call a player gets out of `pace` from `from` to `to`, asking for 10 every 100 ms.
    fn go_out(pace: &mut Pace, kind: Kind, from: i64, to: i64) -> Vec<i64> {
        let mut out = Vec::new();
        for now in (from..to).step_by(100) {
            let granted = calls(pace, now, "ana", kind, 10).granted;
            out.extend(std::iter::repeat_n(now, granted));
        }
        out
    }

    fn most_in(out: &[i64], length: i64) -> usize {
        out.iter().map(|start| out.iter().filter(|at| (*start..start + length).contains(at)).count()).max().unwrap_or(0)
    }

    #[test]
    fn web_pace_never_more_than_both_windows_allow() {
        let out = go_out(&mut Pace::default(), Kind::Visit, 0, 600_000);
        assert_eq!(most_in(&out, 1_000), 15);
        assert_eq!(most_in(&out, 2_000), 15, "a second, for calls that reach Riot up to a second late");
        assert_eq!(most_in(&out, 120_000), 80);
        assert_eq!(out.len(), 5 * 80);
    }

    #[test]
    fn web_pace_an_import_leaves_calls_for_visits() {
        let mut pace = Pace::default();
        assert_eq!(go_out(&mut pace, Kind::Import, 0, 60_000).len(), 70);
        assert_eq!(calls(&mut pace, 60_000, "bo", Kind::Visit, 10).granted, 10);
        assert_eq!(calls(&mut pace, 61_500, "bo", Kind::Visit, 1).granted, 0);
    }

    #[test]
    fn web_pace_says_when_to_ask_again() {
        let mut pace = Pace::default();
        for now in [0, 2_000, 4_000, 6_000, 8_000, 10_000, 12_000, 14_000] {
            assert_eq!(calls(&mut pace, now, "ana", Kind::Visit, 10).granted, 10);
        }
        assert_eq!(calls(&mut pace, 119_000, "ana", Kind::Visit, 1), GateAnswer { granted: 0, wait_ms: 1_000, ahead: 0 });
        assert_eq!(calls(&mut pace, 120_000, "ana", Kind::Visit, 1).granted, 1);
    }

    #[test]
    fn web_pace_imports_go_one_after_the_other_and_visits_first() {
        let mut pace = Pace::default();
        assert_eq!(calls(&mut pace, 0, "ana", Kind::Import, 10).granted, 10);
        let waiting = |granted, ahead| GateAnswer { granted, wait_ms: 15_000, ahead };
        assert_eq!(calls(&mut pace, 5_000, "bo", Kind::Import, 10), waiting(0, 1));
        assert_eq!(calls(&mut pace, 6_000, "cy", Kind::Import, 10), waiting(0, 2));
        assert_eq!(calls(&mut pace, 7_000, "cy", Kind::Visit, 2).granted, 2);
        // Bo's own new games do not wait behind Bo's own import.
        assert_eq!(calls(&mut pace, 8_000, "bo", Kind::Visit, 1).granted, 1);
        assert_eq!(calls(&mut pace, 10_000, "ana", Kind::Import, 10).granted, 10);

        // Ana's games are in: the names of their players wait for everyone's import.
        assert_eq!(calls(&mut pace, 20_000, "ana", Kind::Names, 10), waiting(0, 2));
        assert_eq!(calls(&mut pace, 21_000, "bo", Kind::Import, 10).granted, 10);
        pace.ask(22_000, &GateAsk::Leave { player: "bo".into() });
        assert_eq!(calls(&mut pace, 23_000, "cy", Kind::Import, 10).granted, 10);
    }

    #[test]
    fn web_pace_a_place_gone_quiet_is_lost() {
        let mut pace = Pace::default();
        calls(&mut pace, 0, "ana", Kind::Import, 10);
        assert_eq!(calls(&mut pace, 359_999, "bo", Kind::Import, 1).ahead, 1);
        assert_eq!(calls(&mut pace, 360_000, "bo", Kind::Import, 1).granted, 1);
    }

    #[test]
    fn wsg_pace_apps_leave_start_gg_calls_for_the_web_and_nobody_waits_in_line() {
        let mut pace = Pace::default();
        let mut out = |now, kind, times| (0..times).map(|_| pace.ask(now, &GateAsk::Startgg { kind }).granted).sum::<usize>();
        assert_eq!(out(0, Kind::App, 50), 40);
        assert_eq!(out(10_000, Kind::Visit, 30), 20);
        assert_eq!((out(59_999, Kind::App, 1), out(59_999, Kind::Visit, 1)), (0, 0));
        assert_eq!(out(60_000, Kind::App, 50), 20, "the web's 20 still count");
        assert_eq!(pace.ask(60_000, &GateAsk::Startgg { kind: Kind::App }), GateAnswer { granted: 0, wait_ms: 10_000, ahead: 0 });
    }

    #[test]
    fn web_pace_too_many_calls_stops_everyone_for_as_long_as_riot_says() {
        let mut pace = Pace::default();
        pace.ask(0, &GateAsk::Blocked { for_ms: Some(12_000) });
        assert_eq!(calls(&mut pace, 1_000, "ana", Kind::Visit, 1), GateAnswer { granted: 0, wait_ms: 11_000, ahead: 0 });
        assert_eq!(calls(&mut pace, 12_000, "ana", Kind::Visit, 1).granted, 1);
        pace.ask(20_000, &GateAsk::Blocked { for_ms: None });
        assert_eq!(calls(&mut pace, 29_999, "ana", Kind::Visit, 1).granted, 0);
    }
}
