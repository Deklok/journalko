// Which account the window shows. Transition table: docs/machines/screen.md ("The account on screen").
//
// The window opens on the account that played last and then stays on it: it moves only when the
// player picks another one, or when the account it was on is no longer in the journal.
import type { AccountRow } from './types';
import { dayLabel, sameDay } from './when';
import { t } from './i18n/lang.svelte';

// `current`: the account's id; null until the first shell answer. `switches` counts every move to
// another account after that; the screens are rebuilt when it changes, so filters, searches and
// the place in a list never carry over from one account to the next.
export type AccountState = { current: string | null; switches: number };

export const initialAccount: AccountState = { current: null, switches: 0 };

export type AccountEvent =
  // A shell answer: the account it is for, and the ids of every account in the journal.
  | { t: 'shell'; account: string; ids: string[] }
  // The player picked an account in the top bar.
  | { t: 'pick'; id: string };

export function step(s: AccountState, e: AccountEvent): AccountState {
  if (e.t === 'pick') return e.id === s.current ? s : { current: e.id, switches: s.switches + 1 };
  if (s.current === null) return { ...s, current: e.account };
  // Still there (or the answer is for it anyway): stay, whoever played meanwhile.
  if (e.account === s.current || e.ids.includes(s.current)) return s;
  // No account listed: the journal cannot be read right now (it is being rebuilt). Wait for it.
  if (e.ids.length === 0) return s;
  // The journal has learned whose its rows are: the same data under its real id, so not a switch.
  if (s.current === '') return { ...s, current: e.account };
  return { current: e.account, switches: s.switches + 1 };
}

// One account: the top bar is what it always was.
export function showPicker(accounts: AccountRow[]): boolean {
  return accounts.length >= 2;
}

// "Today", else "Nov 24" (with the year when it is another year): when an account last played.
export function lastPlayed(ms: number, nowMs: number, timeZone?: string): string {
  return sameDay(ms, nowMs, timeZone) ? t().today : dayLabel(ms, nowMs, timeZone);
}
