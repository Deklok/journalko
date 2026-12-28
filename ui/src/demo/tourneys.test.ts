import { describe, expect, it } from 'vitest';
import type { BracketCard, HistoryRow, SetTourney } from '../lib/types';
import { cardsLeft, detailOf, listOf } from './tourneys';

type Played = [set: string, atMs: number, score: [number, number], rounds: string[]];
const mark = (name: string, round: string) => ({ name, round }) as SetTourney;
const row = ([seriesId, startedAtMs]: Played, tourneys?: SetTourney[]) => ({ seriesId, startedAtMs, tourneys }) as HistoryRow;
const record = (won: number, lost: number, gamesWon: number, gamesLost: number) => ({ sets: won + lost, won, lost, gamesWon, gamesLost });
const card = (tourney: string, side: boolean, placement: number, total: BracketCard['total'], ...sets: Played[]) =>
  ({
    id: `${tourney} ${side}`, series: tourney.split(' ')[0], seriesKey: tourney.split(' ')[0].toLowerCase(), tourney, side, label: tourney === 'Cup #2' ? { kind: side ? 'side' : 'main' } : null,
    atMs: sets.at(-1)![1], icon: null, placement, entrants: 9, finished: true, total,
    sets: sets.map(([seriesId, , score, rounds]) => ({ seriesId, names: ['Kairo'], faces: [], score, outcome: score[0] > score[1] ? 'win' : 'loss', rounds })),
  }) as BracketCard;

const LATE: Played = ['late', 50, [2, 0], ['Grand Final', 'Grand Final Reset']];
const EARLY: Played = ['early', 40, [2, 1], ['Losers Final']];
const SECOND: Played = ['second', 60, [0, 2], ['Winners Round 1']];
const OTHER: Played = ['other', 10, [1, 2], ['Winners Round 1']];
const SIDE = card('Cup #2', true, 1, record(2, 0, 4, 1), EARLY, LATE);
const MAIN = card('Cup #2', false, 5, record(0, 1, 0, 2), SECOND);
const OPEN = card('Open #7', false, 7, record(0, 1, 1, 2), OTHER);
const CARDS = [MAIN, SIDE, OPEN];
const ROWS = [
  row(SECOND, [mark('Cup #2', 'Winners Round 1')]),
  row(LATE, [mark('Cup #2', 'Grand Final'), mark('Cup #2', 'Grand Final Reset')]),
  row(EARLY, [mark('Cup #2', 'Losers Final')]),
  row(OTHER, [mark('Open #7', 'Winners Round 1')]),
];
const without = (set: string, round?: string) =>
  cardsLeft(CARDS, ROWS.map((r) => (r.seriesId === set ? { ...r, tourneys: round ? r.tourneys?.filter((t) => t.round !== round) : undefined } : r)));

describe('TOUR-demo: the Tournaments screen of a page that holds every card', () => {
  it('TOUR-demo: with every mark there, the cards are as they came', () => {
    expect(cardsLeft(CARDS, ROWS)).toEqual(CARDS);
  });

  it('TOUR-demo: a set goes with its last mark, and its card counts and is dated without it', () => {
    expect(without('late', 'Grand Final')[1].sets[1].rounds).toEqual(['Grand Final Reset']);
    expect(without('late').map(({ tourney, side, atMs, total }) => [tourney, side, atMs, total]), 'TOUR-demo: it still counts').toEqual([
      ['Cup #2', false, 60, record(0, 1, 0, 2)],
      ['Cup #2', true, 40, record(1, 0, 2, 1)],
      ['Open #7', false, 10, record(0, 1, 1, 2)],
    ]);
  });

  it('TOUR-demo: a card goes with its last set, the split with its last side bracket, the series with its last card', () => {
    const split = detailOf(CARDS, 'cup', 'side', [])!;
    expect([split.total, split.best, split.cards.length, split.split?.main]).toEqual([record(2, 0, 4, 1), 1, 1, record(0, 1, 0, 2)]);
    expect(detailOf(CARDS, 'cup', null, [])!.best, 'a side bracket is not the best result').toBe(5);
    const mainOnly = detailOf(without('second'), 'cup', 'main', [])!;
    expect([mainOnly.split, mainOnly.total, mainOnly.best]).toEqual([null, record(2, 0, 4, 1), null]);
    const sideGone = cardsLeft(CARDS, ROWS.filter((r) => !['late', 'early'].includes(r.seriesId)));
    expect(sideGone.map((c) => c.label), 'nothing left to tell it from').toEqual([null, null]);
    expect(listOf(without('other'), 'recent').series.map((s) => s.key)).toEqual(['cup']);
    expect(detailOf(without('other'), 'open', null, [])).toBeNull();
    expect(listOf(CARDS, 'recent').all).toMatchObject({ tournaments: 2, lastAtMs: 60, total: record(2, 2, 5, 5) });
  });
});
