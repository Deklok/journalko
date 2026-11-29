// The expanded "All N sessions" list: pages of 50, newest first. It starts again only when a new session
// arrives; when the newest one grows (online training adds a game to it on every reset) its row is updated in
// place, and a page asked for before it started again is dropped, so a reload
// (range, star, month, journal change) never collapses it or mixes two lists.
import type { Lang } from './i18n/lang.svelte';
import type { LabSession, LabSessionsPage } from './types';

export type LabList = {
  // The newest session's key when the list started.
  key: string | null;
  // Bumped on every restart; a page carries the generation it was asked for in.
  gen: number;
  // The language its rows were read in: a switch starts it again.
  lang: Lang;
  rows: LabSession[];
  next: number | null;
  done: boolean;
};

const keyOf = (latest: LabSession[]) => latest[0]?.key ?? null;

export function listFor(latest: LabSession[], gen = 0, lang: Lang = 'en'): LabList {
  return { key: keyOf(latest), gen, lang, rows: [], next: null, done: false };
}

export function refreshed(list: LabList, latest: LabSession[], lang = list.lang): LabList {
  if (keyOf(latest) !== list.key || lang !== list.lang) return listFor(latest, list.gen + 1, lang);
  const newest = latest[0];
  const shown = newest && list.rows.find((r) => r.key === newest.key);
  if (!shown || shown.active === newest.active) return list;
  return { ...list, rows: list.rows.map((r) => (r.key === newest.key ? newest : r)) };
}

export function landed(list: LabList, gen: number, page: LabSessionsPage): LabList {
  if (gen !== list.gen) return list;
  const seen = new Set(list.rows.map((r) => r.key));
  return {
    ...list,
    rows: [...list.rows, ...page.rows.filter((r) => !seen.has(r.key))],
    next: page.nextBefore,
    done: page.nextBefore === null,
  };
}
