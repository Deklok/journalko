import { describe, expect, it } from 'vitest';
import { landed, listFor, refreshed } from './labList';
import type { LabSession } from './types';

const s = (key: string, at: number, active = '1m'): LabSession => ({ key, startedAtMs: at, faces: [], fuse: null, active });

describe('the "All N sessions" list', () => {
  it('keeps its pages while the newest session stays the same', () => {
    let list = listFor([s('g9', 9)]);
    const gen = list.gen;
    list = landed(list, gen, { rows: [s('g9', 9), s('g8', 8)], nextBefore: 8 });
    expect(refreshed(list, [s('g9', 9)])).toBe(list);
  });
  it('starts again when a new session arrives', () => {
    let list = listFor([s('g9', 9)]);
    list = landed(list, list.gen, { rows: [s('g9', 9)], nextBefore: null });
    const next = refreshed(list, [s('g10', 10), s('g9', 9)]);
    expect(next.rows).toEqual([]);
    expect(next.done).toBe(false);
    expect(next.next).toBeNull();
    expect(next.gen).toBe(list.gen + 1);
  });
  it('updates the newest session in place when it grows (online training: a reset adds a game to it)', () => {
    let list = listFor([s('g9', 9, '1m')]);
    list = landed(list, list.gen, { rows: [s('g9', 9, '1m'), s('g8', 8)], nextBefore: 8 });
    const next = refreshed(list, [s('g9', 9, '2m'), s('g8', 8)]);
    expect(next.gen).toBe(list.gen);
    expect(next.rows.map((r) => [r.key, r.active])).toEqual([
      ['g9', '2m'],
      ['g8', '1m'],
    ]);
    expect(next.next).toBe(8);
    expect(refreshed(next, [s('g9', 9, '2m')])).toBe(next);
  });
  it('drops a page that was asked for before the list started again', () => {
    const list = listFor([s('g9', 9)]);
    const stale = list.gen;
    const next = refreshed(list, [s('g10', 10)]);
    expect(landed(next, stale, { rows: [s('g9', 9)], nextBefore: 8 })).toBe(next);
  });
  it('appends pages in order and never shows a session twice', () => {
    let list = listFor([s('g3', 3)]);
    list = landed(list, list.gen, { rows: [s('g3', 3), s('g2', 2)], nextBefore: 2 });
    list = landed(list, list.gen, { rows: [s('g2', 2), s('g1', 1)], nextBefore: null });
    expect(list.rows.map((r) => r.key)).toEqual(['g3', 'g2', 'g1']);
    expect(list.done).toBe(true);
  });
});

describe('I18N-switch: the open sessions list', () => {
  it('I18N-switch: Lab sessions start again on a language switch', () => {
    const latest = [{ key: 'k1' } as LabSession];
    const list = landed(listFor(latest, 0, 'en'), 0, { rows: latest, nextBefore: 5 });
    expect(refreshed(list, latest, 'en')).toBe(list);
    const next = refreshed(list, latest, 'es');
    expect(next.rows, 'Lab sessions start again on a language switch').toEqual([]);
    expect([next.gen, next.lang]).toEqual([1, 'es']);
  });
});
