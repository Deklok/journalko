import type { Tile } from './types';

export type Seg = { x1: number; y1: number; x2: number; y2: number; kind: 'w' | 'l' | 'n' };
export type Momentum = { segs: Seg[]; mid: number };

// `line` is one letter per game ('w', 'l', 'n'). `slots` is how many equal columns the width is cut
// into: at least one per game, more when a game is still being played. The vertical range fits the
// set, with a floor of two so a 2-0 does not fill the whole height. It is the same above and below `mid`, the height
// of an even set, unless `fit`: then it goes from the lowest lead to the highest, even always inside.
export function momentum(line: string, width: number, height: number, pad: number, slots?: number, fit = false): Momentum {
  const kinds = [...line].map((c) => (c === 'w' || c === 'l' ? c : 'n')) as Seg['kind'][];
  if (kinds.length === 0) return { segs: [], mid: height / 2 };

  const leads: number[] = [0];
  for (const k of kinds) leads.push(leads[leads.length - 1] + (k === 'w' ? 1 : k === 'l' ? -1 : 0));
  const range = Math.max(2, ...leads.map(Math.abs));
  const lowest = fit ? Math.min(...leads) : -range;
  const highest = fit ? Math.max(...leads, lowest + 2) : range;
  const room = Math.max(0, height - 2 * pad);
  const mid = pad + (highest * room) / (highest - lowest);
  const y = (lead: number) => mid - (lead * room) / (highest - lowest);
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

// The line of a set from its tiles: 'w' won, 'l' lost, 'n' no known winner. A last game still being played has no
// letter yet.
export function lineOf(tiles: Tile[]): string {
  const played = tiles.at(-1)?.state === 'running' ? tiles.slice(0, -1) : tiles;
  return played.map((t) => (t.won === true ? 'w' : t.won === false ? 'l' : 'n')).join('');
}
