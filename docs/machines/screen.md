# Screen machine: transition table

Which tab and which set the window shows. Code: `ui/src/lib/screen.ts`, one test per row in `ui/src/lib/screen.test.ts`.
Written by hand (the generated tables under this folder come from `journal-core`; this one lives in the UI).
Scope 0 is the whole set; scope `n` is game `n`. `tiles` is how many game tiles the set has.
`TABS` is the list of tabs that exist: `home`, `history`, `characters`, `training` and `rivals`. The app starts on `home`, with no set, no preset and no rival. `rival` is the picked
rival's player id (lower case); it stays through tab switches and `history`, and only a `rival` event replaces it. `preset` is a filter another tab sends to History
(Home's "All N sets", a character's "All N"); its counter `n` goes up with every one, so the same filter sent twice
still reaches the list.

The layout is not part of the machine: at 1,100 px and wider the list and the picked set sit side by side, and
with nothing picked on the History tab the app sends `open` for the newest set; below that the list opens a set full width and
Escape or Backspace send `back`.

| From | Event | To |
|---|---|---|
| no set | open `a` | set `a`, scope 0 |
| no set | back, prev, next, scope, gone | unchanged |
| set `a` scope 0 | scope 3 of 5 tiles | scope 3 |
| set `a` scope 0 | scope 6 of 5 tiles | scope 5 (the last tile) |
| set `a` scope 8 | scope 8 of 3 tiles (a refresh with fewer games) | scope 3 |
| set `a` scope 2 | scope -1 | unchanged |
| set `a` scope 5 | next of 5 tiles | unchanged |
| set `a` scope 2 | next of 5 tiles | scope 3 |
| set `a` scope 0 | prev | unchanged |
| set `a` scope 2 | prev | scope 1 |
| set `a` scope 2 | back | no set |
| set `a` scope 2 | gone | no set |
| set `a` scope 2 | open `b` | set `b`, scope 0 |
| any | tab `t`, `t` in `TABS` | tab `t`, no set, no preset (rival kept) |
| any | tab `t`, `t` not in `TABS` | unchanged |
| any | history, filter `f`, set `a` | tab `history`, set `a` scope 0, preset `f` (n + 1) |
| any | history, nothing named | tab `history`, no set, preset `{}` (n + 1) |
| any | rival `r` | tab `rivals`, rival `r`, no set, no preset |
| rival `r` | tab `t`, `t` in `TABS` | tab `t`, rival `r` kept, no set, no preset |
| any | history with filter `{ opponentId: r }` | tab `history`, preset with that filter, rival unchanged |
