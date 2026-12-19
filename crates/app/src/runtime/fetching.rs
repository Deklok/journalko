//! Fetch jobs: one attempt at a time, results written to `raw/` before anything decodes them.

use std::collections::{HashMap, VecDeque};

use journal_core::ids::{GameId, LogTime};
use journal_core::machine::fetch::{
    step, FetchEffect, FetchInput, FetchState, GiveUp, Outcome, CLIENT_RECHECK_MS, GIVE_UP_AFTER_MS,
};
use journal_sources::riot::FetchResult;
use journal_store::journal::{AnomalyClass, SummaryState};
use journal_store::pipeline::{apply_summary, job_summary_state};
use journal_store::rawfiles::write_if_absent;
use journal_store::state::{Job, StateDb};
use journal_store::Result;

use super::{journal_of, Event, FetchOrder, Runtime};
use crate::trouble::{self, Kind};

/// This app run's last tries (`FetchInput::Retry`) for games given up as too old or region.
#[derive(Debug, Default)]
pub(super) struct Retries {
    /// Not taken yet, oldest first, with the stored count. Read once at start, so each game is
    /// taken at most once per run, whatever its try ends in.
    waiting: VecDeque<(Job, u8)>,
    /// Taken this run, with the give-up each one had.
    taken: HashMap<GameId, GiveUp>,
    saved: usize,
    reported: bool,
}

impl Retries {
    pub(super) fn load(state: &StateDb, now: LogTime) -> Result<Retries> {
        let mut waiting = state.retry_candidates()?;
        // An open job that passed 24 h while the app was closed turns `TooOld` only at this start's first tick, after
        // this list is read: it joins now, or its one try would wait for the start after next.
        for job in state.open_jobs()? {
            let (FetchState::Scheduled { requests, .. } | FetchState::WaitingForClient { requests }) = job.state else { continue };
            if now.0 >= job.ended_at.0 + GIVE_UP_AFTER_MS {
                waiting.push((job, requests));
            }
        }
        waiting.sort_by(|(a, _), (b, _)| (a.ended_at, &a.game).cmp(&(b.ended_at, &b.game)));
        Ok(Retries { waiting: waiting.into(), ..Retries::default() })
    }
}

impl Runtime {
    pub(super) fn fetch_in_flight(&self) -> Result<bool> {
        Ok(self.state.open_jobs()?.iter().any(|j| matches!(j.state, FetchState::InFlight { .. })))
    }

    /// Records what a machine asked for. Only `WakeAt` and `Anomaly` need anything done here.
    fn note_effects(
        &mut self,
        game: &GameId,
        now: LogTime,
        effects: Vec<FetchEffect>,
        wakes: &mut Vec<LogTime>,
    ) -> Result<bool> {
        let mut start = false;
        for effect in effects {
            match effect {
                FetchEffect::Start => start = true,
                FetchEffect::WakeAt(at) => wakes.push(at),
                FetchEffect::Anomaly { state, input } => {
                    self.mark_changed();
                    journal_of(&mut self.journal)?.add_anomaly(
                        &format!("fetch:{}", game.0),
                        now.0,
                        0,
                        now,
                        AnomalyClass::Summary,
                        "fetch",
                        state,
                        &input,
                    )?;
                    self.events.push(Event::FetchAnomaly { game: game.clone(), state, input });
                }
            }
        }
        Ok(start)
    }

    /// An attempt ended. Its bytes go to `raw/` first, as served.
    pub(super) fn finish_fetch(
        &mut self,
        game: &GameId,
        result: FetchResult,
        now: LogTime,
        wakes: &mut Vec<LogTime>,
    ) -> Result<()> {
        let Some(job) = self.state.job(game)? else { return Ok(()) };
        if !matches!(job.state, FetchState::InFlight { .. }) {
            return Ok(());
        }
        if let Some(puuid) = &result.self_puuid {
            self.state.add_identity(puuid, now)?;
        }
        if let Some(body) = &result.body {
            write_if_absent(&self.places.data.summary(game), body)?;
        }
        let requests = match job.state {
            FetchState::InFlight { requests } => requests,
            FetchState::Scheduled { requests, .. } | FetchState::WaitingForClient { requests } => requests,
            FetchState::Done | FetchState::GaveUp(_) => 0,
        };
        self.events.push(Event::FetchFinished {
            game: game.clone(),
            outcome: result.outcome,
            requests,
            region: job.region.clone(),
            lookup_host: result.lookup_host.clone(),
            client_region: result.client_region.clone(),
            download_host: result.download_host.clone(),
        });
        let (mut state, effects) = step(job.state, job.ended_at, FetchInput::Finished { now, outcome: result.outcome });
        self.note_effects(game, now, effects, wakes)?;
        let retried = self.retries.taken.get(game).copied();
        // A retry held back for another server answered with the client's region: the client is fine.
        let held_back = retried.is_some() && result.outcome == Outcome::NoClient && result.client_region.is_some();
        if result.outcome == Outcome::NoClient && !held_back {
            // The client is not answering: no other job probes it before the re-check time.
            self.client_silent_until = Some(LogTime(now.0 + CLIENT_RECHECK_MS));
        } else {
            self.client_silent_until = None;
        }
        match (retried, &state) {
            // A retry given back returns to its give-up with the attempt given back, never to a live attempt that
            // would skip the same-server rule: it is tried at the next start.
            (Some(why), &FetchState::Scheduled { requests, .. }) => {
                state = FetchState::GaveUp(why);
                self.state.save_given_up(game, why, requests)?;
            }
            _ => self.state.save_job(game, &state)?,
        }
        self.mark_changed();
        let done = state == FetchState::Done;
        let unreadable = done && self.apply_done(game)? == SummaryState::Unreadable;
        if retried.is_some() {
            // A retried game raises no strip: it is a last try at an old game, not a live one going wrong.
            self.retries.saved += usize::from(done && !unreadable);
        } else {
            // Only a live fetch notes trouble: a rebuild re-reading old files never passes here.
            match state {
                // Code 0 is the app's own refusal (an address off its allowlist), not Riot's.
                FetchState::GaveUp(GiveUp::Rejected(code)) if code != 0 => trouble::note(self.trouble, Kind::Rejected(code)),
                FetchState::GaveUp(GiveUp::Region) => trouble::note(self.trouble, Kind::Region),
                _ if unreadable => trouble::note(self.trouble, Kind::Unreadable),
                _ => {}
            }
        }
        if !done {
            journal_of(&mut self.journal)?.set_summary_state(game, job_summary_state(&state))?;
            self.note_given_up(&state);
        }
        Ok(())
    }

    /// The site may have the stats this PC does not get.
    fn note_given_up(&mut self, state: &FetchState) {
        self.past_due |= matches!(state, FetchState::GaveUp(_));
    }

    /// Puts a finished game's summary into the journal.
    fn apply_done(&mut self, game: &GameId) -> Result<SummaryState> {
        self.mark_changed();
        let identities = self.state.identities()?;
        apply_summary(journal_of(&mut self.journal)?, &self.places.data, game, &identities, &self.roster)
    }

    /// Asks each open job, oldest first, whether it is time. Stops at the first attempt to start.
    /// While an attempt is in flight nothing is asked, and after a client that did not answer
    /// nothing is asked for a minute, however many jobs wait: one attempt a minute is the probe.
    pub(super) fn schedule(&mut self, now: LogTime, wakes: &mut Vec<LogTime>) -> Result<Option<FetchOrder>> {
        let mut jobs = self.state.open_jobs()?;
        if jobs.iter().any(|j| matches!(j.state, FetchState::InFlight { .. })) {
            return Ok(None);
        }
        if let Some(until) = self.client_silent_until {
            if now < until {
                wakes.push(until);
                return Ok(None);
            }
            self.client_silent_until = None;
        }
        jobs.sort_by_key(|j| (waiting_since(j), j.game.clone()));
        let client_present = !jobs.is_empty() && self.riot.client_present();
        for job in jobs {
            let (mut state, effects) = step(job.state.clone(), job.ended_at, FetchInput::Tick { now, client_present });
            let mut start = self.note_effects(&job.game, now, effects, wakes)?;
            if start && self.places.data.summary(&job.game).exists() {
                // The bytes are already on disk (a result that arrived late): finish the job as
                // saved before the attempt is counted, and make no request.
                state = step(state, job.ended_at, FetchInput::Finished { now, outcome: Outcome::Saved }).0;
                start = false;
            }
            if state != job.state {
                self.mark_changed();
            }
            if state == FetchState::Done && state != job.state {
                self.state.save_job(&job.game, &state)?;
                // A live result kept on disk while the watcher restarted: as live as `finish_fetch`.
                if self.apply_done(&job.game)? == SummaryState::Unreadable {
                    trouble::note(self.trouble, Kind::Unreadable);
                }
            } else if state != job.state {
                // The journal first: an error there must not cost a counted attempt.
                journal_of(&mut self.journal)?.set_summary_state(&job.game, job_summary_state(&state))?;
                self.state.save_job(&job.game, &state)?;
                self.note_given_up(&state);
            }
            if start {
                return Ok(Some(FetchOrder { game: job.game, region: job.region, retry: false }));
            }
        }
        self.take_retry()
    }

    /// Called only when no attempt is in flight, none is starting and the client is not in its
    /// silent minute. Takes the next waiting game whose stats are still missing; once none waits,
    /// says once how this start's tries went.
    fn take_retry(&mut self) -> Result<Option<FetchOrder>> {
        if !self.retries.waiting.is_empty() && !self.riot.client_present() {
            return Ok(None);
        }
        while let Some((loaded, requests)) = self.retries.waiting.pop_front() {
            // As it is now: an open job loaded at start has given up since, and a set dropped as training took its job.
            let Some(job) = self.state.job(&loaded.game)? else { continue };
            let FetchState::GaveUp(why) = job.state else { continue };
            if journal_of(&mut self.journal)?.is_recorded(&job.game)? {
                continue;
            }
            let (state, effects) = step(job.state, job.ended_at, FetchInput::Retry { requests });
            if !effects.contains(&FetchEffect::Start) {
                continue;
            }
            journal_of(&mut self.journal)?.set_summary_state(&job.game, job_summary_state(&state))?;
            self.state.save_job(&job.game, &state)?;
            self.mark_changed();
            self.retries.taken.insert(job.game.clone(), why);
            return Ok(Some(FetchOrder { game: job.game, region: job.region, retry: true }));
        }
        if !self.retries.reported {
            self.retries.reported = true;
            self.events.push(Event::RetryRound { games: self.retries.taken.len(), saved: self.retries.saved });
        }
        Ok(None)
    }
}

/// `due` of a scheduled job, else when the game ended.
fn waiting_since(job: &Job) -> i64 {
    match job.state {
        FetchState::Scheduled { due, .. } => due.0,
        FetchState::WaitingForClient { .. }
        | FetchState::InFlight { .. }
        | FetchState::Done
        | FetchState::GaveUp(_) => job.ended_at.0,
    }
}
