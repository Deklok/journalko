import type { Words } from '../lib/i18n/en';
import { dayLabel } from '../lib/when';
import type { Me } from './server';

export function checkedLabel(checkedAtMs: number | null, nowMs: number, w: Words): string {
  if (checkedAtMs === null) return '';
  const minutes = Math.floor((nowMs - checkedAtMs) / 60_000);
  if (minutes < 1) return w.web.checkedNow;
  return minutes < 60 ? w.web.checkedMinutes(minutes) : w.web.checkedHours(Math.floor(minutes / 60));
}

export function seenLabel(seenAtMs: number, nowMs: number, w: Words): string {
  const minutes = Math.floor((nowMs - seenAtMs) / 60_000);
  if (minutes < 1) return w.web.seenNow;
  if (minutes < 60) return w.web.seenMinutes(minutes);
  return minutes < 24 * 60 ? w.web.seenHours(Math.floor(minutes / 60)) : w.web.seenDay(dayLabel(seenAtMs, nowMs));
}

// How often to ask: sooner while something takes seconds.
export function pollEveryMs(me: Me | null): number {
  return me?.state === 'ready' && (me.rebuilding || me.import?.state === 'listing' || me.startgg?.looking) ? 5_000 : 30_000;
}
