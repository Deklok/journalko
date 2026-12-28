import { describe, expect, it } from 'vitest';
import type { Face, HistoryRow, RivalEntry, SetDetail, Tile } from '../lib/types';
import { filtered, matches, pageOf, rivalsFound } from './rows';

const face = (slug: string): Face => ({ slug, name: slug });
const row = (change: Partial<HistoryRow> = {}): HistoryRow => ({
  seriesId: 's1', startedAtMs: 1000, score: [2, 1], outcome: 'win', live: false, games: 3, unscored: 0,
  lobby: 'Privada', lobbyKind: 'private', theirFaces: [face('ahri'), face('darius')], theirNames: ['Zéphyr'],
  theirIds: ['big-opp-0007'], myFaces: [face('lux'), face('thresh')], duoPartner: null, swap: false, line: 'wlw', ...change,
});
const tile = (mine: string[], theirs: string[]): Tile => ({ label: '1', state: 'recorded', won: true, rounds: null, swap: false, myFaces: mine.map(face), theirFaces: theirs.map(face) });
// A set swapped after game 1: Ekko + Vi first, Lux + Thresh after, as the row shows.
const swapped = { tiles: [tile(['ekko', 'vi'], ['ahri', 'darius']), tile(['lux', 'thresh'], ['ahri', 'darius'])] } as SetDetail;

describe('DEMO-filter: the store’s rules, in the page', () => {
  it('DEMO-filter: an opponent by part of a name, any case, or by id', () => {
    expect(matches(row(), { opponent: '  zÉph ' }, null)).toBe(true);
    expect(matches(row(), { opponent: 'kairo' }, null)).toBe(false);
    expect(['zéphyr#DEMO', 'zéphyr #DEMO', '#demo', 'demo'].map((opponent) => matches(row(), { opponent }, null))).toEqual([true, true, false, false]);
    expect(matches(row(), { opponentId: 'BIG-OPP-0007', opponent: 'kairo' }, null)).toBe(true);
    expect(matches(row(), { opponentId: 'big-opp-0008' }, null)).toBe(false);
    expect(matches(row(), { opponent: '   ' }, null)).toBe(true);
  });

  it('DEMO-filter: the result of a closed set', () => {
    expect(matches(row(), { result: 'win' }, null)).toBe(true);
    expect(matches(row(), { result: 'loss' }, null)).toBe(false);
    expect(matches(row({ outcome: 'even' }), { result: 'win' }, null)).toBe(false);
  });

  it('TOUR-line TOUR-all: the total is of what the other filters leave, with a tied and an open set in neither side', () => {
    const rows = [
      row(),
      row({ score: [0, 2], outcome: 'loss' }),
      row({ score: [1, 1], outcome: 'even' }),
      row({ score: [1, 0], outcome: 'open', live: true }),
      row({ score: null, outcome: 'none' }),
      row({ lobby: 'Casual', lobbyKind: 'casual' }),
    ];
    const total = { sets: 5, won: 1, lost: 1, gamesWon: 4, gamesLost: 4 };
    const of = (result?: 'win' | 'loss') => filtered(rows, { lobby: 'private', result }, () => null);
    expect(of()).toEqual({ rows: rows.slice(0, 5), total });
    expect(of('win')).toEqual({ rows: [rows[0]], total });
    expect(of('loss')).toEqual({ rows: [rows[1]], total });
  });

  it('DEMO-filter: the lobby, whatever language its word is in', () => {
    expect(matches(row(), { lobby: 'private' }, null)).toBe(true);
    expect(matches(row({ lobby: 'Casual', lobbyKind: 'casual' }), { lobby: 'private' }, null)).toBe(false);
  });

  it('TRN-filter: tournaments, all of them or one series; a private one is only private', () => {
    const cup = { bracketSet: 1, name: 'Cup #1', series: 'Cup', seriesKey: 'cup', round: '', url: '' };
    const marked = row({ lobby: 'Torneo', lobbyKind: 'tournament', tourneys: [cup] });
    const shows = (of: HistoryRow) => ['casual', 'private', 'tournament', 'series:cup', 'series:open'].filter((lobby) => matches(of, { lobby }, null));
    expect([shows(marked), shows(row())]).toEqual([['tournament', 'series:cup'], ['private']]);
  });

  it('DEMO-filter: a character on either side, in any game', () => {
    expect(matches(row(), { character: 'darius' }, null)).toBe(true);
    expect(matches(row(), { character: 'ekko' }, swapped)).toBe(true);
    expect(matches(row(), { character: 'jinx' }, swapped)).toBe(false);
  });

  it('DEMO-filter: "mine" is any character the player played, before a swap too, and none of theirs', () => {
    expect(matches(row(), { character: 'ekko', mine: true }, swapped)).toBe(true);
    expect(matches(row(), { character: 'lux', mine: true }, swapped)).toBe(true);
    expect(matches(row(), { character: 'darius', mine: true }, swapped)).toBe(false);
  });

  it('DEMO-filter: pages of the newest first', () => {
    const rows = [5, 4, 3, 2, 1].map((n) => ({ startedAtMs: n }));
    expect(pageOf(rows, null, 2)).toEqual({ rows: [{ startedAtMs: 5 }, { startedAtMs: 4 }], nextBefore: 4 });
    expect(pageOf(rows, 4, 2)).toEqual({ rows: [{ startedAtMs: 3 }, { startedAtMs: 2 }], nextBefore: 2 });
    expect(pageOf(rows, 2, 2)).toEqual({ rows: [{ startedAtMs: 1 }], nextBefore: null });
    expect(pageOf(rows, 3, 2).nextBefore).toBe(null);
  });

  it('DEMO-filter: Rivals’ search finds part of a name, any case, in the list’s order', () => {
    const rival = (name: string) => ({ name }) as RivalEntry;
    const everyone = [rival('Kairo'), rival('nopecat'), rival('Okto')];
    expect(rivalsFound(everyone, ' KT').map((r) => r.name)).toEqual(['Okto']);
    expect(rivalsFound(everyone, 'okto#demo').map((r) => r.name)).toEqual(['Okto']);
    expect(rivalsFound(everyone, 'o').map((r) => r.name)).toEqual(['Kairo', 'nopecat', 'Okto']);
  });
});
