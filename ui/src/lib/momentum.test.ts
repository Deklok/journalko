import { describe, expect, it } from 'vitest';
import { lineOf, momentum } from './momentum';
import type { Tile } from './types';

describe('momentum', () => {
  it('goes up on a win and back on a loss', () => {
    const m = momentum('wl', 100, 40, 4);
    expect(m.mid).toBe(20);
    expect(m.segs).toEqual([
      { x1: 0, y1: 20, x2: 50, y2: 12, kind: 'w' },
      { x1: 50, y1: 12, x2: 100, y2: 20, kind: 'l' },
    ]);
  });
  it('never uses less than a range of two', () => expect(momentum('w', 100, 40, 4).segs[0].y2).toBe(12));
  it('fits a long lead inside the box', () => expect(momentum('wwww', 100, 40, 4).segs[3].y2).toBe(4));
  it('keeps a game with no winner flat', () => {
    const [a, n] = momentum('wn', 100, 40, 4).segs;
    expect(n).toEqual({ x1: 50, y1: a.y2, x2: 100, y2: a.y2, kind: 'n' });
  });
  it('leaves room for a game in progress', () => expect(momentum('w', 100, 40, 4, 2).segs[0].x2).toBe(50));
  it('has nothing to draw for an empty set', () => expect(momentum('', 100, 40, 4)).toEqual({ segs: [], mid: 20 }));
  it('stays finite and inside the box for 60 games', () => {
    for (const s of momentum('l'.repeat(60), 300, 28, 3).segs) {
      for (const v of [s.x1, s.y1, s.x2, s.y2]) expect(Number.isFinite(v)).toBe(true);
      expect(s.y2).toBeLessThanOrEqual(25);
    }
  });
  it('stays finite with no width, no height or a set of only unknown games', () => {
    for (const m of [momentum('wlw', 0, 28, 3), momentum('wlw', 100, 0, 3), momentum('nnnn', 100, 28, 3)]) {
      for (const s of m.segs) for (const v of [s.x1, s.y1, s.x2, s.y2]) expect(Number.isFinite(v)).toBe(true);
    }
    expect(momentum('nnnn', 100, 28, 3).segs.every((s) => s.y1 === 14 && s.y2 === 14)).toBe(true);
  });
});

describe('LONG-chart: a long set fits its own range', () => {
  const ys = (line: string) => {
    const { mid, segs } = momentum(line, 100, 104, 5, undefined, true);
    return [mid, ...segs.map((s) => s.y2)];
  };
  it('LONG-chart: the lowest and the highest lead are the bottom and the top', () => {
    const ahead = ys('w'.repeat(10));
    expect([ahead[0], ahead[10]], 'LONG-chart: never behind, even is the bottom').toEqual([99, 5]);
    const behind = ys('l'.repeat(10));
    expect([behind[0], behind[10]], 'LONG-chart: never ahead, even is the top').toEqual([5, 99]);
    const both = ys('lwwww');
    expect([both[0], both[1], both[5]]).toEqual([75.5, 99, 5]);
  });
  it('LONG-chart: a range is never less than two', () => {
    expect(ys('w')).toEqual([99, 52]);
    expect(ys('nnn')).toEqual([99, 99, 99, 99]);
  });
  it('LONG-chart: without it the range is the same above and below even', () => {
    expect(momentum('w'.repeat(10), 100, 104, 5).mid).toBe(52);
  });
});

describe('lineOf', () => {
  const tile = (won: boolean | null, state: Tile['state'] = 'recorded'): Tile => ({
    label: 'G',
    state,
    won,
    rounds: null,
    swap: false,
    myFaces: [],
    theirFaces: [],
  });
  it('reads each tile in order', () => {
    expect(lineOf([tile(true), tile(false), tile(null, 'pending'), tile(null, 'logonly'), tile(true)])).toBe('wlnnw');
  });
  it('leaves out the game being played', () => {
    expect(lineOf([tile(true), tile(null, 'running')])).toBe('w');
    expect(lineOf([tile(null, 'running'), tile(true)]), 'one that never ended has its place').toBe('nw');
  });
  it('is empty for no tiles', () => expect(lineOf([])).toBe(''));
});
