import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import appSource from '../App.svelte?raw';
import * as api from '../lib/api';
import { language } from '../lib/i18n/lang.svelte';
import { tournaments } from '../lib/tournaments.svelte';
import type { Me } from './server';
import { ask, press, refresh, session, shellView, view } from './session.svelte';

const ready = (change: object = {}): Me => ({
  state: 'ready', email: 'a@b.c', riotId: 'A#B', connectedAtMs: 1, shell: { player: 'A', sinceMs: null, sets: 3, roster: [] },
  rebuilding: false, import: null, checkedAtMs: null, pcs: [], training: false, rev: 1,
  profile: { shared: false, choices: { mainTeam: true, teamStats: true, overall: true, characters: true, sets: 'twenty' } }, ...change,
});

const site = vi.fn<(path: string, init: RequestInit) => Promise<Response>>();
const says = (body: unknown) => site.mockResolvedValueOnce(Response.json(body));
const status = (code: number) => site.mockResolvedValueOnce(new Response('{}', { status: code }));
const redirected = () => site.mockResolvedValueOnce({ type: 'opaqueredirect', status: 0, ok: false } as Response);

let changed = 0;
let off = () => {};

beforeEach(() => {
  vi.stubGlobal('fetch', site);
  vi.stubGlobal('window', {});
  site.mockReset();
  Object.assign(session, { me: ready(), trouble: null, left: false, notConnected: null });
  changed = 0;
  off = api.onJournalChanged(() => changed++);
});

afterEach(() => {
  off();
  vi.unstubAllGlobals();
});

describe('WEB-session: what a failed request means', () => {
  const CASES: [what: string, go: () => unknown, trouble: string][] = [
    ['a redirect to the login', redirected, 'signed-out'],
    ['a login the site refuses', () => status(403), 'signed-out'],
    ['a login asked for again', () => status(401), 'signed-out'],
    ['an error of the site', () => status(500), 'unreachable'],
    ['a site that is down', () => status(503), 'unreachable'],
    ['a limit reached', () => status(429), 'busy'],
    ['no network', () => site.mockRejectedValueOnce(new TypeError('failed to fetch')), 'unreachable'],
    ['a page that is not an answer', () => site.mockResolvedValueOnce(new Response('<html>')), 'unreachable'],
  ];

  for (const [what, go, trouble] of CASES) {
    it(`WEB-session: ${what} is "${trouble}", from any request`, async () => {
      go();
      await refresh();
      expect(session.trouble).toBe(trouble);

      session.trouble = null;
      go();
      await expect(view('home_view', {})).rejects.toThrow();
      expect(session.trouble).toBe(trouble);

      session.trouble = null;
      go();
      expect(await press('import')).toBe(false);
      expect(session.trouble).toBe(trouble);
      expect(session.me).toEqual(ready());
    });
  }

  it('WEB-session: an answer clears it, and the screens read again', async () => {
    session.trouble = 'unreachable';
    says(ready());
    await refresh();
    expect([session.trouble, changed]).toEqual([null, 1]);
  });

  it('WEB-session: the login page is never followed', async () => {
    says(ready());
    await refresh();
    expect(site.mock.calls[0]).toEqual(['/api/me', expect.objectContaining({ method: 'GET', redirect: 'manual' })]);
  });

  it('WEB-session, WEB-taken: a Riot ID nobody has, or someone else connected, is not an outage', async () => {
    session.me = { state: 'connect', email: 'a@b.c', riotId: 'A#B' };
    for (const [code, why] of [[404, 'unknown'], [409, 'taken']] as const) {
      status(code);
      await press('connect');
      expect([code, session.notConnected, session.trouble]).toEqual([code, why, null]);
    }
    says(ready());
    await press('connect');
    expect(session.notConnected).toBe(null);
  });

  it('SGG-link: a link that is no profile is not an outage either', async () => {
    status(400);
    says(ready());
    expect(await press('startgg', { link: 'x' })).toBe(false);
    expect([session.startggFailed, session.trouble]).toEqual([true, null]);
    says(ready({ startgg: { profile: 'start.gg/user/a', sets: 0, tourneys: 0, looking: true, trouble: false } }));
    expect(await press('startgg', { link: 'a' })).toBe(true);
    expect(session.startggFailed).toBe(false);
  });

  it('TOUR-tab TOUR-empty: the tab follows every answer, also one with nothing new in the journal', async () => {
    const startgg = { profile: 'start.gg/user/a', sets: 0, tourneys: 0, looking: true, trouble: false };
    const after = async (change: object) => {
      says(ready(change));
      await refresh();
      return { ...tournaments };
    };
    expect(await after({ startgg })).toEqual({ there: true, looking: true, trouble: false });
    expect(await after({ startgg: { ...startgg, looking: false, trouble: true } }), 'TOUR-empty: the same rev').toEqual({ there: true, looking: false, trouble: true });
    expect(await after({ startgg: null })).toEqual({ there: false, looking: false, trouble: false });
    expect(changed).toBe(0);
  });

  it('PUB-search: nobody there is an answer, not a failure', async () => {
    says(null);
    expect(await ask('public', { riotId: 'nopecat#DEMO' })).toBe(null);
    expect([session.trouble, site.mock.calls.length]).toEqual([null, 1]);
  });

  it('PUB-ask: connecting says what they chose, and nothing else shares', async () => {
    const sent = () => JSON.parse(String(site.mock.calls.at(-1)![1].body));
    for (const share of [true, false]) {
      says(ready());
      await press('connect', { share });
      expect(sent()).toEqual({ share });
    }
    says(ready());
    await press('import');
    expect(sent()).toEqual({});
  });

  it('WEB-session: a journal deleted from somewhere else', async () => {
    status(409);
    says({ state: 'connect', email: 'a@b.c', riotId: 'A#B' });
    await expect(view('home_view', {})).rejects.toThrow();
    await vi.waitFor(() => expect(session.me?.state).toBe('connect'));
    expect(session.trouble).toBe(null);
  });
});

describe('WEB-session: the journal', () => {
  it('WEB-session: the screens read again when the journal moved, or is whole again', async () => {
    says(ready({ checkedAtMs: 5 }));
    await refresh();
    expect(changed).toBe(0);
    says(ready({ rev: 2 }));
    await refresh();
    expect(changed).toBe(1);
    says(ready({ rev: 2, rebuilding: true, shell: null }));
    await refresh();
    says(ready({ rev: 2 }));
    await refresh();
    expect(changed).toBe(3);
  });

  it('WEB-session: an older answer never replaces a newer one', async () => {
    let late!: (r: Response) => void;
    site.mockReturnValueOnce(new Promise((done) => (late = done)));
    const first = refresh();
    says(ready({ rev: 9 }));
    await press('import');
    late(Response.json(ready({ rev: 1 })));
    await first;
    expect(session.me).toMatchObject({ rev: 9 });
  });

  it('WEB-session: nothing asked while a button waits throws its answer away', async () => {
    session.me = { state: 'connect', email: 'a@b.c', riotId: 'A#B' };
    let late!: (r: Response) => void;
    site.mockReturnValueOnce(new Promise((done) => (late = done)));
    const pressed = press('connect');
    await refresh().catch(() => {});
    expect(site).toHaveBeenCalledTimes(1);
    late(Response.json(ready()));
    await pressed;
    expect(session.me?.state).toBe('ready');
    says(ready({ rev: 3 }));
    await refresh();
    expect(session.me).toMatchObject({ rev: 3 });
  });

  it('WEB-session: disconnected here, then connected again', async () => {
    says({ state: 'connect', email: 'a@b.c', riotId: 'A#B' });
    await press('disconnect');
    expect([session.left, session.me?.state]).toEqual([true, 'connect']);
    says(ready());
    await press('connect');
    expect([session.left, session.me?.state]).toEqual([false, 'ready']);
  });

  it('ONE-seam: a view is asked for by name, in the language on screen, and never by account', async () => {
    language.current = 'es';
    says({ rows: [] });
    expect(await view('history_page', { account: 'someone', before: 5 })).toEqual({ rows: [] });
    language.current = 'en';
    const [path, init] = site.mock.calls[0];
    expect(path).toBe('/api/view/history_page');
    expect(init).toMatchObject({ method: 'POST', headers: { 'x-journalko': '1' } });
    expect(JSON.parse(String(init.body))).toEqual({ args: { account: null, before: 5 }, lang: 'es' });
  });

  it('ONE-seam: the top bar has the app’s facts, and none of its notices', async () => {
    expect(await shellView()).toMatchObject({ player: 'A', sets: 3, accounts: [], firstStartNotice: false, pastGames: 0, canFeedback: false, trouble: null, update: null });
    session.me = ready({ shell: null });
    await expect(shellView()).rejects.toThrow();
  });
});

describe('LAB-tab: Training is there only with training', () => {
  beforeEach(() => {
    vi.resetModules();
    vi.stubEnv('MODE', 'web');
    vi.stubEnv('DEV', false);
    vi.stubGlobal('window', { localStorage: { getItem: () => 'en' }, navigator: { language: 'en' }, location: { hash: '' } });
  });
  afterEach(() => {
    vi.unstubAllEnvs();
    vi.resetModules();
  });

  it('LAB-tab: it shows up with the next answer, and goes when the last training does', async () => {
    const { initial, step, tabs, undone } = await import('../lib/screen');
    const { refresh: ask } = await import('./session.svelte');
    const five = ['home', 'history', 'characters', 'rivals', 'profile'];
    const on = (training: boolean) => (says(ready({ training })), ask());
    expect(tabs(), 'before any answer').toEqual(five);
    await on(false);
    expect(tabs()).toEqual(five);
    expect(step(initial, { t: 'tab', tab: 'training' })).toEqual(initial);
    await on(true);
    expect(tabs()).toEqual(['home', 'history', 'characters', 'training', 'rivals', 'profile']);
    const trained = step({ ...initial, rival: 'r' }, { t: 'tab', tab: 'training' });
    expect(trained.tab).toBe('training');
    expect(undone(initial, trained)).toEqual(trained);
    await on(false);
    expect(undone(initial, trained), 'Back goes to Home instead').toEqual({ ...initial, rival: 'r' });
    await on(true);
    says({ state: 'connect', email: 'a@b.c', riotId: 'A#B' });
    await ask();
    expect(tabs()).toEqual(five);
  });

  it('LAB-tab, LAB-phone: the bar and the phone’s menu have the same tabs, each with its icon', async () => {
    const { render } = await import('svelte/server');
    const { refresh: ask } = await import('./session.svelte');
    const menu = (await import('./PhoneMenu.svelte')).default;
    const bar = (await import('../components/TopBar.svelte')).default;
    const none = () => {};
    const names = (body: string) => [...body.replace(/<!--.*?-->/g, '').matchAll(/<button[^>]*>(?:<svg.*?<path d="M[^"]+".*?<\/svg>|<span[^>]*>)([A-Z][a-z]+)/g)].map((m) => m[1]);
    for (const [training, want] of [[false, ['Home', 'History', 'Characters', 'Rivals', 'Profile']], [true, ['Home', 'History', 'Characters', 'Training', 'Rivals', 'Profile']]] as const) {
      says(ready({ training }));
      await ask();
      expect(names(render(menu, { props: { tab: 'home', ontab: none } }).body)).toEqual(want);
      const top = render(bar, { props: { shell: null, tab: 'home', ontab: none, onaccount: none, onfeedback: none, onabout: none } }).body;
      expect(names(/<nav[^]*<\/nav>/.exec(top)![0])).toEqual(want);
    }
  });

  it('LAB-tab: the page leaves Training for Home when it goes', () => {
    expect(appSource).toMatch(/\$effect\(\(\) => \{\s*if \(!tabs\(\)\.includes\(screen\.tab\)\) send\(\{ t: 'tab', tab: 'home' \}, true\);/);
  });
});

describe('ONE-seam: the web build of the shared code', () => {
  beforeEach(() => {
    vi.resetModules();
    vi.stubEnv('MODE', 'web');
    vi.stubEnv('DEV', false);
    vi.stubGlobal('window', { localStorage: { getItem: () => 'es' }, navigator: { language: 'en' }, location: { hash: '' } });
  });
  afterEach(() => {
    vi.unstubAllEnvs();
    vi.resetModules();
  });

  it('TRN-filter: a mode goes with every view that has one', async () => {
    const api = await import('../lib/api');
    const sent = () => JSON.parse(String(site.mock.calls.at(-1)![1].body)).args;
    const calls = [() => api.charactersView('games', 'tournament'), () => api.characterDetail('lux', 'all', 'tournament'), () => api.rivalsView('games', false, '', 'tournament'), () => api.rivalDetail('b', 'all', 'tournament')];
    for (const call of calls) {
      says({});
      await call();
      expect(sent().mode).toBe('tournament');
    }
    says({});
    await api.charactersView('games');
    expect('mode' in sent()).toBe(false);
  });

  it('ONE-seam: the screens’ calls reach the site', async () => {
    const web = await import('../lib/api');
    const { session: fresh } = await import('./session.svelte');
    fresh.me = ready();
    expect(await web.shellView()).toMatchObject({ player: 'A' });
    site.mockImplementation(async () => Response.json(null));
    await web.teamList();
    await web.setMainTeam('lux+vi');
    expect(site.mock.calls.map(([path, init]) => [path, JSON.parse(String(init.body))])).toEqual([
      ['/api/view/team_list', { args: { account: null }, lang: 'es' }],
      ['/api/main-team', { team: 'lux+vi' }],
    ]);
  });
});
