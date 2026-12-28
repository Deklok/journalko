// Browser preview only: answers like the app, from hand-made samples first and then the recorded
// fixture sets. Never part of the production bundle.
import samples from './samples.json';
import recorded from './views.json';
import recordedEs from './views.es.json';
import { language } from '../lib/i18n/lang.svelte';
import { filtered, totalOf } from '../demo/rows';
import { detailOf as tourneyDetailOf, listOf } from '../demo/tourneys';
import type {
  AboutInfo,
  AccountRow,
  Bracket,
  BracketCard,
  CharacterDetail,
  CharactersView,
  CharSort,
  Face,
  HistoryFilter,
  HistoryPage,
  HistoryRow,
  HomeView,
  LabSessionsPage,
  LinkInfo,
  PastGames,
  Range,
  RivalDetail,
  RivalEntry,
  RivalSort,
  RivalsView,
  RivalStep,
  SetDetail,
  ShellView,
  StartggInfo,
  StartupView,
  TeamRow,
  TeamVsRow,
  TournamentDetail,
  TournamentsView,
  TourneySort,
  TrainingView,
  TrainingWindow, DayTotals } from '../lib/types';

type Views = {
  history: HistoryPage;
  sets: Record<string, SetDetail>;
  shell?: { player: string | null; roster: Face[] };
  home?: HomeView;
  teams?: TeamRow[];
  characters?: Record<CharSort, CharactersView>;
  details?: Record<string, Record<Range, CharacterDetail>>;
  training?: Record<Range, TrainingView>;
  labSessions?: LabSessionsPage;
};

const PAGE = 100;
const own = samples as unknown as Views;
const fx = () => (language.current === 'es' ? recordedEs : recorded) as unknown as Views;

// A series in both files shows once, as the sample.
const sampleIds = new Set(own.history.rows.map((r) => r.seriesId));
const allRows = () => [...own.history.rows, ...fx().history.rows.filter((r) => !sampleIds.has(r.seriesId))];

function detailOf(seriesId: string): SetDetail | null {
  return own.sets[seriesId] ?? fx().sets[seriesId] ?? null;
}

export async function historyPage(before?: number, filter: HistoryFilter = {}): Promise<HistoryPage> {
  const { rows: pool, total } = filtered(allRows(), filter, (r) => detailOf(r.seriesId));
  // The two lists are each newest first, so a cut by start time keeps their order.
  const rows = (before === undefined ? pool : pool.filter((r) => r.startedAtMs < before)).slice(0, PAGE);
  const more = rows.length === PAGE && pool.some((r) => r.startedAtMs < rows[rows.length - 1].startedAtMs);
  return { ...own.history, rows, nextBefore: more ? rows[rows.length - 1].startedAtMs : null, total: before === undefined ? total : null };
}

// Every set but the live one, five to a bracket, in three made-up series; none unless `#startgg=on`.
function brackets(): BracketCard[] {
  if (!startggInfo().startgg?.sets) return [];
  const rows = allRows().filter((row) => !row.live && row.score);
  const names = ['Teapot Open', 'Midnight Ladle', 'A Series With a Much Longer Name'];
  return Array.from({ length: Math.ceil(rows.length / 5) }, (_, i) => {
    const sets = rows.slice(i * 5, i * 5 + 5).reverse();
    const [series, edition, side] = [names[(i >> 1) % 3], 90 - i, i % 6 === 0];
    return {
      id: `event ${i}`,
      seriesKey: series.toLowerCase(),
      series,
      tourney: i % 6 === 3 ? series : `${series} #${side ? edition - 1 : edition}`,
      side,
      label: side ? { kind: 'side' } : i % 6 === 1 ? { kind: 'main' } : null,
      atMs: sets[sets.length - 1].startedAtMs,
      icon: null,
      placement: i === 7 ? null : ((i * 7) % 33) + 2,
      entrants: 58,
      finished: i !== 1,
      total: totalOf(sets),
      sets: sets.map((row, n) => ({ seriesId: row.seriesId, names: row.theirNames, faces: row.theirFaces, score: row.score, outcome: row.outcome, rounds: n === 4 ? ['Grand Final', 'Grand Final Reset'] : [`Winners Round ${n + 1}`] })),
    };
  });
}

export async function tournamentsView(sort: TourneySort): Promise<TournamentsView> {
  return listOf(brackets(), sort);
}

export async function tournamentDetail(series: string | null, bracket: Bracket | null): Promise<TournamentDetail | null> {
  return tourneyDetailOf(brackets(), series, bracket, duo('ahri', 'ekko'));
}

let noticeGone = false;

// Two made-up accounts, so the picker shows in the preview: the first has the fixtures' name, the
// second has none yet. Both show the same sets; the preview has only one journal.
function mockAccounts(): AccountRow[] {
  const all = allRows();
  const newest = all.length ? Math.max(...all.map((r) => r.startedAtMs)) : 0;
  const name = fx().shell?.player ?? null;
  return [
    { id: 'preview-first', label: name ?? 'NA account', name, tag: 'NA', lastPlayedMs: newest },
    { id: 'preview-second', label: 'EU account', name: null, tag: 'EU', lastPlayedMs: newest - 17 * 86_400_000 },
  ];
}

export async function shellView(account?: string | null): Promise<ShellView> {
  const accounts = mockAccounts();
  const on = accounts.find((a) => a.id === account) ?? accounts[0];
  const all = allRows();
  return {
    account: on.id,
    accounts,
    player: on.name,
    sinceMs: all.length ? Math.min(...all.map((r) => r.startedAtMs)) : null,
    sets: all.length,
    roster: fx().shell?.roster ?? [],
    status: language.current === 'es' ? 'Esperando' : 'Watching',
    statusKind: 'watching',
    startggToConnect: startggInfo().startgg === null,
    startgg: startggInfo().startgg,
    // The preview is not a placed copy; `#notice=1` shows the first-start notice anyway.
    firstStartNotice: typeof window !== 'undefined' && new URLSearchParams(window.location.hash.slice(1)).get('notice') === '1' && !noticeGone,
    pastGames: mockPastGames(),
    // The preview has no feedback address either; `#feedback=1` shows the button anyway.
    canFeedback: typeof window !== 'undefined' && new URLSearchParams(window.location.hash.slice(1)).get('feedback') === '1',
    // `#trouble=<text>` shows the trouble strip with that reason (its id is the text) until its × is pressed.
    trouble: mockTrouble(),
    // `#update=<version>` shows the update strip for that version until its × is pressed.
    update: mockUpdate(),
  };
}

// `#fail=<kind>` (or `#fail=server` with `#code=503`) makes the send fail with that kind.
export async function sendFeedback(_message: string): Promise<void> {
  await new Promise((done) => setTimeout(done, 600));
  const hash = new URLSearchParams(window.location.hash.slice(1));
  const fail = hash.get('fail');
  if (fail) throw { kind: fail, detail: hash.get('code') };
}

let troubleGone = '';
function mockTrouble(): { id: string; text: string } | null {
  const reason = typeof window === 'undefined' ? null : new URLSearchParams(window.location.hash.slice(1)).get('trouble');
  return reason && reason !== troubleGone ? { id: reason, text: reason } : null;
}

export function dismissTrouble(id: string): void {
  troubleGone = id;
}

// `#past=<count>` shows the line that so many past games are in, until its button is pressed.
let pastGone = false;
function mockPastGames(): number {
  return typeof window === 'undefined' || pastGone ? 0 : Number(new URLSearchParams(window.location.hash.slice(1)).get('past') ?? 0);
}

export function dismissPastGames(): void {
  pastGone = true;
}

let updateGone = false;
let updateInstalling = false;
function mockUpdate(): ShellView['update'] {
  const version = typeof window === 'undefined' ? null : new URLSearchParams(window.location.hash.slice(1)).get('update');
  if (!version || updateGone) return null;
  const notes = language.current === 'es' ? 'Avisa cuando hay una versión nueva.' : 'Tells you when a new version is out.';
  return { version, notes, installing: updateInstalling };
}

export function installUpdate(): void {
  updateInstalling = true;
}

export function dismissUpdate(): void {
  updateGone = true;
}

// `#about=newest|failed|found|checking|none` picks what About's check answers; `none` is a copy
// that can't update.
let aboutChecked = false;
export function aboutInfo(): AboutInfo {
  const pick = typeof window === 'undefined' ? null : new URLSearchParams(window.location.hash.slice(1)).get('about');
  const base: AboutInfo = { version: '0.9.10', canUpdate: pick !== 'none', checking: false, lastResult: 'none', found: null };
  if (!aboutChecked) return base;
  if (pick === 'checking') return { ...base, checking: true };
  if (pick === 'found') return { ...base, found: '1.0.0' };
  return { ...base, lastResult: pick === 'failed' ? 'failed' : 'newest' };
}

// `#link=asking|linking|late|failed|waiting|linked|refused|off` picks the link About shows; with `#getting=340/835` its past
// games are on their way, with `#getting=none` the older ones are not imported.
let link: LinkInfo | null = null;
const linkAs = (state: LinkInfo['state'], failed: LinkInfo['failed'] = null): LinkInfo => ({
  canLink: true,
  state,
  riotId: state === 'waiting' || state === 'linked' ? 'YourName#MX1' : null,
  address: state === 'asking' ? `https://journalko.com/app/?port=51734&proof=${'8f3a5c0e'.repeat(8)}&until=1800000000000` : null,
  failed,
  past: mockPast(),
});
function mockPast(): PastGames {
  const getting = typeof window === 'undefined' ? null : new URLSearchParams(window.location.hash.slice(1)).get('getting');
  const [have, of] = (getting ?? '').split('/').map(Number);
  return { getting: of ? { have, of } : null, importMore: getting === 'none' };
}
export function linkInfo(): LinkInfo {
  const pick = typeof window === 'undefined' ? null : new URLSearchParams(window.location.hash.slice(1)).get('link');
  const picked = pick === 'late' || pick === 'failed' ? linkAs('none', pick) : linkAs((pick ?? 'none') as LinkInfo['state']);
  return link ?? (pick === 'off' ? { ...linkAs('none'), canLink: false } : picked);
}

export async function linkPc(): Promise<LinkInfo> {
  return (link = linkAs('asking'));
}

export const cancelLink = unlinkPc;

export async function unlinkPc(): Promise<LinkInfo> {
  return (link = linkAs('none'));
}

// `#startgg=on|looking|trouble` starts it connected.
let startgg: StartggInfo | null = null;
const startggAs = (of: string | null): StartggInfo => ({
  canConnect: true,
  shared: of === 'on' && linkInfo().state === 'linked',
  startgg: of ? { profile: 'start.gg/user/a1b2c3d4', sets: of === 'on' ? 38 : 0, tourneys: of === 'on' ? 9 : 0, looking: of === 'looking', trouble: of === 'trouble' } : null,
});
export function startggInfo(): StartggInfo {
  return startgg ?? startggAs(typeof window === 'undefined' ? null : new URLSearchParams(window.location.hash.slice(1)).get('startgg'));
}

export async function connectStartgg(link: string): Promise<StartggInfo> {
  if (!link.includes('/user/')) throw 'not a profile';
  return (startgg = startggAs('on'));
}

export async function leaveStartgg(): Promise<StartggInfo> {
  return (startgg = startggAs(null));
}

export function checkForUpdates(): void {
  aboutChecked = true;
}

export function dismissFirstStartNotice(): void {
  noticeGone = true;
}

export async function setDetail(seriesId: string): Promise<SetDetail | null> {
  return detailOf(seriesId);
}

// The preview is not a placed copy: no switch, no notice.
export async function startupView(): Promise<StartupView> {
  return { available: false, on: false, notice: false };
}

// Home, Teams and Characters come from the exported fixtures; the preview may pick a sample by hash
// (`#home=empty`).
const NO_SETS: DayTotals = { sets: null, live: 0, matches: null, lab: null };
const EMPTY_HOME: HomeView = {
  live: null,
  main: null,
  today: { chips: [], more: 0, totals: NO_SETS },
  week: { days: Array.from({ length: 7 }, () => ({ outcomes: [], more: 0, record: null, lab: null })), totals: NO_SETS },
  teams: [],
  teamsTotal: 0,
  recent: [],
  setsTotal: 0,
};

let mainTeam: string | null = null;

function withMain<T extends { team: string; main: boolean }>(rows: T[]): T[] {
  if (mainTeam === null) return rows;
  return rows.map((r) => ({ ...r, main: r.team === mainTeam }));
}

export async function homeView(): Promise<HomeView> {
  const variant = new URLSearchParams(window.location.hash.slice(1)).get('home');
  if (variant === 'empty') return EMPTY_HOME;
  const base = fx().home ?? EMPTY_HOME;
  if (variant === 'live') {
    // The hand-made sample's live set, on top of the fixtures' Home.
    const row = own.history.rows.find((r) => r.live);
    if (row) return { ...base, live: row.seriesId, recent: [row, ...base.recent.slice(0, 5)], teams: withMain(base.teams) };
  }
  return { ...base, teams: withMain(base.teams) };
}

export async function teamList(): Promise<TeamRow[]> {
  return withMain(own.teams ?? fx().teams ?? []);
}

export async function setMainTeam(team: string): Promise<void> {
  mainTeam = team;
}

export async function charactersView(sort: CharSort): Promise<CharactersView> {
  return fx().characters?.[sort] ?? { roster: (fx().shell?.roster ?? []).map((face) => ({ key: face.slug, face, played: false, badge: null })) };
}

export async function characterDetail(slug: string, range: Range): Promise<CharacterDetail | null> {
  return fx().details?.[slug]?.[range] ?? null;
}

// Training from the exported fixtures (November 2026); `#training=empty` shows a new install.
export async function trainingView(range: Range, window: TrainingWindow): Promise<TrainingView> {
  const variant = new URLSearchParams(window_hash()).get('training');
  const days = Math.max(0, window.month.length - 1);
  const empty: TrainingView = {
    cards: [],
    rows: [],
    latest: [],
    sessionsTotal: 0,
    calendar: Array.from({ length: days }, () => ({ active: null, level: 0 })),
    week: '0m',
    month: '0m',
    allTime: '0m',
    empty: true,
  };
  const base = fx().training?.[range];
  if (variant === 'empty' || !base) return empty;
  // The calendar is November's; another month shows no lab time in the preview.
  const november = window.month.length === 31 && new Date(window.month[15]).getUTCMonth() === 10;
  const view = { ...base, cards: withMain(base.cards), rows: withMain(base.rows) };
  return november ? view : { ...view, calendar: empty.calendar, month: '0m' };
}

function window_hash(): string {
  return typeof window === 'undefined' ? '' : window.location.hash.slice(1);
}

export async function labSessionsPage(before?: number): Promise<LabSessionsPage> {
  const all = fx().labSessions?.rows ?? [];
  const pool = before === undefined ? all : all.filter((s) => s.startedAtMs < before);
  const rows = pool.slice(0, 50);
  const more = rows.length === 50 && pool.length > 50;
  return { rows, nextBefore: more ? rows[rows.length - 1].startedAtMs : null };
}

// Rivals: one hand-made rival (Rival0281) and a list around it. Dates are fixed, and
// "now" is fixed too (MOCK_NOW), so `7d` is empty for them: they were last met Nov 12.
const MOCK_NOW = Date.UTC(2026, 10, 21, 12);
const DAY = 86_400_000;
const range_days: Record<Range, number> = { '7d': 7, '30d': 30, all: 100_000 };
const face = (slug: string): Face => ({ slug, name: slug[0].toUpperCase() + slug.slice(1) });
const duo = (a: string, b: string): Face[] => [face(a), face(b)];
const day = (m: number, d: number) => Date.UTC(2026, m - 1, d, 20);

type RivalSeed = { id: string; name: string; faces: Face[]; sets: number; games: number; w: number; l: number; last: number };
const seeds: RivalSeed[] = [
  { id: 'big-opp-0281', name: 'Rival0281', faces: duo('akali', 'ekko'), sets: 14, games: 51, w: 7, l: 6, last: day(11, 12) },
  { id: 'big-opp-0017', name: 'Rival0017', faces: duo('warwick', 'vi'), sets: 11, games: 38, w: 3, l: 8, last: day(11, 19) },
  { id: 'big-opp-0142', name: 'Rival0142', faces: duo('jinx', 'caitlyn'), sets: 9, games: 30, w: 6, l: 3, last: day(11, 18) },
  { id: 'big-opp-0309', name: 'Rival0309', faces: duo('ahri', 'lux'), sets: 7, games: 25, w: 4, l: 3, last: day(11, 2) },
  { id: 'big-opp-0088', name: 'Rival0088', faces: duo('yasuo', 'ekko'), sets: 6, games: 21, w: 1, l: 5, last: day(10, 28) },
  { id: 'big-opp-0233', name: 'Rival0233', faces: duo('sett', 'teemo'), sets: 5, games: 17, w: 3, l: 2, last: day(10, 16) },
  { id: 'big-opp-0204', name: 'Rival0204', faces: duo('darius', 'samira'), sets: 4, games: 14, w: 3, l: 1, last: day(11, 11) },
  { id: 'big-opp-0011', name: 'Rival0011', faces: duo('senna', 'braum'), sets: 2, games: 5, w: 1, l: 1, last: day(9, 30) },
  { id: 'big-opp-0190', name: 'Rival0190', faces: duo('blitzcrank', 'illaoi'), sets: 2, games: 4, w: 0, l: 2, last: day(11, 4) },
  { id: 'big-opp-0067', name: 'Rival0067', faces: duo('lux', 'thresh'), sets: 1, games: 3, w: 1, l: 0, last: day(8, 30) },
];

function shareOf(w: number, l: number): { pct: string | null; win: number | null } {
  if (w + l === 0) return { pct: null, win: null };
  const win = Math.round((w / (w + l)) * 100);
  return { pct: `${win}%`, win };
}

function entryOf(s: RivalSeed): RivalEntry {
  const { pct, win } = shareOf(s.w, s.l);
  return { id: s.id, name: s.name, faces: s.faces, sets: `${s.sets} ${s.sets === 1 ? 'set' : 'sets'}`, games: String(s.games), record: `${s.w}-${s.l}`, pct, win, lastAtMs: s.last };
}

// `#rivals=empty`: nobody has 5 games yet (a new journal), only the under-5 opponents.
export async function rivalsView(sort: RivalSort, all: boolean, search?: string): Promise<RivalsView> {
  const q = (search ?? '').trim().toLowerCase();
  const searching = q !== '';
  const pool = new URLSearchParams(window_hash()).get('rivals') === 'empty' ? seeds.filter((s) => s.games < 5) : seeds;
  const matching = pool.filter((s) => s.name.toLowerCase().includes(q));
  const shown = matching.filter((s) => all || searching || s.games >= 5);
  const ratio = (s: RivalSeed) => (s.w + s.l === 0 ? -1 : s.w / (s.w + s.l));
  const by: Record<RivalSort, (a: RivalSeed, b: RivalSeed) => number> = {
    games: (a, b) => b.games - a.games,
    sets: (a, b) => b.sets - a.sets,
    winrate: (a, b) => ratio(b) - ratio(a),
    recent: (a, b) => b.last - a.last,
  };
  const under = all || searching ? 0 : matching.filter((s) => s.games < 5).length;
  return { rivals: [...shown].sort(by[sort]).map(entryOf), under };
}

// Their sets, oldest first: [month, day, result, score].
const SETS: [number, number, 'w' | 'l' | 'e', string][] = [
  [9, 3, 'l', '1-2'], [9, 9, 'w', '2-1'], [9, 17, 'l', '0-2'], [9, 24, 'w', '3-1'], [10, 1, 'l', '2-3'],
  [10, 6, 'w', '2-0'], [10, 12, 'l', '1-3'], [10, 19, 'w', '3-2'], [10, 24, 'e', '2-2'], [10, 29, 'w', '2-1'],
  [11, 2, 'l', '0-2'], [11, 5, 'w', '3-2'], [11, 9, 'l', '1-2'], [11, 12, 'w', '2-0'],
];

function setRow(step: RivalStep, seed: RivalSeed): HistoryRow {
  const [a, b] = step.score.split('-').map(Number);
  const line = step.result === 'e' ? 'wlwl' : step.result === 'w' ? 'w'.repeat(a) + 'l'.repeat(b) : 'l'.repeat(b) + 'w'.repeat(a);
  return {
    seriesId: step.seriesId,
    startedAtMs: step.startedAtMs,
    score: [a, b],
    outcome: step.result === 'w' ? 'win' : step.result === 'l' ? 'loss' : 'even',
    live: false,
    games: a + b,
    unscored: 0,
    lobby: step.startedAtMs % 2 === 0 ? 'Casual' : 'Private',
    lobbyKind: step.startedAtMs % 2 === 0 ? 'casual' : 'private',
    theirFaces: seed.faces,
    theirNames: [seed.name],
    theirIds: [seed.id],
    myFaces: duo('lux', 'thresh'),
    duoPartner: null,
    swap: false,
    line,
  };
}

function teamRow(key: string, a: string, b: string, fuse: string | null, w: number, l: number, e = 0): TeamVsRow {
  const { pct, win } = shareOf(w, l);
  return { key, faces: duo(a, b), fuse, sets: String(w + l + e), record: `${w}-${l}`, pct, win };
}

export async function rivalDetail(id: string, range: Range): Promise<RivalDetail | null> {
  const seed = seeds.find((s) => s.id === id);
  if (!seed) return null;
  const from = MOCK_NOW - range_days[range] * DAY;
  const steps: RivalStep[] = SETS.map(([m, d, result, score], i) => ({
    seriesId: `mock-${seed.id}-${i}`,
    startedAtMs: day(m, d),
    result,
    score,
  })).filter((s) => s.startedAtMs >= from);
  const first = day(9, 3);
  const base = {
    id: seed.id,
    name: seed.name,
    faces: seed.faces,
    firstAtMs: first,
    lastAtMs: seed.last,
    setsTotal: SETS.length,
  };
  if (steps.length === 0) {
    return {
      ...base,
      setsPlayed: '0', gamesPlayed: '0',
      sets: '0-0', setsPct: null, setsWin: null, games: '0-0', gamesPct: null, gamesWin: null,
      steps: [], stepsTotal: 0, theirTeams: [], myTeams: [], setsRows: [], empty: true,
    };
  }
  const sw = steps.filter((s) => s.result === 'w').length;
  const sl = steps.filter((s) => s.result === 'l').length;
  let gw = 0;
  let gl = 0;
  for (const s of steps) {
    const [a, b] = s.score.split('-').map(Number);
    if (s.result === 'e') continue;
    gw += s.result === 'w' ? a : b;
    gl += s.result === 'w' ? b : a;
  }
  const sets = shareOf(sw, sl);
  const games = shareOf(gw, gl);
  return {
    ...base,
    sets: `${sw}-${sl}`, setsPct: sets.pct, setsWin: sets.win,
    games: `${gw}-${gl}`, gamesPct: games.pct, gamesWin: games.win,
    // Sets and games played in the range (the store's count); all time keeps the seed's game count.
    setsPlayed: String(steps.length),
    gamesPlayed: range === 'all' ? String(seed.games) : String(steps.reduce((n, s) => n + s.score.split('-').map(Number).reduce((a, b) => a + b), 0)),
    steps,
    stepsTotal: steps.length,
    theirTeams: [
      teamRow('akali+ekko', 'akali', 'ekko', '2X Assist', 2, 4),
      teamRow('ekko+yasuo', 'yasuo', 'ekko', 'Double Down', 4, 0),
      teamRow('vi+warwick', 'warwick', 'vi', null, 2, 2, 1),
    ],
    myTeams: [teamRow('lux+thresh', 'thresh', 'lux', '2X Assist', 5, 5), teamRow('caitlyn+lux', 'lux', 'caitlyn', 'Sidekick', 3, 1)],
    setsRows: steps.slice(-6).reverse().map((s) => setRow(s, seed)),
    empty: false,
  };
}

// A view by name, as the app's `view` command answers it.
export async function view<T>(name: string, args: Record<string, unknown>): Promise<T> {
  // The arguments come from the typed functions in `lib/api.ts`.
  const a = args as any;
  const before = a.before ?? undefined;
  switch (name) {
    case 'history_page':
      return (await historyPage(before, a.filter ?? undefined)) as T;
    case 'set_detail':
      return (await setDetail(a.seriesId)) as T;
    case 'home_view':
      return (await homeView()) as T;
    case 'team_list':
      return (await teamList()) as T;
    case 'characters_view':
      return (await charactersView(a.sort)) as T;
    case 'character_detail':
      return (await characterDetail(a.slug, a.range)) as T;
    case 'training_view':
      return (await trainingView(a.range, a.window)) as T;
    case 'lab_sessions_page':
      return (await labSessionsPage(before)) as T;
    case 'rivals_view':
      return (await rivalsView(a.sort, a.all, a.search ?? undefined)) as T;
    case 'rival_detail':
      return (await rivalDetail(a.id, a.range)) as T;
    case 'tournaments_view':
      return (await tournamentsView(a.sort)) as T;
    case 'tournament_detail':
      return (await tournamentDetail(a.series, a.bracket)) as T;
    default:
      throw new Error(`unknown view ${name}`);
  }
}
