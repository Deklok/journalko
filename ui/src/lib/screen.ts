// Which tab and which set are showing. Transition table: docs/machines/screen.md
import { training } from './training.svelte';
import { caps, type Caps, WEB } from './transport';
import type { HistoryFilter } from './types';

export type Tab = 'home' | 'history' | 'characters' | 'training' | 'rivals' | 'profile';

export function tabsFor(has: Caps): Tab[] {
  const all: Tab[] = ['home', 'history', 'characters', 'training', 'rivals', 'profile'];
  return all.filter((tab) => (tab !== 'training' || has.training) && (tab !== 'profile' || has.profile));
}

// The tabs there are now: Training comes and goes on the web.
export const tabs = (): Tab[] => tabsFor(caps(WEB, training.there));

// `set` is the picked set, `scope` 0 its whole set and n its game n. `preset` is a filter another
// tab sent History; `n` counts presets, so the same filter sent twice still reaches it. `rival` is the
// picked rival's player id; it survives tab switches and is only replaced by another `rival` event.
// `fromList`: the set was opened from History's list, which is still there behind it.
export type Screen = {
  tab: Tab;
  set: { seriesId: string; scope: number; fromList?: true } | null;
  preset: { filter: HistoryFilter; n: number } | null;
  rival: string | null;
};

export const initial: Screen = { tab: 'home', set: null, preset: null, rival: null };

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
  | { t: 'history'; filter?: HistoryFilter; seriesId?: string };

export function step(s: Screen, e: ScreenEvent): Screen {
  if (e.t === 'open') return { ...s, set: { seriesId: e.seriesId, scope: 0, fromList: true } };
  if (e.t === 'rival') return { tab: 'rivals', set: null, preset: null, rival: e.id };
  if (e.t === 'account') return { tab: s.tab, set: null, preset: null, rival: null };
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
  switch (e.t) {
    case 'scope':
      // Above the last tile (a refresh with fewer games) lands on the last tile.
      return e.scope >= 0 ? { ...s, set: { ...set, scope: Math.min(e.scope, e.tiles) } } : s;
    case 'next':
      return set.scope < e.tiles ? { ...s, set: { ...set, scope: set.scope + 1 } } : s;
    case 'prev':
      return set.scope > 0 ? { ...s, set: { ...set, scope: set.scope - 1 } } : s;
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

// The screen as it was: Home in place of a tab that is gone. A History that was left has to load its list again.
export function undone(now: Screen, was: Screen): Screen {
  if (!tabs().includes(was.tab)) return { ...initial, rival: was.rival };
  if (was.set === null || list(was) === list(now)) return was;
  return { ...was, set: { seriesId: was.set.seriesId, scope: was.set.scope } };
}
