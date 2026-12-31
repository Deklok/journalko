// Browser preview of the web build (`vite --mode web`): answers like the site, with the preview's
// own journal. `&pcs=1` has a Windows app linked, `&lab=0` no training. The hash picks who is looking and what their import is doing: `#web=invite`,
// `connect`, `new`, `private`, `updating`, `signed-out`, `unreachable`, or an import state such as `running`.
import { mapBoards } from '../lib/matchUps';
import type { Board, CharactersView, HistoryPage, HomeView } from '../lib/types';
import type { PublicProfile, PublicSet } from '../web/public';
import type { Choices, Import, Me } from '../web/server';
import * as mock from './mock';

const DAY = 86_400_000;
const landed = new URLSearchParams(window.location.hash.slice(1)).get('web');
let picked: string | null = null;
let pcs = window.location.hash.includes('pcs=1') ? [{ id: '1', name: 'DESKTOP-7Q', seenAtMs: Date.now() - 5 * 60_000 }] : [];
const profile = {
  shared: landed !== 'private',
  choices: { mainTeam: true, teamStats: true, overall: true, characters: true, sets: 'twenty' } as Choices,
};

function importOf(state: string): Import | null {
  const now = Date.now();
  const it: Import = {
    state: 'running', done: 312, total: 1000, cutOff: true, fromMs: now - 83 * DAY, upToMs: now - 69 * DAY,
    minutesLeft: 23, ahead: 0, named: 120, toName: 330, trouble: false,
  };
  if (state === 'waiting') return { ...it, state, done: 0, ahead: 2 };
  if (state === 'listing' || state === 'running' || state === 'paused') return { ...it, state };
  if (state === 'names') return { ...it, state, done: 1000 };
  if (state === 'down') return { ...it, trouble: true };
  if (state === 'done') return { ...it, state, done: 1000 };
  if (state === 'done-all') return { ...it, state: 'done', done: 640, total: 640, cutOff: false };
  return null;
}

async function me(): Promise<Me> {
  const state = picked ?? landed ?? 'new';
  if (state === 'invite') return { state, email: 'you@example.com' };
  if (state === 'connect') return { state, email: 'you@example.com', riotId: 'YourName#MX1' };
  const { player, sinceMs, sets, roster } = await mock.shellView(null);
  return {
    state: 'ready',
    email: 'you@example.com',
    riotId: 'YourName#MX1',
    connectedAtMs: Date.now() - 5 * DAY,
    shell: state === 'updating' ? null : { player, sinceMs, sets, roster },
    rebuilding: state === 'updating',
    profile,
    pcs,
    ...(window.location.hash.includes('startgg=') && { startgg: mock.startggInfo().startgg }),
    import: importOf(state),
    training: !window.location.hash.includes('lab=0'),
    checkedAtMs: Date.now() - 5 * 60_000,
    rev: 1,
  };
}

// Everyone who shares here has the preview's own journal. Nobody in it is named but Vexa.
const SHARING = ['Kairo#DEMO', 'Vexa#DEMO', 'YourName#MX1'];
const sharing = () => SHARING.filter((riotId) => profile.shared || !riotId.startsWith('YourName'));

async function homeView(): Promise<HomeView> {
  return mock.view('home_view', { account: null, window: { today: [0, 0], week: [] } });
}

const games = (badge: string | null) => Number((badge ?? '1').replace(',', ''));

async function publicPage(riotId: string): Promise<PublicProfile> {
  const { mainTeam, teamStats, overall, characters, sets } = profile.choices;
  const main = (await homeView()).main!.row;
  const { roster } = await mock.view<CharactersView>('characters_view', { account: null, sort: 'games' });
  const { rows } = await mock.view<HistoryPage>('history_page', { account: null, before: null, filter: null });
  return {
    riotId,
    mainTeam: mainTeam ? { faces: main.faces, fuse: main.fuse, totals: teamStats ? main : undefined } : undefined,
    overall: overall ? main : undefined,
    characters: characters ? roster.filter((c) => c.played).map(({ face, badge }, _, [first]) => ({ face, games: badge ?? '', share: Math.round((100 * games(badge)) / games(first.badge)) })) : undefined,
    sets: sets === 'off' ? undefined : {
      rows: rows.filter((row) => !row.live).slice(0, sets === 'five' ? 5 : 20).map(({ seriesId, duoPartner: _, ...row }, i) => ({ ...row, id: seriesId, theirNames: i === 1 ? ['Vexa'] : [] })),
      nextBefore: null,
    },
  };
}

async function publicSet(riotId: string, id: string): Promise<PublicSet | null> {
  const set = await mock.setDetail(id);
  const shared = (board: Board) => ({
    ...board,
    me: board.me.map(({ fuse, faces }, i) => ({ ...(i === 0 && { name: riotId.split('#')[0] }), fuse, faces })),
    them: board.them.map(({ fuse, faces }) => ({ fuse, faces })),
    left: board.left.map(({ player: _, ...card }) => card),
    right: board.right.map(({ player: _, ...card }) => card),
  });
  return set && { riotId, id, tiles: set.tiles, notes: set.notes, ...mapBoards(set, shared) };
}

async function shown(path: string, { text, riotId, set }: Record<string, string>): Promise<unknown> {
  if (path === 'find') {
    const faces = (await homeView()).main!.row.faces;
    return { players: sharing().filter((name) => name.toLowerCase().startsWith(text.trim().toLowerCase())).map((name) => ({ riotId: name, faces })) };
  }
  if (!sharing().includes(riotId)) return null;
  return path === 'public' ? publicPage(riotId) : publicSet(riotId, set);
}

export async function answer(path: string, init: RequestInit): Promise<Response> {
  // A page that loaded and then lost the site.
  const lost = performance.now() > 3000;
  if (lost && landed === 'signed-out') return new Response(null, { status: 403 });
  if (lost && landed === 'unreachable') throw new TypeError('no network');
  if (path.startsWith('view/')) {
    const args = JSON.parse(String(init.body)).args;
    return Response.json(await mock.view(path.slice('view/'.length), args));
  }
  const said = JSON.parse(String(init.body ?? '{}'));
  if (path === 'find' || path.startsWith('public')) return Response.json(await shown(path, said));
  if (path === 'connect') profile.shared = said.share;
  if (path === 'share') profile.shared = said.on;
  if (path === 'choices') profile.choices = said.choices;
  if (path === 'pc-code') return Response.json({ code: 'K7QM2XPD' });
  if (path === 'pc-unlink') pcs = [];
  if (path === 'disconnect') picked = 'connect';
  if (path === 'connect') picked = 'new';
  if (path === 'import' || path === 'continue') picked = 'running';
  if (path === 'pause') picked = 'paused';
  return Response.json(await me());
}
