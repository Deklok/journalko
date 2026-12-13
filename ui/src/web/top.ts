// What goes where on a shared profile, from the parts it has.
import type { PublicProfile, PublicRow } from './public';

export type Layout = {
  // Who is at the top: the main team, else the most played character, else nobody.
  lead: 'team' | 'most' | 'none';
  nums: 'team' | 'overall' | 'last' | 'none';
  // Overall numbers under someone's picture are named, or they would read as that team's or character's.
  marked: boolean;
  // Overall under the top, when the team's numbers are already there.
  overallBar: boolean;
  chars: 'cards' | 'tiles' | 'none';
  // Nothing is under it.
  tall: boolean;
  // Nothing shared has anything in it. Not the same as having no sets: a duo player's main team has none to show.
  empty: boolean;
};

export function layout({ mainTeam, overall, characters, sets }: PublicProfile): Layout {
  const rows = (sets?.rows.length ?? 0) > 0;
  const lead = mainTeam ? 'team' : characters?.length ? 'most' : 'none';
  const played = overall && !(overall.sets === '0-0' && overall.gamesRecord === '0-0');
  const nums = mainTeam?.totals ? 'team' : overall && (played || rows || lead !== 'none') ? 'overall' : rows ? 'last' : 'none';
  const overallBar = nums === 'team' && overall !== undefined;
  const chars = !characters?.length ? 'none' : rows ? 'tiles' : 'cards';
  return {
    lead,
    nums,
    marked: nums === 'overall' && lead !== 'none',
    overallBar,
    chars,
    tall: !overallBar && chars === 'none' && !rows,
    empty: lead === 'none' && nums === 'none',
  };
}

const LAST = 20;

// The newest sets of the first page, newest first. A drawn set, or one with no stats, counts for neither side.
export function lastSets(rows: PublicRow[]): { won: string; lost: string; results: PublicRow['outcome'][] } {
  const results = rows.slice(0, LAST).map((row) => row.outcome);
  const count = (outcome: PublicRow['outcome']) => String(results.filter((r) => r === outcome).length);
  return { won: count('win'), lost: count('loss'), results };
}
