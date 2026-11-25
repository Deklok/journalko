// A win-rate ring: the lime arc is the share of wins, drawn clockwise from the top over the red of the
// losses. The share and its percentage text come from the journal (the UI never counts); this only draws them.
export const RING_STROKE = 3;

export type RingArc = { r: number; circle: number; won: number; decided: boolean };

export function ringArc(win: number | null, size: number): RingArc {
  const r = (size - RING_STROKE) / 2;
  const circle = 2 * Math.PI * r;
  if (win === null) return { r, circle, won: 0, decided: false };
  return { r, circle, won: (circle * Math.min(100, Math.max(0, win))) / 100, decided: true };
}

export function ringLabel(pct: string | null, what: 'sets' | 'games'): string {
  return pct === null ? `No ${what} decided yet` : `${pct} of ${what} won`;
}
