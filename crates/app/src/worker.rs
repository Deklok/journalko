//! The threads that talk to the site: each does its turns on its own, so a slow server never holds up tracking, and sleeps
//! until its next one is due or it is woken.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::applog;
use crate::link::{MINUTE_MS, SECOND_MS};
use crate::runtime::{Clock, SystemClock};

/// Wakes the thread that takes `W`.
pub(crate) struct Handle<W>(Sender<W>);

impl<W> Handle<W> {
    pub(crate) fn poke(&self, why: W) {
        // Nobody listens only when the thread did not start, which was logged.
        let _ = self.0.send(why);
    }
}

/// Nothing happens where there is nowhere to send to: the thread was never started.
pub(crate) fn poke<W: Send + 'static>(app: &AppHandle, why: W) {
    if let Some(thread) = app.try_state::<Handle<W>>() {
        thread.poke(why);
    }
}

pub(crate) fn spawn<W: Send + 'static>(name: &'static str, turns: impl FnOnce(Receiver<W>) + Send + 'static) -> Handle<W> {
    let (tx, rx) = mpsc::channel();
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(move || turns(rx)) {
        applog::error(&format!("the {name} thread did not start: {:?}", e.kind()));
    }
    Handle(tx)
}

/// Until `next`, or `longest_ms` from `now`, until a wake other than `changed`, or until a minute after `now` once it was
/// that one: while a game is played the journal changes many times a minute. Answers all other wakes there were; `None`: the
/// app is gone.
pub(crate) fn sleep<W: PartialEq>(rx: &Receiver<W>, now: i64, next: Option<i64>, longest_ms: i64, changed: &W) -> Option<Vec<W>> {
    let mut until = next.map(|at| at.clamp(now + SECOND_MS, now + longest_ms));
    loop {
        let woken = match until {
            Some(at) => rx.recv_timeout(Duration::from_millis((at - SystemClock.now().0).max(0).unsigned_abs())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match woken {
            Ok(wake) if wake == *changed => until = Some(until.unwrap_or(i64::MAX).min(now + MINUTE_MS)),
            // One turn does for all that happened meanwhile.
            Ok(wake) => return Some(std::iter::once(wake).chain(rx.try_iter()).collect()),
            Err(RecvTimeoutError::Timeout) => return Some(Vec::new()),
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}
