// The demo's site, inside the page: answers what the real one would, from a file of made-up games (made by
// `crates/store/examples/export_demo.rs`). Nothing is sent anywhere, and nothing is kept past a reload.
import { language, t } from '../lib/i18n/lang.svelte';
import { mapBoards } from '../lib/matchUps';
import type { Board, BracketCard, CharacterDetail, CharactersView, HistoryPage, HomeView, LabSessionsPage, RivalDetail, RivalsView, SetDetail, SetTourney, ShellView, TeamRow, TournamentDetail, TournamentsView, TourneySort, TrainingView } from '../lib/types';
import type { PublicProfile, PublicSet } from '../web/public';
import { showNothing, type Choices, type Import, type Me } from '../web/server';
import { revive, setClock } from './clock';
import { filtered, pageOf, rivalsFound } from './rows';
import { cardsLeft, detailOf, listOf } from './tourneys';

type Shell = Pick<ShellView, 'player' | 'sinceMs' | 'sets' | 'roster' | 'series'>;
// A training view is put together from what the star and the range change, and the month on screen.
type Month = Pick<TrainingView, 'calendar' | 'month'>;
type Training = Omit<TrainingView, keyof Month>;
type Views = {
  history_page: HistoryPage;
  set_detail: Record<string, SetDetail>;
  // By the main team the star chose, "" before any.
  home_view: Record<string, HomeView>;
  team_list: Record<string, TeamRow[]>;
  // These four by mode, "" for all of them.
  characters_view: Record<string, Record<string, CharactersView>>;
  character_detail: Record<string, Record<string, Record<string, CharacterDetail>>>;
  // `months`: those with something in them, by `2026-11`.
  training_view: { teams: Record<string, Record<string, Training>>; months: Record<string, Month> };
  lab_sessions_page: LabSessionsPage;
  rivals_view: Record<string, Record<string, { all: RivalsView; top: RivalsView }>>;
  rival_detail: Record<string, Record<string, Record<string, RivalDetail>>>;
  tournaments_view: Record<TourneySort, TournamentsView>;
  // `cards`: all of them, once. `pages`: by series, "" for all of them, and bracket, "" for both, without their cards.
  tournament_detail: { cards: BracketCard[]; pages: Record<string, Record<string, TournamentDetail>> };
};
type Team = NonNullable<PublicProfile['mainTeam']>;
// Everything on and every set; the parts are taken out here.
type Shared = { page: PublicProfile; teams: Record<string, Team | null>; sets: Record<string, PublicSet> };
export type Games = {
  nowMs: number;
  shell: Shell;
  views: Views;
  empty: { shell: Shell; views: Record<keyof Views, unknown>; public: Shared };
  public: Record<string, Shared>;
};

export const YOU = 'YourName#DEMO';
const SHARER = 'Kairo#DEMO';
const ALL_ON: Choices = { mainTeam: true, teamStats: true, overall: true, characters: true, sets: 'twenty' };
const PAGE = 100;
const IMPORT_MS = 10_000;
const SHOWN_COUNT: Record<Choices['sets'], number> = { off: 0, five: 5, twenty: 20, all: Infinity };

const files: Partial<Record<string, Promise<Games>>> = {};
let clockSet = false;

// The file of a language. The first one read sets the clock.
export function games(lang: string = language.current): Promise<Games> {
  const read = (files[lang] ??= fetch(`${import.meta.env.BASE_URL}games.${lang}.json`)
    .then((res) => {
      if (!res.ok) throw new Error(`games.${lang}.json: ${res.status}`);
      return res.text();
    })
    .then((text) => {
      const file = JSON.parse(text, revive()) as Games;
      if (!clockSet) setClock(file.nowMs);
      clockSet = true;
      return file;
    }));
  // A file that didn't come is asked for again with the next request.
  read.catch(() => delete files[lang]);
  return read;
}

type Demo = {
  connected: boolean;
  connectedAtMs: number;
  shared: boolean;
  choices: Choices;
  mainTeam: string;
  linked: boolean;
  // How long the import has run, since when it runs again (`null`: paused), and whether the page was told it's done.
  importing: { ranMs: number; sinceMs: number | null; told: boolean } | null;
  // The code of the profile connected. "demo" is nobody's.
  startgg: string | null;
  // The bracket sets that are not theirs, and how often those or the connection changed.
  notTheirs: number[];
  marksRev: number;
};
const fresh = (): Demo => ({ connected: false, connectedAtMs: 0, shared: false, choices: ALL_ON, mainTeam: '', linked: true, importing: null, startgg: 'demo', notTheirs: [], marksRev: 0 });
let demo = fresh();

const ranMs = () => (demo.importing ? demo.importing.ranMs + (demo.importing.sinceMs === null ? 0 : Date.now() - demo.importing.sinceMs) : 0);
const imported = () => ranMs() >= IMPORT_MS;

// Whether the page should ask again soon: the bar moves, or the journal just filled in.
export const importing = () => demo.importing?.sinceMs != null && !demo.importing.told;

function importOf(g: Games): Import | null {
  if (!demo.importing) return null;
  const rows = g.views.history_page.rows;
  const total = rows.reduce((n, row) => n + row.games, 0);
  const share = Math.min(1, ranMs() / IMPORT_MS);
  const [newest, oldest] = [rows[0]?.startedAtMs ?? null, rows.at(-1)?.startedAtMs ?? null];
  const state = share >= 1 ? 'done' : demo.importing.sinceMs === null ? 'paused' : 'running';
  const fromMs = newest === null || oldest === null ? null : Math.round(newest - share * (newest - oldest));
  return { state, done: Math.round(share * total), total, cutOff: false, fromMs, upToMs: newest, minutesLeft: 0, ahead: 0, named: 0, toName: 0, trouble: false };
}

const isTheirs = (tourney: SetTourney) => demo.startgg !== null && !demo.notTheirs.includes(tourney.bracketSet);

// For `JSON.stringify`: a set without the bracket sets that are not theirs, a private one when none is left.
function marked(_key: string, set: any): any {
  if (!Array.isArray(set?.tourneys)) return set;
  const tourneys = set.tourneys.filter(isTheirs);
  if (tourneys.length > 0) return { ...set, tourneys };
  const asPrivate = (board: Board) => ({ ...board, lobbyKind: 'private', meta: board.meta.replace(t().tournament, t().private) });
  return { ...set, tourneys: undefined, ...(set.boards && mapBoards(set, asPrivate)), ...('lobbyKind' in set && { lobbyKind: 'private', lobby: t().private }) };
}

function startgg(g: Games) {
  const rows = imported() ? g.views.history_page.rows.map((row) => row.tourneys?.filter(isTheirs) ?? []) : [];
  const found = rows.flat();
  const series = (g.shell.series ?? []).filter(({ key }) => found.some((tourney) => tourney.seriesKey === key));
  const [sets, tourneys] = [rows.filter((row) => row.length > 0).length, new Set(found.map((tourney) => tourney.name)).size];
  return { series, box: demo.startgg === null ? null : { profile: `start.gg/user/${demo.startgg}`, sets, tourneys, looking: false, trouble: false } };
}

// Whether it could be done: a link has to lead to a profile (crates/web/src/startgg.rs `profile_code`).
function changeStartgg(said: Record<string, any>): boolean {
  if (typeof said.link === 'string') {
    const code = /^(?:(?:https?:\/\/)?(?:www\.)?(?:start\.gg\/)?user\/([a-z0-9]{1,40})(?:[/?#].*)?|([a-z0-9]{1,40}))$/i.exec(said.link.trim());
    if (!code) return false;
    demo.startgg = (code[1] ?? code[2]).toLowerCase();
  } else if (said.leave) {
    [demo.startgg, demo.notTheirs] = [null, []];
  } else {
    demo.notTheirs = demo.notTheirs.filter((id) => id !== said.undo).concat(said.remove ?? []);
  }
  demo.marksRev++;
  return true;
}

function me(g: Games): Me {
  if (!demo.connected) return { state: 'connect', email: '', riotId: YOU };
  if (demo.importing && imported()) demo.importing.told = true;
  const { series, box } = startgg(g);
  return {
    state: 'ready',
    email: '',
    riotId: YOU,
    connectedAtMs: demo.connectedAtMs,
    shell: imported() ? { ...g.shell, series: series.length > 0 ? series : undefined, marks: demo.marksRev } : g.empty.shell,
    rebuilding: false,
    profile: { shared: demo.shared, choices: demo.choices },
    pcs: demo.linked ? [{ id: '1', name: 'DESKTOP-7Q', seenAtMs: Date.now() - 5 * 60_000 }] : [],
    startgg: box,
    import: importOf(g),
    training: imported(),
    checkedAtMs: null,
    // The journal changes when the import is done, and with the bracket sets.
    rev: (imported() ? 2 : 1) + demo.marksRev,
  };
}

// `days`: the month's day boundaries, and its last one's end.
function withMonth(of: Training, months: Record<string, Month>, days: number[], none: string): TrainingView {
  const first = new Date(days[0]);
  const month = months[`${first.getFullYear()}-${String(first.getMonth() + 1).padStart(2, '0')}`];
  return { ...of, ...(month ?? { calendar: days.slice(1).map(() => ({ active: null, level: 0 })), month: none }) };
}

function view(g: Games, name: string, a: Record<string, any>): unknown {
  if (name === 'training_view') {
    const empty = g.empty.views.training_view as TrainingView;
    const { teams, months } = g.views.training_view;
    return imported() ? withMonth(teams[demo.mainTeam][a.range], months, a.window.month, empty.month) : withMonth(empty, {}, a.window.month, empty.month);
  }
  if (!imported()) return name in g.empty.views ? g.empty.views[name as keyof Views] : undefined;
  const v = g.views;
  const mode = a.mode ?? '';
  const cards = () => cardsLeft(v.tournament_detail.cards, v.history_page.rows.map((row) => marked('', row)));
  switch (name) {
    case 'history_page': {
      const { rows, total } = filtered(v.history_page.rows.map((row) => marked('', row)), a.filter ?? {}, (row) => v.set_detail[row.seriesId] ?? null);
      return { ...v.history_page, ...pageOf(rows, a.before ?? null, PAGE), total: a.before == null ? total : null };
    }
    case 'set_detail':
      return v.set_detail[a.seriesId] ?? null;
    case 'home_view':
      return v.home_view[demo.mainTeam];
    case 'team_list':
      return v.team_list[demo.mainTeam];
    case 'characters_view':
      return v.characters_view[mode][a.sort];
    case 'character_detail':
      return v.character_detail[mode][a.slug]?.[a.range] ?? null;
    case 'lab_sessions_page':
      // One page holds them all.
      return v.lab_sessions_page;
    case 'rivals_view':
      if (a.search?.trim()) return { rivals: rivalsFound(v.rivals_view[mode][a.sort].all.rivals, a.search), under: 0 };
      return v.rivals_view[mode][a.sort][a.all ? 'all' : 'top'];
    case 'rival_detail':
      return v.rival_detail[mode][a.id]?.[a.range] ?? null;
    case 'tournaments_view':
      return listOf(cards(), a.sort);
    case 'tournament_detail': {
      const page = v.tournament_detail.pages[a.series ?? ''];
      return detailOf(cards(), a.series, a.bracket, (page?.[a.bracket ?? ''] ?? page?.[''])?.faces ?? []);
    }
  }
  return undefined;
}

// A sharing player's file and what they chose; `null` for anyone who doesn't share.
function sharing(g: Games, riotId: string): { shared: Shared; choices: Choices; main: string } | null {
  const id = riotId.toLowerCase();
  if (id === YOU.toLowerCase() && demo.connected && demo.shared) {
    return { shared: imported() ? g.public[YOU] : g.empty.public, choices: demo.choices, main: demo.mainTeam };
  }
  return id === SHARER.toLowerCase() ? { shared: g.public[SHARER], choices: ALL_ON, main: '' } : null;
}

// Capitals and Spanish accents don't count.
const folded = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

function find(g: Games, text: string) {
  const typed = folded(text.trim());
  const players = [YOU, SHARER]
    .filter((riotId) => folded(riotId).startsWith(typed))
    .flatMap((riotId) => {
      const found = sharing(g, riotId);
      if (!found) return [];
      return [{ riotId, faces: found.choices.mainTeam ? (found.shared.teams[found.main]?.faces ?? []) : [] }];
    });
  return { players };
}

function profile({ shared, choices: c, main }: NonNullable<ReturnType<typeof sharing>>, before: number | null): PublicProfile {
  const { page, teams } = shared;
  const team = teams[main];
  const rows = page.sets?.rows ?? [];
  return {
    riotId: page.riotId,
    mainTeam: c.mainTeam && team ? { ...team, totals: c.teamStats ? team.totals : undefined } : undefined,
    overall: c.overall ? page.overall : undefined,
    characters: c.characters ? page.characters : undefined,
    sets: c.sets === 'off' ? undefined : c.sets === 'all' ? pageOf(rows, before, PAGE) : { rows: rows.slice(0, SHOWN_COUNT[c.sets]), nextBefore: null },
  };
}

function publicSet({ shared, choices }: NonNullable<ReturnType<typeof sharing>>, id: string): PublicSet | null {
  const newer = (shared.page.sets?.rows ?? []).findIndex((row) => row.id === id);
  return newer >= 0 && newer < SHOWN_COUNT[choices.sets] ? shared.sets[id] : null;
}

// Not `Response.json`: older Safari has no such thing.
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body ?? null, marked), { status, headers: { 'content-type': 'application/json' } });

// What `fetch('/api/' + path, init)` would answer on the real site.
export async function answer(path: string, init: RequestInit): Promise<Response> {
  const said = JSON.parse(String(init.body ?? '{}'));
  const g = await games(said.lang);
  if (path === 'connect' && !demo.connected) demo = { ...fresh(), connected: true, connectedAtMs: Date.now(), shared: said.share === true };
  else if (path === 'connect') demo.shared = said.share === true;
  if (path === 'disconnect') demo = fresh();
  if (path === 'me' || path === 'connect' || path === 'disconnect') return json(me(g));
  if (!demo.connected) return json({ error: 'not connected' }, 409);
  const found = sharing(g, String(said.riotId ?? ''));
  switch (path) {
    case 'share':
      demo.shared = said.on === true;
      return json(me(g));
    case 'choices':
      if (!said.choices || showNothing(said.choices)) return json({ error: 'which choices' }, 400);
      demo.choices = said.choices;
      return json(me(g));
    case 'pc-unlink':
      demo.linked = false;
      return json(me(g));
    case 'startgg':
      return changeStartgg(said) ? json(me(g)) : json({ error: 'not a profile' }, 400);
    case 'import':
      demo.importing ??= { ranMs: 0, sinceMs: Date.now(), told: false };
      return json(me(g));
    case 'pause':
      if (demo.importing && !imported()) demo.importing = { ranMs: ranMs(), sinceMs: null, told: false };
      return json(me(g));
    case 'continue':
      if (demo.importing?.sinceMs === null) demo.importing.sinceMs = Date.now();
      return json(me(g));
    case 'main-team':
      demo.mainTeam = said.team;
      return json(null);
    case 'find':
      return json(find(g, String(said.text ?? '')));
    case 'public':
      return json(found && profile(found, said.before ?? null));
    case 'public-set':
      return json(found && publicSet(found, String(said.set ?? '')));
  }
  const shown = path.startsWith('view/') ? view(g, path.slice('view/'.length), said.args ?? {}) : undefined;
  return shown === undefined ? json({ error: 'not found' }, 404) : json(shown);
}

// For the tests: a new page.
export function reload(): void {
  demo = fresh();
}
