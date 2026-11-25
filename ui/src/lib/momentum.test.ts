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
  it('is empty for no tiles', () => expect(lineOf([])).toBe(''));
});
