//! Fetch machine: decides, for one finished game, when a fetch attempt may start, when to wait
//! and when to give up. `step` is pure: there is no clock and no IO, the time arrives in the input.
//! The transition table in `docs/machines/fetch.md` is generated from it by the
//! `fetch_transition_table_matches_docs` test.

use serde::Serialize;

use crate::ids::LogTime;

/// Seconds after the game ended at which attempt 1, 2, ... 5 become due.
pub const SLOTS_S: [i64; 5] = [15, 45, 120, 300, 900];
/// At most this many attempts per game, ever.
pub const MAX_REQUESTS: u8 = 5;
/// A game older than this is not fetched any more.
pub const GIVE_UP_AFTER_MS: i64 = 24 * 3600 * 1000;
/// While the Riot Client is not running or not answering, look again after this long.
pub const CLIENT_RECHECK_MS: i64 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum FetchState {
    /// `requests` = attempts already counted.
    Scheduled { requests: u8, due: LogTime },
    WaitingForClient { requests: u8 },
    /// `requests` includes the running attempt.
    InFlight { requests: u8 },
    Done,
    GaveUp(GiveUp),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum GiveUp {
    TooOld,
    OutOfAttempts,
    Rejected(u16),
    Region,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Outcome {
    Saved,
    NotPublished,
    Unauthorized,
    ServerError,
    Unreachable,
    /// 0 = the download address was refused by our own allowlist.
    Rejected(u16),
    NoClient,
    UnsupportedRegion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchInput {
    Tick { now: LogTime, client_present: bool },
    Finished { now: LogTime, outcome: Outcome },
    Restarted,
    /// One last try for a game given up as `TooOld` or `Region`, at a later start. `requests` is the
    /// stored count, which `GaveUp` does not carry.
    Retry { requests: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchEffect {
    Start,
    WakeAt(LogTime),
    Anomaly { state: &'static str, input: String },
}

/// A new job: the first attempt is due 15 s after the game ended.
pub fn new_job(ended_at: LogTime) -> FetchState {
    FetchState::Scheduled { requests: 0, due: LogTime(ended_at.0 + SLOTS_S[0] * 1000) }
}

pub fn step(state: FetchState, ended_at: LogTime, input: FetchInput) -> (FetchState, Vec<FetchEffect>) {
    let give_up_at = LogTime(ended_at.0 + GIVE_UP_AFTER_MS);
    let slot = |requests: u8| LogTime(ended_at.0 + SLOTS_S[usize::from(requests).min(SLOTS_S.len() - 1)] * 1000);
    match (state, input) {
        (FetchState::Scheduled { requests, due }, FetchInput::Tick { now, client_present }) => {
            if now >= give_up_at {
                (FetchState::GaveUp(GiveUp::TooOld), vec![])
            } else if now < due {
                (FetchState::Scheduled { requests, due }, vec![FetchEffect::WakeAt(due)])
            } else if requests >= MAX_REQUESTS {
                // Cannot happen from `new_job`; guards a state loaded from disk.
                (FetchState::GaveUp(GiveUp::OutOfAttempts), vec![])
            } else if client_present {
                (FetchState::InFlight { requests: requests + 1 }, vec![FetchEffect::Start])
            } else {
                (FetchState::WaitingForClient { requests }, vec![FetchEffect::WakeAt(give_up_at)])
            }
        }
        (FetchState::WaitingForClient { requests }, FetchInput::Tick { now, client_present }) => {
            if now >= give_up_at {
                (FetchState::GaveUp(GiveUp::TooOld), vec![])
            } else if requests >= MAX_REQUESTS {
                (FetchState::GaveUp(GiveUp::OutOfAttempts), vec![])
            } else if client_present {
                (FetchState::InFlight { requests: requests + 1 }, vec![FetchEffect::Start])
            } else {
                (FetchState::WaitingForClient { requests }, vec![FetchEffect::WakeAt(give_up_at)])
            }
        }
        (FetchState::InFlight { requests }, FetchInput::Tick { .. }) => (FetchState::InFlight { requests }, vec![]),
        (FetchState::Done, FetchInput::Tick { .. }) => (FetchState::Done, vec![]),
        (FetchState::GaveUp(why), FetchInput::Tick { .. }) => (FetchState::GaveUp(why), vec![]),

        (FetchState::InFlight { requests }, FetchInput::Finished { now, outcome }) => match outcome {
            Outcome::Saved => (FetchState::Done, vec![]),
            Outcome::NotPublished | Outcome::Unauthorized | Outcome::ServerError | Outcome::Unreachable => {
                if requests < MAX_REQUESTS {
                    let due = LogTime(now.0.max(slot(requests).0));
                    (FetchState::Scheduled { requests, due }, vec![FetchEffect::WakeAt(due)])
                } else {
                    (FetchState::GaveUp(GiveUp::OutOfAttempts), vec![])
                }
            }
            Outcome::Rejected(code) => (FetchState::GaveUp(GiveUp::Rejected(code)), vec![]),
            Outcome::UnsupportedRegion => (FetchState::GaveUp(GiveUp::Region), vec![]),
            Outcome::NoClient => {
                // The attempt is given back, but not retried before the re-check time: a client that
                // is present and not answering must not cause attempts back to back.
                let due = LogTime(now.0 + CLIENT_RECHECK_MS);
                (FetchState::Scheduled { requests: requests.saturating_sub(1), due }, vec![FetchEffect::WakeAt(due)])
            }
        },
        (state @ (FetchState::Scheduled { .. } | FetchState::WaitingForClient { .. }), input @ FetchInput::Finished { .. })
        | (state @ (FetchState::Done | FetchState::GaveUp(_)), input @ FetchInput::Finished { .. }) => {
            let name = state_name(&state);
            (state, vec![FetchEffect::Anomaly { state: name, input: format!("{input:?}") }])
        }

        (FetchState::InFlight { requests }, FetchInput::Restarted) => {
            if requests < MAX_REQUESTS {
                (FetchState::Scheduled { requests, due: slot(requests) }, vec![])
            } else {
                (FetchState::GaveUp(GiveUp::OutOfAttempts), vec![])
            }
        }
        (state @ (FetchState::Scheduled { .. } | FetchState::WaitingForClient { .. }), FetchInput::Restarted)
        | (state @ (FetchState::Done | FetchState::GaveUp(_)), FetchInput::Restarted) => (state, vec![]),

        // The count jumps to the last attempt, so any end but `NoClient` closes the job for good.
        (FetchState::GaveUp(GiveUp::TooOld | GiveUp::Region), FetchInput::Retry { requests }) if requests < MAX_REQUESTS => {
            (FetchState::InFlight { requests: MAX_REQUESTS }, vec![FetchEffect::Start])
        }
        (state, FetchInput::Retry { .. }) => (state, vec![]),
    }
}

fn state_name(state: &FetchState) -> &'static str {
    match state {
        FetchState::Scheduled { .. } => "Scheduled",
        FetchState::WaitingForClient { .. } => "WaitingForClient",
        FetchState::InFlight { .. } => "InFlight",
        FetchState::Done => "Done",
        FetchState::GaveUp(_) => "GaveUp",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDED: LogTime = LogTime(0);

    fn t(ms: i64) -> LogTime {
        LogTime(ms)
    }
    fn tick(ms: i64, client_present: bool) -> FetchInput {
        FetchInput::Tick { now: t(ms), client_present }
    }
    fn fin(ms: i64, outcome: Outcome) -> FetchInput {
        FetchInput::Finished { now: t(ms), outcome }
    }
    fn sched(requests: u8, due: i64) -> FetchState {
        FetchState::Scheduled { requests, due: t(due) }
    }
    fn go(state: FetchState, input: FetchInput) -> (FetchState, Vec<FetchEffect>) {
        step(state, ENDED, input)
    }
    const OLD: i64 = GIVE_UP_AFTER_MS;
    const RETRIES: [Outcome; 4] =
        [Outcome::NotPublished, Outcome::Unauthorized, Outcome::ServerError, Outcome::Unreachable];

    #[test]
    fn new_job_is_due_fifteen_seconds_after_the_end() {
        assert_eq!(new_job(t(1_000)), sched(0, 16_000));
    }

    #[test]
    fn scheduled_and_waiting_tick_when_old_gives_up() {
        for state in [sched(1, 45_000), FetchState::WaitingForClient { requests: 1 }] {
            for present in [true, false] {
                assert_eq!(go(state.clone(), tick(OLD, present)), (FetchState::GaveUp(GiveUp::TooOld), vec![]));
            }
        }
        // One millisecond short of a day is not old.
        assert_ne!(go(sched(1, 45_000), tick(OLD - 1, true)).0, FetchState::GaveUp(GiveUp::TooOld));
    }

    #[test]
    fn scheduled_tick_before_due_waits() {
        assert_eq!(go(sched(1, 45_000), tick(44_999, true)), (sched(1, 45_000), vec![FetchEffect::WakeAt(t(45_000))]));
    }

    #[test]
    fn scheduled_tick_due_with_client_starts() {
        assert_eq!(
            go(sched(1, 45_000), tick(45_000, true)),
            (FetchState::InFlight { requests: 2 }, vec![FetchEffect::Start])
        );
    }

    #[test]
    fn scheduled_tick_due_without_client_waits_for_it() {
        assert_eq!(
            go(sched(1, 45_000), tick(45_000, false)),
            (FetchState::WaitingForClient { requests: 1 }, vec![FetchEffect::WakeAt(t(OLD))])
        );
    }

    #[test]
    fn waiting_tick_with_client_starts() {
        assert_eq!(
            go(FetchState::WaitingForClient { requests: 1 }, tick(50_000, true)),
            (FetchState::InFlight { requests: 2 }, vec![FetchEffect::Start])
        );
    }

    #[test]
    fn waiting_tick_without_client_keeps_waiting() {
        let s = FetchState::WaitingForClient { requests: 1 };
        assert_eq!(go(s.clone(), tick(50_000, false)), (s, vec![FetchEffect::WakeAt(t(OLD))]));
    }

    #[test]
    fn in_flight_tick_changes_nothing() {
        let s = FetchState::InFlight { requests: 2 };
        for present in [true, false] {
            assert_eq!(go(s.clone(), tick(50_000, present)), (s.clone(), vec![]));
        }
    }

    #[test]
    fn in_flight_saved_is_done() {
        assert_eq!(go(FetchState::InFlight { requests: 2 }, fin(50_000, Outcome::Saved)), (FetchState::Done, vec![]));
    }

    #[test]
    fn in_flight_retry_outcomes_schedule_the_next_slot() {
        for outcome in RETRIES {
            // Slot 2 (120 s) is later than now (50 s): wait for the slot.
            assert_eq!(
                go(FetchState::InFlight { requests: 2 }, fin(50_000, outcome)),
                (sched(2, 120_000), vec![FetchEffect::WakeAt(t(120_000))])
            );
            // The slot already passed: due now.
            assert_eq!(
                go(FetchState::InFlight { requests: 2 }, fin(500_000, outcome)),
                (sched(2, 500_000), vec![FetchEffect::WakeAt(t(500_000))])
            );
        }
    }

    #[test]
    fn in_flight_fifth_retry_gives_up() {
        for outcome in RETRIES {
            assert_eq!(
                go(FetchState::InFlight { requests: 5 }, fin(950_000, outcome)),
                (FetchState::GaveUp(GiveUp::OutOfAttempts), vec![])
            );
        }
    }

    #[test]
    fn in_flight_rejected_gives_up() {
        for code in [0, 403, 404] {
            assert_eq!(
                go(FetchState::InFlight { requests: 1 }, fin(20_000, Outcome::Rejected(code))),
                (FetchState::GaveUp(GiveUp::Rejected(code)), vec![])
            );
        }
    }

    #[test]
    fn in_flight_unsupported_region_gives_up() {
        assert_eq!(
            go(FetchState::InFlight { requests: 1 }, fin(20_000, Outcome::UnsupportedRegion)),
            (FetchState::GaveUp(GiveUp::Region), vec![])
        );
    }

    #[test]
    fn in_flight_no_client_gives_the_attempt_back() {
        assert_eq!(
            go(FetchState::InFlight { requests: 1 }, fin(20_000, Outcome::NoClient)),
            (sched(0, 80_000), vec![FetchEffect::WakeAt(t(80_000))])
        );
    }

    #[test]
    fn retry_which_only_a_too_old_or_region_give_up_with_attempts_left_goes_once_more() {
        for why in [GiveUp::Region, GiveUp::TooOld] {
            for used in 0..MAX_REQUESTS {
                assert_eq!(
                    go(FetchState::GaveUp(why), FetchInput::Retry { requests: used }),
                    (FetchState::InFlight { requests: MAX_REQUESTS }, vec![FetchEffect::Start]),
                    "RETRY-which: {why:?} with {used} used"
                );
            }
            let s = FetchState::GaveUp(why);
            assert_eq!(go(s.clone(), FetchInput::Retry { requests: MAX_REQUESTS }), (s, vec![]), "RETRY-which: {why:?} at 5");
        }
        for s in [
            FetchState::GaveUp(GiveUp::OutOfAttempts),
            FetchState::GaveUp(GiveUp::Rejected(403)),
            FetchState::Done,
            sched(1, 45_000),
            FetchState::WaitingForClient { requests: 1 },
            FetchState::InFlight { requests: 2 },
        ] {
            assert_eq!(go(s.clone(), FetchInput::Retry { requests: 1 }), (s, vec![]), "RETRY-which");
        }
        // After the retry, every end but no client closes the job; no client gives the attempt back.
        let retried = FetchState::InFlight { requests: MAX_REQUESTS };
        assert_eq!(go(retried.clone(), fin(OLD * 3, Outcome::NotPublished)).0, FetchState::GaveUp(GiveUp::OutOfAttempts), "RETRY-which");
        assert_eq!(go(retried.clone(), FetchInput::Restarted).0, FetchState::GaveUp(GiveUp::OutOfAttempts), "RETRY-which");
        assert_eq!(go(retried, fin(OLD * 3, Outcome::NoClient)).0, sched(MAX_REQUESTS - 1, OLD * 3 + CLIENT_RECHECK_MS));
    }

    #[test]
    fn in_flight_restart_reschedules_and_keeps_the_count() {
        assert_eq!(go(FetchState::InFlight { requests: 2 }, FetchInput::Restarted), (sched(2, 120_000), vec![]));
        assert_eq!(
            go(FetchState::InFlight { requests: 5 }, FetchInput::Restarted),
            (FetchState::GaveUp(GiveUp::OutOfAttempts), vec![])
        );
    }

    #[test]
    fn restart_leaves_every_other_state_alone() {
        for s in [
            sched(1, 45_000),
            FetchState::WaitingForClient { requests: 1 },
            FetchState::Done,
            FetchState::GaveUp(GiveUp::TooOld),
        ] {
            assert_eq!(go(s.clone(), FetchInput::Restarted), (s, vec![]));
        }
    }

    #[test]
    fn done_and_gave_up_ignore_ticks() {
        for s in [FetchState::Done, FetchState::GaveUp(GiveUp::Region)] {
            for present in [true, false] {
                assert_eq!(go(s.clone(), tick(OLD * 2, present)), (s.clone(), vec![]));
            }
        }
    }

    #[test]
    fn finished_without_an_attempt_is_an_anomaly() {
        for s in [
            sched(1, 45_000),
            FetchState::WaitingForClient { requests: 1 },
            FetchState::Done,
            FetchState::GaveUp(GiveUp::OutOfAttempts),
        ] {
            let (next, fx) = go(s.clone(), fin(50_000, Outcome::Saved));
            assert_eq!(next, s);
            assert!(matches!(fx.as_slice(), [FetchEffect::Anomaly { .. }]), "{fx:?}");
        }
    }

    #[test]
    fn five_misses_give_up_on_the_fifth_slot() {
        let mut state = new_job(ENDED);
        let mut starts = Vec::new();
        for slot_s in SLOTS_S {
            let due = slot_s * 1000;
            let (next, fx) = go(state, tick(due, true));
            if fx.contains(&FetchEffect::Start) {
                starts.push(due);
            }
            let (next, _) = go(next, fin(due + 1_000, Outcome::NotPublished));
            state = next;
        }
        assert_eq!(starts, vec![15_000, 45_000, 120_000, 300_000, 900_000]);
        assert_eq!(state, FetchState::GaveUp(GiveUp::OutOfAttempts));
    }

    #[test]
    fn a_night_without_the_client_costs_nothing() {
        let (state, _) = go(new_job(ENDED), tick(15_000, false));
        assert_eq!(state, FetchState::WaitingForClient { requests: 0 });
        let (state, fx) = go(state, tick(15_000 + 10 * 3600 * 1000, true));
        assert_eq!(state, FetchState::InFlight { requests: 1 });
        assert_eq!(fx, vec![FetchEffect::Start]);
        assert_eq!(go(state, fin(36_100_000, Outcome::Saved)).0, FetchState::Done);
    }

    #[test]
    fn no_client_gives_the_attempt_back() {
        let (state, fx) = go(FetchState::InFlight { requests: 1 }, fin(20_000, Outcome::NoClient));
        assert_eq!(state, sched(0, 20_000 + 60_000));
        assert_eq!(fx, vec![FetchEffect::WakeAt(t(20_000 + 60_000))]);
    }

    const LEGEND: &str = "\
One finished game has one fetch job. The job decides when the app may ask the remote service for the
game's result file, when to wait, and when to stop trying. The tables below are worked examples for
a game that ended at time 0, so every time reads as \"how long after the game ended\".

The rules behind them:

- The first attempt is due 15 s after the game ended. After a miss the next attempts are due at
  45 s, 2 min, 5 min and 15 min after the game ended (or right away if that moment already passed).
- At most 5 attempts per game, ever. An attempt that is lost because the app was closed still counts,
  because the request may have gone out. The one exception is an attempt that never started because
  the Riot Client was not running or did not answer: it is given back, and the next try waits at
  least a minute.
- A game older than 24 h is never fetched on the schedule above. The one exception is `Retry`.
- Only one attempt runs at a time across all games (the runtime enforces that, not this machine).

How to read the columns:

- **Input**: what happened. A `Tick` is the app asking \"is it time?\" and says what time it is and
  whether the Riot Client is running. `Finished` reports how an attempt ended. `Restarted` means
  the app was closed and opened again.
- **Next state**: what the job is in afterwards.
- **Effects**: what the machine asks the app to do. `(none)` means nothing.

States:

- `Scheduled(n used, due T)`: waiting for time T to try again. `n` attempts are already counted.
- `Waiting for client (n used)`: the attempt was due but the Riot Client is not running, so no attempt
  is counted. The job checks again when asked, and gives up after 24 h.
- `In flight (n used)`: an attempt is running right now; the count includes it.
- `Done`: the result file was saved.
- `Gave up (reason)`: the job stopped for good, except that `Retry` gives `too old` and `unsupported
  region` one last try. Reasons: `too old` (24 h passed), `out of attempts`
  (5 used), `rejected (code)` (the service refused for a reason retrying will not fix; code 0 means our
  own safety check refused the download address), `unsupported region` (the game's region is not served).

Inputs:

- `Tick at T, client running` / `Tick at T, no client`: the time is T and the Riot Client is (not) running.
- `Finished at T: saved`: the file was downloaded and stored.
- `Finished at T: not published yet`, `unauthorized`, `server error`, `unreachable`: ordinary failures.
  They all mean \"try again later\" (every attempt gets a fresh sign-in, so unauthorized is not special).
- `Finished at T: rejected (code)`: see `rejected` above.
- `Finished at T: no client`: the client was gone or did not answer when the attempt began; the attempt is given back and the job
  waits a minute before it may try again (`Scheduled`).
- `Finished at T: unsupported region`: see above.
- `Restarted`: the app was closed and reopened.
- `Retry (n used)`: at a later start, one last try for a game the app saw but never looked up (`too old`
  or `unsupported region`, fewer than 5 attempts used; `n` is the count stored with the job). It goes in
  flight with its count at 5, so whatever ends it, the game is not tried again; only `no client` gives
  the attempt back, as always. Every other state, and those two with 5 used, ignore it.

Effects:

- `Start`: begin an attempt now.
- `WakeAt(T)`: the app should call again at time T. Nothing needs to happen before then.
- `Anomaly`: an input the machine has no rule for in that state (for example a result for an attempt
  that is not running). Nothing changes and the anomaly is reported.
";

    fn time(ms: i64) -> String {
        if ms % 3_600_000 == 0 {
            format!("{} h", ms / 3_600_000)
        } else if ms % 60_000 == 0 {
            format!("{} min", ms / 60_000)
        } else if ms % 1000 == 0 {
            format!("{} s", ms / 1000)
        } else {
            format!("{ms} ms")
        }
    }

    fn state_label(s: &FetchState) -> String {
        match s {
            FetchState::Scheduled { requests, due } => format!("Scheduled({requests} used, due {})", time(due.0)),
            FetchState::WaitingForClient { requests } => format!("Waiting for client ({requests} used)"),
            FetchState::InFlight { requests } => format!("In flight ({requests} used)"),
            FetchState::Done => "Done".to_string(),
            FetchState::GaveUp(GiveUp::TooOld) => "Gave up (too old)".to_string(),
            FetchState::GaveUp(GiveUp::OutOfAttempts) => "Gave up (out of attempts)".to_string(),
            FetchState::GaveUp(GiveUp::Rejected(c)) => format!("Gave up (rejected {c})"),
            FetchState::GaveUp(GiveUp::Region) => "Gave up (unsupported region)".to_string(),
        }
    }

    fn effect_label(e: &FetchEffect) -> String {
        match e {
            FetchEffect::Start => "Start".to_string(),
            FetchEffect::WakeAt(at) => format!("WakeAt({})", time(at.0)),
            FetchEffect::Anomaly { .. } => "Anomaly".to_string(),
        }
    }

    fn outcome_label(o: Outcome) -> String {
        match o {
            Outcome::Saved => "saved".to_string(),
            Outcome::NotPublished => "not published yet".to_string(),
            Outcome::Unauthorized => "unauthorized".to_string(),
            Outcome::ServerError => "server error".to_string(),
            Outcome::Unreachable => "unreachable".to_string(),
            Outcome::Rejected(c) => format!("rejected ({c})"),
            Outcome::NoClient => "no client".to_string(),
            Outcome::UnsupportedRegion => "unsupported region".to_string(),
        }
    }

    fn input_label(i: &FetchInput) -> String {
        match i {
            FetchInput::Tick { now, client_present: true } => format!("Tick at {}, client running", time(now.0)),
            FetchInput::Tick { now, client_present: false } => format!("Tick at {}, no client", time(now.0)),
            FetchInput::Finished { now, outcome } => format!("Finished at {}: {}", time(now.0), outcome_label(*outcome)),
            FetchInput::Restarted => "Restarted".to_string(),
            FetchInput::Retry { requests } => format!("Retry ({requests} used)"),
        }
    }

    fn state_samples() -> Vec<FetchState> {
        vec![
            sched(0, 15_000),
            sched(1, 45_000),
            FetchState::WaitingForClient { requests: 1 },
            FetchState::InFlight { requests: 1 },
            FetchState::InFlight { requests: 2 },
            FetchState::InFlight { requests: 5 },
            FetchState::Done,
            FetchState::GaveUp(GiveUp::OutOfAttempts),
            FetchState::GaveUp(GiveUp::TooOld),
            FetchState::GaveUp(GiveUp::Region),
        ]
    }

    fn input_samples() -> Vec<FetchInput> {
        let mut v = vec![
            tick(10_000, true),
            tick(60_000, true),
            tick(60_000, false),
            tick(OLD, true),
            tick(OLD, false),
        ];
        for outcome in [
            Outcome::Saved,
            Outcome::NotPublished,
            Outcome::Unauthorized,
            Outcome::ServerError,
            Outcome::Unreachable,
            Outcome::Rejected(404),
            Outcome::Rejected(0),
            Outcome::NoClient,
            Outcome::UnsupportedRegion,
        ] {
            v.push(fin(80_000, outcome));
        }
        v.push(FetchInput::Restarted);
        v.push(FetchInput::Retry { requests: 1 });
        v.push(FetchInput::Retry { requests: 5 });
        v
    }

    fn render_table() -> String {
        let mut out = String::new();
        out.push_str("# Fetch machine: transition table\n\n");
        out.push_str(
            "Generated from `crates/core/src/machine/fetch.rs` by the `fetch_transition_table_matches_docs` test. \
             Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.\n\n",
        );
        out.push_str(LEGEND);
        for state in state_samples() {
            out.push_str(&format!("\n## {}\n\n", state_label(&state)));
            out.push_str("| Input | Next state | Effects |\n|---|---|---|\n");
            for input in input_samples() {
                let label = input_label(&input);
                let (next, effects) = step(state.clone(), ENDED, input);
                let fx = if effects.is_empty() {
                    "(none)".to_string()
                } else {
                    effects.iter().map(effect_label).collect::<Vec<_>>().join(" + ")
                };
                out.push_str(&format!("| {label} | {} | {fx} |\n", state_label(&next)));
            }
        }
        out
    }

    #[test]
    fn fetch_transition_table_matches_docs() {
        let rendered = render_table();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/machines/fetch.md");
        if std::env::var("UPDATE_TABLES").as_deref() == Ok("1") {
            std::fs::write(&path, &rendered).unwrap();
            return;
        }
        let on_disk = std::fs::read_to_string(&path)
            .expect("docs/machines/fetch.md is missing: regenerate it (see the command in its first lines)")
            .replace("\r\n", "\n");
        assert_eq!(
            on_disk, rendered,
            "docs/machines/fetch.md is stale: regenerate it (see the command in its first lines)"
        );
    }
}
