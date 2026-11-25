// The history list grouped by the local day a set started on, newest first.
import type { HistoryRow } from './types';
import { whenLabel } from './when';

export type DayGroup = {
  key: string;
  label: string;
  rows: HistoryRow[];
  sets: number;
  // Won and lost sets only: even, open and unscored sets count in `sets` alone.
  wins: number;
  losses: number;
  // False for the last group while older pages may still hold more of that day.
  complete: boolean;
};

function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
}

// `rows` newest first, as the pages give them.
export function groupByDay(rows: HistoryRow[], noMorePages: boolean, now: Date): DayGroup[] {
  const groups: DayGroup[] = [];
  for (const row of rows) {
    const key = dayKey(row.startedAtMs);
    let g = groups[groups.length - 1];
    if (!g || g.key !== key) {
      g = { key, label: whenLabel(row.startedAtMs, now.getTime())[0], rows: [], sets: 0, wins: 0, losses: 0, complete: true };
      groups.push(g);
    }
    g.rows.push(row);
    g.sets++;
    if (row.outcome === 'win') g.wins++;
    if (row.outcome === 'loss') g.losses++;
  }
  if (!noMorePages && groups.length > 0) groups[groups.length - 1].complete = false;
  return groups;
}
