// The web's requests to its own site, and what each kind of failure means to the page.
import type { ShellView, Startgg } from '../lib/types';

export type Import = {
  state: 'listing' | 'waiting' | 'running' | 'names' | 'paused' | 'done';
  done: number;
  total: number;
  // Riot had more games than it lists.
  cutOff: boolean;
  fromMs: number | null;
  upToMs: number | null;
  minutesLeft: number;
  ahead: number;
  named: number;
  toName: number;
  // Riot isn't answering.
  trouble: boolean;
};

// What a player shows to others. Mirrors Choices in crates/store/src/views/public.rs.
export const SHOWN = ['off', 'five', 'twenty', 'all'] as const;
export type Choices = { mainTeam: boolean; teamStats: boolean; overall: boolean; characters: boolean; sets: (typeof SHOWN)[number] };

// The site refuses these.
export function showNothing(c: Choices): boolean {
  return !c.mainTeam && !c.overall && !c.characters && c.sets === 'off';
}

// A Windows app linked to the account.
export type Pc = { id: string; name: string; seenAtMs: number };

// Who is signed in, and what is around their journal. Mirrors the answers of crates/web/src/site.rs.
// Under Riot sign-in there is no email, and `signin` is someone not signed in.
export type Me =
  | { state: 'signin' }
  | { state: 'invite'; email: string }
  | { state: 'connect'; email?: string; riotId: string }
  | {
      state: 'ready';
      email?: string;
      riotId: string;
      connectedAtMs: number;
      shell: Pick<ShellView, 'player' | 'sinceMs' | 'sets' | 'roster' | 'series' | 'marks'> | null;
      rebuilding: boolean;
      profile: { shared: boolean; choices: Choices };
      pcs: Pc[];
      // Left out: there is nothing to connect here.
      startgg?: Startgg | null;
      import: Import | null;
      // A linked PC sent some.
      training: boolean;
      checkedAtMs: number | null;
      // Moves when the journal changes.
      rev: number;
    };

// `busy`: this address asked too often for a minute.
export type Trouble = 'signed-out' | 'unreachable' | 'busy';

// `refused`: the site answered, and the answer is no.
export class Failed extends Error {
  constructor(
    readonly why: Trouble | 'refused',
    readonly status = 0,
  ) {
    super(why);
  }
}

const PATIENCE_MS = 30_000;

// With a body it is a POST. The header tells the site the request comes from its own page.
export async function request<T>(path: string, body?: unknown): Promise<T> {
  let res: Response;
  try {
    const init: RequestInit = {
      method: body === undefined ? 'GET' : 'POST',
      headers: { 'x-journalko': '1' },
      body: body === undefined ? undefined : JSON.stringify(body),
      redirect: 'manual',
      signal: AbortSignal.timeout(PATIENCE_MS),
    };
    // The mode itself, not `DEMO`: an imported constant leaves the demo's chunk in the other builds.
    if (import.meta.env.MODE === 'demo') res = await (await import('../demo/site')).answer(path, init);
    else if (import.meta.env.DEV && import.meta.env.MODE === 'web') res = await (await import('../dev/web')).answer(path, init);
    else res = await fetch(`/api/${path}`, init);
  } catch {
    throw new Failed('unreachable');
  }
  // An expired login is sent to the login page: the redirect is never followed, only noticed.
  if (res.type === 'opaqueredirect' || (res.status >= 300 && res.status < 400) || res.status === 401 || res.status === 403) throw new Failed('signed-out');
  if (res.status === 429) throw new Failed('busy');
  if (res.status >= 500) throw new Failed('unreachable');
  if (!res.ok) throw new Failed('refused', res.status);
  try {
    return (await res.json()) as T;
  } catch {
    throw new Failed('unreachable');
  }
}
