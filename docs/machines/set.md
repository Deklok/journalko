# Set machine: transition table

Generated from `crates/core/src/machine/set.rs` by the `set_transition_table_matches_docs` test. Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.

A set is the games of one online series: what a player thinks of as "the games I played against that
person". The set machine does not read the log. It reads what the series machine reports (see
`series.md`) and groups the online games into sets. Spectated, bot and offline (training) series never make
a set: every input about them is ignored, whatever state the machine is in (two of them are
shown near the bottom of each table).

Each row below is one thing the series machine reported, arriving while the set machine is in the
state named in the heading. Inputs are written as the series reports them, for example
`series: GameEnded(last game, Complete)`.

How to read the columns:

- **Next state**: what the set machine is in afterwards.
- **Effects**: what the set machine reports to the rest of the app. `(none)` means nothing.
- **Recorded**: what the machine did that the state label and the Effects column do not already
  show (for example how many games a closed set holds). `-` means nothing.

States:

- `NoSet`: no online set is open.
- `Open(...)`: a set is open. The brackets list its games (`game 2 running`, `game 1 finished: Complete`)
  and, when it is on, the options-changed flag (someone went back to character select between
  games; the next game remembers it, then the flag clears).

Effects:

- `FetchWanted`: this game ended in a way that has a result file to download (Complete,
  Disconnect or GvsFailure). Every other way a game can end stores the result and fetches
  nothing. It is reported once per game, even if the same game end arrives twice.
- `SetClosed(AfterGame)`: the set ended normally, after a finished game.
- `SetClosed(MidGame)`: the set ended during a game or during character select.
- `SetClosed(Interrupted)`: the set was cut off, because another series started or the log rotated.
- `SetAbandoned`: the series ended before any game started. Nothing is shown in history.
- `SetDropped`: the set's series showed a bot controller (`BecamePractice`): it is cabinet training in
  a private lobby, not a set. The set and its games are removed and their fetches cancelled. Later
  games of that series are `Practice` and, like every other non-online input, change nothing.
  Also after `PracticeAfterClose`: the bot line came right after the series closed, so the set just
  closed is removed the same way.
- `Anomaly`: an input the machine did not expect in that state. It is reported so a change in the
  game's log after a patch shows up. Usually nothing else happens; the rows where something
  does (`Opened` for another series while a set is open) say so in the Effects column.

The tables list sample states to show each rule, including a few the game cannot actually produce
(for example two games running at once).

Notes:

- `OptionsChanged` names the game the character-select hop comes before. It is acted on only when
  the series is online, a set is open for that series, and that number is higher than the set's last
  game. If lines are delivered a second time while the game after the hop is still running, the
  repeated hop names that running game and is ignored (the `a game that already started` row), so
  it does not mark the following game. This does not cover every repeat: a repeat that arrives
  after that game has ended looks exactly like a real hop. The full guarantee is that each log line
  is delivered to the machines only once, which the watcher is required to do. With no open set,
  or for another series, the hop is ignored too.
- `series: Anomaly` (the series machine complaining) is never acted on here. The tracker passes it on
  by itself.
- `GameEnded` for the last game when that game already has a result changes nothing.
- A set's games are never thrown away: if the series machine reports a new series while a set is
  open, the old set is finished first (`SetClosed(Interrupted)`, or `SetAbandoned` if it had no
  games), then the new one opens, and an `Anomaly` is reported because the series machine should
  have closed the old one itself.

## NoSet

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| series: Opened(Online) | Open(no games) | (none) | - |
| series: GameStarted(Online) | NoSet | Anomaly | - |
| series: GameEnded(Online, Complete) | NoSet | Anomaly | - |
| series: OptionsChanged | NoSet | (none) | - |
| series: Closed(Online, AfterGame) | NoSet | Anomaly | - |
| series: BecamePractice | NoSet | (none) | - |
| series: PracticeAfterClose | NoSet | SetDropped | - |
| series: Opened(Spectated) | NoSet | (none) | - |
| series: GameStarted(Offline, Training) | NoSet | (none) | - |
| series: Anomaly | NoSet | (none) | - |

## Open(no games)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| series: Opened(Online, another series) | Open(no games) | SetAbandoned + Anomaly | - |
| series: Opened(Online, this series again) | Open(no games) | Anomaly | - |
| series: GameStarted(Online, this series, a new game) | Open(game 1 running) | (none) | picks copied into the game; options changed before it: no |
| series: GameStarted(Online, another series) | Open(no games) | Anomaly | - |
| series: OptionsChanged(this series, before the next game) | Open(no games, options-changed flag set) | (none) | - |
| series: OptionsChanged(another series) | Open(no games) | (none) | - |
| series: GameEnded(a game that is not the last game, Complete) | Open(no games) | Anomaly | - |
| series: GameEnded(another series, Complete) | Open(no games) | Anomaly | - |
| series: Closed(Online, this series, AfterGame) | NoSet | SetAbandoned | - |
| series: Closed(Online, this series, MidGame) | NoSet | SetAbandoned | - |
| series: Closed(Online, this series, Superseded) | NoSet | SetAbandoned | - |
| series: Closed(Online, this series, Rotated) | NoSet | SetAbandoned | - |
| series: Closed(Online, another series, AfterGame) | Open(no games) | Anomaly | - |
| series: BecamePractice(this series) | NoSet | SetDropped | - |
| series: BecamePractice(another series) | Open(no games) | Anomaly | - |
| series: PracticeAfterClose | Open(no games) | Anomaly | - |
| series: Opened(Spectated) | Open(no games) | (none) | - |
| series: GameStarted(Offline, Training) | Open(no games) | (none) | - |
| series: Anomaly | Open(no games) | (none) | - |

## Open(game 1 finished: Complete)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| series: Opened(Online, another series) | Open(no games) | SetClosed(Interrupted) + Anomaly | the closed set holds 1 game |
| series: Opened(Online, this series again) | Open(game 1 finished: Complete) | Anomaly | - |
| series: GameStarted(Online, this series, a new game) | Open(game 1 finished: Complete, game 2 running) | (none) | picks copied into the game; options changed before it: no |
| series: GameStarted(Online, another series) | Open(game 1 finished: Complete) | Anomaly | - |
| series: OptionsChanged(this series, before the next game) | Open(game 1 finished: Complete, options-changed flag set) | (none) | - |
| series: OptionsChanged(this series, a game that already started) | Open(game 1 finished: Complete) | (none) | - |
| series: OptionsChanged(another series) | Open(game 1 finished: Complete) | (none) | - |
| series: GameEnded(last game, result already stored, Complete) | Open(game 1 finished: Complete) | (none) | - |
| series: GameEnded(last game, result already stored, Disconnect) | Open(game 1 finished: Complete) | (none) | - |
| series: GameEnded(last game, result already stored, EndRequested) | Open(game 1 finished: Complete) | (none) | - |
| series: GameEnded(last game, result already stored, SpectateCleanup) | Open(game 1 finished: Complete) | (none) | - |
| series: GameEnded(last game, result already stored, UnhandledTickManagerShutdown) | Open(game 1 finished: Complete) | (none) | - |
| series: GameEnded(last game, result already stored, GvsFailure) | Open(game 1 finished: Complete) | (none) | - |
| series: GameEnded(last game, result already stored, Other Whatever) | Open(game 1 finished: Complete) | (none) | - |
| series: GameEnded(a game that is not the last game, Complete) | Open(game 1 finished: Complete) | Anomaly | - |
| series: GameEnded(another series, Complete) | Open(game 1 finished: Complete) | Anomaly | - |
| series: Closed(Online, this series, AfterGame) | NoSet | SetClosed(AfterGame) | the closed set holds 1 game |
| series: Closed(Online, this series, MidGame) | NoSet | SetClosed(MidGame) | the closed set holds 1 game |
| series: Closed(Online, this series, Superseded) | NoSet | SetClosed(Interrupted) | the closed set holds 1 game |
| series: Closed(Online, this series, Rotated) | NoSet | SetClosed(Interrupted) | the closed set holds 1 game |
| series: Closed(Online, another series, AfterGame) | Open(game 1 finished: Complete) | Anomaly | - |
| series: BecamePractice(this series) | NoSet | SetDropped | the closed set holds 1 game |
| series: BecamePractice(another series) | Open(game 1 finished: Complete) | Anomaly | - |
| series: PracticeAfterClose | Open(game 1 finished: Complete) | Anomaly | - |
| series: Opened(Spectated) | Open(game 1 finished: Complete) | (none) | - |
| series: GameStarted(Offline, Training) | Open(game 1 finished: Complete) | (none) | - |
| series: Anomaly | Open(game 1 finished: Complete) | (none) | - |

## Open(game 1 finished: Complete, game 2 running)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| series: Opened(Online, another series) | Open(no games) | SetClosed(Interrupted) + Anomaly | the closed set holds 2 games |
| series: Opened(Online, this series again) | Open(game 1 finished: Complete, game 2 running) | Anomaly | - |
| series: GameStarted(Online, this series, a new game) | Open(game 1 finished: Complete, game 2 running, game 3 running) | (none) | picks copied into the game; options changed before it: no |
| series: GameStarted(Online, another series) | Open(game 1 finished: Complete, game 2 running) | Anomaly | - |
| series: OptionsChanged(this series, before the next game) | Open(game 1 finished: Complete, game 2 running, options-changed flag set) | (none) | - |
| series: OptionsChanged(this series, a game that already started) | Open(game 1 finished: Complete, game 2 running) | (none) | - |
| series: OptionsChanged(another series) | Open(game 1 finished: Complete, game 2 running) | (none) | - |
| series: GameEnded(last game, Complete) | Open(game 1 finished: Complete, game 2 finished: Complete) | FetchWanted | - |
| series: GameEnded(last game, Disconnect) | Open(game 1 finished: Complete, game 2 finished: Disconnect) | FetchWanted | - |
| series: GameEnded(last game, EndRequested) | Open(game 1 finished: Complete, game 2 finished: EndRequested) | (none) | - |
| series: GameEnded(last game, SpectateCleanup) | Open(game 1 finished: Complete, game 2 finished: SpectateCleanup) | (none) | - |
| series: GameEnded(last game, UnhandledTickManagerShutdown) | Open(game 1 finished: Complete, game 2 finished: UnhandledTickManagerShutdown) | (none) | - |
| series: GameEnded(last game, GvsFailure) | Open(game 1 finished: Complete, game 2 finished: GvsFailure) | FetchWanted | - |
| series: GameEnded(last game, Other Whatever) | Open(game 1 finished: Complete, game 2 finished: Other Whatever) | (none) | - |
| series: GameEnded(a game that is not the last game, Complete) | Open(game 1 finished: Complete, game 2 running) | Anomaly | - |
| series: GameEnded(another series, Complete) | Open(game 1 finished: Complete, game 2 running) | Anomaly | - |
| series: Closed(Online, this series, AfterGame) | NoSet | SetClosed(AfterGame) | the closed set holds 2 games |
| series: Closed(Online, this series, MidGame) | NoSet | SetClosed(MidGame) | the closed set holds 2 games |
| series: Closed(Online, this series, Superseded) | NoSet | SetClosed(Interrupted) | the closed set holds 2 games |
| series: Closed(Online, this series, Rotated) | NoSet | SetClosed(Interrupted) | the closed set holds 2 games |
| series: Closed(Online, another series, AfterGame) | Open(game 1 finished: Complete, game 2 running) | Anomaly | - |
| series: BecamePractice(this series) | NoSet | SetDropped | the closed set holds 2 games |
| series: BecamePractice(another series) | Open(game 1 finished: Complete, game 2 running) | Anomaly | - |
| series: PracticeAfterClose | Open(game 1 finished: Complete, game 2 running) | Anomaly | - |
| series: Opened(Spectated) | Open(game 1 finished: Complete, game 2 running) | (none) | - |
| series: GameStarted(Offline, Training) | Open(game 1 finished: Complete, game 2 running) | (none) | - |
| series: Anomaly | Open(game 1 finished: Complete, game 2 running) | (none) | - |

## Open(game 1 running, options-changed flag set)

| Input | Next state | Effects | Recorded |
|---|---|---|---|
| series: Opened(Online, another series) | Open(no games) | SetClosed(Interrupted) + Anomaly | the closed set holds 1 game |
| series: Opened(Online, this series again) | Open(game 1 running, options-changed flag set) | Anomaly | - |
| series: GameStarted(Online, this series, a new game) | Open(game 1 running, game 2 running) | (none) | picks copied into the game; options changed before it: yes; options-changed flag cleared |
| series: GameStarted(Online, another series) | Open(game 1 running, options-changed flag set) | Anomaly | - |
| series: OptionsChanged(this series, before the next game) | Open(game 1 running, options-changed flag set) | (none) | - |
| series: OptionsChanged(this series, a game that already started) | Open(game 1 running, options-changed flag set) | (none) | - |
| series: OptionsChanged(another series) | Open(game 1 running, options-changed flag set) | (none) | - |
| series: GameEnded(last game, Complete) | Open(game 1 finished: Complete, options-changed flag set) | FetchWanted | - |
| series: GameEnded(last game, Disconnect) | Open(game 1 finished: Disconnect, options-changed flag set) | FetchWanted | - |
| series: GameEnded(last game, EndRequested) | Open(game 1 finished: EndRequested, options-changed flag set) | (none) | - |
| series: GameEnded(last game, SpectateCleanup) | Open(game 1 finished: SpectateCleanup, options-changed flag set) | (none) | - |
| series: GameEnded(last game, UnhandledTickManagerShutdown) | Open(game 1 finished: UnhandledTickManagerShutdown, options-changed flag set) | (none) | - |
| series: GameEnded(last game, GvsFailure) | Open(game 1 finished: GvsFailure, options-changed flag set) | FetchWanted | - |
| series: GameEnded(last game, Other Whatever) | Open(game 1 finished: Other Whatever, options-changed flag set) | (none) | - |
| series: GameEnded(a game that is not the last game, Complete) | Open(game 1 running, options-changed flag set) | Anomaly | - |
| series: GameEnded(another series, Complete) | Open(game 1 running, options-changed flag set) | Anomaly | - |
| series: Closed(Online, this series, AfterGame) | NoSet | SetClosed(AfterGame) | the closed set holds 1 game |
| series: Closed(Online, this series, MidGame) | NoSet | SetClosed(MidGame) | the closed set holds 1 game |
| series: Closed(Online, this series, Superseded) | NoSet | SetClosed(Interrupted) | the closed set holds 1 game |
| series: Closed(Online, this series, Rotated) | NoSet | SetClosed(Interrupted) | the closed set holds 1 game |
| series: Closed(Online, another series, AfterGame) | Open(game 1 running, options-changed flag set) | Anomaly | - |
| series: BecamePractice(this series) | NoSet | SetDropped | the closed set holds 1 game |
| series: BecamePractice(another series) | Open(game 1 running, options-changed flag set) | Anomaly | - |
| series: PracticeAfterClose | Open(game 1 running, options-changed flag set) | Anomaly | - |
| series: Opened(Spectated) | Open(game 1 running, options-changed flag set) | (none) | - |
| series: GameStarted(Offline, Training) | Open(game 1 running, options-changed flag set) | (none) | - |
| series: Anomaly | Open(game 1 running, options-changed flag set) | (none) | - |
