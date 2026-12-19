# Run machine: transition table

Generated from `crates/core/src/machine/run.rs` by the `run_transition_table_matches_docs` test. Do not edit by hand: change the machine, then regenerate from PowerShell with `$env:UPDATE_TABLES='1'; cargo test -p journal-core transition_table; Remove-Item Env:UPDATE_TABLES`.

One run of the game is the time between the game being opened and being closed. It is one sign-in,
so it has one region. This machine holds what is known about a run as a whole.

The rules behind the table:

- The game writes one "Looking For Affinity" line when it starts, naming the region of the run
  (`am`, `eu` or `apac`). That line is the only source of a run's region.
- A run with no such line has no region. This happens when the game wrote none, or when the app's
  first look at a log found it not written in the last minute (the game was closed, so the app entered
  it at its end). A log written in the last minute is read from its first line.
- A run that shows two different regions has no region either, and stays that way: the app does not
  pick one.
- The first "taking photo" line of the game's icon generator in a run names the signed-in player.
  Only that first one is taken: later lines of that kind name other people (friends, players in the
  lobby) and change nothing.
- A run the app joined late, after the game had already started, takes no player at all: the first
  such line it would see is as likely someone else's.
- A game played in a run with a region is looked up on that region's server. A game with no region,
  or with a region the app has no server for, follows the Riot Client's answer: `NA` on the Americas
  server, `EUW1` on the Europe server; any other answer sends nothing.

How to read the columns:

- **Input**: the fact a log line stated. `Player(A)` and `Player(B)` are player lines carrying two
  different player ids.
- **Next state**: what the run knows afterwards.

States (a run's region and its player are tracked side by side):

- `region unknown`: no region line seen yet.
- `region am`: one region seen.
- `region conflicted`: two different regions seen. Treated as no region.
- `player unknown` / `player A`: whether the first player line has been seen.
- `joined late`: the app started after the game; this never changes during a run.

## region unknown, player unknown

| Input | Next state |
|---|---|
| Region(am) | region am, player unknown |
| Region(eu) | region eu, player unknown |
| Player(A) | region unknown, player A |
| Player(B) | region unknown, player B |

## region am, player unknown

| Input | Next state |
|---|---|
| Region(am) | region am, player unknown |
| Region(eu) | region conflicted, player unknown |
| Player(A) | region am, player A |
| Player(B) | region am, player B |

## region conflicted, player unknown

| Input | Next state |
|---|---|
| Region(am) | region conflicted, player unknown |
| Region(eu) | region conflicted, player unknown |
| Player(A) | region conflicted, player A |
| Player(B) | region conflicted, player B |

## region unknown, player A

| Input | Next state |
|---|---|
| Region(am) | region am, player A |
| Region(eu) | region eu, player A |
| Player(A) | region unknown, player A |
| Player(B) | region unknown, player A |

## region unknown, player unknown, joined late

| Input | Next state |
|---|---|
| Region(am) | region am, player unknown, joined late |
| Region(eu) | region eu, player unknown, joined late |
| Player(A) | region unknown, player unknown, joined late |
| Player(B) | region unknown, player unknown, joined late |
