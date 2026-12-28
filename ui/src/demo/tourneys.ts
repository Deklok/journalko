// The Tournaments screen's answers from the cards of all tournaments, by the store's own rules
// (crates/store/src/views/tourneys.rs), for a page that holds them all: the demo, and the browser preview. A tournament is
// told by its name.
import type { Bracket, BracketCard, Face, HistoryRow, SeriesEntry, SetTotal, TournamentDetail, TournamentsView, TourneySort } from '../lib/types';
import { totalOf } from './rows';

// Each set once, also one that is on two cards.
function recordOf(cards: Pick<BracketCard, 'sets'>[]): SetTotal {
  const sets = new Map(cards.flatMap((card) => card.sets).map((set) => [set.seriesId, set]));
  return totalOf([...sets.values()].map(({ score, outcome }) => ({ score, live: outcome === 'open' })));
}

const iconOf = (cards: BracketCard[]) => cards.find((card) => card.icon !== null)?.icon ?? null;

// `cards`: the newest first, as everywhere here.
function entryOf(key: string | null, cards: BracketCard[]): SeriesEntry {
  const name = key === null ? null : cards[0].series;
  return { key, name, icon: iconOf(cards), tournaments: new Set(cards.map((card) => card.tourney)).size, lastAtMs: cards[0].atMs, total: recordOf(cards) };
}

const decided = ({ won, lost }: SetTotal) => won + lost;
const rate = (total: SetTotal) => total.won / Math.max(decided(total), 1);
const SORTS: Record<TourneySort, (a: SetTotal, b: SetTotal) => number> = {
  recent: () => 0,
  sets: (a, b) => decided(b) - decided(a),
  winrate: (a, b) => Number(decided(a) < 5) - Number(decided(b) < 5) || rate(b) - rate(a),
};

export function listOf(cards: BracketCard[], sort: TourneySort): TournamentsView {
  const keys = [...new Set(cards.map((card) => card.seriesKey))].sort();
  const series = keys.map((key) => entryOf(key, cards.filter((card) => card.seriesKey === key)));
  series.sort((a, b) => SORTS[sort](a.total, b.total) || b.lastAtMs - a.lastAtMs);
  return { rebuilding: false, all: cards.length > 0 ? entryOf(null, cards) : null, series };
}

// The cards of what `rows` still have as theirs: a set without its last mark goes, and a card without its last set.
export function cardsLeft(cards: BracketCard[], rows: HistoryRow[]): BracketCard[] {
  const played = new Map(rows.map((row) => [row.seriesId, row]));
  const left = cards.flatMap((card) => {
    const marks = (set: string) => played.get(set)?.tourneys?.filter((mark) => mark.name === card.tourney).map((mark) => mark.round) ?? [];
    const sets = card.sets.map((set) => ({ ...set, rounds: set.rounds.filter((round) => marks(set.seriesId).includes(round)) })).filter((set) => set.rounds.length > 0);
    const last = played.get(sets.at(-1)?.seriesId ?? '');
    return last ? [{ ...card, sets, total: recordOf([{ sets }]), atMs: last.startedAtMs }] : [];
  });
  const alone = (card: BracketCard) => card.label?.kind === 'main' && !left.some((other) => other.side && other.tourney === card.tourney);
  return left.map((card) => (alone(card) ? { ...card, label: null } : card)).sort((a, b) => b.atMs - a.atMs);
}

export function detailOf(all: BracketCard[], series: string | null, bracket: Bracket | null, faces: Face[]): TournamentDetail | null {
  const whole = series === null ? all : all.filter((card) => card.seriesKey === series);
  if (series !== null && whole.length === 0) return null;
  const [main, side] = [whole.filter((card) => !card.side), whole.filter((card) => card.side)];
  const split = main.length > 0 && side.length > 0 ? { all: recordOf(whole), main: recordOf(main), side: recordOf(side) } : null;
  const cards = split && bracket ? { main, side }[bracket] : whole;
  const places = cards.filter((card) => card.finished && (!card.side || (split && bracket === 'side'))).flatMap((card) => card.placement ?? []);
  return {
    rebuilding: false,
    key: series,
    name: series === null ? null : whole[0].series,
    icon: iconOf(whole),
    faces,
    total: recordOf(cards),
    split,
    best: places.length > 0 ? Math.min(...places) : null,
    cards,
  };
}
