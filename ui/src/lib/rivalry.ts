// The rivalry line of a rival's page: one step per set in time order, up for a set won, down for a set
// lost, flat for an even set, starting on the middle line. Pure geometry; RivalryLine draws it.
import type { RivalStep } from './types';
import { monthOf } from './when';

export type RivalPoint = { x: number; y: number; kind: 'w' | 'l' | 'e' };

// The line starts at (0, height / 2); step i ends at x = (i + 1) * width / n, so the last one is on the
// right edge. The vertical scale fits the largest lead, with a floor of three so a 1-0 does not fill
// the whole height.
export function rivalryPoints(steps: RivalStep[], width: number, height: number): RivalPoint[] {
  if (steps.length === 0) return [];
  const mid = height / 2;
  const leads: number[] = [];
  let lead = 0;
  for (const s of steps) {
    lead += s.result === 'w' ? 1 : s.result === 'l' ? -1 : 0;
    leads.push(lead);
  }
  const range = Math.max(3, ...leads.map(Math.abs));
  const step = Math.max(0, width) / steps.length;
  return steps.map((s, i) => ({ x: (i + 1) * step, y: mid - (leads[i] * mid) / range, kind: s.result }));
}

// The month labels under the line: the first step of each local month, labelled "SEP".
export function monthMarks(steps: RivalStep[], timeZone?: string): { index: number; label: string }[] {
  const marks: { index: number; label: string }[] = [];
  let last: number | null = null;
  steps.forEach((s, index) => {
    const m = monthOf(s.startedAtMs, timeZone);
    if (m.key !== last) marks.push({ index, label: m.label });
    last = m.key;
  });
  return marks;
}

// The hover columns of the line: n columns side by side that together cover exactly [left, left + inner],
// each one ending on its own step's dot (dot i is at left + (i + 1) * inner / n), so every step has a
// target and nothing leaves the box.
export function hitColumns(n: number, left: number, inner: number): { left: number; width: number }[] {
  if (n <= 0) return [];
  const width = Math.max(0, inner) / n;
  return Array.from({ length: n }, (_, i) => ({ left: left + i * width, width }));
}
