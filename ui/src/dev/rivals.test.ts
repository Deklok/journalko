// The Rivals answers in the dev mock: the cases the screen has to show.
import { describe, expect, it } from 'vitest';
import { rivalDetail, rivalsView } from './mock';

describe('rivals mock', () => {
  it('the list hides the under-5 rivals until asked', async () => {
    const cut = await rivalsView('games', false);
    const all = await rivalsView('games', true);
    expect(cut.under).toBeGreaterThan(0);
    expect(all.under).toBe(0);
    expect(all.rivals.length).toBe(cut.rivals.length + cut.under);
    expect(cut.rivals.every((r) => Number(r.games) >= 5)).toBe(true);
  });

  it('sorts and searches', async () => {
    const recent = await rivalsView('recent', false);
    const times = recent.rivals.map((r) => r.lastAtMs);
    expect(times).toEqual([...times].sort((a, b) => b - a));
    const found = await rivalsView('games', false, '0281');
    expect(found.rivals.map((r) => r.name)).toEqual(['Rival0281']);
    expect(found.under).toBe(0);
  });

  it('a rival over all time, with an even set, three of theirs and two of mine', async () => {
    const d = await rivalDetail('big-opp-0281', 'all');
    expect(d).not.toBeNull();
    expect(d!.empty).toBe(false);
    expect(d!.steps.length).toBe(14);
    expect(d!.stepsTotal).toBe(14);
    expect(d!.setsTotal).toBe(14);
    expect(d!.steps.some((s) => s.result === 'e')).toBe(true);
    expect(d!.theirTeams.length).toBe(3);
    expect(d!.myTeams.length).toBe(2);
    expect(d!.setsRows.length).toBeGreaterThanOrEqual(4);
    expect(d!.setsRows[0].theirIds).toEqual(['big-opp-0281']);
    // Real data never repeats a team key; the screen keys its rows by it.
    for (const rows of [d!.theirTeams, d!.myTeams]) expect(new Set(rows.map((r) => r.key)).size).toBe(rows.length);
  });

  it('7d is empty for a rival met long ago, and keeps the header dates', async () => {
    const d = await rivalDetail('big-opp-0281', '7d');
    expect(d!.empty).toBe(true);
    expect(d!.steps).toEqual([]);
    expect([d!.setsPlayed, d!.gamesPlayed, d!.sets]).toEqual(['0', '0', '0-0']);
    expect(d!.firstAtMs).toBeGreaterThan(0);
    expect(d!.lastAtMs).toBeGreaterThan(d!.firstAtMs);
  });

  it('an unknown id is null', async () => {
    expect(await rivalDetail('nobody', 'all')).toBeNull();
  });
});
