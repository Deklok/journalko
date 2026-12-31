import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BracketCard, HistoryRow, SetTourney } from '../lib/types';
import type { Me } from '../web/server';
import findSource from '../web/Find.svelte?raw';
import { arrivalOf } from '../web/link';
import { moved } from './clock';
import { answer, importing, reload, YOU, type Games } from './site';

const NOW = Date.UTC(2026, 11, 6, 22);
const HOUR = 3_600_000;

const row = (seriesId: string, hoursAgo: number, change: Partial<HistoryRow> = {}) =>
  ({ seriesId, startedAtMs: NOW - hoursAgo * HOUR, games: 3, outcome: 'win', live: false, theirIds: ['big-opp-0001'], theirNames: ['Kairo'], myFaces: [], theirFaces: [], lobbyKind: 'casual', ...change }) as HistoryRow;
const mark = (bracketSet: number, series: string, round = ''): SetTourney => ({ bracketSet, name: `${series} #1`, series, seriesKey: series.toLowerCase(), round, url: '' });
const bracket = (...tourneys: SetTourney[]) => ({ lobbyKind: 'tournament', lobby: 'Tournament', tourneys }) as Partial<HistoryRow>;
const ROWS = [
  row('a', 1),
  row('b', 2, { outcome: 'loss', games: 2 }),
  row('c', 30),
  row('d', 31, { ...bracket(mark(1, 'Cup', 'Grand Final'), mark(2, 'Cup', 'Grand Final Reset')), score: [2, 0] }),
  row('e', 32, { ...bracket(mark(3, 'Open')), score: [2, 0] }),
  row('f', 33, { lobbyKind: 'private', lobby: 'Private' }),
];
const IDS = ROWS.map((r) => r.seriesId);
const played = (seriesId: string, rounds: string[]) => ({ seriesId, names: ['Kairo'], faces: [], score: [2, 0], outcome: 'win', rounds });
const card = (series: string, seriesId: string, atMs: number, rounds: string[], change: Partial<BracketCard> = {}) =>
  ({ id: `${series} ${seriesId}`, seriesKey: series.toLowerCase(), series, tourney: `${series} #1`, side: false, label: null, atMs, icon: null, placement: 1, entrants: 8, finished: true, total: total(1, 1), sets: [played(seriesId, rounds)], ...change }) as BracketCard;
const total = (sets: number, won = 0, lost = 0) => ({ sets, won, lost, gamesWon: 2 * won, gamesLost: 2 * lost });
const BOTH = [{ key: 'cup', name: 'Cup' }, { key: 'open', name: 'Open' }];

// A sharing player's part of the file: everything on, `sets` sets, a main team per star.
function shared(riotId: string, sets: number, teams: Record<string, string>) {
  const rows = Array.from({ length: sets }, (_, i) => ({ id: String(1000 - i), startedAtMs: NOW - i * HOUR }));
  return {
    page: { riotId, mainTeam: 'not this one', overall: `${riotId} overall`, characters: [`${riotId} characters`], sets: { rows, nextBefore: null } },
    teams: Object.fromEntries(Object.entries(teams).map(([key, team]) => [key, { faces: [{ slug: team }], fuse: null, totals: `${team} totals` }])),
    sets: Object.fromEntries(rows.map((row) => [row.id, `${riotId} set ${row.id}`])),
  };
}

// Each answer says where in the file it is.
const FILE = {
  nowMs: NOW,
  shell: { player: YOU, sinceMs: NOW - 30 * HOUR, sets: 6, roster: [], series: BOTH },
  views: {
    history_page: { rows: ROWS, nextBefore: null, banner: null, rebuilding: false, total: null },
    set_detail: { a: 'set a', b: 'set b', c: 'set c', e: { boards: [{ lobbyKind: 'tournament', meta: 'Tournament · 3 games' }, null], matchUps: [{ from: 1, to: 3, board: { lobbyKind: 'tournament', meta: 'Tournament · 3 games' } }, { from: 4, to: 4, board: null }], tourneys: [mark(3, 'Open')] } },
    home_view: { '': 'home', 'ahri+vi': 'home with ahri+vi' },
    team_list: { '': 'teams', 'ahri+vi': 'teams with ahri+vi' },
    characters_view: { '': { games: 'characters by games', recent: 'characters by recent' }, tournament: { recent: 'characters in tournaments' } },
    character_detail: { '': { lux: { '7d': 'lux 7d', all: 'lux all' } }, 'series:cup': { lux: { '7d': 'lux in the Cup' } } },
    training_view: {
      teams: { '': { '7d': { cards: 'labbed 7d' }, all: { cards: 'labbed' } }, 'ahri+vi': { all: { cards: 'labbed with ahri+vi' } } },
      months: { '2026-11': { calendar: 'november', month: '5h' } },
    },
    lab_sessions_page: 'every session',
    rivals_view: {
      '': { games: { all: { rivals: [{ name: 'Kairo' }, { name: 'nopecat' }], under: 0 }, top: 'top rivals by games' } },
      private: { games: { all: { rivals: [{ name: 'Kairo' }], under: 0 }, top: 'top rivals in private' } },
    },
    rival_detail: { '': { 'big-opp-0001': { '30d': 'kairo 30d' } }, casual: { 'big-opp-0001': { '30d': 'kairo in casual' } } },
    tournament_detail: {
      cards: [
        card('Cup', 'd', NOW - 31 * HOUR, ['Grand Final', 'Grand Final Reset']),
        card('Open', 'e', NOW - 32 * HOUR, [''], { placement: 3 }),
      ],
      pages: { '': { '': { faces: ['all'] } }, cup: { '': { faces: ['cup'] } }, open: { '': { faces: ['open'] } } },
    },
  },
  empty: {
    shell: { player: null, sinceMs: null, sets: 0, roster: [] },
    views: Object.fromEntries(['lab_sessions_page', 'history_page', 'set_detail', 'home_view', 'team_list', 'characters_view', 'character_detail', 'rivals_view', 'rival_detail', 'tournaments_view', 'tournament_detail'].map((v): [string, unknown] => [v, `empty ${v}`]).concat([['training_view', { cards: 'nothing labbed', month: '0m' }]])),
    public: { page: { riotId: YOU }, teams: {}, sets: {} },
  },
  public: {
    [YOU]: shared(YOU, 25, { '': 'lux+thresh', 'ahri+vi': 'ahri+vi' }),
    'Kairo#DEMO': shared('Kairo#DEMO', 25, { '': 'kairo’s' }),
  },
} as unknown as Games;

// Every view the web shows (crates/web/src/site.rs `VIEWS`), as the screens ask for it, and its answer in the file.
const DAYS = (year: number, month: number, days: number) => ({ week: [0, 1], month: Array.from({ length: days + 1 }, (_, i) => new Date(year, month - 1, 1 + i).getTime()) });
const entry = (name: string | null, hoursAgo: number) => ({ key: name?.toLowerCase() ?? null, name, icon: null, tournaments: 1, lastAtMs: moved(NOW - hoursAgo * HOUR), total: total(1, 1) });
const VIEWS: [name: string, args: object, full: unknown, empty?: unknown][] = [
  ['history_page', { before: null, filter: null }, { ...FILE.views.history_page, rows: ROWS, nextBefore: null, total: total(6, 2) }],
  ['set_detail', { seriesId: 'b' }, 'set b'],
  ['home_view', { window: { today: [0, 1], week: [] } }, 'home'],
  ['team_list', {}, 'teams'],
  ['characters_view', { sort: 'recent' }, 'characters by recent'],
  ['character_detail', { slug: 'lux', range: '7d' }, 'lux 7d'],
  ['training_view', { range: '7d', window: DAYS(2026, 11, 1) }, { cards: 'labbed 7d', calendar: 'november', month: '5h' }, { cards: 'nothing labbed', calendar: [{ active: null, level: 0 }], month: '0m' }],
  ['lab_sessions_page', { before: null }, 'every session'],
  ['rivals_view', { sort: 'games', all: false, search: null }, 'top rivals by games'],
  ['rival_detail', { id: 'big-opp-0001', range: '30d' }, 'kairo 30d'],
  ['tournaments_view', { sort: 'recent' }, { rebuilding: false, all: { ...entry(null, 31), tournaments: 2, total: total(2, 2) }, series: [entry('Cup', 31), entry('Open', 32)] }],
  ['tournament_detail', { series: 'open', bracket: null }, { rebuilding: false, key: 'open', name: 'Open', icon: null, faces: ['open'], total: total(1, 1), split: null, best: 3, cards: [{ ...FILE.views.tournament_detail.cards[1], atMs: moved(NOW - 32 * HOUR) }] }],
  ['characters_view', { sort: 'recent', mode: 'tournament' }, 'characters in tournaments'],
  ['character_detail', { slug: 'lux', range: '7d', mode: 'series:cup' }, 'lux in the Cup'],
  ['rivals_view', { sort: 'games', all: false, search: null, mode: 'private' }, 'top rivals in private'],
  ['rival_detail', { id: 'big-opp-0001', range: '30d', mode: 'casual' }, 'kairo in casual'],
];

async function ask(path: string, body?: object): Promise<{ status: number; body: any }> {
  const res = await answer(path, { method: body ? 'POST' : 'GET', body: body && JSON.stringify(body) });
  return { status: res.status, body: await res.json() };
}
const me = async (path = 'me', body?: object) => (await ask(path, body)).body as Extract<Me, { state: 'ready' }>;

beforeAll(() => {
  vi.useFakeTimers({ now: NOW });
  vi.stubGlobal('fetch', async () => new Response(JSON.stringify(FILE)));
});

const RealDate = Date;
afterAll(() => {
  globalThis.Date = RealDate;
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

beforeEach(reload);

describe('DEMO-flow: connect, import, pause, disconnect', () => {
  it('DEMO-flow: a new page asks to connect; connecting starts an empty journal', async () => {
    expect((await ask('me')).body).toEqual({ state: 'connect', email: '', riotId: YOU });
    expect((await ask('view/home_view', { args: {} })).status).toBe(409);
    const connected = await me('connect', { share: false });
    expect([connected.state, connected.shell?.sets, connected.import, connected.profile.shared]).toEqual(['ready', 0, null, false]);
    expect((await ask('view/history_page', { args: {} })).body).toBe('empty history_page');
  });

  it('DEMO-flow: the import fills in about ten seconds, waits while paused, and then the journal is full', async () => {
    await me('connect', { share: true });
    expect((await me('import', {})).import).toMatchObject({ state: 'running', done: 0, total: 17 });
    vi.advanceTimersByTime(4_000);
    expect(importing()).toBe(true);
    const paused = (await me('pause', {})).import!;
    expect([paused.state, paused.done > 0 && paused.done < 17]).toEqual(['paused', true]);
    expect(importing()).toBe(false);
    vi.advanceTimersByTime(60_000);
    expect((await me()).import).toEqual(paused);
    expect((await ask('view/history_page', { args: {} })).body).toBe('empty history_page');
    await me('continue', {});
    vi.advanceTimersByTime(5_000);
    expect((await me()).import?.state).toBe('running');
    vi.advanceTimersByTime(2_000);
    const done = await me();
    expect([done.import?.state, done.import?.done, done.import?.cutOff, done.shell?.sets, importing()]).toEqual(['done', 17, false, 6, false]);
    expect((await ask('view/history_page', { args: {} })).body.rows).toHaveLength(6);
  });

  it('DEMO-flow: the page asks again until it has seen the import done', async () => {
    await me('connect', { share: false });
    await me('import', {});
    vi.advanceTimersByTime(10_500);
    expect(importing()).toBe(true);
    expect((await me()).import?.state).toBe('done');
    expect(importing()).toBe(false);
  });

  it('DEMO-flow: the journal changes once, when the import is done', async () => {
    const before = (await me('connect', { share: false })).rev;
    await me('import', {});
    vi.advanceTimersByTime(9_000);
    expect((await me()).rev).toBe(before);
    vi.advanceTimersByTime(1_000);
    expect((await me()).rev).toBe(before + 1);
  });

  it('DEMO-flow: disconnecting deletes it all; connecting again starts empty', async () => {
    await me('connect', { share: true });
    await me('import', {});
    vi.advanceTimersByTime(10_000);
    expect((await ask('disconnect', {})).body.state).toBe('connect');
    expect((await ask('view/history_page', { args: {} })).status).toBe(409);
    const again = await me('connect', { share: false });
    expect([again.import, again.shell?.sets]).toEqual([null, 0]);
    expect((await ask('view/history_page', { args: {} })).body).toBe('empty history_page');
  });
});

describe('LINK-shown: the demo’s linked PC', () => {
  it('LINK-shown: there is one, and Unlink takes it away', async () => {
    const connected = await me('connect', { share: false });
    expect(connected.pcs.map((pc) => pc.name)).toEqual(['DESKTOP-7Q']);
    expect((await me('pc-unlink', { id: connected.pcs[0].id })).pcs).toEqual([]);
  });

  it('ONE-ask: the demo never asks, whatever its address says', () => {
    const search = `?port=51734&proof=${'a'.repeat(64)}&until=${NOW}&linked=no`;
    expect(arrivalOf(search, 'demo')).toEqual({ question: null, linked: null });
    expect(arrivalOf(search, 'web').question).not.toBeNull();
  });
});

describe('DEMO-views: every view the web shows is answered from the file', () => {
  async function imported() {
    await me('connect', { share: false });
    await me('import', {});
    vi.advanceTimersByTime(10_000);
  }

  it('DEMO-views: before the import, each answers the empty journal', async () => {
    await me('connect', { share: false });
    for (const [name, args, , empty] of VIEWS) expect([name, (await ask(`view/${name}`, { args })).body]).toEqual([name, empty ?? `empty ${name}`]);
  });

  it('DEMO-views: after it, each answers its part of the file', async () => {
    await imported();
    for (const [name, args, full] of VIEWS) {
      const { status, body } = await ask(`view/${name}`, { args });
      expect([name, status, name === 'history_page' ? { ...body, rows: body.rows.map((r: HistoryRow) => r.seriesId) } : body]).toEqual([
        name,
        200,
        name === 'history_page' ? { ...(full as object), rows: IDS } : full,
      ]);
    }
    expect((await ask('view/shell', { args: {} })).status).toBe(404);
    expect((await ask('view/set_detail', { args: { seriesId: 'zzz' } })).body).toBe(null);
  });

  it('DEMO-views: History’s filters and Rivals’ search are worked out here', async () => {
    await imported();
    const losses = await ask('view/history_page', { args: { before: null, filter: { result: 'loss' } } });
    expect(losses.body.rows.map((r: HistoryRow) => r.seriesId)).toEqual(['b']);
    const found = await ask('view/rivals_view', { args: { sort: 'games', all: false, search: 'NOPE' } });
    expect(found.body).toEqual({ rivals: [{ name: 'nopecat' }], under: 0 });
  });
});

describe('LAB-demo: the demo has training', () => {
  it('LAB-demo: the tab comes with the import, and the star and the arrows work', async () => {
    expect((await me('connect', { share: false })).training).toBe(false);
    await me('import', {});
    expect((await me()).training).toBe(false);
    vi.advanceTimersByTime(10_000);
    expect((await me()).training).toBe(true);
    const shown = async (year: number, month: number, days: number) => (await ask('view/training_view', { args: { range: 'all', window: DAYS(year, month, days) } })).body;
    expect(await shown(2026, 11, 30)).toEqual({ cards: 'labbed', calendar: 'november', month: '5h' });
    const december = await shown(2026, 12, 31);
    expect([december.calendar.length, december.calendar[0], december.month]).toEqual([31, { active: null, level: 0 }, '0m']);
    expect((await shown(2025, 11, 30)).month, 'another year').toBe('0m');
    await ask('main-team', { team: 'ahri+vi' });
    expect((await shown(2026, 11, 30)).cards).toBe('labbed with ahri+vi');
  });
});

describe('TRN-demo: tournament sets, from a start.gg that is connected', () => {
  const ids = async (lobby?: string) => (await ask('view/history_page', { args: { filter: { lobby } } })).body.rows.map((r: HistoryRow) => r.seriesId);
  const modes = async () => Object.fromEntries(await Promise.all(['casual', 'private', 'tournament', 'series:cup', 'series:open'].map(async (mode) => [mode, (await ids(mode)).join('')])));
  const MARKED = { casual: 'abc', private: 'f', tournament: 'de', 'series:cup': 'd', 'series:open': 'e' };
  const NONE = { casual: 'abc', private: 'def', tournament: '', 'series:cup': '', 'series:open': '' };

  beforeEach(async () => {
    await me('connect', { share: false });
    await me('import', {});
    vi.advanceTimersByTime(10_000);
  });

  it('TRN-demo: it starts connected, with every mode', async () => {
    const now = await me();
    expect([now.startgg, now.shell?.series]).toEqual([{ profile: 'start.gg/user/demo', sets: 2, tourneys: 2, looking: false, trouble: false }, BOTH]);
    expect(await modes()).toEqual(MARKED);
  });

  it('TRN-demo: Disconnect takes the marks away, and a profile’s link brings them back', async () => {
    const before = (await me()).rev;
    const left = await me('startgg', { leave: true });
    expect([left.startgg, left.shell?.series, left.rev]).toEqual([null, undefined, before + 1]);
    expect(await modes()).toEqual(NONE);
    const set = (await ask('view/set_detail', { args: { seriesId: 'e' } })).body;
    const asPrivate = { lobbyKind: 'private', meta: 'Private · 3 games' };
    expect(set).toEqual({ boards: [asPrivate, null], matchUps: [{ from: 1, to: 3, board: asPrivate }, { from: 4, to: 4, board: null }] });
    const row = (await ask('view/history_page', { args: {} })).body.rows[4];
    expect([row.lobby, row.lobbyKind, 'tourneys' in row]).toEqual(['Private', 'private', false]);

    for (const link of ['https://www.start.gg/user/0A1b2c3d/results?page=2', 'start.gg/user/0a1b2c3d', 'user/0a1b2c3d', ' 0a1b2c3d ']) {
      expect([link, (await me('startgg', { link })).startgg?.profile]).toEqual([link, 'start.gg/user/0a1b2c3d']);
    }
    expect(await modes()).toEqual(MARKED);
    for (const link of ['', 'https://start.gg/tournament/cup-1', 'two words', 'example.com/user']) expect([link, (await ask('startgg', { link })).status]).toEqual([link, 400]);
    expect((await me()).startgg?.profile).toBe('start.gg/user/0a1b2c3d');
  });

  it('TOUR-line: Not this one takes the set out of the total', async () => {
    const totals = async () => Promise.all(['tournament', 'series:cup', 'private'].map(async (lobby) => (await ask('view/history_page', { args: { filter: { lobby } } })).body.total));
    expect(await totals()).toEqual([total(2, 2), total(1, 1), total(1)]);
    await me('startgg', { remove: 1 });
    expect(await totals(), 'one of its two marks').toEqual([total(2, 2), total(1, 1), total(1)]);
    await me('startgg', { remove: 2 });
    expect(await totals(), 'TOUR-line: it still counts').toEqual([total(1, 1), total(0), total(2, 1)]);
    for (const undo of [1, 2]) await me('startgg', { undo });
  });

  it('TOUR-demo: Not this one takes the tile, then its card and series; Disconnect takes them all, and a link brings them back', async () => {
    const list = async () => (await ask('view/tournaments_view', { args: { sort: 'recent' } })).body;
    const cup = async () => (await ask('view/tournament_detail', { args: { series: 'cup', bracket: null } })).body;
    const before = await list();
    await me('startgg', { remove: 1 });
    expect((await cup()).cards[0].sets[0].rounds).toEqual(['Grand Final Reset']);
    await me('startgg', { remove: 2 });
    expect([await cup(), (await list()).series.map((s: { key: string }) => s.key), (await list()).all.total], 'TOUR-demo: it is still there').toEqual([null, ['open'], total(1, 1)]);
    for (const undo of [1, 2]) await me('startgg', { undo });
    expect(await list()).toEqual(before);
    await me('startgg', { leave: true });
    expect([await list(), await cup()]).toEqual([{ rebuilding: false, all: null, series: [] }, null]);
    await me('startgg', { link: '0a1b2c3d' });
    expect(await list()).toEqual(before);
  });

  it('TRN-demo: Not this one takes one mark off, the series with its last, and Undo puts it back', async () => {
    const one = await me('startgg', { remove: 1 });
    expect([one.startgg?.sets, one.shell?.series]).toEqual([2, BOTH]);
    expect((await ask('view/history_page', { args: { filter: { lobby: 'series:cup' } } })).body.rows[0].tourneys).toEqual([mark(2, 'Cup', 'Grand Final Reset')]);
    const both = await me('startgg', { remove: 2 });
    expect([both.startgg?.sets, both.startgg?.tourneys, both.shell?.series]).toEqual([1, 1, [BOTH[1]]]);
    expect(await modes()).toEqual({ ...MARKED, private: 'df', tournament: 'e', 'series:cup': '' });
    await me('startgg', { undo: 1 });
    await me('startgg', { undo: 2 });
    expect(await modes()).toEqual(MARKED);
  });
});

describe('DEMO-team: the star picks the main team', () => {
  it('DEMO-team: Home and the team list follow the star', async () => {
    await me('connect', { share: false });
    await me('import', {});
    vi.advanceTimersByTime(10_000);
    expect((await ask('view/home_view', { args: {} })).body).toBe('home');
    expect((await ask('main-team', { team: 'ahri+vi' })).body).toBe(null);
    expect((await ask('view/home_view', { args: {} })).body).toBe('home with ahri+vi');
    expect((await ask('view/team_list', { args: {} })).body).toBe('teams with ahri+vi');
  });
});

describe('DEMO-share: the Public profile box and the Connect card’s two buttons', () => {
  const found = async (text: string) => (await ask('find', { text })).body.players.map((p: { riotId: string }) => p.riotId);
  const page = async (riotId = YOU) => (await ask('public', { riotId })).body;

  it('DEMO-share: Connect and share shows everything but Rivals and the last 20 sets; Keep it private shows nothing', async () => {
    await me('connect', { share: true });
    await me('import', {});
    vi.advanceTimersByTime(10_000);
    expect(await found('your')).toEqual([YOU]);
    const shown = await page();
    expect([shown.mainTeam.totals, shown.overall, shown.characters, shown.sets.rows.length, shown.sets.nextBefore]).toEqual(['lux+thresh totals', `${YOU} overall`, [`${YOU} characters`], 20, null]);
    reload();
    await me('connect', { share: false });
    expect([await found('your'), await page()]).toEqual([[], null]);
  });

  it('DEMO-share: each choice shows at once; a set out of the range shown is not there', async () => {
    await me('connect', { share: true });
    await me('import', {});
    vi.advanceTimersByTime(10_000);
    const choices = { mainTeam: true, teamStats: false, overall: false, characters: true, sets: 'five' };
    expect((await me('choices', { choices })).profile.choices).toEqual(choices);
    const shown = await page();
    expect([shown.mainTeam, 'overall' in shown, shown.sets.rows.length]).toEqual([{ faces: [{ slug: 'lux+thresh' }], fuse: null }, false, 5]);
    expect((await ask('public-set', { riotId: YOU, set: '996' })).body).toBe(`${YOU} set 996`);
    expect((await ask('public-set', { riotId: YOU, set: '995' })).body).toBe(null);
    await me('choices', { choices: { ...choices, sets: 'all' } });
    const all = await page();
    expect([all.sets.rows.length, all.sets.nextBefore]).toEqual([25, null]);
    expect((await ask('choices', { choices: { mainTeam: false, teamStats: false, overall: false, characters: false, sets: 'off' } })).status).toBe(400);
    await ask('main-team', { team: 'ahri+vi' });
    expect((await page()).mainTeam.faces).toEqual([{ slug: 'ahri+vi' }]);
  });

  it('DEMO-share: Stop sharing hides the page and the search at once; Share it brings them back', async () => {
    await me('connect', { share: true });
    expect((await me('share', { on: false })).profile.shared).toBe(false);
    expect([await found('YourName#DEMO'), await page()]).toEqual([[], null]);
    await me('share', { on: true });
    expect(await found('YourName#DEMO')).toEqual([YOU]);
    expect((await page()).riotId).toBe(YOU);
  });

  it('DEMO-share: every address stays under /demo/', async () => {
    vi.stubEnv('MODE', 'demo');
    vi.stubEnv('BASE_URL', '/demo/');
    vi.resetModules();
    const { addressOf, PLACES, placeAt } = await import('../web/place');
    vi.unstubAllEnvs();
    const address = addressOf(PLACES, { riotId: 'Kairo#DEMO', set: '1000' });
    expect(address).toBe('/demo/#u/Kairo-DEMO/s/1000');
    expect(placeAt(PLACES, address)).toEqual({ riotId: 'Kairo#DEMO', set: '1000' });
  });
});

describe('DEMO-search: one player who shares, one who doesn’t', () => {
  const found = async (text: string) => (await ask('find', { text })).body.players;

  it('DEMO-search: Kairo is found however it is typed, with their main team; nopecat is not', async () => {
    await me('connect', { share: false });
    for (const typed of ['kai', 'KAIRO#demo', ' Káiro ']) expect([typed, await found(typed)]).toEqual([typed, [{ riotId: 'Kairo#DEMO', faces: [{ slug: 'kairo’s' }] }]]);
    expect(await found('nopecat#DEMO')).toEqual([]);
    expect((await ask('public', { riotId: 'kairo#demo' })).body.riotId).toBe('Kairo#DEMO');
    expect((await ask('public', { riotId: 'nopecat#DEMO' })).body).toBe(null);
    expect((await ask('public-set', { riotId: 'Kairo#DEMO', set: '1000' })).body).toBe('Kairo#DEMO set 1000');
  });

  it('DEMO-search: the two are suggested under the box, only in the demo', async () => {
    vi.stubEnv('MODE', 'demo');
    vi.resetModules();
    const { SUGGESTED } = await import('../web/place');
    vi.unstubAllEnvs();
    expect(SUGGESTED).toEqual(['Kairo#DEMO', 'nopecat#DEMO']);
    vi.resetModules();
    expect((await import('../web/place')).SUGGESTED).toEqual([]);
    expect(findSource).toContain('{#each SUGGESTED as name (name)}');
  });
});
