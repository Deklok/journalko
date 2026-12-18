// The tournaments of a journal's sets: which of them a mode shows, what a row says of them, and the titles over
// History's rows.
import type { HistoryRow, SeriesName, SetTourney } from './types';

export const modeOf = (series: SeriesName) => `series:${series.key}`;

export const isTournament = (mode?: string) => mode === 'tournament' || !!mode?.startsWith('series:');

// Whether the menu still has `mode`: a series goes with its last set.
export function stillThere(mode: string | undefined, series: SeriesName[] = []): boolean {
  return !isTournament(mode) || series.some((s) => mode === 'tournament' || mode === modeOf(s));
}

// Those of a row that `mode` shows: all of them, or those of its series.
export function tourneysIn(row: HistoryRow, mode?: string): SetTourney[] {
  const all = row.tourneys ?? [];
  return mode?.startsWith('series:') ? all.filter((t) => mode === `series:${t.seriesKey}`) : all;
}

const unique = (words: string[]) => [...new Set(words)];

// "Grand Final + Reset": the second drops the words it shares with the first. An event is there only where the
// tournament had two of the player's, and goes before the round.
export function roundOf(tourneys: SetTourney[], short = false): string {
  const rounds = unique(tourneys.map((t) => (t.event && t.round ? `${t.event} · ${t.round}` : t.round)).filter(Boolean));
  const said = rounds.map((r, i) => (i > 0 && r.startsWith(`${rounds[0]} `) ? r.slice(rounds[0].length + 1) : r)).join(' + ');
  return short ? said.replace(/\bRound (?=\d)/g, 'R') : said;
}

// `titled`: under its tournament's title. `turns`: under a title of several. `alone`: under none.
export type Place = 'titled' | 'turns' | 'alone';

// What a row says in place of its lobby. Where space is short `name` is cut, `round` never.
export function saysOf(row: HistoryRow, mode: string | undefined, place: Place, short: boolean): { name: string; round: string } | null {
  const tourneys = tourneysIn(row, mode);
  if (tourneys.length === 0) return null;
  const series = unique(tourneys.map((t) => t.series)).join(' + ');
  // The rounds of two tournaments are in the set.
  if (place === 'alone' || unique(tourneys.map((t) => t.name)).length > 1) return { name: series, round: '' };
  if (place === 'turns') return { name: series, round: roundOf(tourneys, true) };
  return { name: '', round: roundOf(tourneys, short) || (row.lobby ?? '') };
}

// The rows of one day. A title stands over sets in a row of one tournament; over tournaments that took turns, one title
// names them all.
export function titled(rows: HistoryRow[], mode?: string): { row: HistoryRow; title: string | null; place: Place }[] {
  const out = rows.map((row) => ({ row, title: null as string | null, place: 'alone' as Place }));
  const names = rows.map((row) => unique(tourneysIn(row, mode).map((t) => t.name)));
  for (let from = 0, to = 0; from < rows.length; from = Math.max(to, from + 1)) {
    to = from;
    while (to < rows.length && names[to].length > 0) to++;
    const run = names.slice(from, to);
    const said = run.map((n) => n.join(' + '));
    const changes = said.filter((n, i) => i > 0 && n !== said[i - 1]).length;
    const turns = changes > 0 && changes >= new Set(said).size;
    said.forEach((name, i) => {
      out[from + i].place = turns ? 'turns' : 'titled';
      if (i === 0) out[from].title = turns ? unique(run.flat()).join(' + ') : name;
      else if (!turns && name !== said[i - 1]) out[from + i].title = name;
    });
  }
  return out;
}
