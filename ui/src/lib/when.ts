// The one place the UI touches time: "Today 21:40", "Nov 7 22:01" ("Hoy 21:40", "7 nov 22:01").
// Month and day names come from the language's own lists, not Intl (whose abbreviations vary by version).
import { t as words } from './i18n/lang.svelte';

// "Nov 20" or "Nov 20 2025": the year only when it is not `thisYear`.
function shortDate(p: Parts, thisYear: number): string {
  const w = words();
  const month = w.months[p.month - 1];
  return p.year === thisYear ? w.dayMonth(p.day, month) : w.dayMonthYear(p.day, month, p.year);
}

type Parts = { year: number; month: number; day: number; hour: number; minute: number };

function parts(ms: number, timeZone?: string): Parts {
  const fmt = new Intl.DateTimeFormat('en-US', {
    timeZone,
    hourCycle: 'h23',
    year: 'numeric',
    month: 'numeric',
    day: 'numeric',
    hour: 'numeric',
    minute: 'numeric',
  });
  const p: Record<string, number> = {};
  for (const x of fmt.formatToParts(ms)) if (x.type !== 'literal') p[x.type] = Number(x.value);
  return { year: p.year, month: p.month, day: p.day, hour: p.hour, minute: p.minute };
}

// Calendar day number, so "yesterday" is a day apart whatever the clock says.
const dayNumber = (p: Parts) => Date.UTC(p.year, p.month - 1, p.day) / 86_400_000;

export function whenLabel(ms: number, nowMs: number, timeZone?: string): [string, string] {
  const t = parts(ms, timeZone);
  const now = parts(nowMs, timeZone);
  const time = `${String(t.hour).padStart(2, '0')}:${String(t.minute).padStart(2, '0')}`;
  const apart = dayNumber(now) - dayNumber(t);
  if (apart === 0) return [words().today, time];
  if (apart === 1) return [words().yesterday, time];
  return [shortDate(t, now.year), time];
}

// "Nov 20" (with the year when it is another year), never "Today": a day named in a sentence, such as
// when a rival was first and last met.
export function dayLabel(ms: number, nowMs: number, timeZone?: string): string {
  return shortDate(parts(ms, timeZone), parts(nowMs, timeZone).year);
}

// Whether two instants fall on the same local calendar day.
export function sameDay(ms: number, nowMs: number, timeZone?: string): boolean {
  return dayNumber(parts(ms, timeZone)) === dayNumber(parts(nowMs, timeZone));
}

// The local month of an instant: `key` tells months apart across years, `label` reads "SEP".
export function monthOf(ms: number, timeZone?: string): { key: number; label: string } {
  const t = parts(ms, timeZone);
  return { key: t.year * 12 + t.month - 1, label: words().months[t.month - 1].toUpperCase() };
}

// "Nov 20, 2026": when tracking began, in the top bar.
export function sinceLabel(ms: number, timeZone?: string): string {
  const t = parts(ms, timeZone);
  return words().fullDate(t.day, words().months[t.month - 1], t.year);
}

const DAY_MS = 86_400_000;

// How far the zone's clock is ahead of UTC at `ms`.
function offsetAt(ms: number, timeZone?: string): number {
  const fmt = new Intl.DateTimeFormat('en-US', {
    timeZone,
    hourCycle: 'h23',
    year: 'numeric',
    month: 'numeric',
    day: 'numeric',
    hour: 'numeric',
    minute: 'numeric',
    second: 'numeric',
  });
  const p: Record<string, number> = {};
  for (const x of fmt.formatToParts(ms)) if (x.type !== 'literal') p[x.type] = Number(x.value);
  const asUtc = Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second);
  return asUtc - Math.floor(ms / 1000) * 1000;
}

// The UTC instant of 00:00 local on a calendar day (`dayNumber`: days since 1970-01-01).
function midnight(day: number, timeZone?: string): number {
  const wall = day * DAY_MS;
  let at = wall - offsetAt(wall, timeZone);
  // Twice: the offset at the guess can differ from the one at the real midnight near a clock change.
  at = wall - offsetAt(at, timeZone);
  // A clock that jumps forward at 00:00 has no midnight that day: the guess then lands on 23:00 of the day
  // before. The day starts where the jump lands, measured with the offset from before the jump.
  if (dayNumber(parts(at, timeZone)) !== day) at = wall - offsetAt(at - 3_600_000, timeZone);
  return at;
}

// Local day boundaries as UTC ms, for the Home window: today is [00:00, next 00:00) and the week is
// eight boundaries, Monday 00:00 first. Days follow the zone, so a clock-change day is 23 or 25 hours.
export function localDays(now: Date, timeZone?: string): { today: [number, number]; week: number[] } {
  const p = parts(now.getTime(), timeZone);
  const today = dayNumber(p);
  // 1970-01-01 was a Thursday: (day + 3) mod 7 is days since Monday.
  const monday = today - ((((today + 3) % 7) + 7) % 7);
  return {
    today: [midnight(today, timeZone), midnight(today + 1, timeZone)],
    week: Array.from({ length: 8 }, (_, i) => midnight(monday + i, timeZone)),
  };
}

// Local day boundaries of a month as UTC ms (`month` 0-based, as in Date): days + 1 instants, from
// 00:00 on the 1st to 00:00 on the 1st of the next month. A clock-change day is 23 or 25 hours.
export function monthDays(year: number, month: number, timeZone?: string): number[] {
  const first = Date.UTC(year, month, 1) / DAY_MS;
  const days = new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
  return Array.from({ length: days + 1 }, (_, i) => midnight(first + i, timeZone));
}

// "Today", "Yesterday", a weekday name within six days ("Wed"), then "Nov 30" (with the year when it
// is another year): when a team was last labbed.
export function lastLabel(ms: number, nowMs: number, timeZone?: string): string {
  const t = parts(ms, timeZone);
  const now = parts(nowMs, timeZone);
  const apart = dayNumber(now) - dayNumber(t);
  if (apart === 0) return words().today;
  if (apart === 1) return words().yesterday;
  // 1970-01-01 was a Thursday: (day + 4) mod 7 counts from Sunday.
  if (apart > 1 && apart <= 6) return words().weekdays[(((dayNumber(t) + 4) % 7) + 7) % 7];
  return shortDate(t, now.year);
}

// Training's window: this week from Monday 00:00, and the shown month's day boundaries.
export function trainingWindow(now: Date, year: number, month: number, timeZone?: string): { week: [number, number]; month: number[] } {
  const { week } = localDays(now, timeZone);
  return { week: [week[0], week[7]], month: monthDays(year, month, timeZone) };
}

// Milliseconds until the next local 00:00 (a whole day when it is exactly midnight): when Home moves to the new day.
export function msToNextDay(nowMs: number, timeZone?: string): number {
  return localDays(new Date(nowMs), timeZone).today[1] - nowMs;
}

// The local weekday, 0 for Monday to 6 for Sunday: today's column on Home.
export function dayIndex(nowMs: number, timeZone?: string): number {
  // 1970-01-01 was a Thursday: (day + 3) mod 7 counts from Monday.
  return (((dayNumber(parts(nowMs, timeZone)) + 3) % 7) + 7) % 7;
}
