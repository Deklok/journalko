import { describe, expect, it } from 'vitest';
import { historyList, isFiltered, type ListState } from './historyList';
import type { HistoryFilter, HistoryPage, HistoryRow, SetTotal } from './types';

const row = (id: string, startedAtMs: number) => ({ seriesId: id, startedAtMs }) as HistoryRow;
const page = (rows: HistoryRow[], nextBefore: number | null, total: SetTotal | null = null): HistoryPage => ({ rows, nextBefore, banner: null, rebuilding: false, total });
const won = (sets: number): SetTotal => ({ sets, won: sets, lost: 0, gamesWon: 2 * sets, gamesLost: 0 });

// Every fetch waits until the test answers it, so answers can be given in any order.
function rig(anyPage = false) {
  const calls: { before: number | undefined; filter: HistoryFilter; answer: (p: HistoryPage) => Promise<void> }[] = [];
  let state: ListState | null = null;
  const list = historyList(
    (before, filter) =>
      new Promise<HistoryPage>((resolve) => {
        calls.push({ before, filter, answer: async (p) => { resolve(p); await new Promise((r) => setTimeout(r, 0)); } });
      }),
    (s) => (state = s),
    'en',
    anyPage,
  );
  return { list, calls, state: () => state! };
}

describe('historyList', () => {
  it('a page asked under an old filter is not added under the new one', async () => {
    const r = rig();
    r.list.first();
    await r.calls[0].answer(page([row('a', 30), row('b', 20)], 20));
    r.list.more(); // filter {}: the page before 20
    r.list.setFilter({ result: 'win' });
    expect(r.state().rows).toEqual([]);
    expect(r.calls[2].filter).toEqual({ result: 'win' });
    await r.calls[2].answer(page([row('w', 25)], null));
    await r.calls[1].answer(page([row('c', 10)], null)); // late, from the old filter
    expect(r.state().rows.map((x) => x.seriesId)).toEqual(['w']);
    expect(r.state().nextBefore).toBe(null);
  });

  it('a first page of an old filter that answers last is dropped', async () => {
    const r = rig();
    r.list.setFilter({ lobby: 'casual' });
    r.list.setFilter({ lobby: 'private' });
    await r.calls[1].answer(page([row('p', 5)], null));
    await r.calls[0].answer(page([row('c', 9)], null));
    expect(r.state().rows.map((x) => x.seriesId)).toEqual(['p']);
  });

  it('more pages follow the current filter', async () => {
    const r = rig();
    r.list.setFilter({ character: 'lux' });
    await r.calls[0].answer(page([row('a', 30)], 30));
    r.list.more();
    expect(r.calls[1]).toMatchObject({ before: 30, filter: { character: 'lux' } });
    await r.calls[1].answer(page([row('b', 20)], null));
    expect(r.state().rows.map((x) => x.seriesId)).toEqual(['a', 'b']);
  });

  it('a reload keeps the filter and the older pages', async () => {
    const r = rig();
    r.list.setFilter({ result: 'loss' });
    await r.calls[0].answer(page([row('a', 30)], 30));
    r.list.more();
    await r.calls[1].answer(page([row('b', 20)], null));
    r.list.reload();
    expect(r.calls[2].filter).toEqual({ result: 'loss' });
    await r.calls[2].answer(page([row('new', 40), row('a', 30)], 30));
    expect(r.state().rows.map((x) => x.seriesId)).toEqual(['new', 'a', 'b']);
  });

  it('TOUR-line: the total stays with its mode until the next filter is answered, and through later pages', async () => {
    const r = rig();
    const shown = () => [r.state().total, r.state().mode];
    r.list.setFilter({ lobby: 'series:cup' });
    await r.calls[0].answer(page([row('a', 30)], 30, won(34)));
    expect(shown()).toEqual([won(34), 'series:cup']);
    r.list.more();
    await r.calls[1].answer(page([row('b', 20)], null));
    expect(shown(), 'TOUR-line: a later page took the total away').toEqual([won(34), 'series:cup']);
    r.list.setFilter({ lobby: 'series:open' });
    expect(shown(), 'TOUR-line: the total is gone, or another series has it, before the answer').toEqual([won(34), 'series:cup']);
    await r.calls[2].answer(page([row('c', 10)], null, won(3)));
    expect(shown()).toEqual([won(3), 'series:open']);
    r.list.reload();
    await r.calls[3].answer(page([row('d', 40)], null, won(4)));
    expect(shown(), 'TOUR-line: a new set is not counted').toEqual([won(4), 'series:open']);
  });

  it('WSG-live: other marks read every page on screen again, and no more', async () => {
    const r = rig();
    r.list.marked(1);
    r.list.setFilter({ lobby: 'private' });
    await r.calls[0].answer(page([row('a', 40), row('b', 30)], 30));
    r.list.more();
    await r.calls[1].answer(page([row('c', 20), row('d', 10)], 10));
    r.list.marked(2);
    // c is a tournament's now, so each page ends at another row.
    await r.calls[2].answer(page([row('new', 50), row('a', 40)], 40));
    await r.calls[3].answer(page([row('b', 30), row('d', 10)], 10));
    expect(r.state().rows.map((x) => x.seriesId)).toEqual(['new', 'a', 'b', 'd']);
    expect(r.state().nextBefore).toBe(10);
    expect(r.calls.map((c) => c.before)).toEqual([undefined, 30, undefined, 40]);
    r.list.more();
    expect(r.calls[4]).toMatchObject({ before: 10, filter: { lobby: 'private' } });
  });

  it('WSG-live: where names come in after their sets, every change reads every page on screen', async () => {
    const r = rig(true);
    r.list.first();
    await r.calls[0].answer(page([row('a', 40)], 40));
    r.list.more();
    await r.calls[1].answer(page([row('b', 30)], 30));
    r.list.reload();
    await r.calls[2].answer(page([row('a', 40)], 40));
    expect(r.calls.map((c) => c.before)).toEqual([undefined, 40, undefined, 40]);
  });

  it('WSG-live: a game that ends meanwhile does not leave the older pages with the old marks', async () => {
    const r = rig();
    r.list.marked(0);
    r.list.first();
    await r.calls[0].answer(page([row('a', 40)], 40));
    r.list.more();
    await r.calls[1].answer(page([row('b', 30)], null));
    r.list.marked(7);
    r.list.reload();
    await r.calls[2].answer(page([row('a', 40)], 40));
    await r.calls[3].answer(page([row('new', 50), row('a', 40)], 40));
    expect(r.calls.map((c) => c.before)).toEqual([undefined, 40, undefined, undefined, 40]);
    await r.calls[4].answer(page([row('b', 30)], null));
    // Read whole, so the next game reads one page.
    r.list.marked(7);
    r.list.reload();
    await r.calls[5].answer(page([row('newer', 60), row('new', 50)], 50));
    expect(r.calls.length).toBe(6);
    expect(r.state().rows.map((x) => x.seriesId)).toEqual(['newer', 'new', 'a', 'b']);
  });

  it('TRN-live: a filter picked while the pages are read again wins', async () => {
    const r = rig();
    r.list.marked(1);
    r.list.first();
    await r.calls[0].answer(page([row('a', 40)], 40));
    r.list.more();
    await r.calls[1].answer(page([row('b', 30)], null));
    r.list.marked(2);
    r.list.setFilter({ lobby: 'casual' });
    await r.calls[3].answer(page([row('z', 5)], null));
    await r.calls[2].answer(page([row('a', 40)], 40));
    expect(r.calls.length, 'nothing more is asked under the old one').toBe(4);
    expect(r.state().rows.map((x) => x.seriesId)).toEqual(['z']);
  });

  it('a filter that matches nothing is loaded and empty', async () => {
    const r = rig();
    r.list.setFilter({ opponent: 'nobody' });
    await r.calls[0].answer(page([], null));
    expect(r.state()).toMatchObject({ rows: [], loaded: true, failed: false });
  });
});

describe('isFiltered', () => {
  it('is off for an empty filter and a blank search', () => {
    expect(isFiltered({})).toBe(false);
    expect(isFiltered({ opponent: '   ' })).toBe(false);
  });
  it('is on for any field', () => {
    for (const f of [{ opponent: 'x' }, { opponentId: 'big-opp-0281' }, { result: 'win' }, { lobby: 'casual' }, { character: 'lux' }] as HistoryFilter[]) {
      expect(isFiltered(f)).toBe(true);
    }
  });
});

describe('I18N-switch', () => {
  it('I18N-switch: History restarts at page one on a language switch', async () => {
    const r = rig();
    r.list.first();
    await r.calls[0].answer(page([row('a', 30), row('b', 20)], 20));
    r.list.more();
    await r.calls[1].answer(page([row('c', 10)], null));
    expect(r.state().rows.map((x) => x.seriesId)).toEqual(['a', 'b', 'c']);
    expect(r.list.switched('en')).toBeUndefined();
    r.list.switched('es');
    expect(r.calls[2].before).toBeUndefined();
    await r.calls[2].answer(page([row('a', 30), row('b', 20)], 20));
    expect(r.state().rows.map((x) => x.seriesId), 'History restarts at page one').toEqual(['a', 'b']);
    expect(r.state().nextBefore).toBe(20);
  });

  it('I18N-switch: a reload that overtakes the switch keeps no old-language rows', async () => {
    const r = rig();
    r.list.first();
    await r.calls[0].answer(page([row('a', 30), row('b', 20)], 20));
    r.list.more();
    await r.calls[1].answer(page([row('c', 10)], null));
    r.list.switched('es');
    r.list.reload(); // journal-changed lands while the switch's first page is still being read
    await r.calls[3].answer(page([row('a', 30), row('b', 20)], 20));
    await r.calls[2].answer(page([row('a', 30), row('b', 20)], 20));
    expect(r.state().rows.map((x) => x.seriesId), 'no row stays in the old words').toEqual(['a', 'b']);
  });
});
