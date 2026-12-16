import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Component } from 'svelte';
import type { Me } from './server';
import webSource from './Web.svelte?raw';
import AccessProfile from './Profile.svelte';
import { render } from 'svelte/server';

// Riot sign-in is a build of its own: its modules are loaded again, in it.
async function riot() {
  vi.stubEnv('VITE_LOGIN', 'riot');
  vi.resetModules();
  const [outside, strip, lang, server, session, login, en, es, profile] = await Promise.all([
    import('./Outside.svelte'), import('./Strip.svelte'), import('../lib/i18n/lang.svelte'), import('svelte/server'),
    import('./session.svelte'), import('./login'), import('../lib/i18n/en'), import('../lib/i18n/es'), import('./Profile.svelte'),
  ]);
  vi.unstubAllEnvs();
  const words = (component: Component<any>, props: Record<string, unknown>) =>
    server.render(component, { props }).body.replace(/<!--.*?-->/g, '').replace(/<\/(h2|h3|h4|p|button|a|div)>/g, '\n')
      .replace(/<[^>]+>/g, '').replace(/\s*\n\s*/g, '\n').trim();
  const both = (component: Component<any>, props: Record<string, unknown>) => {
    lang.language.current = 'en';
    const inEn = words(component, props);
    lang.language.current = 'es';
    return { en: inEn, es: words(component, props) };
  };
  return { both, Outside: outside.default, Strip: strip.default, Profile: profile.default, session, login, en: en.en, es: es.es };
}

const none = () => {};
const ready: Extract<Me, { state: 'ready' }> = {
  state: 'ready', riotId: 'Ana#LAN', connectedAtMs: 1, shell: null, rebuilding: false, import: null, checkedAtMs: null, pcs: [],
  training: false, rev: 1, profile: { shared: false, choices: { mainTeam: true, teamStats: true, overall: true, characters: true, sets: 'twenty' } },
};

afterEach(() => vi.unstubAllGlobals());

describe('RSO-card: Riot sign-in on the page', () => {
  it('RSO-card: no session, and the page shows the Sign-in card in both languages, with Find a player', async () => {
    const { both, Outside, session, login } = await riot();
    expect(login.LOGIN).toBe('riot');
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 403 })));
    session.session.me = null;
    await session.refresh();
    expect([session.session.me, session.session.trouble]).toEqual([{ state: 'signin' }, null]);
    expect(both(Outside, { me: { state: 'signin' }, left: false, unknownPlayer: false, busy: false, onconnect: none })).toEqual({
      en: 'Sign in to JournalKO\nJournalKO doesn’t save any games until you connect.\nSign in with Riot\nFind a player',
      es: 'Entra a JournalKO\nJournalKO no guarda partidas hasta que te conectes.\nEntrar con Riot\nBuscar jugador',
    });
  });

  it('RSO-card: a page with a journal on it gets the strip, whose Sign in goes to Riot and back', async () => {
    const { session, login } = await riot();
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 403 })));
    session.session.me = ready;
    await session.refresh();
    expect([session.session.me?.state, session.session.trouble]).toEqual(['ready', 'signed-out']);
    expect(login.signInAt({ pathname: '/u/Ana-LAN', search: '?x=1', hash: '#s' })).toBe('/auth/riot/start?back=%2Fu%2FAna-LAN%3Fx%3D1%23s');
    expect(webSource).toContain("if (LOGIN === 'riot') location.assign(signInAt(location));");
  });

  it('RSO-out: Sign out on the Connect card leaves the Sign-in card, with no reload', async () => {
    const { both, Outside, session } = await riot();
    const connect: Me = { state: 'connect', riotId: 'Ana#LAN' };
    const card = both(Outside, { me: connect, left: false, unknownPlayer: false, busy: false, onconnect: none });
    expect(card.en.split('\n').slice(0, 2)).toEqual(['Connect your games', 'You’re signed in as Ana#LAN. Sign out']);
    expect(card.es.split('\n').slice(0, 2)).toEqual(['Conecta tus partidas', 'Entraste como Ana#LAN. Salir']);
    const site = vi.fn(async () => new Response(''));
    vi.stubGlobal('fetch', site);
    session.session.me = connect;
    await session.signOut();
    expect(site).toHaveBeenCalledWith('/auth/out', { method: 'POST', headers: { 'x-journalko': '1' } });
    expect(session.session.me).toEqual({ state: 'signin' });
  });

  it('LOOK-limit: too many look-ups say to wait a minute', async () => {
    const { both, Strip, session } = await riot();
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 429 })));
    await expect(session.ask('find', { text: 'ana' })).rejects.toThrow('busy');
    expect(session.session.trouble).toBe('busy');
    expect(both(Strip, { trouble: 'busy', onsignin: none, onretry: none })).toEqual({
      en: 'Too many requests. Try again in a minute. Try again',
      es: 'Demasiadas consultas. Intenta de nuevo en un minuto. Reintentar',
    });
  });

  it('TEXT-pick: the demo line of a riot build', async () => {
    const { en, es } = await riot();
    expect([en.web.demoSignIn, es.web.demoSignIn]).toEqual([
      'To keep your own journal here, sign in with your Riot account.',
      'Para llevar tu propio diario aquí, entra con tu cuenta de Riot.',
    ]);
  });
});

describe('RSO-out-profile: Sign out on Profile', () => {
  const props = (me: Extract<Me, { state: 'ready' }>) => ({
    me, nowMs: 2, busy: false, onpress: none, onchoose: none, onshare: none, onopen: none, onabout: none, linkFailed: false,
    onunlink: none, startggFailed: false, onstartgg: none, onsignout: none,
  });

  it('RSO-out-profile: under Riot sign-in a connected player can sign out, and it leads to the Sign-in card', async () => {
    const { both, Profile } = await riot();
    const words = both(Profile, props(ready));
    expect(words.en).toContain('Disconnect\nSign out');
    expect(words.es).toContain('Desconectar\nSalir');
    expect(webSource).toContain('onsignout={signOut}\n    />');
  });

  it('RSO-out-profile: under the email login Profile has no Sign out', () => {
    expect(render(AccessProfile, { props: props(ready) }).body).not.toContain('Sign out');
  });
});

