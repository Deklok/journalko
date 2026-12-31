import { afterEach, describe, expect, it } from 'vitest';
import { caps } from './transport';
import { initial, isStep, narrowed, scrollAfter, step, tabs, tabsFor, undone, type Screen, type Tab } from './screen';
import { connected } from './tournaments.svelte';

const history: Screen = { tab: 'history', set: null, preset: null, rival: null, tourney: null, bracket: null };
const set = (seriesId: string, scope: number): Screen => ({ tab: 'history', set: { seriesId, scope }, preset: null, rival: null, tourney: null, bracket: null });
// Opened from History's list.
const opened = (seriesId: string): Screen => ({ ...history, set: { seriesId, scope: 0, fromList: true } });
const home: Screen = { ...history, tab: 'home' };

describe('screen machine', () => {
  afterEach(() => connected(null));

  it('account: a switch keeps the tab and drops what belonged to the old account', () => {
    const before: Screen = { tab: 'rivals', set: { seriesId: 's', scope: 2 }, preset: { filter: { character: 'lux' }, n: 4 }, rival: 'x', tourney: 'cup', bracket: 'side' };
    expect(step(before, { t: 'account' })).toEqual({ ...home, tab: 'rivals' });
    expect(step(home, { t: 'account' })).toEqual(home);
  });

  it('history: open goes to the whole set', () => {
    expect(step(history, { t: 'open', seriesId: 'a' })).toEqual(opened('a'));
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

  it('LONG-scope: a match-up is picked by its first game, and one past the tiles gives the whole set', () => {
    for (const [scope, picked] of [[-1, -1], [-4, -4], [-5, -5], [-6, 0]]) {
      expect(step(set('a', 2), { t: 'scope', scope, tiles: 5 }), `LONG-scope: ${scope} of 5 tiles`).toEqual(set('a', picked));
    }
  });

  it('LONG-keys: next goes into the match-up’s first game, prev to the whole set', () => {
    for (const from of [1, 4, 5]) {
      expect(step(set('a', -from), { t: 'next', tiles: 5 }), 'LONG-keys: next').toEqual(set('a', from));
      expect(step(set('a', -from), { t: 'prev' }), 'LONG-keys: prev').toEqual(set('a', 0));
    }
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
    expect(step(set('a', 2), { t: 'open', seriesId: 'b' })).toEqual(opened('b'));
  });

  it('a_refresh_keeps_the_scope', () => {
    const s = set('a', 2);
    expect(step(s, { t: 'scope', scope: 2, tiles: 7 })).toEqual(s);
  });

  it('tab: a tab there is switches and clears the set', () => {
    expect(tabs()).toContain('history');
    expect(step(set('a', 2), { t: 'tab', tab: 'history' })).toEqual(history);
  });

  it('tab: a tab that isn’t there changes nothing', () => {
    const unknown = 'lab' as Tab;
    expect(step(set('a', 2), { t: 'tab', tab: unknown })).toEqual(set('a', 2));
    expect(step(history, { t: 'tab', tab: unknown })).toEqual(history);
  });

  it('tab: training switches and clears the set and the preset', () => {
    const preset = step(home, { t: 'history', filter: { character: 'lux' } });
    expect(step(preset, { t: 'tab', tab: 'training' })).toEqual({ ...home, tab: 'training' });
  });

  it('the app starts on home', () => {
    expect(initial).toEqual(home);
    expect(tabs()).toEqual(['home', 'history', 'characters', 'training', 'rivals']);
  });

  it('WEB-caps: the web has Profile, and Training only when told; the app is as it was', () => {
    expect(tabsFor(caps(true))).toEqual(['home', 'history', 'characters', 'rivals', 'profile']);
    expect(tabsFor(caps(true, true))).toEqual(['home', 'history', 'characters', 'training', 'rivals', 'profile']);
    expect(tabsFor(caps(false))).toEqual(['home', 'history', 'characters', 'training', 'rivals']);
    expect(caps(true)).toEqual({ training: false, tournaments: false, updater: false, profile: true, desktop: false });
  });

  it('TOUR-tab: Tournaments comes after History while a profile is connected, also while its sets are looked for', () => {
    const profile = { profile: 'start.gg/user/a', sets: 0, tourneys: 0, looking: true, trouble: false };
    connected(profile);
    expect(tabs()).toEqual(['home', 'history', 'tournaments', 'characters', 'training', 'rivals']);
    expect(tabsFor(caps(true, true, true))).toHaveLength(7);
    for (const nobody of [undefined, null, { ...profile, unknown: true }]) {
      connected(nobody);
      expect(tabs(), 'TOUR-tab: the tab with no profile').not.toContain('tournaments');
    }
    connected({ ...profile, looking: false, trouble: true });
    expect(tabs(), 'TOUR-icon: also while start.gg is out of reach').toContain('tournaments');
  });

  it('TOUR-nav: tourney goes to the tab with that series picked, and nowhere while there is no tab', () => {
    const from: Screen = { ...set('a', 2), preset: { filter: { lobby: 'series:cup' }, n: 1 }, rival: 'r' };
    expect(step(from, { t: 'tourney', series: 'cup' })).toEqual(from);
    connected({ profile: '', sets: 1, tourneys: 1, looking: false, trouble: false });
    const cup = step(from, { t: 'tourney', series: 'cup' });
    expect(cup).toEqual({ tab: 'tournaments', set: null, preset: null, rival: 'r', tourney: 'cup', bracket: null });
    const side = step(cup, { t: 'bracket', bracket: 'side' });
    expect([side, isStep(cup, side, true)], 'the brackets on a page are no step').toEqual([{ ...cup, bracket: 'side' }, false]);
    expect(undone(step(side, { t: 'history', seriesId: 'a' }), side).bracket, 'TOUR-nav: Back finds the bracket picked').toBe('side');
    expect([step(side, { t: 'tourney', series: 'open' }).bracket, step(side, { t: 'account' }).bracket], 'TOUR-nav: another page shows both').toEqual([null, null]);
    expect(step(cup, { t: 'tourney', series: '' }).tourney).toBe('');
    for (const e of [{ t: 'tab', tab: 'home' }, { t: 'history', seriesId: 'a' }, { t: 'rival', id: 'x' }] as const) expect(step(cup, e).tourney).toBe('cup');
  });

  it('TOUR-nav: the way back from a series’ page is History as it was narrowed, also by hand', () => {
    connected({ profile: '', sets: 1, tourneys: 1, looking: false, trouble: false });
    const filter = { lobby: 'series:cup' };
    const was = narrowed(history, filter);
    const cup = step(was, { t: 'tourney', series: 'cup' });
    const tile = step(cup, { t: 'history', filter, seriesId: 'a' });
    expect([isStep(was, cup, true), isStep(cup, tile, true), isStep(cup, step(cup, { t: 'tourney', series: 'open' }), true)]).toEqual([true, true, false]);
    expect(undone(tile, cup)).toEqual(cup);
    expect(undone(cup, was).preset?.filter).toEqual(filter);
    connected(null);
    expect(undone(tile, cup)).toEqual({ ...home, tourney: 'cup', bracket: null });
  });

  it('history: goes to History with that set picked and the filter preset', () => {
    const got = step(home, { t: 'history', filter: { character: 'lux', mine: true }, seriesId: 'a' });
    expect(got.tab).toBe('history');
    expect(got.set).toEqual({ seriesId: 'a', scope: 0 });
    expect(got.preset?.filter).toEqual({ character: 'lux', mine: true });
  });

  it('history: with nothing named it opens the list unfiltered, nothing picked', () => {
    const got = step(set('a', 3), { t: 'history' });
    expect(got).toEqual({ ...history, preset: { filter: {}, n: 1 } });
  });

  it('history: the same preset twice is a new preset each time', () => {
    const once = step(home, { t: 'history', filter: { result: 'win' } });
    const twice = step(once, { t: 'history', filter: { result: 'win' } });
    expect(twice.preset?.n).toBe((once.preset?.n ?? 0) + 1);
  });

  it('tab: switching tabs clears the set and the preset', () => {
    const preset = step(home, { t: 'history', filter: { result: 'win' }, seriesId: 'a' });
    expect(step(preset, { t: 'tab', tab: 'characters' })).toEqual({ ...home, tab: 'characters' });
    expect(step(preset, { t: 'tab', tab: 'history' })).toEqual(history);
  });

  it('rival: picks the rival on the Rivals tab, no set, no preset', () => {
    const from = step(step(home, { t: 'history', filter: { result: 'win' }, seriesId: 'a' }), { t: 'rival', id: 'old' });
    expect(from).toEqual({ ...home, tab: 'rivals', rival: 'old' });
    expect(step(set('a', 2), { t: 'rival', id: 'r' })).toEqual({ ...home, tab: 'rivals', rival: 'r' });
  });

  it('rival: a tab switch keeps the rival and clears the set and the preset', () => {
    const picked = step(home, { t: 'rival', id: 'r' });
    expect(step(picked, { t: 'tab', tab: 'history' })).toEqual({ ...history, rival: 'r' });
    expect(step(picked, { t: 'tab', tab: 'rivals' })).toEqual({ ...home, tab: 'rivals', rival: 'r' });
    expect(step({ ...set('a', 1), rival: 'r' }, { t: 'tab', tab: 'home' })).toEqual({ ...home, rival: 'r' });
  });

  it('rival: history with an opponent filter keeps the rival unchanged', () => {
    const picked = step(home, { t: 'rival', id: 'r' });
    const got = step(picked, { t: 'history', filter: { opponentId: 'r', opponentName: 'Rival0001' } });
    expect(got).toEqual({
      ...history,
      preset: { filter: { opponentId: 'r', opponentName: 'Rival0001' }, n: 1 },
      rival: 'r',
    });
    expect(step(home, { t: 'history', filter: { opponentId: 'x' } }).rival).toBeNull();
  });

  it('SCROLL-rule: the list is put back only when a set closes onto the list it was opened from', () => {
    const fromList = step(history, { t: 'open', seriesId: 'a' });
    const closed = (s: Screen) => scrollAfter(s, step(s, { t: 'back' }));
    expect(closed(fromList)).toBe('list');
    expect(closed(step(fromList, { t: 'scope', scope: 2, tiles: 5 }))).toBe('list');
    expect(scrollAfter(fromList, step(fromList, { t: 'gone' }))).toBe('list');
    expect(scrollAfter(fromList, step(fromList, { t: 'tab', tab: 'history' }))).toBe('list');

    const fromHome = step(home, { t: 'history', seriesId: 'a' });
    const fromRivals = step({ ...home, tab: 'rivals', rival: 'r' }, { t: 'history', seriesId: 'a' });
    expect(closed(fromHome)).toBe('top');
    expect(closed(fromRivals)).toBe('top');
    for (const e of [{ t: 'tab', tab: 'home' }, { t: 'rival', id: 'r' }] as const) {
      expect(scrollAfter(fromList, step(fromList, e))).toBe('top');
    }
    // Its list had been narrowed to what another tab sent: without that it is another list.
    const narrowed = step(step(home, { t: 'history', filter: { result: 'win' } }), { t: 'open', seriesId: 'a' });
    expect(scrollAfter(narrowed, step(narrowed, { t: 'tab', tab: 'history' }))).toBe('top');
  });

  it('SCROLL-rule: opening a set or picking a rival beside the list moves nothing', () => {
    expect(scrollAfter(history, step(history, { t: 'open', seriesId: 'a' }))).toBe('stay');
    const rivals: Screen = { ...home, tab: 'rivals', rival: 'r' };
    expect(scrollAfter(rivals, step(rivals, { t: 'rival', id: 'other' }))).toBe('stay');
  });

  it('BACK-steps: another tab is a step; a set is one where it takes the whole page', () => {
    const fromList = step(history, { t: 'open', seriesId: 'a' });
    expect(isStep(home, step(home, { t: 'tab', tab: 'characters' }), true)).toBe(true);
    expect(isStep(home, step(home, { t: 'rival', id: 'r' }), true)).toBe(true);
    expect(isStep(home, step(home, { t: 'history', seriesId: 'a' }), true)).toBe(true);
    expect(isStep(history, fromList, false)).toBe(true);
    expect(isStep(history, fromList, true)).toBe(false);
    const rivals: Screen = { ...home, tab: 'rivals', rival: null };
    expect(isStep(rivals, step(rivals, { t: 'rival', id: 'first' }), true)).toBe(false);
    expect(isStep(fromList, step(fromList, { t: 'scope', scope: 1, tiles: 3 }), false)).toBe(false);
    expect(isStep(home, step(home, { t: 'tab', tab: 'home' }), false)).toBe(false);
  });

  it('BACK-undo: a set reopened after its list was left does not put the new list where the old one was', () => {
    const fromList = step(history, { t: 'open', seriesId: 'a' });
    const back = undone(step(fromList, { t: 'tab', tab: 'characters' }), fromList);
    expect(back).toEqual(set('a', 0));
    expect(scrollAfter(back, step(back, { t: 'back' }))).toBe('top');
    expect(undone(fromList, history)).toEqual(history);
    expect(undone(history, fromList)).toEqual(fromList);
  });
});
