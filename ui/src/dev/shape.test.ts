// The hand-made samples must have the shape Rust really produces (views.json is Rust's output).
import { describe, expect, it } from 'vitest';
import samples from './samples.json';
import recorded from './views.json';
import { historyPage, setDetail, shellView } from './mock';
import type { HistoryPage, HistoryRow } from '../lib/types';

type Obj = Record<string, unknown>;
type Collected = Record<string, Set<string>>;

const STRUCTURES = ['row', 'detail', 'tile', 'matchUp', 'board', 'player', 'card', 'cell', 'stat'] as const;

function add(into: Collected, kind: string, o: Obj) {
  (into[kind] ??= new Set()).add(Object.keys(o).sort().join(','));
}

function collect(file: { history: { rows: Obj[] }; sets: Record<string, Obj> }): Collected {
  const out: Collected = {};
  const each = (list: unknown, kind: string, then?: (o: Obj) => void) => {
    for (const o of (list as Obj[] | undefined) ?? []) {
      add(out, kind, o);
      then?.(o);
    }
  };
  each(file.history.rows, 'row');
  // Merge is offered for the recorded sets alone: those keys come and go with the neighbours of a set.
  const details = Object.values(file.sets).map(({ mergeBefore: _, mergeAfter: __, ...d }) => d);
  each(details, 'detail', (d) => {
    each(d.tiles, 'tile');
    each(d.matchUps, 'matchUp');
    const boards = [...(d.boards as (Obj | null)[]), ...((d.matchUps ?? []) as Obj[]).map((m) => m.board as Obj | null)];
    each(boards.filter((b) => b !== null), 'board', (b) => {
      each(b.me, 'player');
      each(b.them, 'player');
      each(b.rows, 'stat');
      for (const side of [b.left, b.right]) each(side, 'card', (c) => each(c.cells, 'cell'));
    });
  });
  return out;
}

// Each entry is one instance's whole key list, so a structure with two shapes in one file shows up too.
const mine = collect(samples as never);
const theirs = collect(recorded as never);

function words(file: { history: { rows: Obj[] }; sets: Record<string, Obj> }, field: 'outcome' | 'state' | 'lead') {
  const found = new Set<string>();
  const walk = (v: unknown) => {
    if (Array.isArray(v)) v.forEach(walk);
    else if (v && typeof v === 'object') {
      for (const [k, x] of Object.entries(v)) {
        if (k === field && typeof x === 'string') found.add(x);
        else walk(x);
      }
    }
  };
  walk(file);
  return [...found];
}

describe('samples.json and views.json', () => {
  for (const kind of STRUCTURES) {
    it(`${kind}: the same keys in both files`, () => {
      expect(mine[kind], `samples.json has no ${kind}`).toBeDefined();
      expect(theirs[kind], `views.json has no ${kind}`).toBeDefined();
      expect([...mine[kind]].sort()).toEqual([...theirs[kind]].sort());
    });
  }

  const allowed = {
    outcome: ['win', 'loss', 'even', 'open', 'none'],
    state: ['running', 'pending', 'recorded', 'logonly', 'unreadable'],
    lead: ['me', 'them', 'none'],
  };
  for (const [field, list] of Object.entries(allowed)) {
    it(`every ${field} is an allowed word`, () => {
      for (const file of [samples, recorded]) {
        for (const w of words(file as never, field as 'outcome')) expect(list).toContain(w);
      }
    });
  }
});

describe('the line of every row', () => {
  for (const [name, file] of [['samples.json', samples], ['views.json', recorded]] as const) {
    it(`${name}: one letter per game, only w, l and n`, () => {
      for (const row of (file as unknown as { history: { rows: { line: string; games: number }[] } }).history.rows) {
        expect(row.line).toMatch(/^[wln]*$/);
        expect(row.line.length).toBe(row.games);
      }
    });
  }
});

describe('the preview samples', () => {
  const rows = (samples as unknown as { history: { rows: { games: number; unscored: number; live: boolean; startedAtMs: number; theirNames: string[] }[] } }).history.rows;
  it('hold the cases the screens must survive', () => {
    expect(rows.some((r) => r.games === 22)).toBe(true);
    expect(rows.some((r) => r.games > 0 && r.unscored === r.games)).toBe(true);
    expect(rows.some((r) => r.live)).toBe(true);
    expect(rows.some((r) => r.theirNames.some((n) => /[^\x00-\x7f]/.test(n)))).toBe(true);
    const days = new Set(rows.map((r) => new Date(r.startedAtMs).toDateString()));
    expect(days.size).toBeGreaterThanOrEqual(4);
  });
});

describe('the preview mock', () => {
  const ids = (p: HistoryPage) => p.rows.map((r) => r.seriesId);
  const facesOf = async (row: HistoryRow) => {
    const detail = await setDetail(row.seriesId);
    const slugs = [...row.myFaces, ...row.theirFaces].map((f) => f.slug);
    for (const t of detail?.tiles ?? []) slugs.push(...[...t.myFaces, ...t.theirFaces].map((f) => f.slug));
    return slugs;
  };

  it('answers like the app with no filter', async () => {
    const all = await historyPage();
    expect(all.rows.length).toBeGreaterThan(8);
    expect(ids(await historyPage(undefined, {}))).toEqual(ids(all));
  });

  it('filters by result', async () => {
    const wins = await historyPage(undefined, { result: 'win' });
    const losses = await historyPage(undefined, { result: 'loss' });
    expect(wins.rows.length).toBeGreaterThan(0);
    expect(losses.rows.length).toBeGreaterThan(0);
    expect(wins.rows.every((r) => r.outcome === 'win')).toBe(true);
    expect(losses.rows.every((r) => r.outcome === 'loss')).toBe(true);
  });

  it('filters by mode', async () => {
    const all = await historyPage();
    const priv = await historyPage(undefined, { lobby: 'private' });
    expect(priv.rows.length).toBeGreaterThan(0);
    expect(priv.rows.length).toBeLessThan(all.rows.length);
    expect(priv.rows.every((r) => r.lobby === 'Private')).toBe(true);
  });

  it('filters by a character on either side, in any game', async () => {
    const all = await historyPage();
    const teemo = await historyPage(undefined, { character: 'teemo' });
    expect(teemo.rows.length).toBeGreaterThan(0);
    expect(teemo.rows.length).toBeLessThan(all.rows.length);
    for (const row of teemo.rows) expect(await facesOf(row)).toContain('teemo');
  });

  it('filters by opponent as plain text in any case', async () => {
    const found = await historyPage(undefined, { opponent: 'ñANDÚ' });
    expect(ids(found)).toContain('ed8451e9');
    expect(found.rows.every((r) => r.theirNames.some((n) => n.toLowerCase().includes('ñandú')))).toBe(true);
    expect((await historyPage(undefined, { opponent: '%' })).rows).toEqual([]);
    expect(ids(await historyPage(undefined, { opponent: '   ' }))).toEqual(ids(await historyPage()));
  });

  it('filters by one opponent id, in any case, replacing the text', async () => {
    const all = await historyPage();
    const id = all.rows.find((r) => r.theirIds.length > 0)!.theirIds[0];
    const one = await historyPage(undefined, { opponentId: id.toUpperCase(), opponent: 'zzz-no-such-name' });
    expect(one.rows.length).toBeGreaterThan(0);
    expect(one.rows.every((r) => r.theirIds.includes(id))).toBe(true);
    expect((await historyPage(undefined, { opponentId: 'nobody-at-all' })).rows).toEqual([]);
  });

  it('every row has one id per name', () => {
    for (const file of [samples, recorded]) {
      for (const r of (file as unknown as { history: { rows: HistoryRow[] } }).history.rows) {
        expect(r.theirIds.length).toBe(r.theirNames.length);
      }
    }
  });

  it('gives the shell view', async () => {
    const shell = await shellView();
    expect(shell.sets).toBe((await historyPage()).rows.length);
    expect(shell.roster.length).toBeGreaterThan(10);
    expect(shell.player).toBe('Owner');
    expect(typeof shell.status).toBe('string');
  });

  it('gives two accounts, so the picker shows in the preview', async () => {
    const shell = await shellView();
    expect(shell.accounts.length).toBe(2);
    for (const row of shell.accounts) {
      expect(Object.keys(row).sort()).toEqual(['id', 'label', 'lastPlayedMs', 'name', 'tag']);
    }
    // Last played first, and with no account asked for the shell is on that one.
    expect(shell.accounts[0].lastPlayedMs).toBeGreaterThan(shell.accounts[1].lastPlayedMs);
    expect(shell.account).toBe(shell.accounts[0].id);
    // One of them has no name: its label is its region.
    expect(shell.accounts[1].name).toBeNull();
    expect(shell.accounts[1].label).toBe('EU account');
    expect((await shellView(shell.accounts[1].id)).account).toBe(shell.accounts[1].id);
    expect((await shellView('nobody')).account).toBe(shell.accounts[0].id);
  });
});
