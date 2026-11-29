import { describe, expect, it } from 'vitest';
import { afterEach } from 'vitest';
import { dayIndex, dayLabel, lastLabel, localDays, monthDays, monthOf, msToNextDay, whenLabel, sinceLabel } from './when';
import { setLanguage } from './i18n/lang.svelte';

const tz = 'America/Mexico_City';
const now = Date.parse('2026-11-21T04:30:00Z'); // Nov 20, 22:30 local

describe('whenLabel', () => {
  it('today', () => {
    expect(whenLabel(Date.parse('2026-11-21T04:19:08Z'), now, tz)).toEqual(['Today', '22:19']);
  });
  it('yesterday', () => {
    expect(whenLabel(Date.parse('2026-11-20T05:59:59Z'), now, tz)).toEqual(['Yesterday', '23:59']);
  });
  it('earlier this year', () => {
    expect(whenLabel(Date.parse('2026-11-08T04:01:00Z'), now, tz)).toEqual(['Nov 7', '22:01']);
  });
  it('another year', () => {
    expect(whenLabel(Date.parse('2025-11-08T04:01:00Z'), now, tz)).toEqual(['Nov 7 2025', '22:01']);
  });
});

describe('dayLabel', () => {
  it('the month and day, never Today, with the year when it is another year', () => {
    expect(dayLabel(Date.parse('2026-11-21T04:19:08Z'), now, tz)).toBe('Nov 20');
    expect(dayLabel(Date.parse('2026-09-03T20:00:00Z'), now, tz)).toBe('Sep 3');
    expect(dayLabel(Date.parse('2025-11-08T04:01:00Z'), now, tz)).toBe('Nov 7 2025');
  });
});

describe('sinceLabel', () => {
  it('reads as month, day and year', () => {
    expect(sinceLabel(Date.UTC(2026, 10, 20, 18, 0), 'UTC')).toBe('Nov 20, 2026');
    expect(sinceLabel(Date.UTC(2026, 0, 2, 3, 0), 'America/Mexico_City')).toBe('Jan 1, 2026');
  });
});

describe('localDays', () => {
  const berlin = 'Europe/Berlin';
  const local = (ms: number) =>
    new Intl.DateTimeFormat('en-GB', { timeZone: berlin, weekday: 'short', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(ms);

  it('a plain Wednesday: today and the week from Monday 00:00', () => {
    const { today, week } = localDays(new Date('2026-11-18T15:00:00Z'), berlin);
    expect(today).toEqual([Date.parse('2026-11-17T23:00:00Z'), Date.parse('2026-11-18T23:00:00Z')]);
    expect(week.length).toBe(8);
    expect(week[0]).toBe(Date.parse('2026-11-15T23:00:00Z'));
    expect(local(week[0])).toBe('Mon 00:00');
    for (let i = 1; i < 8; i++) expect(week[i] - week[i - 1]).toBe(86_400_000);
  });

  it('the clock-change Sunday is 25 hours and the week still starts on Monday 00:00', () => {
    const { today, week } = localDays(new Date('2026-10-25T12:00:00Z'), berlin);
    expect(today).toEqual([Date.parse('2026-10-24T22:00:00Z'), Date.parse('2026-10-25T23:00:00Z')]);
    expect(today[1] - today[0]).toBe(25 * 3_600_000);
    expect(week[0]).toBe(Date.parse('2026-10-18T22:00:00Z'));
    expect(week[7]).toBe(Date.parse('2026-10-25T23:00:00Z'));
    for (const b of week) expect(local(b).endsWith('00:00')).toBe(true);
    for (let i = 1; i < 8; i++) expect(week[i]).toBeGreaterThan(week[i - 1]);
    expect(local(week[0])).toBe('Mon 00:00');
  });

  it('a Monday is its own week start, and the day edge is local', () => {
    const tz = 'America/Mexico_City';
    const { today, week } = localDays(new Date('2026-11-16T05:59:00Z'), tz); // Sunday 23:59 local
    expect(today[0]).toBe(Date.parse('2026-11-15T06:00:00Z'));
    expect(week[0]).toBe(Date.parse('2026-11-09T06:00:00Z'));
    const after = localDays(new Date('2026-11-16T06:01:00Z'), tz); // Monday 00:01 local
    expect(after.week[0]).toBe(Date.parse('2026-11-16T06:00:00Z'));
    expect(after.today[0]).toBe(after.week[0]);
  });
});

describe('monthDays', () => {
  it('November 2026: 30 days, 31 strictly increasing local midnights', () => {
    const b = monthDays(2026, 10, tz);
    expect(b.length).toBe(31);
    for (let i = 1; i < b.length; i++) expect(b[i]).toBeGreaterThan(b[i - 1]);
    expect(b[0]).toBe(Date.parse('2026-11-01T06:00:00Z'));
    expect(b[30]).toBe(Date.parse('2026-12-01T06:00:00Z'));
  });
  it('a month with the European clock change has its 25-hour day', () => {
    const berlin = 'Europe/Berlin';
    const b = monthDays(2026, 9, berlin);
    expect(b.length).toBe(32);
    expect(b[0]).toBe(Date.parse('2026-09-30T22:00:00Z'));
    expect(b[25] - b[24]).toBe(25 * 3_600_000); // Oct 25
    expect(b[31]).toBe(Date.parse('2026-10-31T23:00:00Z'));
    for (let i = 1; i < b.length; i++) expect(b[i]).toBeGreaterThan(b[i - 1]);
  });
  it('February of a leap year', () => {
    expect(monthDays(2028, 1, 'UTC').length).toBe(30);
  });
});

describe('lastLabel', () => {
  // now: Friday Nov 20, 22:30 local
  it('today and yesterday', () => {
    expect(lastLabel(Date.parse('2026-11-20T07:00:00Z'), now, tz)).toBe('Today');
    expect(lastLabel(Date.parse('2026-11-20T05:59:00Z'), now, tz)).toBe('Yesterday');
  });
  it('a weekday name within six days', () => {
    expect(lastLabel(Date.parse('2026-11-18T18:00:00Z'), now, tz)).toBe('Wed');
    expect(lastLabel(Date.parse('2026-11-14T18:00:00Z'), now, tz)).toBe('Sat');
  });
  it('then the date', () => {
    expect(lastLabel(Date.parse('2026-11-13T18:00:00Z'), now, tz)).toBe('Nov 13');
    expect(lastLabel(Date.parse('2025-11-13T18:00:00Z'), now, tz)).toBe('Nov 13 2025');
  });
});

describe('msToNextDay', () => {
  it('one minute before local midnight', () => {
    expect(msToNextDay(Date.parse('2026-11-21T05:59:00Z'), tz)).toBe(60_000); // 23:59 local
  });
  it('the 25-hour clock-change Sunday in Berlin: noon is 12 hours from midnight', () => {
    expect(msToNextDay(Date.parse('2026-10-25T11:00:00Z'), 'Europe/Berlin')).toBe(12 * 3_600_000);
  });
  it('exactly at midnight it is a whole day away', () => {
    expect(msToNextDay(Date.parse('2026-11-21T06:00:00Z'), tz)).toBe(86_400_000);
  });
});

describe('dayIndex', () => {
  it('Monday 00:00 is 0 and Sunday 23:59 is 6, local', () => {
    expect(dayIndex(Date.parse('2026-11-16T06:00:00Z'), tz)).toBe(0);
    expect(dayIndex(Date.parse('2026-11-23T05:59:00Z'), tz)).toBe(6);
    expect(dayIndex(Date.parse('2026-11-21T04:30:00Z'), tz)).toBe(4); // Friday 22:30 local
  });
});

describe('a day that starts with a clock jump at midnight', () => {
  // Havana, 2026-03-08: clocks jump from 00:00 CST to 01:00 CDT; the day starts at 05:00 UTC.
  const havana = 'America/Havana';
  it('msToNextDay at 23:30 the evening before is 30 minutes', () => {
    expect(msToNextDay(Date.parse('2026-03-08T04:30:00Z'), havana)).toBe(30 * 60_000);
  });
  it('that day is 23 hours long, and the day before 24', () => {
    const jump = localDays(new Date('2026-03-08T17:00:00Z'), havana);
    expect(jump.today[0]).toBe(Date.parse('2026-03-08T05:00:00Z'));
    expect(jump.today[1] - jump.today[0]).toBe(23 * 3_600_000);
    const before = localDays(new Date('2026-03-07T17:00:00Z'), havana);
    expect(before.today[1] - before.today[0]).toBe(24 * 3_600_000);
  });
  it('the 25-hour day in Berlin measures 25 hours from its own midnight', () => {
    const d = localDays(new Date('2026-10-25T00:30:00Z'), 'Europe/Berlin');
    expect(d.today[1] - d.today[0]).toBe(25 * 3_600_000);
    expect(msToNextDay(d.today[0], 'Europe/Berlin')).toBe(25 * 3_600_000);
  });
});

describe('I18N-dates: Spanish', () => {
  afterEach(() => setLanguage('en'));
  it('I18N-dates: today, yesterday and dates read in Spanish', () => {
    setLanguage('es');
    expect(whenLabel(Date.parse('2026-11-21T04:19:08Z'), now, tz)).toEqual(['Hoy', '22:19']);
    expect(whenLabel(Date.parse('2026-11-20T05:59:59Z'), now, tz)).toEqual(['Ayer', '23:59']);
    expect(whenLabel(Date.parse('2026-11-08T04:01:00Z'), now, tz)).toEqual(['7 nov', '22:01']);
    expect(whenLabel(Date.parse('2025-11-08T04:01:00Z'), now, tz)).toEqual(['7 nov 2025', '22:01']);
    expect(dayLabel(Date.parse('2026-11-08T04:01:00Z'), now, tz)).toBe('7 nov');
    expect(sinceLabel(Date.parse('2026-11-08T04:01:00Z'), tz)).toBe('7 nov 2026');
    expect(monthOf(Date.parse('2026-09-08T04:01:00Z'), tz).label).toBe('SEP');
  });
  it('I18N-dates: a weekday within six days reads Lun … Dom', () => {
    setLanguage('es');
    // Nov 16 2026 is a Monday.
    expect(lastLabel(Date.parse('2026-11-16T18:00:00Z'), now, tz)).toBe('Lun');
    expect(lastLabel(Date.parse('2026-11-15T18:00:00Z'), now, tz)).toBe('Dom');
  });
  it('I18N-dates: English is unchanged after a switch back', () => {
    setLanguage('es');
    setLanguage('en');
    expect(whenLabel(Date.parse('2026-11-08T04:01:00Z'), now, tz)).toEqual(['Nov 7', '22:01']);
  });
});
