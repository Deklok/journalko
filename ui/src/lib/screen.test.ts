import { describe, expect, it } from 'vitest';
import { initial, step, TABS, type Screen, type Tab } from './screen';

const history: Screen = { tab: 'history', set: null, preset: null, rival: null };
const set = (seriesId: string, scope: number): Screen => ({ tab: 'history', set: { seriesId, scope }, preset: null, rival: null });
const home: Screen = { tab: 'home', set: null, preset: null, rival: null };

describe('screen machine', () => {
  it('account: a switch keeps the tab and drops what belonged to the old account', () => {
    const before: Screen = { tab: 'rivals', set: { seriesId: 's', scope: 2 }, preset: { filter: { character: 'lux' }, n: 4 }, rival: 'x' };
    expect(step(before, { t: 'account' })).toEqual({ tab: 'rivals', set: null, preset: null, rival: null });
    expect(step(home, { t: 'account' })).toEqual(home);
  });

  it('history: open goes to the whole set', () => {
    expect(step(history, { t: 'open', seriesId: 'a' })).toEqual(set('a', 0));
  });

  it('history: every other event leaves it unchanged', () => {
    for (const e of [
      { t: 'back' },
      { t: 'prev' },
      { t: 'next', tiles: 5 },
      { t: 'scope', scope: 2, tiles: 5 },
      { t: 'gone' },
    ] as const) {
      expect(step(history, e)).toEqual(history);
    }
  });

  it('set: scope inside the tiles moves', () => {
    expect(step(set('a', 0), { t: 'scope', scope: 3, tiles: 5 })).toEqual(set('a', 3));
  });

  it('set: scope above the tiles lands on the last tile', () => {
    expect(step(set('a', 0), { t: 'scope', scope: 6, tiles: 5 })).toEqual(set('a', 5));
    expect(step(set('a', 8), { t: 'scope', scope: 8, tiles: 3 })).toEqual(set('a', 3));
  });

  it('set: negative scope is ignored', () => {
    expect(step(set('a', 2), { t: 'scope', scope: -1, tiles: 5 })).toEqual(set('a', 2));
  });

  it('set: next stops at the last tile', () => {
    expect(step(set('a', 5), { t: 'next', tiles: 5 })).toEqual(set('a', 5));
  });

  it('set: next moves one tile', () => {
    expect(step(set('a', 2), { t: 'next', tiles: 5 })).toEqual(set('a', 3));
  });

  it('set: prev stops at the whole set', () => {
    expect(step(set('a', 0), { t: 'prev' })).toEqual(set('a', 0));
  });

  it('set: prev moves one tile back', () => {
    expect(step(set('a', 2), { t: 'prev' })).toEqual(set('a', 1));
  });

  it('set: back returns to history', () => {
    expect(step(set('a', 2), { t: 'back' })).toEqual(history);
  });

  it('set: gone returns to history', () => {
    expect(step(set('a', 2), { t: 'gone' })).toEqual(history);
  });

  it('set: open another set starts at its whole set', () => {
    expect(step(set('a', 2), { t: 'open', seriesId: 'b' })).toEqual(set('b', 0));
  });

  it('a_refresh_keeps_the_scope', () => {
    const s = set('a', 2);
    expect(step(s, { t: 'scope', scope: 2, tiles: 7 })).toEqual(s);
  });

  it('tab: a tab in TABS switches and clears the set', () => {
    expect(TABS).toContain('history');
    expect(step(set('a', 2), { t: 'tab', tab: 'history' })).toEqual(history);
  });

  it('tab: a tab not in TABS changes nothing', () => {
    const unknown = 'lab' as Tab;
    expect(step(set('a', 2), { t: 'tab', tab: unknown })).toEqual(set('a', 2));
    expect(step(history, { t: 'tab', tab: unknown })).toEqual(history);
  });

  it('tab: training switches and clears the set and the preset', () => {
    const preset = step(home, { t: 'history', filter: { character: 'lux' } });
    expect(step(preset, { t: 'tab', tab: 'training' })).toEqual({ tab: 'training', set: null, preset: null, rival: null });
  });

  it('the app starts on home', () => {
    expect(initial).toEqual(home);
    expect(TABS).toEqual(['home', 'history', 'characters', 'training', 'rivals']);
  });

  it('history: goes to History with that set picked and the filter preset', () => {
    const got = step(home, { t: 'history', filter: { character: 'lux', mine: true }, seriesId: 'a' });
    expect(got.tab).toBe('history');
    expect(got.set).toEqual({ seriesId: 'a', scope: 0 });
    expect(got.preset?.filter).toEqual({ character: 'lux', mine: true });
  });

  it('history: with nothing named it opens the list unfiltered, nothing picked', () => {
    const got = step(set('a', 3), { t: 'history' });
    expect(got).toEqual({ tab: 'history', set: null, preset: { filter: {}, n: 1 }, rival: null });
  });

  it('history: the same preset twice is a new preset each time', () => {
    const once = step(home, { t: 'history', filter: { result: 'win' } });
    const twice = step(once, { t: 'history', filter: { result: 'win' } });
    expect(twice.preset?.n).toBe((once.preset?.n ?? 0) + 1);
  });

  it('tab: switching tabs clears the set and the preset', () => {
    const preset = step(home, { t: 'history', filter: { result: 'win' }, seriesId: 'a' });
    expect(step(preset, { t: 'tab', tab: 'characters' })).toEqual({ tab: 'characters', set: null, preset: null, rival: null });
    expect(step(preset, { t: 'tab', tab: 'history' })).toEqual(history);
  });

  it('rival: picks the rival on the Rivals tab, no set, no preset', () => {
    const from = step(step(home, { t: 'history', filter: { result: 'win' }, seriesId: 'a' }), { t: 'rival', id: 'old' });
    expect(from).toEqual({ tab: 'rivals', set: null, preset: null, rival: 'old' });
    expect(step(set('a', 2), { t: 'rival', id: 'r' })).toEqual({ tab: 'rivals', set: null, preset: null, rival: 'r' });
  });

  it('rival: a tab switch keeps the rival and clears the set and the preset', () => {
    const picked = step(home, { t: 'rival', id: 'r' });
    expect(step(picked, { t: 'tab', tab: 'history' })).toEqual({ ...history, rival: 'r' });
    expect(step(picked, { t: 'tab', tab: 'rivals' })).toEqual({ tab: 'rivals', set: null, preset: null, rival: 'r' });
    expect(step({ ...set('a', 1), rival: 'r' }, { t: 'tab', tab: 'home' })).toEqual({ ...home, rival: 'r' });
  });

  it('rival: history with an opponent filter keeps the rival unchanged', () => {
    const picked = step(home, { t: 'rival', id: 'r' });
    const got = step(picked, { t: 'history', filter: { opponentId: 'r', opponentName: 'Rival0001' } });
    expect(got).toEqual({
      tab: 'history',
      set: null,
      preset: { filter: { opponentId: 'r', opponentName: 'Rival0001' }, n: 1 },
      rival: 'r',
    });
    expect(step(home, { t: 'history', filter: { opponentId: 'x' } }).rival).toBeNull();
  });
});
