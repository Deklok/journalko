// What a shared profile answers. Mirrors crates/store/src/views/public.rs: a part that isn't shared isn't
// there, and neither are the numbers of anyone who doesn't share.
import { mapBoards } from '../lib/matchUps';
import type { Board, Card, Face, HeaderPlayer, HistoryRow, MatchUp, SetDetail, StatRow, Totals } from '../lib/types';

export type PublicRow = Omit<HistoryRow, 'seriesId' | 'live' | 'theirIds' | 'duoPartner'> & { id: string; duoPartner?: string };
export type PublicProfile = {
  riotId: string;
  mainTeam?: { faces: Face[]; fuse: string | null; totals?: Totals };
  overall?: Totals;
  // The most played first. `share`: its games against the first one's, 1 to 100.
  characters?: { face: Face; games: string; share: number }[];
  sets?: { rows: PublicRow[]; nextBefore: number | null };
};

type Player = Omit<HeaderPlayer, 'name' | 'id'> & { name?: string };
type Character = Omit<Card, 'player'> & { player?: string };
type Row = Pick<StatRow, 'label' | 'lead'> & { mine?: string; theirs?: string };
type PublicBoard = Omit<Board, 'me' | 'them' | 'left' | 'right' | 'rows'> & {
  me: Player[];
  them: Player[];
  left: Character[];
  right: Character[];
  rows: Row[];
};
type PublicMatchUp = Omit<MatchUp, 'board'> & { board: PublicBoard | null };
export type PublicSet = Pick<SetDetail, 'tiles' | 'notes'> & { riotId: string; id: string; boards: (PublicBoard | null)[]; matchUps?: PublicMatchUp[] };

// `null`: nobody shares anything there.
export type Answer<T> = T | { updating: true } | null;

// How long until a journal that is being read again is asked for once more.
export const UPDATING_MS = 5_000;

// Whether these come after the sets already there. A list cut short meanwhile starts at the newest again.
export function follow(rows: PublicRow[], before: number): boolean {
  return rows.every((row) => row.startedAtMs < before);
}

export function rowOf({ id, ...row }: PublicRow): HistoryRow {
  return { duoPartner: null, ...row, seriesId: id, live: false, theirIds: [] };
}

const player = ({ name, ...p }: Player): HeaderPlayer => ({ name: name ?? '', id: null, ...p });
const character = (c: Character): Card => ({ player: null, ...c });

export function wholeSet(set: PublicSet): Pick<SetDetail, 'tiles' | 'boards' | 'notes' | 'matchUps'> {
  const board = (b: PublicBoard): Board => ({
    ...b,
    me: b.me.map(player),
    them: b.them.map(player),
    left: b.left.map(character),
    right: b.right.map(character),
    rows: b.rows.map((row) => ({ mine: '', theirs: '', ...row })),
  });
  return { ...set, ...mapBoards(set, board) };
}
