// The second line of a compact history row: lobby, time, then the tags as text. `dated` shows the short day in
// place of the time ("Today", "Nov 8"), for lists with no day headers (a character's sets): the column there is
// about 340 px wide, too narrow for both.
import type { HistoryRow } from './types';
import { whenLabel } from './when';

export function rowSub(row: HistoryRow, nowMs: number, dated: boolean, timeZone?: string): string {
  const [day, time] = whenLabel(row.startedAtMs, nowMs, timeZone);
  return [row.lobby, dated ? day : time, row.swap ? '⇄ swap' : null, row.duoPartner ? `duo · ${row.duoPartner}` : null]
    .filter(Boolean)
    .join(' · ');
}
