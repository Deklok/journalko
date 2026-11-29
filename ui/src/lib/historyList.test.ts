import { describe, expect, it } from 'vitest';
import { historyList, isFiltered, type ListState } from './historyList';
import type { HistoryFilter, HistoryPage, HistoryRow } from './types';

const row = (id: string, startedAtMs: number) => ({ seriesId: id, startedAtMs }) as HistoryRow;
const page = (rows: HistoryRow[], nextBefore: number | null): HistoryPage => ({ rows, nextBefore, banner: null, rebuilding: false });

// Every fetch waits until the test answers it, so answers can be given in any order.
function rig() {
  const calls: { before: number | undefined; filter: HistoryFilter; answer: (p: HistoryPage) => Promise<void> }[] = [];
  let state: ListState | null = null;
  const list = historyList(
    (before, filter) =>
      new Promise<HistoryPage>((resolve) => {
        calls.push({ before, filter, answer: async (p) => { resolve(p); await new Promise((r) => setTimeout(r, 0)); } });
      }),
    (s) => (state = s),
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
