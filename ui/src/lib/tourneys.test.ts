import { describe, expect, it } from 'vitest';
import { boxOf, editionOf, isGold, nothingYet, pictureOf, rateOf, roundOf, saysOf, stillThere, titled } from './tourneys';
import type { HistoryRow, SetTourney } from './types';

const CUP = ['Cup #7', 'The Cup', 'cup'];
const OPEN = ['Open #52', 'Open Series', 'open'];
const LAST = ['Last #3', 'Last', 'last'];
const set = ([name, series, seriesKey]: string[], round = 'Losers Round 3'): SetTourney => ({ bracketSet: 1, name, series, seriesKey, round, url: '' });
const row = (...tourneys: SetTourney[]) => ({ lobby: 'Tournament', tourneys: tourneys.length ? tourneys : undefined }) as HistoryRow;
// Each row as its title and what it says.
const read = (rows: HistoryRow[], mode?: string) =>
  titled(rows, mode).map(({ row, title, place }) => {
    const says = saysOf(row, mode, place, false);
    return [title, says && [says.name, says.round].filter(Boolean).join(' · ')];
  });

const R3 = 'Losers Round 3';

describe('the record over History', () => {
  const total = { sets: 34, won: 12, lost: 22, gamesWon: 38, gamesLost: 51 };
  const series = [{ key: 'cup', name: 'The Cup' }];

  it('TOUR-line: a box for tournaments and for a series that has sets, and for nothing else', () => {
    expect(boxOf(total, 'series:cup', series)).toEqual({ series: series[0], total });
    expect(boxOf(total, 'tournament', series)).toEqual({ series: null, total });
    for (const mode of [undefined, 'casual', 'private']) expect(boxOf(total, mode, series), `TOUR-line: a box in ${mode ?? 'All modes'}`).toBe(null);
    expect(boxOf({ ...total, sets: 0 }, 'series:cup', series), 'TOUR-line: a box over no sets').toBe(null);
    expect([boxOf(null, 'series:cup', series), boxOf(total, 'series:open', series), boxOf(total, 'tournament', [])]).toEqual([null, null, null]);
  });

  it('TOUR-line: the win rate is rounded half up, over the sets won and lost', () => {
    expect([[12, 22], [1, 7], [1, 1], [3, 0], [0, 2], [0, 0]].map(([won, lost]) => rateOf({ won, lost }))).toEqual(['35%', '13%', '50%', '100%', '0%', '–']);
  });
});

describe('a bracket’s card', () => {
  it('TOUR-card: what tells an edition from the others', () => {
    const editions = { 'The Cup #59': '#59', 'Teapot (Vol. 3) #1': 'Vol. 3', 'Teapot Vol.12': 'Vol.12', 'Ladle | Autumn Finals': 'Autumn Finals', 'Teapot Open': 'Teapot Open', 'Revolver 2 | #4 Night': '#4 Night' };
    expect(Object.keys(editions).map(editionOf)).toEqual(Object.values(editions));
  });

  it('TOUR-card: gold for a final top 3 of a main bracket only', () => {
    const gold = (placement: number | null, side = false, finished = true) => isGold({ placement, side, finished });
    expect([gold(1), gold(3), gold(4), gold(null)]).toEqual([true, true, false, false]);
    expect(gold(1, true), 'TOUR-card: gold for a side bracket').toBe(false);
    expect(gold(3, false, false), 'TOUR-card: gold for a place so far').toBe(false);
  });
});

describe('a tournament’s picture', () => {
  it('TOUR-icon: the small copy, then the whole one, then the trophy; with no address, nothing is asked for', () => {
    const src = 'https://images.start.gg/images/tournament/1/image-ab.png';
    expect([0, 1, 2].map((failed) => pictureOf(src, failed)), 'TOUR-icon').toEqual(['https://images.start.gg/images/tournament/1/image-ab-optimized.png', src, null]);
    expect(pictureOf(null, 0)).toBeNull();
  });
});

describe('nothing to list', () => {
  it('TOUR-empty: rebuilding first, then looking, then start.gg out of reach', () => {
    const says = (rebuilding: boolean, looking: boolean, trouble: boolean) => nothingYet(rebuilding, { looking, trouble });
    expect([says(true, true, true), says(false, true, true), says(false, false, true), says(false, false, false)]).toEqual([
      'Rebuilding the journal…', 'Looking…', 'Can’t reach start.gg. Trying again later.', 'No sets matched yet.',
    ]);
  });
});

describe('titled', () => {
  it('TRN-list: the name once over a tournament’s sets, and again after another set', () => {
    expect(read([row(set(CUP, 'Grand Final')), row(set(CUP)), row(), row(set(CUP)), row()])).toEqual([
      ['Cup #7', 'Grand Final'], [null, R3], [null, null], ['Cup #7', R3], [null, null],
    ]);
    expect(read([])).toEqual([]);
  });

  it('TRN-overlap: one after the other, a title each', () => {
    expect(read([row(set(CUP)), row(set(CUP)), row(set(OPEN)), row(set(OPEN))])).toEqual([['Cup #7', R3], [null, R3], ['Open #52', R3], [null, R3]]);
    expect(read([row(set(CUP)), row(set(OPEN)), row(set(LAST))]).map(([title]) => title)).toEqual(['Cup #7', 'Open #52', 'Last #3']);
  });

  it('TRN-overlap: in turns, one title with every name, and each row says its own', () => {
    const turns = [row(set(CUP)), row(set(OPEN, 'Winners Round 2')), row(set(CUP))];
    expect(read([...turns, row(), row(set(CUP))])).toEqual([
      ['Cup #7 + Open #52', 'The Cup · Losers R3'], [null, 'Open Series · Winners R2'], [null, 'The Cup · Losers R3'], [null, null], ['Cup #7', R3],
    ]);
    expect(read([row(set(CUP)), row(set(OPEN)), row(set(LAST)), row(set(OPEN))])[0][0]).toBe('Cup #7 + Open #52 + Last #3');
    expect(read([row(set(CUP)), row(set(OPEN))])[0][0], 'the row a later page brings').toBe('Cup #7');
    expect(read([...turns], 'series:cup')).toEqual([['Cup #7', R3], [null, null], ['Cup #7', R3]]);
  });

  it('TRN-two: a set that counted for two says both names, and with a series picked only that one', () => {
    const both = row(set(CUP), set(OPEN, 'Grand Final'));
    expect(read([both])).toEqual([['Cup #7 + Open #52', 'The Cup + Open Series']]);
    expect(read([row(set(CUP)), both, row(set(CUP))]).map(([title]) => title)).toEqual(['Cup #7 + Open #52', null, null]);
    expect(read([both], 'tournament')).toEqual(read([both]));
    expect(read([both], 'series:open')).toEqual([['Open #52', 'Grand Final']]);
    expect(saysOf(both, 'series:open', 'alone', false)).toEqual({ name: 'Open Series', round: '' });
  });
});

describe('saysOf', () => {
  it('TRN-two: the two sets of one tournament are its round', () => {
    const final = row(set(CUP, 'Grand Final'), set(CUP, 'Grand Final Reset'));
    expect(read([final])).toEqual([['Cup #7', 'Grand Final + Reset']]);
    expect(roundOf([set(CUP, 'Winners Round 1'), set(CUP, 'Winners Round 12')], true)).toBe('Winners R1 + Winners R12');
  });

  it('ROW-event: the event goes before the round where the row has one', () => {
    const inEvent = (round: string, event?: string) => ({ ...set(CUP, round), event });
    expect(roundOf([inEvent('Grand Final', 'Redemption Bracket'), inEvent('Grand Final Reset', 'Redemption Bracket')])).toBe('Redemption Bracket · Grand Final + Reset');
    expect(read([row(inEvent('Winners Final', 'Redemption Bracket')), row(inEvent('Winners Round 1', '2XKO'))])).toEqual([
      ['Cup #7', 'Redemption Bracket · Winners Final'], [null, '2XKO · Winners Round 1'],
    ]);
    expect(read([row(inEvent('Winners Round 1'))])).toEqual([['Cup #7', 'Winners Round 1']]);
  });

  it('TRN-list: a phone says R for Round, and a set with no round its kind', () => {
    expect(saysOf(row(set(CUP)), undefined, 'titled', true)).toEqual({ name: '', round: 'Losers R3' });
    expect(saysOf(row(set(CUP, 'Round Robin')), undefined, 'titled', true)!.round).toBe('Round Robin');
    expect(saysOf(row(set(CUP, '')), undefined, 'titled', false)!.round).toBe('Tournament');
    expect(saysOf(row(), undefined, 'alone', false)).toBeNull();
  });
});

describe('stillThere', () => {
  it('TRN-live: a series goes with its last set, the tournaments with the last series', () => {
    const series = [{ key: 'cup', name: 'The Cup' }];
    for (const mode of [undefined, 'casual', 'private']) expect(stillThere(mode, undefined)).toBe(true);
    expect([stillThere('series:cup', series), stillThere('tournament', series)]).toEqual([true, true]);
    expect([stillThere('series:open', series), stillThere('tournament', []), stillThere('series:cup', undefined)]).toEqual([false, false, false]);
  });
});
