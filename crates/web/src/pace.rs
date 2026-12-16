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

/// The Personal key: Riot allows 100 and 20. The key's short limit is for one second. Two here, because a call reaches Riot up to a
/// second after it was let out: with one, the end of one batch and the start of the next arrive together.
const PERSONAL: [Window; 2] =
    [Window { length_ms: 120_000, most: 80, for_visits: 10 }, Window { length_ms: 2_000, most: 15, for_visits: 5 }];
/// The Production key: Riot allows 30,000 and 500; these are 80% of them.
const PRODUCTION: [Window; 2] =
    [Window { length_ms: 600_000, most: 24_000, for_visits: 2_000 }, Window { length_ms: 10_000, most: 400, for_visits: 50 }];
/// start.gg allows 80.
const STARTGG: [Window; 1] = [Window { length_ms: 60_000, most: 60, for_visits: 20 }];
/// The longest anyone is told to wait before asking again.
const ASK_AGAIN_MS: i64 = 15_000;
/// When Riot says "too many calls" and not for how long.
const BLOCKED_MS: i64 = 10_000;
const SECOND_MS: i64 = 1_000;
/// Where the gate keeps its `Pace`. What `pace` holds is one entry per call and does not parse.
pub const STORED_AS: &str = "pace-2";

/// Which Riot key the site holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Personal,
    Production,
}

impl KeyKind {
    /// From `LOGIN` and `RIOT_KEY_KIND`: the Production windows only for the pair that holds that key, the Personal
    /// ones for anything else.
    pub fn of(login: &str, key_kind: &str) -> KeyKind {
        match crate::rso::switched(login, key_kind) {
            Ok(crate::rso::Login::Riot) => KeyKind::Production,
            _ => KeyKind::Personal,
        }
    }

    /// The longest first.
    fn windows(self) -> &'static [Window; 2] {
        match self {
            KeyKind::Personal => &PERSONAL,
            KeyKind::Production => &PRODUCTION,
        }
    }
}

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
    /// How many calls went out in each second, by the second's start, oldest first. A second counts until its last millisecond
    /// leaves a window, so a window never holds more calls than it counts.
    seconds: Vec<(i64, usize)>,
    blocked_until: i64,
    line: Vec<Place>,
}

impl Pace {
    pub fn ask(&mut self, now: i64, key: KeyKind, ask: &GateAsk) -> GateAnswer {
        match ask {
            GateAsk::Calls { player, kind, count } => return self.calls(now, key.windows(), player, *kind, *count),
            GateAsk::Startgg { kind } => {
                self.forget(now, &STARTGG[0]);
                let wait_ms = self.wait_ms(now, *kind, &STARTGG);
                if wait_ms == 0 {
                    self.went_out(now, 1);
                }
                return GateAnswer { granted: usize::from(wait_ms == 0), wait_ms, ahead: 0 };
            }
            GateAsk::Leave { player } => self.line.retain(|p| p.player != *player),
            GateAsk::Blocked { for_ms } => self.blocked_until = self.blocked_until.max(now + for_ms.unwrap_or(BLOCKED_MS)),
        }
        GateAnswer::default()
    }

    fn calls(&mut self, now: i64, windows: &[Window], player: &str, kind: Kind, count: usize) -> GateAnswer {
        self.forget(now, &windows[0]);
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

        let wait_ms = self.wait_ms(now, kind, windows);
        if at > 0 || wait_ms > 0 {
            let wait_ms = if at > 0 { ASK_AGAIN_MS } else { wait_ms.min(ASK_AGAIN_MS) };
            return GateAnswer { granted: 0, wait_ms, ahead };
        }
        let granted = count.min(windows.iter().map(|window| self.free(now, kind, window)).min().unwrap_or(0));
        self.went_out(now, granted);
        if kind == Kind::Visit && granted == count {
            self.line.remove(at);
        }
        GateAnswer { granted, wait_ms: 0, ahead }
    }

    fn most(kind: Kind, window: &Window) -> usize {
        if kind == Kind::Visit { window.most } else { window.most - window.for_visits }
    }

    fn went_out(&mut self, now: i64, count: usize) {
        let second = now - now.rem_euclid(SECOND_MS);
        match self.seconds.last_mut() {
            Some((last, calls)) if *last == second => *calls += count,
            _ if count > 0 => self.seconds.push((second, count)),
            _ => {}
        }
    }

    /// The first moment `second` no longer counts in `window`.
    fn leaves(second: i64, window: &Window) -> i64 {
        second + SECOND_MS - 1 + window.length_ms
    }

    fn forget(&mut self, now: i64, longest: &Window) {
        self.seconds.retain(|(second, _)| now < Pace::leaves(*second, longest));
    }

    fn in_window<'a>(&'a self, now: i64, window: &'a Window) -> impl Iterator<Item = &'a (i64, usize)> {
        self.seconds.iter().filter(move |(second, _)| now < Pace::leaves(*second, window))
    }

    fn free(&self, now: i64, kind: Kind, window: &Window) -> usize {
        let used: usize = self.in_window(now, window).map(|(_, calls)| calls).sum();
        Pace::most(kind, window).saturating_sub(used)
    }

    /// Until one call may go out.
    fn wait_ms(&self, now: i64, kind: Kind, windows: &[Window]) -> i64 {
        let until_free = |window: &Window| {
            let used: usize = self.in_window(now, window).map(|(_, calls)| calls).sum();
            // This many must leave the window; `seconds` is in order.
            let over = (used + 1).saturating_sub(Pace::most(kind, window));
            let mut left = 0;
            self.in_window(now, window)
                .find(|(_, calls)| {
                    left += calls;
                    over > 0 && left >= over
                })
                .map_or(0, |(second, _)| Pace::leaves(*second, window) - now)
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

    fn calls_with(pace: &mut Pace, key: KeyKind, now: i64, player: &str, kind: Kind, count: usize) -> GateAnswer {
        pace.ask(now, key, &GateAsk::Calls { player: player.into(), kind, count })
    }

    fn calls(pace: &mut Pace, now: i64, player: &str, kind: Kind, count: usize) -> GateAnswer {
        calls_with(pace, KeyKind::Personal, now, player, kind, count)
    }

    /// Every call a player gets out of `pace` from `from` to `to`, asking for 10 every 100 ms.
    fn go_out_with(pace: &mut Pace, key: KeyKind, kind: Kind, from: i64, to: i64) -> Vec<i64> {
        let mut out = Vec::new();
        for now in (from..to).step_by(100) {
            let granted = calls_with(pace, key, now, "ana", kind, 10).granted;
            out.extend(std::iter::repeat_n(now, granted));
        }
        out
    }

    fn go_out(pace: &mut Pace, kind: Kind, from: i64, to: i64) -> Vec<i64> {
        go_out_with(pace, KeyKind::Personal, kind, from, to)
    }

    /// The most calls in any `length` ms; `out` is in order.
    fn most_in(out: &[i64], length: i64) -> usize {
        let mut first = 0;
        (0..out.len())
            .map(|last| {
                while out[last] - out[first] >= length {
                    first += 1;
                }
                last + 1 - first
            })
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn pace_kind_production_windows_hold_400_in_ten_seconds() {
        let mut pace = Pace::default();
        assert_eq!(calls_with(&mut pace, KeyKind::Production, 0, "ana", Kind::Visit, 400).granted, 400, "PACE-kind");
        let next = calls_with(&mut pace, KeyKind::Production, 500, "ana", Kind::Visit, 1);
        assert_eq!(next, GateAnswer { granted: 0, wait_ms: 10_499, ahead: 0 }, "PACE-kind: until the first second leaves 10 s");
        assert_eq!(calls_with(&mut pace, KeyKind::Production, 10_999, "ana", Kind::Visit, 1).granted, 1);
        let mut pace = Pace::default();
        assert_eq!(calls_with(&mut pace, KeyKind::Production, 0, "ana", Kind::Import, 400).granted, 350, "PACE-kind: 50 for visits");
        assert_eq!(calls_with(&mut Pace::default(), KeyKind::Personal, 0, "bo", Kind::Visit, 400).granted, 15);
        assert_eq!(KeyKind::of("riot", "production"), KeyKind::Production);
        for (login, key_kind) in [("access", "production"), ("access", "personal"), ("riot", "personal"), ("", "")] {
            assert_eq!(KeyKind::of(login, key_kind), KeyKind::Personal, "PACE-kind: a mixed pair keeps the Personal windows");
        }
    }

    #[test]
    fn pace_count_never_more_than_a_window_and_late_by_a_second_at_most() {
        let personal = go_out(&mut Pace::default(), Kind::Visit, 0, 600_000);
        assert_eq!(personal.len(), 5 * 80, "PACE-count: as many as counting each call");
        let production = go_out_with(&mut Pace::default(), KeyKind::Production, Kind::Visit, 0, 600_000);
        assert_eq!(most_in(&production, 10_000), 400, "PACE-count");
        assert!(most_in(&production, 600_000) <= 24_000, "PACE-count");
        assert!(production.len() >= 54 * 400, "PACE-count: 400 every 11 s at least, {}", production.len());
    }

    #[test]
    fn pace_old_the_old_stored_pace_is_never_read() {
        let old = r#"{"calls":[1,2],"blocked_until":0,"line":[]}"#;
        assert!(serde_json::from_str::<Pace>(old).is_err(), "PACE-old: the old form does not parse");
        assert_ne!(STORED_AS, "pace", "PACE-old: not under the old key");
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
        for now in [0, 3_000, 6_000, 9_000, 12_000, 15_000, 18_000, 21_000] {
            assert_eq!(calls(&mut pace, now, "ana", Kind::Visit, 10).granted, 10);
        }
        assert_eq!(calls(&mut pace, 120_000, "ana", Kind::Visit, 1), GateAnswer { granted: 0, wait_ms: 999, ahead: 0 });
        assert_eq!(calls(&mut pace, 120_999, "ana", Kind::Visit, 1).granted, 1);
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
        assert_eq!(calls(&mut pace, 11_000, "ana", Kind::Import, 10).granted, 10);

        // Ana's games are in: the names of their players wait for everyone's import.
        assert_eq!(calls(&mut pace, 20_000, "ana", Kind::Names, 10), waiting(0, 2));
        assert_eq!(calls(&mut pace, 21_000, "bo", Kind::Import, 10).granted, 10);
        pace.ask(22_000, KeyKind::Personal, &GateAsk::Leave { player: "bo".into() });
        assert_eq!(calls(&mut pace, 24_000, "cy", Kind::Import, 10).granted, 10);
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
        let mut out =
            |now, kind, times| (0..times).map(|_| pace.ask(now, KeyKind::Personal, &GateAsk::Startgg { kind }).granted).sum::<usize>();
        assert_eq!(out(0, Kind::App, 50), 40);
        assert_eq!(out(10_000, Kind::Visit, 30), 20);
        assert_eq!((out(59_999, Kind::App, 1), out(59_999, Kind::Visit, 1)), (0, 0));
        assert_eq!(out(61_000, Kind::App, 50), 20, "the web's 20 still count");
        let next = pace.ask(61_000, KeyKind::Personal, &GateAsk::Startgg { kind: Kind::App });
        assert_eq!(next, GateAnswer { granted: 0, wait_ms: 9_999, ahead: 0 });
    }

    #[test]
    fn web_pace_too_many_calls_stops_everyone_for_as_long_as_riot_says() {
        let mut pace = Pace::default();
        pace.ask(0, KeyKind::Personal, &GateAsk::Blocked { for_ms: Some(12_000) });
        assert_eq!(calls(&mut pace, 1_000, "ana", Kind::Visit, 1), GateAnswer { granted: 0, wait_ms: 11_000, ahead: 0 });
        assert_eq!(calls(&mut pace, 12_000, "ana", Kind::Visit, 1).granted, 1);
        pace.ask(20_000, KeyKind::Personal, &GateAsk::Blocked { for_ms: None });
        assert_eq!(calls(&mut pace, 29_999, "ana", Kind::Visit, 1).granted, 0);
    }
}
