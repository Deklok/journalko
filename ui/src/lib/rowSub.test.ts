import { describe, expect, it } from 'vitest';
import { rowSub } from './rowSub';
import type { HistoryRow } from './types';

const tz = 'America/Mexico_City';
const now = Date.parse('2026-11-21T04:30:00Z'); // Nov 20, 22:30 local
const row = (startedAtMs: number, extra: Partial<HistoryRow> = {}): HistoryRow => ({
  seriesId: 's',
  startedAtMs,
  score: [2, 1],
  outcome: 'win',
  live: false,
  games: 3,
  unscored: 0,
  lobby: 'Casual',
  lobbyKind: 'casual',
  theirFaces: [],
  theirNames: ['A'],
  theirIds: ['a'],
  myFaces: [],
  duoPartner: null,
  swap: false,
  line: 'wlw',
  ...extra,
});

describe('rowSub', () => {
  it('without the day it reads as before', () => {
    expect(rowSub(row(Date.parse('2026-11-21T03:40:00Z')), now, false, tz)).toBe('Casual · 21:40');
    expect(rowSub(row(Date.parse('2026-11-21T03:40:00Z'), { swap: true, duoPartner: 'Pal', lobby: 'Private' }), now, false, tz)).toBe(
      'Private · 21:40 · ⇄ swap · duo · Pal',
    );
  });
  it('with the day in place of the time: Today, Yesterday, then the date', () => {
    expect(rowSub(row(Date.parse('2026-11-21T03:40:00Z')), now, true, tz)).toBe('Casual · Today');
    expect(rowSub(row(Date.parse('2026-11-20T05:00:00Z'), { swap: true }), now, true, tz)).toBe('Casual · Yesterday · ⇄ swap');
    expect(rowSub(row(Date.parse('2026-11-08T17:02:00Z')), now, true, tz)).toBe('Casual · Nov 8');
    expect(rowSub(row(Date.parse('2025-11-08T17:02:00Z')), now, true, tz)).toBe('Casual · Nov 8 2025');
  });
  it('a set with no lobby starts with the day', () => {
    expect(rowSub(row(Date.parse('2026-11-21T03:40:00Z'), { lobby: null }), now, true, tz)).toBe('Today');
  });
});
