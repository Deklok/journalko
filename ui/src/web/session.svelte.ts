// Who is signed in on the web, and whether the site can be reached. The journal's screens get their
// data through here too, so that any failed read shows as the same strip.
import { journalChanged } from '../lib/api';
import { language } from '../lib/i18n/lang.svelte';
import { latest } from '../lib/latest';
import { connected } from '../lib/tournaments.svelte';
import { training } from '../lib/training.svelte';
import type { ShellView } from '../lib/types';
import { LOGIN } from './login';
import { Failed, request, type Me, type Trouble } from './server';

export const session = $state({
  me: null as Me | null,
  trouble: null as Trouble | null,
  // Their games were deleted just now, on this page.
  left: false,
  // Why connecting was refused: Riot has no player with the Riot ID, or another login has that player.
  notConnected: null as null | 'unknown' | 'taken',
  // The link sent last leads to no start.gg profile.
  startggFailed: false,
  // When the site was last asked, for what says "5 min ago".
  nowMs: Date.now(),
});

const answers = latest();
// A button is pressed: what it answers is newer than anything asked meanwhile.
let pressing = false;

function take(me: Me) {
  const before = session.me;
  const mark = (m: Me | null) => (m?.state === 'ready' ? `${m.rev} ${m.rebuilding}` : m?.state);
  const moved = session.trouble !== null || mark(before) !== mark(me);
  session.me = me;
  training.there = me.state === 'ready' && me.training;
  connected(me.state === 'ready' ? me.startgg : null);
  session.trouble = null;
  if (before !== null && moved) journalChanged();
}

// What a failed request says about the whole page. Under Riot sign-in, someone with no journal on the page signs in
// on it; the email login is a page of Cloudflare's, so they are sent to it.
function failed(e: unknown) {
  if (!(e instanceof Failed)) throw e;
  if (e.why === 'signed-out' && LOGIN === 'riot' && session.me?.state !== 'ready') {
    session.me = { state: 'signin' };
    session.trouble = null;
  } else if (e.why !== 'refused') session.trouble = e.why;
}

// Riot sign-in only: the cookie goes, and the page shows the Sign-in card.
export async function signOut(): Promise<void> {
  const out = await fetch('/auth/out', { method: 'POST', headers: { 'x-journalko': '1' } }).then((res) => res.ok, () => false);
  if (!out) {
    session.trouble = 'unreachable';
    return;
  }
  session.me = { state: 'signin' };
  session.trouble = null;
}

export async function refresh(): Promise<void> {
  if (pressing) return;
  const wanted = answers.start();
  session.nowMs = Date.now();
  try {
    const me = await request<Me>('me');
    if (wanted()) take(me);
  } catch (e) {
    if (wanted()) failed(e);
  }
}

// Presses one of the page's buttons. Whether the site did it.
export async function press(button: 'connect' | 'share' | 'choices' | 'import' | 'pause' | 'continue' | 'disconnect' | 'pc-unlink' | 'startgg' | 'merge', says: object = {}): Promise<boolean> {
  const wanted = answers.start();
  session.notConnected = null;
  session.startggFailed = false;
  pressing = true;
  try {
    const me = await request<Me>(button, says).finally(() => (pressing = false));
    session.left = button === 'disconnect';
    if (wanted()) take(me);
    return true;
  } catch (e) {
    failed(e);
    if (e instanceof Failed && e.why === 'refused') {
      if (button === 'startgg') session.startggFailed = true;
      if (button === 'connect') session.notConnected = e.status === 409 ? 'taken' : 'unknown';
      else await refresh();
    }
    return false;
  }
}

// A read or a change the screens ask for.
export async function ask<T>(path: string, body: unknown): Promise<T> {
  try {
    return await request<T>(path, body);
  } catch (e) {
    failed(e);
    if (e instanceof Failed && e.why === 'refused') refresh();
    throw e;
  }
}

export function view<T>(name: string, args: Record<string, unknown>): Promise<T> {
  // A journal here is one player's, so a view is never told which account it is for.
  const own = 'account' in args ? { ...args, account: null } : args;
  return ask(`view/${name}`, { args: own, lang: language.current });
}

export async function setMainTeam(team: string): Promise<void> {
  await ask('main-team', { team });
}

// The app's top bar facts, as far as the web has them.
export async function shellView(): Promise<ShellView> {
  const shell = session.me?.state === 'ready' ? session.me.shell : null;
  if (shell === null) throw new Error('no journal yet');
  return {
    ...shell,
    account: '',
    accounts: [],
    status: '',
    statusKind: 'watching',
    firstStartNotice: false,
    pastGames: 0,
    canFeedback: false,
    trouble: null,
    update: null,
    startggToConnect: false,
  };
}
