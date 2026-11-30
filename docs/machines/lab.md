# Lab machine: transition table

Generated from `crates/core/src/machine/lab.rs` by the `transition_table_matches_docs` test. Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.

States: no session; a training session (offline `DA_LionTrainingRuleset`); an online session, which is
cabinet training only once a bot-controller line follows one of its ended games (`Online practice`).
Other series kinds (spectated, bots, replays) open no session.

Outputs: `LabGame` is one finished training game with its wall and active time (wall minus pauses).

Rules (the reference timings the tests hold):

- Picks are the `LeftPoint` and `LeftAssist` champions and the `LeftPoint` fuse; they carry over inside a
  series and reset with a new one. A game takes a copy of them when it starts. Online (cabinet training), when
  the left side has no picks the right side's are the team: online logs carry the local player's picks only.
- A pause counts only while a game is open. A second PAUSE restarts the pause; an UNPAUSE with no PAUSE
  counts nothing; a pause still open at the game's end is closed there. Active time is never below zero.
- Offline, a game's end closes the open game whatever its id; online, it must name the open game (as the
  series machine requires). A second start replaces the open game.
- Idle with no game open ends the session (not the `Series ended` notice, which can arrive late). With a game
  open, that game's end still counts and then ends the session.
- A new series or a rotation drops an open game.

Cabinet training: an online game's end is held; the bot line that follows releases it, and from then on
the series' games count at their end. A game start, a new series or a rotation before any bot line drops
the held game, so a real online set never yields lab time. Idle with a game held waits one event: a bot line
as the very next event releases it (training quit after one game writes it ~140 ms after Idle); a repeated
Idle keeps it waiting; anything else drops it and is handled as with no session.

## No session

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | No session | (none) |
| ModifierSelected(LeftPoint) | No session | (none) |
| GameStarted | No session | (none) |
| PauseChanged(PAUSE) | No session | (none) |
| PauseChanged(UNPAUSE) | No session | (none) |
| GameEnded | No session | (none) |
| BotController | No session | (none) |
| PhaseChanged(Idle) | No session | (none) |
| SeriesEndedNotice | No session | (none) |
| Rotated | No session | (none) |

## Training, no game open

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | Training, no game open | (none) |
| ModifierSelected(LeftPoint) | Training, no game open | (none) |
| GameStarted | Training, game open | (none) |
| PauseChanged(PAUSE) | Training, no game open | (none) |
| PauseChanged(UNPAUSE) | Training, no game open | (none) |
| GameEnded | Training, no game open | (none) |
| BotController | Training, no game open | (none) |
| PhaseChanged(Idle) | No session | (none) |
| SeriesEndedNotice | Training, no game open | (none) |
| Rotated | No session | (none) |

## Training, game open

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | Training, game open | (none) |
| ModifierSelected(LeftPoint) | Training, game open | (none) |
| GameStarted | Training, game open | (none) |
| PauseChanged(PAUSE) | Training, game open, paused | (none) |
| PauseChanged(UNPAUSE) | Training, game open | (none) |
| GameEnded | Training, no game open | LabGame(g1) |
| BotController | Training, game open | (none) |
| PhaseChanged(Idle) | Training, game open, closing | (none) |
| SeriesEndedNotice | Training, game open | (none) |
| Rotated | No session | (none) |

## Training, game open and paused

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | Training, game open, paused | (none) |
| ModifierSelected(LeftPoint) | Training, game open, paused | (none) |
| GameStarted | Training, game open, paused | (none) |
| PauseChanged(PAUSE) | Training, game open, paused | (none) |
| PauseChanged(UNPAUSE) | Training, game open | (none) |
| GameEnded | Training, no game open | LabGame(g1) |
| BotController | Training, game open, paused | (none) |
| PhaseChanged(Idle) | Training, game open, paused, closing | (none) |
| SeriesEndedNotice | Training, game open, paused | (none) |
| Rotated | No session | (none) |

## Training, closing (Idle came during the game)

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | Training, game open, closing | (none) |
| ModifierSelected(LeftPoint) | Training, game open, closing | (none) |
| GameStarted | No session | (none) |
| PauseChanged(PAUSE) | Training, game open, paused, closing | (none) |
| PauseChanged(UNPAUSE) | Training, game open, closing | (none) |
| GameEnded | No session | LabGame(g1) |
| BotController | Training, game open, closing | (none) |
| PhaseChanged(Idle) | Training, game open, closing | (none) |
| SeriesEndedNotice | Training, game open, closing | (none) |
| Rotated | No session | (none) |

## Online, no game ended yet

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | Online, no game open | (none) |
| ModifierSelected(LeftPoint) | Online, no game open | (none) |
| GameStarted | Online, game open | (none) |
| PauseChanged(PAUSE) | Online, no game open | (none) |
| PauseChanged(UNPAUSE) | Online, no game open | (none) |
| GameEnded | Online, no game open | (none) |
| BotController | Online, no game open | (none) |
| PhaseChanged(Idle) | No session | (none) |
| SeriesEndedNotice | Online, no game open | (none) |
| Rotated | No session | (none) |

## Online, game open

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | Online, game open | (none) |
| ModifierSelected(LeftPoint) | Online, game open | (none) |
| GameStarted | Online, game open | (none) |
| PauseChanged(PAUSE) | Online, game open, paused | (none) |
| PauseChanged(UNPAUSE) | Online, game open | (none) |
| GameEnded | Online, game open | (none) |
| BotController | Online, game open | (none) |
| PhaseChanged(Idle) | Online, game open, closing | (none) |
| SeriesEndedNotice | Online, game open | (none) |
| Rotated | No session | (none) |

## Online, game held (ended, no bot line yet)

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | Online, game held | (none) |
| ModifierSelected(LeftPoint) | Online, game held | (none) |
| GameStarted | Online, game open | (none) |
| PauseChanged(PAUSE) | Online, game held | (none) |
| PauseChanged(UNPAUSE) | Online, game held | (none) |
| GameEnded | Online, game held | (none) |
| BotController | Online practice, no game open | LabGame(c1) |
| PhaseChanged(Idle) | Online, game held, after close | (none) |
| SeriesEndedNotice | Online, game held | (none) |
| Rotated | No session | (none) |

## Online, game held, after close (Idle came after the end)

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | No session | (none) |
| ModifierSelected(LeftPoint) | No session | (none) |
| GameStarted | No session | (none) |
| PauseChanged(PAUSE) | No session | (none) |
| PauseChanged(UNPAUSE) | No session | (none) |
| GameEnded | No session | (none) |
| BotController | No session | LabGame(c1) |
| PhaseChanged(Idle) | Online, game held, after close | (none) |
| SeriesEndedNotice | No session | (none) |
| Rotated | No session | (none) |

## Online practice, game open

| Input | Next state | Output |
|---|---|---|
| SeriesStarted(Training) | Training, no game open | (none) |
| SeriesStarted(Online) | Online, no game open | (none) |
| SeriesStarted(Spectated, Bots, Replay) | No session | (none) |
| ChampionSelected(LeftPoint or LeftAssist) | Online practice, game open | (none) |
| ModifierSelected(LeftPoint) | Online practice, game open | (none) |
| GameStarted | Online practice, game open | (none) |
| PauseChanged(PAUSE) | Online practice, game open, paused | (none) |
| PauseChanged(UNPAUSE) | Online practice, game open | (none) |
| GameEnded | Online practice, game open | (none) |
| BotController | Online practice, game open | (none) |
| PhaseChanged(Idle) | Online practice, game open, closing | (none) |
| SeriesEndedNotice | Online practice, game open | (none) |
| Rotated | No session | (none) |
