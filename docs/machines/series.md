# Series machine: transition table

Generated from `crates/core/src/machine/series.rs` by the `transition_table_matches_docs` test. Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.

A series is the games played in a row against one opponent online (rematches included, not a best-of),
or one training or spectating session. The machine reads log events one at a time. Each row below
is one event arriving while the machine is in the state named in the heading.

How to read the columns:

- **Next state**: what the machine is in afterwards. `None` means no series is open.
- **Effects**: what the machine reports to the rest of the app. `(none)` means it reports nothing
  (the event was a replay, or is legitimately ignored in that state).
- **Recorded**: what the machine stored that the state label does not show. `-` means nothing.

Effects:

- `Opened`: a series began.
- `GameStarted(#n)`: game number n of the series began. It carries a copy of the current picks.
- `GameEnded`: the running game finished.
- `OptionsChanged`: someone went back to character select between games. It names the game it
  comes before (`before game 3`). If lines are delivered a second time while the game after the
  hop is still running, the repeated hop names that running game and is ignored by the set machine,
  so it does not mark the following game. This does not cover every repeat: a repeat that arrives
  after that game has ended looks exactly like a real hop. The full guarantee is that each log line
  is delivered to the machines only once, which the watcher is required to do.
- `Closed(AfterGame)`: normal end of the series (the series went from post-match to idle).
- `Closed(MidGame)`: the series ended during a game or during character select. With no games yet
  (a disconnect at character select) it is a close with zero games; the set machine turns that
  into "abandoned".
- `Closed(Superseded)`: a new series started while this one was still open.
- `Closed(Rotated)`: the game restarted and its log rotated.
- `BecamePractice`: an online series showed a bot controller line (`Destroy BotController` or
  `Destroy MLBotController`) after one of its games ended. That is cabinet training in a private
  lobby, not a set: the series becomes `Practice` and is reported once. Its games go on being
  reported, as `Practice`. Before any of its games has ended the line changes nothing: offline
  training writes it just after its own Idle, and a new online series can start in that moment.
- `PracticeAfterClose`: the bot controller line came as the very next event after an online series
  closed with its last game finished (`JustClosed`). Cabinet training quit after one game, with no
  reset, writes it about 140 ms after Idle; a real set never writes one. The set machine drops the
  set it just closed. A repeated Idle keeps it waiting; any other event first and the close stands:
  the event is handled as in `None`.
- `Anomaly`: an input the machine has no rule for in that state. Nothing else changes and the anomaly
  is counted, so a game patch that changes the log shows up.

Notes:

- Picks (champions and fuses) persist across games and across the return from post-match to
  character select, because the game only logs a pick when it changes.
- A line that names a game this series has already started is a replay and changes nothing.
- The one exception is the end line of an earlier game that never got its own end: it is recorded,
  reported as an `Anomaly` and not passed on as a game end. The sample state ending in `game 1 never
  ended` shows it; in the other states the same line is a plain replay. A state label also says
  `game n never ended` when a new game starts while the one before it was still running.
- A game's end line can arrive just after its training series has closed, so a game end with no open
  series is ignored. A game start with no open series means the start of the series was missed, so it
  is reported as an anomaly.
- Rotated with no open series does nothing.
- The bot controller lines also follow every offline training game (often after the series has
  closed), so outside an online series they change nothing.

## None

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted | Active(Online, Idle, no games yet) | Opened | new series with empty picks |
| GameStarted | None | Anomaly | - |
| GameEnded(Complete) | None | (none) | - |
| PhaseChanged(Idle) | None | (none) | - |
| PhaseChanged(Pregame) | None | (none) | - |
| PhaseChanged(InGame) | None | (none) | - |
| PhaseChanged(PostMatch) | None | (none) | - |
| ChampionSelected | None | (none) | - |
| ModifierSelected | None | (none) | - |
| RunbackSelected(Accepted) | None | (none) | - |
| SeriesEndedNotice | None | (none) | - |
| ConnectionClosed | None | (none) | - |
| BotController | None | (none) | - |
| PauseChanged(PAUSE) | None | (none) | - |
| Unrecognized | None | Anomaly | - |
| Rotated | None | (none) | - |

## Active(Online, Pregame, no games yet)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Online, Pregame, no games yet) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks; closed with no games |
| GameStarted(a new game) | Active(Online, Pregame, game 1 running) | GameStarted(#1) | game added to this series; picks copied into the game (champions: 0, fuses: 0) |
| GameEnded(a game not in this series, Complete) | Active(Online, Pregame, no games yet) | Anomaly | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Online, Pregame, no games yet) | (none) | - |
| PhaseChanged(Idle) | None | Closed(MidGame) | closed with no games |
| PhaseChanged(Pregame) | Active(Online, Pregame, no games yet) | (none) | - |
| PhaseChanged(InGame) | Active(Online, InGame, no games yet) | (none) | - |
| PhaseChanged(PostMatch) | Active(Online, PostMatch, no games yet) | (none) | - |
| ChampionSelected | Active(Online, Pregame, no games yet) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Online, Pregame, no games yet) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Online, Pregame, no games yet) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Online, Pregame, no games yet) | (none) | - |
| ConnectionClosed | Active(Online, Pregame, no games yet) | (none) | - |
| BotController | Active(Online, Pregame, no games yet) | (none) | - |
| PauseChanged(PAUSE) | Active(Online, Pregame, no games yet) | (none) | - |
| Unrecognized | Active(Online, Pregame, no games yet) | Anomaly | - |
| Rotated | None | Closed(Rotated) | closed with no games |

## Active(Online, InGame, game 2 running)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Online, InGame, game 2 running) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Online, InGame, game 2 running) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Online, InGame, game 2 running) | (none) | - |
| GameStarted(a new game) | Active(Online, InGame, game 3 running, game 2 never ended) | GameStarted(#3) | game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Online, InGame, game 2 finished) | GameEnded | - |
| GameEnded(an earlier game of this series, Complete) | Active(Online, InGame, game 2 running) | (none) | - |
| GameEnded(a game not in this series, Complete) | Active(Online, InGame, game 2 running) | Anomaly | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Online, InGame, game 2 running) | (none) | - |
| PhaseChanged(Idle) | None | Closed(MidGame) | - |
| PhaseChanged(Pregame) | Active(Online, Pregame, game 2 running) | (none) | - |
| PhaseChanged(InGame) | Active(Online, InGame, game 2 running) | (none) | - |
| PhaseChanged(PostMatch) | Active(Online, PostMatch, game 2 running) | (none) | - |
| ChampionSelected | Active(Online, InGame, game 2 running) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Online, InGame, game 2 running) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Online, InGame, game 2 running) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Online, InGame, game 2 running) | (none) | - |
| ConnectionClosed | Active(Online, InGame, game 2 running) | (none) | - |
| BotController | Active(Practice, InGame, game 2 running) | BecamePractice | kind = Practice |
| PauseChanged(PAUSE) | Active(Online, InGame, game 2 running) | (none) | - |
| Unrecognized | Active(Online, InGame, game 2 running) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## Active(Online, PostMatch, game 2 finished)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| GameStarted(a new game) | Active(Online, PostMatch, game 3 running) | GameStarted(#3) | last choice cleared; game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| GameEnded(an earlier game of this series, Complete) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| GameEnded(a game not in this series, Complete) | Active(Online, PostMatch, game 2 finished) | Anomaly | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| PhaseChanged(Idle) | JustClosed(Online, last game finished) | Closed(AfterGame) | - |
| PhaseChanged(Pregame) | Active(Online, Pregame, between games: game 2 finished) | OptionsChanged(before game 3) | - |
| PhaseChanged(InGame) | Active(Online, InGame, game 2 finished) | (none) | - |
| PhaseChanged(PostMatch) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| ChampionSelected | Active(Online, PostMatch, game 2 finished) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Online, PostMatch, game 2 finished) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| SeriesEndedNotice | Active(Online, PostMatch, game 2 finished) | (none) | - |
| ConnectionClosed | Active(Online, PostMatch, game 2 finished) | (none) | - |
| BotController | Active(Practice, PostMatch, game 2 finished) | BecamePractice | kind = Practice |
| PauseChanged(PAUSE) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| Unrecognized | Active(Online, PostMatch, game 2 finished) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## Active(Online, PostMatch, game 2 running)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Online, PostMatch, game 2 running) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Online, PostMatch, game 2 running) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Online, PostMatch, game 2 running) | (none) | - |
| GameStarted(a new game) | Active(Online, PostMatch, game 3 running, game 2 never ended) | GameStarted(#3) | game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Online, PostMatch, game 2 finished) | GameEnded | - |
| GameEnded(an earlier game of this series, Complete) | Active(Online, PostMatch, game 2 running) | (none) | - |
| GameEnded(a game not in this series, Complete) | Active(Online, PostMatch, game 2 running) | Anomaly | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Online, PostMatch, game 2 running) | (none) | - |
| PhaseChanged(Idle) | None | Closed(AfterGame) | - |
| PhaseChanged(Pregame) | Active(Online, Pregame, game 2 running) | OptionsChanged(before game 2) | - |
| PhaseChanged(InGame) | Active(Online, InGame, game 2 running) | (none) | - |
| PhaseChanged(PostMatch) | Active(Online, PostMatch, game 2 running) | (none) | - |
| ChampionSelected | Active(Online, PostMatch, game 2 running) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Online, PostMatch, game 2 running) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Online, PostMatch, game 2 running) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Online, PostMatch, game 2 running) | (none) | - |
| ConnectionClosed | Active(Online, PostMatch, game 2 running) | (none) | - |
| BotController | Active(Practice, PostMatch, game 2 running) | BecamePractice | kind = Practice |
| PauseChanged(PAUSE) | Active(Online, PostMatch, game 2 running) | (none) | - |
| Unrecognized | Active(Online, PostMatch, game 2 running) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## Active(Online, Pregame, between games: game 2 finished)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| GameStarted(a new game) | Active(Online, Pregame, game 3 running) | GameStarted(#3) | game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| GameEnded(an earlier game of this series, Complete) | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| GameEnded(a game not in this series, Complete) | Active(Online, Pregame, between games: game 2 finished) | Anomaly | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| PhaseChanged(Idle) | JustClosed(Online, last game finished) | Closed(MidGame) | - |
| PhaseChanged(Pregame) | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| PhaseChanged(InGame) | Active(Online, InGame, game 2 finished) | (none) | - |
| PhaseChanged(PostMatch) | Active(Online, PostMatch, game 2 finished) | (none) | - |
| ChampionSelected | Active(Online, Pregame, between games: game 2 finished) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Online, Pregame, between games: game 2 finished) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Online, Pregame, between games: game 2 finished) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| ConnectionClosed | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| BotController | Active(Practice, Pregame, between games: game 2 finished) | BecamePractice | kind = Practice |
| PauseChanged(PAUSE) | Active(Online, Pregame, between games: game 2 finished) | (none) | - |
| Unrecognized | Active(Online, Pregame, between games: game 2 finished) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## Active(Online, InGame, game 2 running, game 1 never ended)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| GameStarted(a new game) | Active(Online, InGame, game 3 running, game 1 never ended) | GameStarted(#3) | game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Online, InGame, game 2 finished, game 1 never ended) | GameEnded | - |
| GameEnded(an earlier game of this series, Complete) | Active(Online, InGame, game 2 running) | Anomaly | end of game 1 recorded |
| GameEnded(a game not in this series, Complete) | Active(Online, InGame, game 2 running, game 1 never ended) | Anomaly | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| PhaseChanged(Idle) | None | Closed(MidGame) | - |
| PhaseChanged(Pregame) | Active(Online, Pregame, game 2 running, game 1 never ended) | (none) | - |
| PhaseChanged(InGame) | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| PhaseChanged(PostMatch) | Active(Online, PostMatch, game 2 running, game 1 never ended) | (none) | - |
| ChampionSelected | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| ConnectionClosed | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| BotController | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| PauseChanged(PAUSE) | Active(Online, InGame, game 2 running, game 1 never ended) | (none) | - |
| Unrecognized | Active(Online, InGame, game 2 running, game 1 never ended) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## Active(Offline(Training), InGame, game 2 running)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| GameStarted(a new game) | Active(Offline(Training), InGame, game 3 running, game 2 never ended) | GameStarted(#3) | game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Offline(Training), InGame, game 2 finished) | GameEnded | - |
| GameEnded(an earlier game of this series, Complete) | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| GameEnded(a game not in this series, Complete) | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| PhaseChanged(Idle) | None | Closed(MidGame) | - |
| PhaseChanged(Pregame) | Active(Offline(Training), Pregame, game 2 running) | (none) | - |
| PhaseChanged(InGame) | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| PhaseChanged(PostMatch) | Active(Offline(Training), PostMatch, game 2 running) | (none) | - |
| ChampionSelected | Active(Offline(Training), InGame, game 2 running) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Offline(Training), InGame, game 2 running) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Offline(Training), InGame, game 2 running) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| ConnectionClosed | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| BotController | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| PauseChanged(PAUSE) | Active(Offline(Training), InGame, game 2 running) | (none) | - |
| Unrecognized | Active(Offline(Training), InGame, game 2 running) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## Active(Spectated, InGame, game 2 running)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Spectated, InGame, game 2 running) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Spectated, InGame, game 2 running) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Spectated, InGame, game 2 running) | (none) | - |
| GameStarted(a new game) | Active(Spectated, InGame, game 3 running, game 2 never ended) | GameStarted(#3) | game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Spectated, InGame, game 2 finished) | GameEnded | - |
| GameEnded(an earlier game of this series, Complete) | Active(Spectated, InGame, game 2 running) | (none) | - |
| GameEnded(a game not in this series, Complete) | Active(Spectated, InGame, game 2 running) | (none) | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Spectated, InGame, game 2 running) | (none) | - |
| PhaseChanged(Idle) | None | Closed(MidGame) | - |
| PhaseChanged(Pregame) | Active(Spectated, Pregame, game 2 running) | (none) | - |
| PhaseChanged(InGame) | Active(Spectated, InGame, game 2 running) | (none) | - |
| PhaseChanged(PostMatch) | Active(Spectated, PostMatch, game 2 running) | (none) | - |
| ChampionSelected | Active(Spectated, InGame, game 2 running) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Spectated, InGame, game 2 running) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Spectated, InGame, game 2 running) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Spectated, InGame, game 2 running) | (none) | - |
| ConnectionClosed | Active(Spectated, InGame, game 2 running) | (none) | - |
| BotController | Active(Spectated, InGame, game 2 running) | (none) | - |
| PauseChanged(PAUSE) | Active(Spectated, InGame, game 2 running) | (none) | - |
| Unrecognized | Active(Spectated, InGame, game 2 running) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## Active(Bots, InGame, game 2 running)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Bots, InGame, game 2 running) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Bots, InGame, game 2 running) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Bots, InGame, game 2 running) | (none) | - |
| GameStarted(a new game) | Active(Bots, InGame, game 3 running, game 2 never ended) | GameStarted(#3) | game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Bots, InGame, game 2 finished) | GameEnded | - |
| GameEnded(an earlier game of this series, Complete) | Active(Bots, InGame, game 2 running) | (none) | - |
| GameEnded(a game not in this series, Complete) | Active(Bots, InGame, game 2 running) | (none) | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Bots, InGame, game 2 running) | (none) | - |
| PhaseChanged(Idle) | None | Closed(MidGame) | - |
| PhaseChanged(Pregame) | Active(Bots, Pregame, game 2 running) | (none) | - |
| PhaseChanged(InGame) | Active(Bots, InGame, game 2 running) | (none) | - |
| PhaseChanged(PostMatch) | Active(Bots, PostMatch, game 2 running) | (none) | - |
| ChampionSelected | Active(Bots, InGame, game 2 running) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Bots, InGame, game 2 running) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Bots, InGame, game 2 running) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Bots, InGame, game 2 running) | (none) | - |
| ConnectionClosed | Active(Bots, InGame, game 2 running) | (none) | - |
| BotController | Active(Bots, InGame, game 2 running) | (none) | - |
| PauseChanged(PAUSE) | Active(Bots, InGame, game 2 running) | (none) | - |
| Unrecognized | Active(Bots, InGame, game 2 running) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## Active(Practice, InGame, game 2 finished)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted(same id as the open series) | Active(Practice, InGame, game 2 finished) | (none) | - |
| SeriesStarted(a different id, Online) | Active(Online, Idle, no games yet) | Closed(Superseded) + Opened | new series with empty picks |
| GameStarted(the current game) | Active(Practice, InGame, game 2 finished) | (none) | - |
| GameStarted(an earlier game of this series) | Active(Practice, InGame, game 2 finished) | (none) | - |
| GameStarted(a new game) | Active(Practice, InGame, game 3 running) | GameStarted(#3) | game added to this series; picks copied into the game (champions: 1, fuses: 0) |
| GameEnded(the current game, Complete) | Active(Practice, InGame, game 2 finished) | (none) | - |
| GameEnded(an earlier game of this series, Complete) | Active(Practice, InGame, game 2 finished) | (none) | - |
| GameEnded(a game not in this series, Complete) | Active(Practice, InGame, game 2 finished) | (none) | - |
| GameEnded(a game not in this series, SpectateCleanup) | Active(Practice, InGame, game 2 finished) | (none) | - |
| PhaseChanged(Idle) | None | Closed(MidGame) | - |
| PhaseChanged(Pregame) | Active(Practice, Pregame, between games: game 2 finished) | (none) | - |
| PhaseChanged(InGame) | Active(Practice, InGame, game 2 finished) | (none) | - |
| PhaseChanged(PostMatch) | Active(Practice, PostMatch, game 2 finished) | (none) | - |
| ChampionSelected | Active(Practice, InGame, game 2 finished) | (none) | champion stored (RightPoint) |
| ModifierSelected | Active(Practice, InGame, game 2 finished) | (none) | fuse stored (LeftPoint) |
| RunbackSelected(Accepted) | Active(Practice, InGame, game 2 finished) | (none) | last choice = Accepted |
| SeriesEndedNotice | Active(Practice, InGame, game 2 finished) | (none) | - |
| ConnectionClosed | Active(Practice, InGame, game 2 finished) | (none) | - |
| BotController | Active(Practice, InGame, game 2 finished) | (none) | - |
| PauseChanged(PAUSE) | Active(Practice, InGame, game 2 finished) | (none) | - |
| Unrecognized | Active(Practice, InGame, game 2 finished) | Anomaly | - |
| Rotated | None | Closed(Rotated) | - |

## JustClosed(Online, last game finished)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| SeriesStarted | Active(Online, Idle, no games yet) | Opened | new series with empty picks |
| GameStarted | None | Anomaly | - |
| GameEnded(Complete) | None | (none) | - |
| PhaseChanged(Idle) | JustClosed(Online, last game finished) | (none) | - |
| PhaseChanged(Pregame) | None | (none) | - |
| PhaseChanged(InGame) | None | (none) | - |
| PhaseChanged(PostMatch) | None | (none) | - |
| ChampionSelected | None | (none) | - |
| ModifierSelected | None | (none) | - |
| RunbackSelected(Accepted) | None | (none) | - |
| SeriesEndedNotice | None | (none) | - |
| ConnectionClosed | None | (none) | - |
| BotController | None | PracticeAfterClose | - |
| PauseChanged(PAUSE) | None | (none) | - |
| Unrecognized | None | Anomaly | - |
| Rotated | None | (none) | - |
