// The tournaments of a journal's sets: which of them a mode shows, what a row says of them, and the titles over
// History's rows.
import { fmt } from './i18n/en';
import { t } from './i18n/lang.svelte';
import type { BracketCard, HistoryRow, SeriesName, SetTotal, SetTourney, WonLost } from './types';

export const modeOf = (series: Pick<SeriesName, 'key'>) => `series:${series.key}`;

export const isTournament = (mode?: string) => mode === 'tournament' || !!mode?.startsWith('series:');

// Whether the menu still has `mode`: a series goes with its last set.
export function stillThere(mode: string | undefined, series: SeriesName[] = []): boolean {
  return !isTournament(mode) || series.some((s) => mode === 'tournament' || mode === modeOf(s));
}

export const wonLost = (won: number, lost: number): WonLost => ({ won: fmt(won), lost: fmt(lost) });

// The share of sets won, rounded half up as `win_share` does (crates/store/src/views/text.rs).
export function rateOf({ won, lost }: { won: number; lost: number }): string {
  return won + lost === 0 ? '–' : `${Math.floor((won * 200 + won + lost) / ((won + lost) * 2))}%`;
}

// The box over History's list: whose record it is (`series: null`, every tournament's), or no box.
export function boxOf(total: SetTotal | null, mode: string | undefined, series: SeriesName[] = []): { series: SeriesName | null; total: SetTotal } | null {
  if (!total || total.sets === 0 || !isTournament(mode) || !stillThere(mode, series)) return null;
  return { series: series.find((s) => mode === modeOf(s)) ?? null, total };
}

// What is said where there is no tournament to list.
export function nothingYet(rebuilding: boolean, search: { looking: boolean; trouble: boolean }): string {
  if (rebuilding) return t().rebuilding;
  if (search.looking) return t().web.startggLooking;
  return search.trouble ? t().web.startggDown : t().web.startggNone;
}

// Those of a row that `mode` shows: all of them, or those of its series.
export function tourneysIn(row: HistoryRow, mode?: string): SetTourney[] {
  const all = row.tourneys ?? [];
  return mode?.startsWith('series:') ? all.filter((t) => mode === `series:${t.seriesKey}`) : all;
}

// What tells a tournament from the others of its series: "Vol. 3", what follows "|", "#59", or its whole name.
export function editionOf(name: string): string {
  return /\bVol\. ?\d+/.exec(name)?.[0] ?? /\|\s*(.+)$/.exec(name)?.[1] ?? /#\d+/.exec(name)?.[0] ?? name;
}

// A final top 3 of a main bracket.
export const isGold = ({ side, placement, finished }: Pick<BracketCard, 'side' | 'placement' | 'finished'>) => finished && !side && placement !== null && placement <= 3;

// Where to load a picture from after `failed` addresses did not work: start.gg's small copy, then the whole one, then nowhere.
export function pictureOf(src: string | null, failed: number): string | null {
  return src === null ? null : ([src.replace(/\.\w+$/, '-optimized$&'), src][failed] ?? null);
}

const unique = (words: string[]) => [...new Set(words)];

// "Grand Final + Reset": the second drops the words it shares with the first. An event is there only where the
// tournament had two of the player's, and goes before the round.
export function roundOf(tourneys: Pick<SetTourney, 'round' | 'event'>[], short = false): string {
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
