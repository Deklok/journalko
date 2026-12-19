# Fetch machine: transition table

Generated from `crates/core/src/machine/fetch.rs` by the `fetch_transition_table_matches_docs` test. Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.

One finished game has one fetch job. The job decides when the app may ask the remote service for the
game's result file, when to wait, and when to stop trying. The tables below are worked examples for
a game that ended at time 0, so every time reads as "how long after the game ended".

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

- **Input**: what happened. A `Tick` is the app asking "is it time?" and says what time it is and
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
  They all mean "try again later" (every attempt gets a fresh sign-in, so unauthorized is not special).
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

## Scheduled(0 used, due 15 s)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | Scheduled(0 used, due 15 s) | WakeAt(15 s) |
| Tick at 1 min, client running | In flight (1 used) | Start |
| Tick at 1 min, no client | Waiting for client (0 used) | WakeAt(24 h) |
| Tick at 24 h, client running | Gave up (too old) | (none) |
| Tick at 24 h, no client | Gave up (too old) | (none) |
| Finished at 80 s: saved | Scheduled(0 used, due 15 s) | Anomaly |
| Finished at 80 s: not published yet | Scheduled(0 used, due 15 s) | Anomaly |
| Finished at 80 s: unauthorized | Scheduled(0 used, due 15 s) | Anomaly |
| Finished at 80 s: server error | Scheduled(0 used, due 15 s) | Anomaly |
| Finished at 80 s: unreachable | Scheduled(0 used, due 15 s) | Anomaly |
| Finished at 80 s: rejected (404) | Scheduled(0 used, due 15 s) | Anomaly |
| Finished at 80 s: rejected (0) | Scheduled(0 used, due 15 s) | Anomaly |
| Finished at 80 s: no client | Scheduled(0 used, due 15 s) | Anomaly |
| Finished at 80 s: unsupported region | Scheduled(0 used, due 15 s) | Anomaly |
| Restarted | Scheduled(0 used, due 15 s) | (none) |
| Retry (1 used) | Scheduled(0 used, due 15 s) | (none) |
| Retry (5 used) | Scheduled(0 used, due 15 s) | (none) |

## Scheduled(1 used, due 45 s)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | Scheduled(1 used, due 45 s) | WakeAt(45 s) |
| Tick at 1 min, client running | In flight (2 used) | Start |
| Tick at 1 min, no client | Waiting for client (1 used) | WakeAt(24 h) |
| Tick at 24 h, client running | Gave up (too old) | (none) |
| Tick at 24 h, no client | Gave up (too old) | (none) |
| Finished at 80 s: saved | Scheduled(1 used, due 45 s) | Anomaly |
| Finished at 80 s: not published yet | Scheduled(1 used, due 45 s) | Anomaly |
| Finished at 80 s: unauthorized | Scheduled(1 used, due 45 s) | Anomaly |
| Finished at 80 s: server error | Scheduled(1 used, due 45 s) | Anomaly |
| Finished at 80 s: unreachable | Scheduled(1 used, due 45 s) | Anomaly |
| Finished at 80 s: rejected (404) | Scheduled(1 used, due 45 s) | Anomaly |
| Finished at 80 s: rejected (0) | Scheduled(1 used, due 45 s) | Anomaly |
| Finished at 80 s: no client | Scheduled(1 used, due 45 s) | Anomaly |
| Finished at 80 s: unsupported region | Scheduled(1 used, due 45 s) | Anomaly |
| Restarted | Scheduled(1 used, due 45 s) | (none) |
| Retry (1 used) | Scheduled(1 used, due 45 s) | (none) |
| Retry (5 used) | Scheduled(1 used, due 45 s) | (none) |

## Waiting for client (1 used)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | In flight (2 used) | Start |
| Tick at 1 min, client running | In flight (2 used) | Start |
| Tick at 1 min, no client | Waiting for client (1 used) | WakeAt(24 h) |
| Tick at 24 h, client running | Gave up (too old) | (none) |
| Tick at 24 h, no client | Gave up (too old) | (none) |
| Finished at 80 s: saved | Waiting for client (1 used) | Anomaly |
| Finished at 80 s: not published yet | Waiting for client (1 used) | Anomaly |
| Finished at 80 s: unauthorized | Waiting for client (1 used) | Anomaly |
| Finished at 80 s: server error | Waiting for client (1 used) | Anomaly |
| Finished at 80 s: unreachable | Waiting for client (1 used) | Anomaly |
| Finished at 80 s: rejected (404) | Waiting for client (1 used) | Anomaly |
| Finished at 80 s: rejected (0) | Waiting for client (1 used) | Anomaly |
| Finished at 80 s: no client | Waiting for client (1 used) | Anomaly |
| Finished at 80 s: unsupported region | Waiting for client (1 used) | Anomaly |
| Restarted | Waiting for client (1 used) | (none) |
| Retry (1 used) | Waiting for client (1 used) | (none) |
| Retry (5 used) | Waiting for client (1 used) | (none) |

## In flight (1 used)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | In flight (1 used) | (none) |
| Tick at 1 min, client running | In flight (1 used) | (none) |
| Tick at 1 min, no client | In flight (1 used) | (none) |
| Tick at 24 h, client running | In flight (1 used) | (none) |
| Tick at 24 h, no client | In flight (1 used) | (none) |
| Finished at 80 s: saved | Done | (none) |
| Finished at 80 s: not published yet | Scheduled(1 used, due 80 s) | WakeAt(80 s) |
| Finished at 80 s: unauthorized | Scheduled(1 used, due 80 s) | WakeAt(80 s) |
| Finished at 80 s: server error | Scheduled(1 used, due 80 s) | WakeAt(80 s) |
| Finished at 80 s: unreachable | Scheduled(1 used, due 80 s) | WakeAt(80 s) |
| Finished at 80 s: rejected (404) | Gave up (rejected 404) | (none) |
| Finished at 80 s: rejected (0) | Gave up (rejected 0) | (none) |
| Finished at 80 s: no client | Scheduled(0 used, due 140 s) | WakeAt(140 s) |
| Finished at 80 s: unsupported region | Gave up (unsupported region) | (none) |
| Restarted | Scheduled(1 used, due 45 s) | (none) |
| Retry (1 used) | In flight (1 used) | (none) |
| Retry (5 used) | In flight (1 used) | (none) |

## In flight (2 used)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | In flight (2 used) | (none) |
| Tick at 1 min, client running | In flight (2 used) | (none) |
| Tick at 1 min, no client | In flight (2 used) | (none) |
| Tick at 24 h, client running | In flight (2 used) | (none) |
| Tick at 24 h, no client | In flight (2 used) | (none) |
| Finished at 80 s: saved | Done | (none) |
| Finished at 80 s: not published yet | Scheduled(2 used, due 2 min) | WakeAt(2 min) |
| Finished at 80 s: unauthorized | Scheduled(2 used, due 2 min) | WakeAt(2 min) |
| Finished at 80 s: server error | Scheduled(2 used, due 2 min) | WakeAt(2 min) |
| Finished at 80 s: unreachable | Scheduled(2 used, due 2 min) | WakeAt(2 min) |
| Finished at 80 s: rejected (404) | Gave up (rejected 404) | (none) |
| Finished at 80 s: rejected (0) | Gave up (rejected 0) | (none) |
| Finished at 80 s: no client | Scheduled(1 used, due 140 s) | WakeAt(140 s) |
| Finished at 80 s: unsupported region | Gave up (unsupported region) | (none) |
| Restarted | Scheduled(2 used, due 2 min) | (none) |
| Retry (1 used) | In flight (2 used) | (none) |
| Retry (5 used) | In flight (2 used) | (none) |

## In flight (5 used)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | In flight (5 used) | (none) |
| Tick at 1 min, client running | In flight (5 used) | (none) |
| Tick at 1 min, no client | In flight (5 used) | (none) |
| Tick at 24 h, client running | In flight (5 used) | (none) |
| Tick at 24 h, no client | In flight (5 used) | (none) |
| Finished at 80 s: saved | Done | (none) |
| Finished at 80 s: not published yet | Gave up (out of attempts) | (none) |
| Finished at 80 s: unauthorized | Gave up (out of attempts) | (none) |
| Finished at 80 s: server error | Gave up (out of attempts) | (none) |
| Finished at 80 s: unreachable | Gave up (out of attempts) | (none) |
| Finished at 80 s: rejected (404) | Gave up (rejected 404) | (none) |
| Finished at 80 s: rejected (0) | Gave up (rejected 0) | (none) |
| Finished at 80 s: no client | Scheduled(4 used, due 140 s) | WakeAt(140 s) |
| Finished at 80 s: unsupported region | Gave up (unsupported region) | (none) |
| Restarted | Gave up (out of attempts) | (none) |
| Retry (1 used) | In flight (5 used) | (none) |
| Retry (5 used) | In flight (5 used) | (none) |

## Done

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | Done | (none) |
| Tick at 1 min, client running | Done | (none) |
| Tick at 1 min, no client | Done | (none) |
| Tick at 24 h, client running | Done | (none) |
| Tick at 24 h, no client | Done | (none) |
| Finished at 80 s: saved | Done | Anomaly |
| Finished at 80 s: not published yet | Done | Anomaly |
| Finished at 80 s: unauthorized | Done | Anomaly |
| Finished at 80 s: server error | Done | Anomaly |
| Finished at 80 s: unreachable | Done | Anomaly |
| Finished at 80 s: rejected (404) | Done | Anomaly |
| Finished at 80 s: rejected (0) | Done | Anomaly |
| Finished at 80 s: no client | Done | Anomaly |
| Finished at 80 s: unsupported region | Done | Anomaly |
| Restarted | Done | (none) |
| Retry (1 used) | Done | (none) |
| Retry (5 used) | Done | (none) |

## Gave up (out of attempts)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | Gave up (out of attempts) | (none) |
| Tick at 1 min, client running | Gave up (out of attempts) | (none) |
| Tick at 1 min, no client | Gave up (out of attempts) | (none) |
| Tick at 24 h, client running | Gave up (out of attempts) | (none) |
| Tick at 24 h, no client | Gave up (out of attempts) | (none) |
| Finished at 80 s: saved | Gave up (out of attempts) | Anomaly |
| Finished at 80 s: not published yet | Gave up (out of attempts) | Anomaly |
| Finished at 80 s: unauthorized | Gave up (out of attempts) | Anomaly |
| Finished at 80 s: server error | Gave up (out of attempts) | Anomaly |
| Finished at 80 s: unreachable | Gave up (out of attempts) | Anomaly |
| Finished at 80 s: rejected (404) | Gave up (out of attempts) | Anomaly |
| Finished at 80 s: rejected (0) | Gave up (out of attempts) | Anomaly |
| Finished at 80 s: no client | Gave up (out of attempts) | Anomaly |
| Finished at 80 s: unsupported region | Gave up (out of attempts) | Anomaly |
| Restarted | Gave up (out of attempts) | (none) |
| Retry (1 used) | Gave up (out of attempts) | (none) |
| Retry (5 used) | Gave up (out of attempts) | (none) |

## Gave up (too old)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | Gave up (too old) | (none) |
| Tick at 1 min, client running | Gave up (too old) | (none) |
| Tick at 1 min, no client | Gave up (too old) | (none) |
| Tick at 24 h, client running | Gave up (too old) | (none) |
| Tick at 24 h, no client | Gave up (too old) | (none) |
| Finished at 80 s: saved | Gave up (too old) | Anomaly |
| Finished at 80 s: not published yet | Gave up (too old) | Anomaly |
| Finished at 80 s: unauthorized | Gave up (too old) | Anomaly |
| Finished at 80 s: server error | Gave up (too old) | Anomaly |
| Finished at 80 s: unreachable | Gave up (too old) | Anomaly |
| Finished at 80 s: rejected (404) | Gave up (too old) | Anomaly |
| Finished at 80 s: rejected (0) | Gave up (too old) | Anomaly |
| Finished at 80 s: no client | Gave up (too old) | Anomaly |
| Finished at 80 s: unsupported region | Gave up (too old) | Anomaly |
| Restarted | Gave up (too old) | (none) |
| Retry (1 used) | In flight (5 used) | Start |
| Retry (5 used) | Gave up (too old) | (none) |

## Gave up (unsupported region)

| Input | Next state | Effects |
|---|---|---|
| Tick at 10 s, client running | Gave up (unsupported region) | (none) |
| Tick at 1 min, client running | Gave up (unsupported region) | (none) |
| Tick at 1 min, no client | Gave up (unsupported region) | (none) |
| Tick at 24 h, client running | Gave up (unsupported region) | (none) |
| Tick at 24 h, no client | Gave up (unsupported region) | (none) |
| Finished at 80 s: saved | Gave up (unsupported region) | Anomaly |
| Finished at 80 s: not published yet | Gave up (unsupported region) | Anomaly |
| Finished at 80 s: unauthorized | Gave up (unsupported region) | Anomaly |
| Finished at 80 s: server error | Gave up (unsupported region) | Anomaly |
| Finished at 80 s: unreachable | Gave up (unsupported region) | Anomaly |
| Finished at 80 s: rejected (404) | Gave up (unsupported region) | Anomaly |
| Finished at 80 s: rejected (0) | Gave up (unsupported region) | Anomaly |
| Finished at 80 s: no client | Gave up (unsupported region) | Anomaly |
| Finished at 80 s: unsupported region | Gave up (unsupported region) | Anomaly |
| Restarted | Gave up (unsupported region) | (none) |
| Retry (1 used) | In flight (5 used) | Start |
| Retry (5 used) | Gave up (unsupported region) | (none) |
