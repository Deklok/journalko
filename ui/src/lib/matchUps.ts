import type { MatchUp, SetDetail } from './types';

type Set = Pick<SetDetail, 'matchUps'>;

type Of<B> = Omit<MatchUp, 'board'> & { board: B | null };

// Every board of a set changed the same way.
export function mapBoards<B, C>(set: { boards: (B | null)[]; matchUps?: Of<B>[] }, change: (board: B) => C) {
  const each = (board: B | null): C | null => board && change(board);
  return { boards: set.boards.map(each), matchUps: set.matchUps?.map((m): Of<C> => ({ ...m, board: each(m.board) })) };
}

// The match-up a scope below 0 picks: the one that starts at that game.
export function matchUpAt(set: Set, scope: number): MatchUp | undefined {
  return set.matchUps?.find((m) => m.board !== null && m.from === -scope);
}

// `scope` while the set still has it: the match-ups move with a split, a merge or a game whose stats arrive, and one
// that is gone gives way to the whole set.
export function scopeIn(set: Set, scope: number): number {
  return scope < 0 && !matchUpAt(set, scope) ? 0 : scope;
}
