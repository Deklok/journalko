import type { Tile } from './types';

// The momentum line of a set: it starts on the "even" line in the middle, a won game steps up, a
// lost one steps down, a game with no known winner stays flat. Pure geometry; MomentumLine draws it.

export type Seg = { x1: number; y1: number; x2: number; y2: number; kind: 'w' | 'l' | 'n' };
export type Momentum = { segs: Seg[]; mid: number };

// `line` is one letter per game ('w', 'l', 'n'). `slots` is how many equal columns the width is cut
// into: at least one per game, more when a game is still being played. The vertical range fits the
// set, with a floor of two so a 2-0 does not fill the whole height.
export function momentum(line: string, width: number, height: number, pad: number, slots?: number): Momentum {
  const mid = height / 2;
  const kinds = [...line].map((c) => (c === 'w' || c === 'l' ? c : 'n')) as Seg['kind'][];
  if (kinds.length === 0) return { segs: [], mid };

  const leads: number[] = [0];
  for (const k of kinds) leads.push(leads[leads.length - 1] + (k === 'w' ? 1 : k === 'l' ? -1 : 0));
  const range = Math.max(2, ...leads.map(Math.abs));
  const half = Math.max(0, height / 2 - pad);
  const y = (lead: number) => mid - (lead * half) / range;
  const step = Math.max(0, width) / Math.max(slots ?? 0, kinds.length, 1);

  const segs = kinds.map((kind, i) => ({
    x1: i * step,
    y1: y(leads[i]),
    x2: (i + 1) * step,
    y2: y(leads[i + 1]),
    kind,
  }));
  return { segs, mid };
}

// The line of a set from its tiles: 'w' won, 'l' lost, 'n' no known winner.
export function lineOf(tiles: Tile[]): string {
  return tiles.map((t) => (t.won === true ? 'w' : t.won === false ? 'l' : 'n')).join('');
}
