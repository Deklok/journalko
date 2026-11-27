// Which tab and which set are showing. Transition table: docs/machines/screen.md
import type { HistoryFilter } from './types';

export type Tab = 'home' | 'history' | 'characters' | 'training' | 'rivals';
// Every tab, in the top bar's order.
export const TABS: Tab[] = ['home', 'history', 'characters', 'training', 'rivals'];

// `set` is the picked set, `scope` 0 its whole set and n its game n. `preset` is a filter another
// tab sent History; `n` counts presets, so the same filter sent twice still reaches it. `rival` is the
// picked rival's player id; it survives tab switches and is only replaced by another `rival` event.
export type Screen = {
  tab: Tab;
  set: { seriesId: string; scope: number } | null;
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
  // From the Rivals tab or a name: the Rivals tab with this rival picked.
  | { t: 'rival'; id: string }
  // From Home or Characters: History with this filter and, when named, this set picked.
  | { t: 'history'; filter?: HistoryFilter; seriesId?: string };

export function step(s: Screen, e: ScreenEvent): Screen {
  if (e.t === 'open') return { ...s, set: { seriesId: e.seriesId, scope: 0 } };
  if (e.t === 'rival') return { tab: 'rivals', set: null, preset: null, rival: e.id };
  if (e.t === 'account') return { tab: s.tab, set: null, preset: null, rival: null };
  if (e.t === 'tab') return TABS.includes(e.tab) ? { ...s, tab: e.tab, set: null, preset: null } : s;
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
