# Screen machine: transition table

Which tab and which set the window shows. Code: `ui/src/lib/screen.ts`, one test per row in `ui/src/lib/screen.test.ts`.
Written by hand (the generated tables under this folder come from `journal-core`; this one lives in the UI).
Scope 0 is the whole set; scope `n` is game `n`; scope `-n` is the match-up that starts at game `n` (a long set only: the screen finds it, and sends scope 0 when none starts there). `tiles` is how many game tiles the set has.
`tabs()` is the list of tabs there are: `home`, `history`, `characters`, `training` and `rivals` in the app; on the web `profile` too, and `training` only while the journal has some. In both, `tournaments` comes after `history` while a start.gg profile is connected, also while its sets are still looked for. When the tab on screen goes, the screen goes to `home`, and so does a step back to it. The app starts on `home`, with no set, no preset, no rival, no tourney and no bracket. `rival` is the picked
rival's player id (lower case); it stays through tab switches and `history`, and only a `rival` event replaces it. `tourney` stays the same way until another `tourney` event: the key of the picked series, or empty for all tournaments. `bracket` is which of its brackets are shown, main or side, or none for both. `preset` is a filter another tab sends to History
(Home's "All N sets", a character's "All N"); its counter `n` goes up with every one, so the same filter sent twice
still reaches the list.

The layout is not part of the machine: at 1,100 px and wider the list and the picked set sit side by side, and
with nothing picked on the History tab the app sends `open` for the newest set; below that the list opens a set full width and
Escape or Backspace send `back`.

A set opened from the list is marked `fromList`. When it closes onto that same list, the list is put back where it was;
every other screen that takes the place of another starts at its top (`scrollAfter`). On the web, what `isStep` says is a
step is one press of the browser's Back (`ui/src/web/back.ts`); `undone` is the screen it returns to.

| From | Event | To |
|---|---|---|
| no set | open `a` | set `a`, scope 0, from the list |
| no set | back, prev, next, scope, gone | unchanged |
| set `a` scope 0 | scope 3 of 5 tiles | scope 3 |
| set `a` scope 0 | scope 6 of 5 tiles | scope 5 (the last tile) |
| set `a` scope 8 | scope 8 of 3 tiles (a refresh with fewer games) | scope 3 |
| set `a` scope 2 | scope -4 of 5 tiles | scope -4 |
| set `a` scope 2 | scope -6 of 5 tiles | scope 0 |
| set `a` scope -4 | next of 5 tiles | scope 4 |
| set `a` scope -4 | prev | scope 0 |
| set `a` scope 5 | next of 5 tiles | unchanged |
| set `a` scope 2 | next of 5 tiles | scope 3 |
| set `a` scope 0 | prev | unchanged |
| set `a` scope 2 | prev | scope 1 |
| set `a` scope 2 | back | no set |
| set `a` scope 2 | gone | no set |
| set `a` scope 2 | open `b` | set `b`, scope 0, from the list |
| any | tab `t`, `t` in `tabs()` | tab `t`, no set, no preset (rival kept) |
| any | tab `t`, `t` not in `tabs()` | unchanged |
| any | history, filter `f`, set `a` | tab `history`, set `a` scope 0, preset `f` (n + 1) |
| any | history, nothing named | tab `history`, no set, preset `{}` (n + 1) |
| any | rival `r` | tab `rivals`, rival `r`, no set, no preset |
| rival `r` | tab `t`, `t` in `tabs()` | tab `t`, rival `r` kept, no set, no preset |
| any | tourney `s`, `tournaments` in `tabs()` | tab `tournaments`, tourney `s`, no bracket, no set, no preset (rival kept) |
| any | tourney `s`, `tournaments` not in `tabs()` | unchanged |
| tourney `s` | tab, history or rival | tourney `s` and the bracket kept |
| any | bracket `b` | bracket `b` |
| any | history with filter `{ opponentId: r }` | tab `history`, preset with that filter, rival unchanged |
| any | account | same tab, no set, no preset, no rival, no tourney, no bracket |

## The account on screen

A journal can hold more than one account (an account is one of the player's own player ids). The window shows one
at a time. Code: `ui/src/lib/account.ts`, one test per row in `ui/src/lib/account.test.ts`.

The rules behind the table:

- The window opens on the account that played last. It learns which one that is from its first answer about the
  top bar, and stays on it.
- It never moves by itself. If the other account plays while the window is open, its row in the picker moves to
  the top and nothing else happens.
- It moves when the player picks another account in the top bar, and when the account it was on is no longer in
  the journal (then it goes to the one that played last).
- Every move to another account counts as a switch. On a switch the screens are built again, so no filter, search or place in a list
  carries over, and the screen machine above gets an `account` event: the tab stays, the picked set, preset,
  rival and tourney go.
- Nothing is stored. A window that is closed and opened again starts over on the account that played last.

With one account in the journal the top bar shows no picker, and none of this is visible.

| State | Event | Result |
|---|---|---|
| no account yet | answer for `a` | on `a` |
| on `a` | answer for `a` | unchanged |
| on `a` | answer for `b`, `a` still in the journal | unchanged |
| on `a` | answer for `b`, `a` gone from the journal | on `b`, one more switch |
| on `a` | pick `b` | on `b`, one more switch |
| on `a` | pick `a` | unchanged |
| on the account with no id | answer for `a` | on `a`, no switch: the journal learned whose its rows are, and they are the same rows |
| on `a` | an answer that lists no accounts (the journal is being rebuilt) | unchanged |
