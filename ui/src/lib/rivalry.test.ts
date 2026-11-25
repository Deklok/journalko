import { describe, expect, it } from 'vitest';
import { hitColumns, monthMarks, rivalryPoints } from './rivalry';
import type { RivalStep } from './types';

const tz = 'America/Mexico_City';

// Steps one day apart from Sep 1 2026 (local noon), with the given results.
function steps(results: string, from = new Date(2026, 8, 1, 12).getTime()): RivalStep[] {
  return [...results].map((r, i) => ({
    seriesId: `s${i}`,
    startedAtMs: from + i * 86_400_000,
    result: r as RivalStep['result'],
    score: r === 'w' ? '2-1' : r === 'l' ? '1-2' : '2-2',
  }));
}

describe('rivalryPoints', () => {
  it('W W L goes up, up, then down from the middle line', () => {
    const p = rivalryPoints(steps('wwl'), 300, 80);
    expect(p.map((x) => x.kind)).toEqual(['w', 'w', 'l']);
    expect(p[0].y).toBeLessThan(40);
    expect(p[1].y).toBeLessThan(p[0].y);
    expect(p[2].y).toBeGreaterThan(p[1].y);
    expect(p[2].y).toBe(p[0].y);
  });

  it('a loss from the start goes below the middle line', () => {
    const p = rivalryPoints(steps('l'), 300, 80);
    expect(p[0].y).toBeGreaterThan(40);
  });

  it('an even set is a flat step', () => {
    const p = rivalryPoints(steps('wew'), 300, 80);
    expect(p[1].kind).toBe('e');
    expect(p[1].y).toBe(p[0].y);
    const flat = rivalryPoints(steps('e'), 300, 80);
    expect(flat[0].y).toBe(40);
  });

  it('the points span the width, evenly spaced, the line starting at x 0', () => {
    const p = rivalryPoints(steps('wlwlw'), 500, 80);
    expect(p.length).toBe(5);
    expect(p[0].x).toBe(100);
    expect(p[4].x).toBe(500);
    for (let i = 1; i < p.length; i++) expect(p[i].x - p[i - 1].x).toBeCloseTo(100);
  });

  it('a run of 40 wins fits the height, the last one on top', () => {
    const p = rivalryPoints(steps('w'.repeat(40)), 800, 80);
    expect(p.every((x) => x.y >= 0 && x.y <= 80)).toBe(true);
    expect(p[39].y).toBe(0);
    const down = rivalryPoints(steps('l'.repeat(40)), 800, 80);
    expect(down[39].y).toBe(80);
  });

  it('no steps, no points', () => {
    expect(rivalryPoints([], 300, 80)).toEqual([]);
  });
});

describe('monthMarks', () => {
  it('one mark per local month, at its first step', () => {
    const s: RivalStep[] = [
      { seriesId: 'a', startedAtMs: Date.parse('2026-09-03T20:00:00Z'), result: 'w', score: '2-0' },
      { seriesId: 'b', startedAtMs: Date.parse('2026-09-20T20:00:00Z'), result: 'l', score: '0-2' },
      { seriesId: 'c', startedAtMs: Date.parse('2026-10-02T20:00:00Z'), result: 'w', score: '2-1' },
    ];
    expect(monthMarks(s, tz)).toEqual([
      { index: 0, label: 'SEP' },
      { index: 2, label: 'OCT' },
    ]);
  });

  it('a set at 23:30 local on Sep 30 is September (it is Oct 1 in UTC)', () => {
    const s: RivalStep[] = [
      { seriesId: 'a', startedAtMs: Date.parse('2026-09-30T05:30:00Z'), result: 'w', score: '2-0' }, // Sep 29 23:30
      { seriesId: 'b', startedAtMs: Date.parse('2026-10-01T05:30:00Z'), result: 'w', score: '2-0' }, // Sep 30 23:30
      { seriesId: 'c', startedAtMs: Date.parse('2026-10-01T06:30:00Z'), result: 'l', score: '0-2' }, // Oct 1 00:30
    ];
    expect(monthMarks(s, tz)).toEqual([
      { index: 0, label: 'SEP' },
      { index: 2, label: 'OCT' },
    ]);
  });

  it('the PC time zone when none is given', () => {
    const late = new Date(2026, 8, 30, 23, 30).getTime();
    const s = steps('ww', late);
    expect(monthMarks(s)).toEqual([
      { index: 0, label: 'SEP' },
      { index: 1, label: 'OCT' },
    ]);
  });

  it('the same month a year later is a new mark', () => {
    const s: RivalStep[] = [
      { seriesId: 'a', startedAtMs: Date.parse('2026-09-10T20:00:00Z'), result: 'w', score: '2-0' },
      { seriesId: 'b', startedAtMs: Date.parse('2027-09-10T20:00:00Z'), result: 'w', score: '2-0' },
    ];
    expect(monthMarks(s, tz).map((m) => m.index)).toEqual([0, 1]);
  });

  it('no steps, no marks', () => {
    expect(monthMarks([])).toEqual([]);
  });
});

describe('hitColumns', () => {
  for (const n of [1, 2, 40]) {
    it(`${n} steps: columns cover [left, left + inner] with no gap and no overflow`, () => {
      const left = 6;
      const inner = 301;
      const cols = hitColumns(n, left, inner);
      expect(cols).toHaveLength(n);
      expect(cols[0].left).toBeCloseTo(left);
      cols.forEach((c, i) => {
        expect(c.width).toBeGreaterThan(0);
        if (i > 0) expect(c.left).toBeCloseTo(cols[i - 1].left + cols[i - 1].width);
      });
      const last = cols[n - 1];
      expect(last.left + last.width).toBeCloseTo(left + inner);
    });
  }

  it('no steps, no columns', () => {
    expect(hitColumns(0, 6, 300)).toEqual([]);
  });
});
