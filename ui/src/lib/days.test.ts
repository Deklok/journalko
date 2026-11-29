import { describe, expect, it } from 'vitest';
import { groupByDay } from './days';
import type { HistoryRow, Outcome } from './types';

const at = (y: number, m: number, d: number, h: number, min: number) => new Date(y, m - 1, d, h, min).getTime();

function row(id: string, startedAtMs: number, outcome: Outcome): HistoryRow {
  return {
    seriesId: id,
    startedAtMs,
    score: null,
    outcome,
    live: outcome === 'open',
    games: 0,
    unscored: 0,
    lobby: null,
    lobbyKind: null,
    theirFaces: [],
    theirNames: [],
    theirIds: [],
    myFaces: [],
    duoPartner: null,
    swap: false,
    line: '',
  };
}

const now = new Date(2026, 10, 21, 12, 0);

describe('groupByDay', () => {
  const rows = [
    row('a', at(2026, 11, 21, 10, 0), 'win'),
    row('b', at(2026, 11, 21, 9, 0), 'loss'),
    row('c', at(2026, 11, 21, 8, 0), 'open'),
    row('d', at(2026, 11, 20, 22, 0), 'even'),
    row('e', at(2026, 11, 20, 21, 0), 'loss'),
    row('f', at(2026, 11, 17, 20, 0), 'none'),
  ];

  it('makes one group per local day, newest first, labelled like the rows', () => {
    const groups = groupByDay(rows, true, now);
    expect(groups.map((g) => g.label)).toEqual(['Today', 'Yesterday', 'Nov 17']);
    expect(groups.map((g) => g.rows.map((r) => r.seriesId))).toEqual([['a', 'b', 'c'], ['d', 'e'], ['f']]);
    expect(new Set(groups.map((g) => g.key)).size).toBe(3);
  });

  it('counts every set, and only won and lost sets in the record', () => {
    const [today, yesterday, older] = groupByDay(rows, true, now);
    expect([today.sets, today.wins, today.losses]).toEqual([3, 1, 1]);
    expect([yesterday.sets, yesterday.wins, yesterday.losses]).toEqual([2, 0, 1]);
    expect([older.sets, older.wins, older.losses]).toEqual([1, 0, 0]);
  });

  it('marks only the last group incomplete while more pages exist', () => {
    expect(groupByDay(rows, true, now).map((g) => g.complete)).toEqual([true, true, true]);
    expect(groupByDay(rows, false, now).map((g) => g.complete)).toEqual([true, true, false]);
  });

  it('puts 23:59 and 00:01 on different days', () => {
    const groups = groupByDay([row('late', at(2026, 11, 19, 0, 1), 'win'), row('early', at(2026, 11, 18, 23, 59), 'win')], true, now);
    expect(groups.length).toBe(2);
  });

  it('has no group for no rows', () => {
    expect(groupByDay([], true, now)).toEqual([]);
  });
});
