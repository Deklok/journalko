// Which tab and which set are showing. Transition table: docs/machines/screen.md
import { tournaments } from './tournaments.svelte';
import { training } from './training.svelte';
import { caps, type Caps, WEB } from './transport';
import type { Bracket, HistoryFilter } from './types';

export type Tab = 'home' | 'history' | 'tournaments' | 'characters' | 'training' | 'rivals' | 'profile';

export function tabsFor(has: Caps): Tab[] {
  const all: Tab[] = ['home', 'history', 'tournaments', 'characters', 'training', 'rivals', 'profile'];
  return all.filter((tab) => (has as Partial<Record<Tab, boolean>>)[tab] !== false);
}

// The tabs there are now: Tournaments comes and goes with the start.gg profile, and Training on the web.
export const tabs = (): Tab[] => tabsFor(caps(WEB, training.there, tournaments.there));

// `set` is the picked set, `scope` 0 its whole set, n its game n and -n the match-up that starts at game n. `preset` is a filter another
// tab sent History; `n` counts presets, so the same filter sent twice still reaches it. `rival` is the
// picked rival's player id; it survives tab switches and is only replaced by another `rival` event.
// `tourney` is kept the same way: the picked series' key, `''` for all tournaments, and `bracket` which of
// its brackets are shown, `null` for both.
// `fromList`: the set was opened from History's list, which is still there behind it.
export type Screen = {
  tab: Tab;
  set: { seriesId: string; scope: number; fromList?: true } | null;
  preset: { filter: HistoryFilter; n: number } | null;
  rival: string | null;
  tourney: string | null;
  bracket: Bracket | null;
};

export const initial: Screen = { tab: 'home', set: null, preset: null, rival: null, tourney: null, bracket: null };

export type ScreenEvent =
  | { t: 'open'; seriesId: string }
  | { t: 'scope'; scope: number; tiles: number }
  | { t: 'next'; tiles: number }
  | { t: 'prev' }
  | { t: 'back' }
  | { t: 'gone' }
  | { t: 'tab'; tab: Tab }
  // Another account is on screen: the tab stays, everything picked under the old account goes.
  | { t: 'account' }
  | { t: 'rival'; id: string }
  | { t: 'tourney'; series: string }
  | { t: 'bracket'; bracket: Bracket | null }
  | { t: 'history'; filter?: HistoryFilter; seriesId?: string };

export function step(s: Screen, e: ScreenEvent): Screen {
  if (e.t === 'open') return { ...s, set: { seriesId: e.seriesId, scope: 0, fromList: true } };
  if (e.t === 'rival') return { ...s, tab: 'rivals', set: null, preset: null, rival: e.id };
  if (e.t === 'tourney') return tabs().includes('tournaments') ? { ...s, tab: 'tournaments', set: null, preset: null, tourney: e.series, bracket: null } : s;
  if (e.t === 'bracket') return { ...s, bracket: e.bracket };
  if (e.t === 'account') return { ...initial, tab: s.tab };
  if (e.t === 'tab') return tabs().includes(e.tab) ? { ...s, tab: e.tab, set: null, preset: null } : s;
  if (e.t === 'history') {
    return {
      ...s,
      tab: 'history',
      set: e.seriesId ? { seriesId: e.seriesId, scope: 0 } : null,
      preset: { filter: e.filter ?? {}, n: (s.preset?.n ?? 0) + 1 },
    };
  }
  const set = s.set;
  if (set === null) return s;
  const pick = (scope: number): Screen => ({ ...s, set: { ...set, scope } });
  switch (e.t) {
    case 'scope':
      // Past the last tile (a refresh with fewer games) a game lands on the last one, a match-up on the whole set.
      if (e.scope < 0) return pick(-e.scope <= e.tiles ? e.scope : 0);
      return pick(Math.min(e.scope, e.tiles));
    case 'next':
      if (set.scope < 0) return pick(-set.scope);
      return set.scope < e.tiles ? pick(set.scope + 1) : s;
    case 'prev':
      return set.scope === 0 ? s : pick(Math.max(set.scope - 1, 0));
    case 'back':
    case 'gone':
      return { ...s, set: null };
  }
}

const list = (s: Screen) => `${s.tab} ${s.preset?.n ?? 0}`;

// Where the page is scrolled to when one screen gives way to another: History's list is put back where it
// was when a set opened from it closes, and anything else that is new starts at its top.
export function scrollAfter(was: Screen, now: Screen): 'list' | 'top' | 'stay' {
  if (list(was) !== list(now)) return 'top';
  if (was.set !== null && now.set === null) return was.set.fromList ? 'list' : 'top';
  return 'stay';
}

// Whether someone who went from one screen to the other would press Back to return. Wide, a set opens
// beside the list.
export function isStep(was: Screen, now: Screen, wide: boolean): boolean {
  return list(was) !== list(now) || (!wide && was.set?.seriesId !== now.set?.seriesId);
}

// History as it was narrowed by hand, for the way back to it: leaving forgets its filter.
export function narrowed(s: Screen, filter: HistoryFilter): Screen {
  return { ...s, preset: { filter, n: (s.preset?.n ?? 0) + 1 } };
}

// The screen as it was: Home in place of a tab that is gone. A History that was left has to load its list again.
export function undone(now: Screen, was: Screen): Screen {
  if (!tabs().includes(was.tab)) return { ...initial, rival: was.rival, tourney: was.tourney };
  if (was.set === null || list(was) === list(now)) return was;
  return { ...was, set: { seriesId: was.set.seriesId, scope: was.set.scope } };
}
