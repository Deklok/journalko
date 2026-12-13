import { afterEach, describe, expect, it } from 'vitest';
import { localDays } from '../lib/when';
import { moved, revive, setClock, type Offset } from './clock';

// Sunday 2026-12-06 22:00 UTC, the demo's now; a set at 16:30 that day.
const NOW = Date.UTC(2026, 11, 6, 22);
const SET = Date.UTC(2026, 11, 6, 16, 30);
const SUNDAY = Date.UTC(2026, 11, 6);
const DAY = 86_400_000;

// How a viewer in `timeZone` is behind UTC, as their browser says it.
function offsetIn(timeZone: string): Offset {
  const format = new Intl.DateTimeFormat('en-US', { timeZone, hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric' });
  return (ms) => {
    const p = Object.fromEntries(format.formatToParts(ms).map(({ type, value }) => [type, Number(value)]));
    return (ms - Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute)) / 60_000;
  };
}
const read = (ms: number, timeZone: string) =>
  new Intl.DateTimeFormat('en-GB', { timeZone, weekday: 'short', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(ms);

const RealDate = Date;
afterEach(() => {
  globalThis.Date = RealDate;
});

describe('DEMO-clock: the demo’s times read the same in every time zone', () => {
  for (const zone of ['America/Mexico_City', 'Asia/Tokyo', 'Europe/Madrid']) {
    it(`DEMO-clock: in ${zone}, now is Sunday 22:00 and the set was at 16:30`, () => {
      const offset = offsetIn(zone);
      expect(read(moved(NOW, offset), zone)).toBe('Sun 22:00');
      const file = JSON.parse(JSON.stringify({ nowMs: NOW, rows: [{ startedAtMs: SET, games: 3 }] }), revive(offset));
      expect(read(file.rows[0].startedAtMs, zone)).toBe('Sun 16:30');
      expect(file.rows[0].games).toBe(3);
      // Today is the file's Sunday, as the exporter worked it out.
      expect(localDays(new Date(file.nowMs), zone).today).toEqual([moved(SUNDAY, offset), moved(SUNDAY + DAY, offset)]);
    });
  }

  it('DEMO-clock: a set just after the viewer’s clocks went forward reads at its own time', () => {
    // Auckland went to summer time at 14:00 UTC on Saturday 2026-09-26.
    const offset = offsetIn('Pacific/Auckland');
    expect(read(moved(Date.UTC(2026, 8, 26, 16, 30), offset), 'Pacific/Auckland')).toBe('Sat 16:30');
  });

  it('DEMO-clock: the clock starts at the file’s now and runs on; a date given stays that date', () => {
    setClock(NOW);
    const at = Date.now();
    expect(Math.abs(at - NOW)).toBeLessThan(1000);
    expect(Math.abs(new Date().getTime() - NOW)).toBeLessThan(1000);
    expect(new Date(5).getTime()).toBe(5);
    expect(new Date(2026, 0, 2).getDate()).toBe(2);
    expect(Date.UTC(1970, 0, 1)).toBe(0);
  });
});
