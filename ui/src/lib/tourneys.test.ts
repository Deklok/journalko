import { describe, expect, it } from 'vitest';
import { roundOf, saysOf, stillThere, titled } from './tourneys';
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
