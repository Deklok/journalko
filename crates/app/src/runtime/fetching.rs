//! Fetch jobs: one attempt at a time, results written to `raw/` before anything decodes them.

use journal_core::ids::{GameId, LogTime};
use journal_core::machine::fetch::{step, FetchEffect, FetchInput, FetchState, GiveUp, Outcome, CLIENT_RECHECK_MS};
use journal_sources::riot::FetchResult;
use journal_store::journal::{AnomalyClass, SummaryState};
use journal_store::pipeline::{apply_summary, job_summary_state};
use journal_store::rawfiles::write_if_absent;
use journal_store::state::Job;
use journal_store::Result;

use super::{journal_of, Event, FetchOrder, Runtime};
use crate::trouble::{self, Kind};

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
        let (state, effects) = step(job.state, job.ended_at, FetchInput::Finished { now, outcome: result.outcome });
        self.note_effects(game, now, effects, wakes)?;
        if result.outcome == Outcome::NoClient {
            // The client is not answering: no other job probes it before the re-check time.
            self.client_silent_until = Some(LogTime(now.0 + CLIENT_RECHECK_MS));
        } else {
            self.client_silent_until = None;
        }
        self.state.save_job(game, &state)?;
        self.mark_changed();
        // Only a live fetch notes trouble: a rebuild re-reading old files never passes here.
        match state {
            // Code 0 is the app's own refusal (an address off its allowlist), not Riot's.
            FetchState::GaveUp(GiveUp::Rejected(code)) if code != 0 => trouble::note(self.trouble, Kind::Rejected(code)),
            FetchState::GaveUp(GiveUp::Region) => trouble::note(self.trouble, Kind::Region),
            _ => {}
        }
        if state == FetchState::Done {
            if self.apply_done(game)? == SummaryState::Unreadable {
                trouble::note(self.trouble, Kind::Unreadable);
            }
        } else {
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
                return Ok(Some(FetchOrder { game: job.game, region: job.region }));
            }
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
