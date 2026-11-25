import { describe, expect, it } from 'vitest';
import { ringArc, ringLabel } from './ring';

describe('a win-rate ring', () => {
  it('fills the share of wins of its circle', () => {
    const half = ringArc(50, 14);
    expect(half.r).toBe(5.5);
    expect(half.won).toBeCloseTo(half.circle / 2);
    expect(ringArc(55, 14).won).toBeCloseTo(half.circle * 0.55);
  });
  it('is all losses at 0% and all wins at 100%', () => {
    expect(ringArc(0, 14).won).toBe(0);
    expect(ringArc(100, 14).won).toBeCloseTo(ringArc(100, 14).circle);
  });
  it('is empty when nothing was decided', () => {
    const none = ringArc(null, 20);
    expect(none.won).toBe(0);
    expect(none.decided).toBe(false);
    expect(ringArc(0, 20).decided).toBe(true);
  });
  it('says its percentage on hover', () => {
    expect(ringLabel('61%', 'sets')).toBe('61% of sets won');
    expect(ringLabel('1%', 'games')).toBe('1% of games won');
    expect(ringLabel(null, 'games')).toBe('No games decided yet');
  });
});
