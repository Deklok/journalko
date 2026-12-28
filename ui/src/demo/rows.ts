// History's filters and Rivals' search, by the store's own rules (crates/store/src/views/read.rs `FILTER`,
// rivals.rs `rivals`), for a page that holds the whole list: the demo, and the browser preview.
import { isTournament, tourneysIn } from '../lib/tourneys';
import type { HistoryFilter, HistoryRow, RivalEntry, SetDetail, SetTotal } from '../lib/types';

const given = (text?: string) => text?.trim().toLowerCase() || undefined;
// Names are listed without their tag: a whole Riot ID finds its name.
const untagged = (text?: string) => text?.replace(/(\S)\s*#[^#]*$/, '$1');

// `detail`: the set's games, for whoever played in any of them.
export function matches(row: HistoryRow, f: HistoryFilter, detail: SetDetail | null): boolean {
  const id = given(f.opponentId);
  if (id && !row.theirIds.some((their) => their.toLowerCase() === id)) return false;
  const name = id ? undefined : untagged(given(f.opponent));
  if (name && !row.theirNames.some((n) => n.toLowerCase().includes(name))) return false;
  if (f.result && (row.live || row.outcome !== f.result)) return false;
  if (f.lobby && (isTournament(f.lobby) ? tourneysIn(row, f.lobby).length === 0 : row.lobbyKind !== f.lobby)) return false;
  if (f.character) {
    const tiles = detail?.tiles ?? [];
    const mine = [row.myFaces, ...tiles.map((tile) => tile.myFaces)].flat();
    const played = f.mine ? mine : [...mine, row.theirFaces, ...tiles.map((tile) => tile.theirFaces)].flat();
    if (!played.some((face) => face.slug === f.character)) return false;
  }
  return true;
}

// A set is won or lost once it is over (`TOTAL` in read.rs).
export function totalOf(rows: Pick<HistoryRow, 'score' | 'live'>[]): SetTotal {
  const total = { sets: rows.length, won: 0, lost: 0, gamesWon: 0, gamesLost: 0 };
  for (const { score, live } of rows) {
    const [won, lost] = score ?? [0, 0];
    total.gamesWon += won;
    total.gamesLost += lost;
    if (!live && won > lost) total.won++;
    if (!live && lost > won) total.lost++;
  }
  return total;
}

// History's first page says the total of what the other filters leave.
export function filtered(rows: HistoryRow[], filter: HistoryFilter, detailOf: (row: HistoryRow) => SetDetail | null): { rows: HistoryRow[]; total: SetTotal } {
  const left = rows.filter((row) => matches(row, { ...filter, result: undefined }, detailOf(row)));
  return { rows: left.filter((row) => matches(row, { result: filter.result }, null)), total: totalOf(left) };
}

// Newest first, `size` at a time, from before `before`.
export function pageOf<T extends { startedAtMs: number }>(rows: T[], before: number | null, size: number): { rows: T[]; nextBefore: number | null } {
  const after = before === null ? rows : rows.filter((row) => row.startedAtMs < before);
  const page = after.slice(0, size);
  return { rows: page, nextBefore: after.length > size ? page[page.length - 1].startedAtMs : null };
}

// A search shows everyone whose name has it, under the 5-game cut too, in the list's order.
export function rivalsFound(everyone: RivalEntry[], search: string): RivalEntry[] {
  const text = untagged(given(search)) ?? '';
  return everyone.filter((rival) => rival.name.toLowerCase().includes(text));
}
