import { afterEach, describe, expect, it, vi } from 'vitest';
import { render } from 'svelte/server';
import { createRawSnippet, type Component } from 'svelte';
import { language, t } from '../lib/i18n/lang.svelte';
import HistoryFilters from '../components/HistoryFilters.svelte';
import HistoryRow from '../components/HistoryRow.svelte';
import SetTourneys from '../components/SetTourneys.svelte';
import SetView from '../components/SetView.svelte';
import TeamCard from '../components/TeamCard.svelte';
import artSource from '../components/TeamArt.svelte?raw';
import VersusHeader from '../components/VersusHeader.svelte';
import { matchUpAt, scopeIn } from '../lib/matchUps';
import { phone } from '../lib/phone.svelte';
import samples from '../dev/samples.json';
import type { SetDetail } from '../lib/types';
import setSource from '../screens/SetDetail.svelte?raw';
import { checkedLabel, pollEveryMs, seenLabel } from './around';
import Find from './Find.svelte';
import ImportBox from './ImportBox.svelte';
import LinkAsk from './LinkAsk.svelte';
import LinkBox from './LinkBox.svelte';
import LinkPc from '../components/LinkPc.svelte';
import Outside from './Outside.svelte';
import outsideSource from './Outside.svelte?raw';
import Profile from './Profile.svelte';
import profileSource from './Profile.svelte?raw';
import { follow, wholeSet, type PublicProfile, type PublicSet } from './public';
import PublicPage from './PublicPage.svelte';
import publicSetSource from './PublicSet.svelte?raw';
import type { Choices, Import, Me } from './server';
import RivalList from '../components/RivalList.svelte';
import RivalPanel from '../components/RivalPanel.svelte';
import Sharing from './Sharing.svelte';
import Notice from '../components/Notice.svelte';
import ModeMenu from '../components/ModeMenu.svelte';
import StartggBox from '../components/StartggBox.svelte';
import TourneyIcon from '../components/TourneyIcon.svelte';
import TourneyList from '../components/TourneyList.svelte';
import TourneyPage from '../components/TourneyPage.svelte';
import TourneyTotal from '../components/TourneyTotal.svelte';
import Strip from './Strip.svelte';
import Updating from './Updating.svelte';
import webSource from './Web.svelte?raw';
import appSource from '../App.svelte?raw';
import aboutSource from '../components/AboutDialog.svelte?raw';
import historySource from '../screens/History.svelte?raw';
import homeSource from '../screens/Home.svelte?raw';
import rivalsSource from '../screens/Rivals.svelte?raw';
import tournamentsSource from '../screens/Tournaments.svelte?raw';
import { en } from '../lib/i18n/en';
import { es } from '../lib/i18n/es';

const none = () => {};
// Riot's two notices, word for word, one paragraph each.
const NOTICES = { en: en.aboutNotices.map((n) => n.text).join('\n'), es: es.aboutNotices.map((n) => n.text).join('\n') };
const at = (month: number, day: number) => new Date(2026, month - 1, day, 12).getTime();
const NOW = at(12, 20);

// The words of a component, as a reader gets them.
function words<P extends Record<string, unknown>>(component: Component<any>, props: P, renders = render): string {
  const { body } = renders(component, { props });
  return body.replace(/<!--.*?-->/g, '').replace(/<\/(h2|h3|h4|p|button|a|div)>/g, '\n').replace(/<[^>]+>/g, '').replace(/\s*\n\s*/g, '\n').trim();
}

function both<P extends Record<string, unknown>>(component: Component<any>, props: P): { en: string; es: string } {
  language.current = 'en';
  const en = words(component, props);
  language.current = 'es';
  return { en, es: words(component, props) };
}

afterEach(() => {
  language.current = 'en';
});

const running: Import = {
  state: 'running', done: 312, total: 1000, cutOff: true, fromMs: at(9, 18), upToMs: at(10, 2),
  minutesLeft: 23, ahead: 0, named: 0, toName: 0, trouble: false,
};
const box = (change: Partial<Import> | null) =>
  both(ImportBox, { progress: change && { ...running, ...change }, nowMs: NOW, busy: false, onpress: none });

describe('WEB-screens: an import', () => {
  it('WEB-screens: not asked for', () => {
    expect(box(null)).toEqual({
      en: 'Import past games\nFill your history with up to your last 1,000 games. It takes about 35 minutes and keeps going if you close this page.\nImport past games',
      es: 'Importar partidas anteriores\nCompleta tu historial con hasta tus últimas 1,000 partidas. Tarda unos 35 minutos y sigue aunque cierres esta página.\nImportar',
    });
  });

  it('WEB-screens: running', () => {
    expect(box({})).toEqual({
      en: '312 of 1,000 games\nFrom Sep 18 up to Oct 2 · about 23 min left\nPause',
      es: '312 de 1,000 partidas\nDel 18 sep al 2 oct · faltan unos 23 min\nPausar',
    });
  });

  it('WEB-screens: waiting for someone else', () => {
    expect(box({ state: 'waiting', done: 0, ahead: 2 })).toEqual({
      en: 'Waiting in line\n2 players ahead of you.\nPause',
      es: 'En fila\n2 jugadores antes que tú.\nPausar',
    });
  });

  it('WEB-screens: paused', () => {
    expect(box({ state: 'paused' })).toEqual({
      en: 'Paused: 312 of 1,000 games\nFrom Sep 18 up to Oct 2\nContinue',
      es: 'En pausa: 312 de 1,000 partidas\nDel 18 sep al 2 oct\nContinuar',
    });
  });

  it('WEB-screens: the names', () => {
    expect(box({ state: 'names', done: 1000, named: 120, toName: 330 })).toEqual({
      en: 'Getting opponents’ names\nAll 1,000 games are in. 120 of 330 names.',
      es: 'Buscando los nombres de tus rivales\nYa están las 1,000 partidas. 120 de 330 nombres.',
    });
  });

  it('WEB-screens: Riot is down', () => {
    expect(box({ trouble: true })).toEqual({
      en: '312 of 1,000 games\nRiot isn’t answering. JournalKO will keep trying.',
      es: '312 de 1,000 partidas\nRiot no responde. JournalKO seguirá intentando.',
    });
  });

  it('WEB-screens: done, with and without more at Riot', () => {
    expect(box({ state: 'done', done: 1000 })).toEqual({
      en: '1,000 games imported\nYour history goes back to Sep 18.',
      es: '1,000 partidas importadas\nTu historial llega hasta el 18 de septiembre.',
    });
    expect(box({ state: 'done', done: 640, total: 640, cutOff: false, fromMs: at(10, 4) })).toEqual({
      en: '640 games imported\nThat’s every game Riot has. Your history goes back to Oct 4.',
      es: '640 partidas importadas\nSon todas las que Riot tiene. Tu historial llega hasta el 4 de octubre.',
    });
  });

  it('WEB-screens: the bar is as full as the import', () => {
    const full = (change: Partial<Import>) =>
      /class="bar.*?width: ?(\d+%)/.exec(render(ImportBox, { props: { progress: { ...running, ...change }, nowMs: NOW, busy: false, onpress: none } }).body)?.[1];
    expect(full({})).toBe('31%');
    expect(full({ state: 'names', done: 1000, named: 120, toName: 330 })).toBe('36%');
    expect(full({ done: 0, total: 0 })).toBe('0%');
  });
});

const EVERYTHING: Choices = { mainTeam: true, teamStats: true, overall: true, characters: true, sets: 'twenty' };
const sharing = { shared: true, choices: EVERYTHING };

describe('WEB-screens: around the journal', () => {
  const invite: Me = { state: 'invite', email: 'you@email.com' };
  const connect: Me = { state: 'connect', email: 'you@email.com', riotId: 'YourName#MX1' };
  const outside = (me: Me, more = {}) => both(Outside, { me, left: false, notConnected: null, busy: false, onconnect: none, ...more });

  it('WEB-screens: an email nobody invited', () => {
    expect(outside(invite)).toEqual({
      en: 'JournalKO web is invite-only for now\nyou@email.com isn’t on the list. You can still use the Windows app.\nGet the Windows app\nUse another email',
      es: 'Por ahora, JournalKO web es solo con invitación\nyou@email.com no está en la lista. Aún puedes usar la app de Windows.\nDescargar la app\nUsar otro correo',
    });
  });

  it('PUB-ask: nothing is saved before Connect, which asks whether to share', () => {
    expect(outside(connect)).toEqual({
      en: `Connect your games\nYou’re signed in as you@email.com, linked to YourName#MX1.\nWhen you connect, JournalKO starts saving your new 2XKO games here, so you can see them on any device.\nIf you share, other players can see your main team, stats, characters and last 20 sets. You can change this later in Profile.\nIf you keep it private, your name and the score can still show on sets other players share, but not your stats.\nConnect and share\nKeep it private\nBy connecting, you accept the Terms\n.\nWhat’s kept and how to delete it\n${NOTICES.en}`,
      es: `Conecta tus partidas\nEntraste como you@email.com, vinculado a YourName#MX1.\nAl conectar, JournalKO empieza a guardar aquí tus nuevas partidas de 2XKO para que las veas en cualquier dispositivo.\nSi compartes, otros jugadores pueden ver tu equipo main, tus stats, tus personajes y tus últimos 20 sets. Puedes cambiarlo después en Perfil.\nSi lo dejas privado, tu nombre y el marcador pueden salir en sets que otros jugadores comparten, pero no tus stats.\nConectar y compartir\nDejarlo privado\nAl conectar, aceptas los Términos\n.\nQué se guarda y cómo borrarlo\n${NOTICES.es}`,
    });
  });

  it('WEB-notice: Riot’s two notices are under the Connect card', () => {
    const card = outside(connect);
    for (const lang of ['en', 'es'] as const) expect(card[lang].endsWith(NOTICES[lang])).toBe(true);
  });

  it('WEB-empty: Home with no sets on the web points to the import; the app’s says what it always said', () => {
    expect(homeSource).toMatch(/\{#if caps\(\)\.desktop\}\s*<p class="note">\{t\(\)\.homeEmpty\}<\/p>\s*\{:else\}\s*<p class="note">\{t\(\)\.web\.noSets\}<br \/>\{t\(\)\.web\.noSetsHow\}<\/p>/);
    expect(en.web.noSetsHow).toContain('import your past games from Profile');
  });

  it('WEB-terms: the Connect card and Profile link the terms beside the privacy page', () => {
    for (const source of [outsideSource, profileSource]) {
      expect([...source.matchAll(/<a href="(\/\w+)">/g)].map((m) => m[1]).sort()).toEqual(['/privacy', '/terms']);
    }
    expect(outsideSource).toContain('{w.connectTerms[0]}<a href="/terms">{w.terms}</a>{w.connectTerms[1]}');
  });

  it('PUB-ask: each button says what it says', () => {
    expect(outsideSource).toContain('onclick={() => onconnect(true)}>{w.connectShare}<');
    expect(outsideSource).toContain('onclick={() => onconnect(false)}>{w.connectPrivate}<');
    expect(webSource).toContain("onconnect={(share) => pressed('connect', { share })}");
    expect(webSource).toContain("onshare={(on) => pressed('share', { on })}");
  });

  it('PUB-ask: after disconnecting, sharing is not a button away', () => {
    expect(outside(connect, { left: true })).toEqual({
      en: 'You’re disconnected\nEvery game saved here was deleted.\nConnect again',
      es: 'Te desconectaste\nSe borraron todas las partidas guardadas aquí.\nConectar de nuevo',
    });
  });

  it('WEB-screens: an invite for a Riot ID nobody has', () => {
    expect(outside(connect, { notConnected: 'unknown' }).en).toContain('Riot doesn’t know YourName#MX1. Ask for a new invite.');
  });

  it('WEB-taken: a player connected to another account', () => {
    const card = outside(connect, { notConnected: 'taken' });
    expect(card.en).toContain('\nYourName#MX1 is already connected to another account.\n');
    expect(card.es).toContain('\nYourName#MX1 ya está conectado a otra cuenta.\n');
    expect(card.en).not.toContain('Riot doesn’t know');
  });

  it('WEB-screens: Profile, and Disconnect asks once', () => {
    const me: Me = { state: 'ready', email: 'you@email.com', riotId: 'YourName#MX1', connectedAtMs: at(12, 12), shell: null, rebuilding: false, profile: sharing, import: null, checkedAtMs: null, pcs: [], training: false, rev: 1 };
    const profile = (asking: boolean) => both(Profile, { me, nowMs: NOW, busy: false, onpress: none, onchoose: none, onshare: none, onopen: none, onabout: none, linkFailed: false, onunlink: none, asking });
    expect(profile(false).en).toMatch(/^YourName#MX1\nConnected since Dec 12\n/);
    expect(profile(false).en).toContain('\nDisconnect\nDeletes every game saved here. The Windows app keeps its own journal.\nDisconnect\nPrivacy\n· Terms\n· About');
    expect(profile(false).es).toMatch(/^YourName#MX1\nConectado desde el 12 dic\n/);
    expect(profile(false).es).toContain('\nDesconectar\nBorra todas las partidas guardadas aquí. La app de Windows conserva su propio diario.\nDesconectar\nPrivacidad\n· Términos\n· Acerca de');
    expect(profile(true).en).toContain('\nDelete everything saved here?\nYou can’t undo this.\nDelete everything\nCancel\n');
    expect(profile(true).es).toContain('\n¿Borrar todo lo guardado aquí?\nNo se puede deshacer.\nBorrar todo\nCancelar\n');
  });

  it('WEB-screens: an import keeps Disconnect', () => {
    const me: Me = { state: 'ready', email: '', riotId: 'A#B', connectedAtMs: NOW, shell: null, rebuilding: true, profile: sharing, import: running, checkedAtMs: null, pcs: [], training: false, rev: 1 };
    expect(both(Profile, { me, nowMs: NOW, busy: false, onpress: none, onchoose: none, onshare: none, onopen: none, onabout: none, linkFailed: false, onunlink: none }).en).toMatch(/312 of 1,000 games[^]*Disconnect/);
  });

  it('REC-words: updating', () => {
    expect(both(Updating, {})).toEqual({
      en: 'Updating your journal…\nThis can take a minute and you won’t lose any games.',
      es: 'Actualizando tu diario…\nPuede tardar un minuto y no vas a perder ninguna partida.',
    });
  });

  it('WEB-session: signed out and out of reach never share a strip', () => {
    const strip = (trouble: string) => both(Strip, { trouble, onsignin: none, onretry: none });
    expect(strip('signed-out')).toEqual({ en: 'You’ve been signed out. Sign in', es: 'Se cerró tu sesión. Entrar' });
    expect(strip('unreachable')).toEqual({ en: 'Can’t reach JournalKO right now. Try again', es: 'No se puede conectar con JournalKO. Reintentar' });
  });

  it('WEB-screens: when the site last asked Riot', () => {
    const label = (ms: number | null) => checkedLabel(ms, NOW, t());
    expect(label(NOW - 5 * 60_000)).toBe('Checked 5 min ago');
    expect(label(NOW - 59_000)).toBe('Checked just now');
    expect(label(NOW - 3 * 3_600_000)).toBe('Checked 3 h ago');
    expect(label(null)).toBe('');
    language.current = 'es';
    expect(label(NOW - 5 * 60_000)).toBe('Revisado hace 5 min');
  });

  it('WEB-screens: what takes seconds is asked about sooner', () => {
    const ready = (change: object) => ({ state: 'ready', rebuilding: false, import: null, ...change }) as Me;
    expect(pollEveryMs(null)).toBe(30_000);
    expect(pollEveryMs(ready({}))).toBe(30_000);
    expect(pollEveryMs(ready({ import: running }))).toBe(30_000);
    expect(pollEveryMs(ready({ rebuilding: true }))).toBe(5_000);
    expect(pollEveryMs(ready({ import: { ...running, state: 'listing' } }))).toBe(5_000);
    expect(pollEveryMs(ready({ startgg: { looking: false } }))).toBe(30_000);
    expect(pollEveryMs(ready({ startgg: { looking: true } }))).toBe(5_000);
  });
});

describe('LINK-shown: linking the two apps', () => {
  const pc = { id: '1', name: 'DESKTOP-7Q', seenAtMs: NOW - 5 * 60_000 };
  const box = (change: object) => both(LinkBox, { pcs: [], failed: false, nowMs: NOW, busy: false, onunlink: none, ...change });
  const about = (state: string, change: object = {}) =>
    both(LinkPc, { info: { canLink: true, state, riotId: 'Name#TAG', address: null, failed: null, past: { getting: null, importMore: false }, ...change }, busy: false, onlink: none, oncancel: none, onunlink: none });
  const question = (change: object = {}) => ({ riotId: 'Name#TAG', late: false, busy: false, onyes: none, onno: none, ...change });

  it('LINK-shown: Profile with nothing linked, and ONE-fail when it did not go through', () => {
    const en = 'Link your Windows app\nYour sets here will match the app exactly, new games show up sooner, and you get the Training tab.\nIn the Windows app, open About, click the version number 5 times and press Link.';
    const es = 'Vincula tu app de Windows\nTus sets aquí van a coincidir con los de la app, las partidas nuevas aparecen antes y tienes la pestaña de Lab.\nEn la app de Windows, abre Acerca de, haz clic 5 veces en el número de versión y presiona Vincular.';
    expect(box({})).toEqual({ en, es });
    expect(box({ failed: true })).toEqual({
      en: `${en}\nIt didn't work. Press Link in the app to try again.`,
      es: `${es}\nNo funcionó. Presiona Vincular en la app para intentar de nuevo.`,
    });
  });

  it('LINK-shown: Profile with a PC linked', () => {
    expect(box({ pcs: [pc] })).toEqual({
      en: 'Windows app\nDESKTOP-7Qlast seen 5 min ago Unlink\nAnother PC? In its app, open About, click the version number 5 times and press Link.',
      es: 'App de Windows\nDESKTOP-7Qvisto hace 5 min Desvincular\n¿Otra PC? En su app, abre Acerca de, haz clic 5 veces en el número de versión y presiona Vincular.',
    });
  });

  it('ONE-ask: the question says who the PC will be linked to', () => {
    expect(both(LinkAsk, question())).toEqual({
      en: 'Link this PC?\nThe Windows app on this PC will be linked to Name#TAG.\nYes, link it\nNot now',
      es: '¿Vincular esta PC?\nLa app de Windows de esta PC quedará vinculada con Name#TAG.\nSí, vincular\nAhora no',
    });
    const off = (change: object) => render(LinkAsk, { props: question(change) }).body.match(/<button[^>]* disabled/g)?.length ?? 0;
    expect([off({}), off({ busy: true })]).toEqual([0, 2]);
  });

  it('ONE-late: after 10 minutes there is nothing to answer', () => {
    expect(both(LinkAsk, question({ late: true }))).toEqual({
      en: 'Link this PC?\nMore than 10 minutes went by. In the Windows app, open About, click the version number 5 times and press Link again.',
      es: '¿Vincular esta PC?\nPasaron más de 10 minutos. En la app de Windows, abre Acerca de, haz clic 5 veces en el número de versión y presiona Vincular otra vez.',
    });
    expect(webSource).toContain('let late = $derived(question !== null && session.nowMs >= question.untilMs);');
    expect(webSource, 'also right when they press').toContain('session.nowMs = Date.now();\n    if (question === null || late) return;');
  });

  it('ONE-wait: the question is read before they are signed in or connected, and asked once they are', () => {
    expect(webSource).toContain('const { question, linked } = arrivalOf(location.search);');
    expect(webSource).toContain("placeAt(PLACES, location.pathname + location.hash) ?? (question && 'link')");
    expect(webSource).toContain("{#if over === 'link'}\n    {#if me?.state === 'ready'}<LinkAsk riotId={me.riotId}");
  });

  it('ONE-no: Not now, a tab and Find leave the question without telling the app', () => {
    expect(webSource).toContain('onyes={linkWanted} onno={leave}');
    expect(webSource, 'before anything else is put over their screens').toContain("if (over === 'link') leave();\n    const was = over;");
    expect(webSource.match(/handOver\(/g)?.length, 'only a Yes hands over').toBe(1);
  });

  it('ONE-carry ONE-back: the page a Yes hands over from is this one', () => {
    expect(webSource, 'not once they left the question').toContain("asked: () => over === 'link',");
    expect(webSource, 'the question out of the address').toContain('settle: () => steps.settle(OWN),');
    expect(webSource, 'no history entry with the code').toContain('go: (address) => location.replace(address),');
    expect(webSource, 'the rest of the page is not held').toContain('\n    going = await handOver(');
    expect(webSource).toContain('    });\n    busy = false;\n  }');
    expect(webSource).toContain('busy={busy || going} onyes={linkWanted}');
  });

  it('ONE-back: Profile opens, and the address forgets how it went', () => {
    expect(webSource).toContain('if (linked !== null) steps.settle(OWN);');
    expect(webSource).toContain("start: linked === null ? undefined : 'profile'");
    expect(appSource).toContain("$state(web?.start ? step(initial, { t: 'tab', tab: web.start }) : initial)");
    expect(webSource).toContain('linkFailed={linked === false}');
  });

  it('LINK-shown: when a PC was last heard of', () => {
    const label = (ms: number) => seenLabel(NOW - ms, NOW, t());
    expect([label(0), label(59 * 60_000), label(23 * 3_600_000), label(8 * 86_400_000)]).toEqual([
      'last seen just now', 'last seen 59 min ago', 'last seen 23 h ago', 'last seen Dec 12',
    ]);
    language.current = 'es';
    expect([label(0), label(8 * 86_400_000)]).toEqual(['visto hace un momento', 'visto el 12 dic']);
  });

  it('LINK-shown: About, not linked, refused, and what can go wrong', () => {
    const en = 'Link to journalko.com\nOnce linked, the app sends which games make up each set, your training sessions (when, how long, characters and fuse), your main team and your start.gg profile, if you connected it. It gets the games your account has and this PC doesn\'t, with your rivals\' names. Unlink deletes them from here.\nLink';
    const es = 'Vincular con journalko.com\nAl vincular, la app envía qué partidas forman cada set, tus sesiones de lab (cuándo, cuánto duraron, personajes y fuse), tu equipo main y tu perfil de start.gg, si lo conectaste. Recibe las partidas que tu cuenta tiene y esta PC no, con los nombres de tus rivales. Al desvincular se borran de aquí.\nVincular';
    expect(about('none')).toEqual({ en, es });
    expect(about('refused')).toEqual({ en: `${en}\nThis PC isn't linked anymore.`, es: `${es}\nEsta PC ya no está vinculada.` });
    expect(about('none', { failed: 'late' })).toEqual({
      en: `${en}\nNobody answered in 10 minutes. Press Link to try again.`,
      es: `${es}\nNadie respondió en 10 minutos. Presiona Vincular para intentar de nuevo.`,
    });
    expect(about('refused', { failed: 'failed' })).toEqual({
      en: `${en}\nIt didn't work. Press Link in the app to try again.`,
      es: `${es}\nNo funcionó. Presiona Vincular en la app para intentar de nuevo.`,
    });
  });

  it('ONE-about: waiting with Cancel and the address, and linking without', () => {
    const address = 'https://journalko.com/app/?port=51734';
    expect(about('asking', { address })).toEqual({
      en: `Link to journalko.com\nFinish in your browser: press "Yes, link it" there.\nCancel\nSigned in on another browser? Open this there: ${address}`,
      es: `Vincular con journalko.com\nTermina en tu navegador: ahí presiona "Sí, vincular".\nCancelar\n¿Entraste en otro navegador? Abre esto ahí: ${address}`,
    });
    expect(about('linking')).toEqual({ en: 'Link to journalko.com\nLinking…', es: 'Vincular con journalko.com\nVinculando…' });
    expect(aboutSource).toContain('onLinkChanged(() => readLink())');
  });

  it('PST-notice: About says how far the past games are, and that older ones can be imported', () => {
    const past = (getting: object | null, importMore: boolean) => ({ past: { getting, importMore } });
    expect(about('linked', past({ have: 340, of: 1835 }, true))).toEqual({
      en: 'Linked to Name#TAG\nUnlink\nGetting your past games: 340 of 1,835',
      es: 'Vinculada con Name#TAG\nDesvincular\nTrayendo tus partidas anteriores: 340 de 1,835',
    });
    expect(about('linked', past(null, true))).toEqual({
      en: 'Linked to Name#TAG\nUnlink\nWant your older games too? Import them from Profile on journalko.com.',
      es: 'Vinculada con Name#TAG\nDesvincular\n¿Quieres también las más viejas? Impórtalas desde Perfil en journalko.com.',
    });
    // Reading the link again would ask the site, once for every few games.
    expect(aboutSource).toContain('onPastGames((past) => link && past && (link = { ...link, past }))');
  });

  it('PST-notice: the line says how many came, over Home and over the list in History', () => {
    const line = (text: string) => both(Notice, { text, button: t().gotIt, onbutton: none });
    expect(line(en.pastGamesIn(1835)).en).toBe('1,835 past games from journalko.com are in. Your stats count them now. Got it');
    expect(es.pastGamesIn(835)).toBe('Ya están 835 partidas anteriores de journalko.com. Tus estadísticas ya las cuentan.');
    expect(appSource).toContain('{#if shell?.pastGames}<Notice text={t().pastGamesIn(shell.pastGames)} button={t().gotIt} onbutton={hidePastGames} />{/if}');
    expect(appSource).toMatch(/<Home \{pastGames\} [^]*<History\s+bind:this=\{history\}\s+\{pastGames\}/);
    for (const screen of [homeSource, historySource]) expect(screen).toContain('{@render pastGames()}');
  });

  it('LINK-shown: About, linked and waiting for a game', () => {
    expect(about('linked')).toEqual({ en: 'Linked to Name#TAG\nUnlink', es: 'Vinculada con Name#TAG\nDesvincular' });
    expect(about('waiting')).toEqual({
      en: 'Linked to Name#TAG. Waiting for a game from that account.\nUnlink',
      es: 'Vinculada con Name#TAG. Esperando una partida de esa cuenta.\nDesvincular',
    });
  });

  it('LINK-shown: the buttons do what they say', () => {
    expect(webSource).toContain("onunlink={(id) => pressed('pc-unlink', { id })}");
    expect(aboutSource).toContain('onlink={() => pressLink(linkPc)} oncancel={() => pressLink(cancelLink)} onunlink={() => pressLink(unlinkPc)}');
    expect(aboutSource, 'only where the copy may send').toContain('{#if link && showsLink(link, versionClicks)}');
  });
});

describe('PUB-defaults: what a player shows', () => {
  const props = (shared: boolean, choices: Choices, busy = false) => ({ riotId: 'You, Me#MX1', profile: { shared, choices }, busy, onchoose: none, onshare: none, onopen: none });
  // Every switch: on or off, and `!` when it can't be pressed.
  function switches(choices: Choices, busy = false): string {
    const { body } = render(Sharing, { props: props(true, choices, busy) });
    const found = [...body.matchAll(/<button[^>]*aria-checked="(true|false)"([^>]*)>/g)];
    return found.map(([, on, rest]) => `${on === 'true' ? 'on' : 'off'}${rest.includes('disabled') ? '!' : ''}`).join(' ');
  }

  it('PUB-defaults: shared, both languages', () => {
    expect(both(Sharing, props(true, EVERYTHING))).toEqual({
      en: 'Public profile\nOn. Other players can see it.\njournalko.com/u/You,%20Me-MX1\nMain team\nMain team stats\nOverall stats\nCharacters\nRecent sets\nOff\n5\n20\nAll\nYour shared sets show everyone’s name and the score. A player’s stats only show if they share their profile too. Nobody else can see your Rivals tab.\nOpen\nStop sharing',
      es: 'Perfil público\nActivo. Otros jugadores pueden verlo.\njournalko.com/u/You,%20Me-MX1\nEquipo main\nStats del equipo main\nStats generales\nPersonajes\nSets recientes\nNo\n5\n20\nTodos\nTus sets compartidos muestran el nombre de todos y el marcador. Las stats de un jugador solo salen si también comparte su perfil. Nadie más puede ver tu pestaña de Rivales.\nAbrir\nDejar de compartir',
    });
  });

  it('PUB-defaults: not shared: no address, and nothing to open', () => {
    const { en, es } = both(Sharing, props(false, EVERYTHING));
    expect(en).toMatch(/^Public profile\nOff. Nobody can find you.\nMain team\n[^]*\nShare it$/);
    expect(es).toMatch(/^Perfil público\nApagado. Nadie puede encontrarte.\nEquipo main\n[^]*\nCompartirlo$/);
  });

  it('PUB-defaults: everything but Rivals, and the last 20 sets', () => {
    expect(switches(EVERYTHING)).toBe('on on on on off off on off');
  });

  it('PUB-defaults: the last thing shown can’t be turned off, nor a team’s stats shown without the team', () => {
    const nothing: Choices = { mainTeam: false, teamStats: true, overall: false, characters: false, sets: 'off' };
    expect(switches({ ...nothing, characters: true })).toBe('off on! off on! on off off off');
    expect(switches({ ...nothing, mainTeam: true })).toBe('on! on off off on off off off');
    expect(switches({ ...nothing, sets: 'five' })).toBe('off on! off off off! on off off');
  });

  it('PUB-defaults: nothing can be pressed while a press is on its way', () => {
    expect(switches(EVERYTHING, true)).toBe('on! on! on! on! off! off! on! off!');
  });
});

describe('PUB-search: looking a player up', () => {
  it('PUB-search: before a search, and one that found somebody', () => {
    expect(both(Find, { onopen: none })).toEqual({
      en: 'Find a player\nYou’ll only find players who share their profile.',
      es: 'Buscar jugador\nSolo aparecen jugadores que comparten su perfil.',
    });
    const hits = [{ riotId: 'Kairo#DEMO', faces: [] }];
    expect(both(Find, { text: 'kai', found: { text: 'kai', hits }, onopen: none }).en).toBe('Find a player\nKairo#DEMO');
  });

  it('PUB-search: nobody who shares', () => {
    const { en, es } = both(Find, { text: 'nopecat#DEMO', found: { text: 'nopecat#DEMO', hits: [] }, onopen: none });
    expect(en).toBe('Find a player\nNo shared profile matches “nopecat#DEMO”.\nThey might not be sharing their profile.');
    expect(es).toBe('Buscar jugador\nNingún perfil compartido coincide con “nopecat#DEMO”.\nPuede que no esté compartiendo su perfil.');
  });

  const page = (start: unknown) => both(PublicPage, { riotId: 'Kairo#DEMO', start, onback: none, onset: none });

  it('PUB-search: an address nobody shares at says so, and is not an error', () => {
    expect(page(null)).toEqual({ en: '◂ Back\nThis player isn’t sharing a profile.', es: '◂ Volver\nEste jugador no comparte su perfil.' });
  });

  it('PUB-search: a journal being read again', () => {
    expect(page({ updating: true }).en).toBe('◂ Back\nUpdating this profile…');
  });

  const totals = { sets: '71-44', setsPct: '62%', setsWin: 62, gamesRecord: '389-318', gamesPct: '55%', gamesWin: 55, played: '38h' };
  const lux = { slug: 'lux', name: 'Lux' };
  const thresh = { slug: 'thresh', name: 'Thresh' };
  const row = { id: '1760000000000', startedAtMs: Date.now(), score: [3, 2] as [number, number], outcome: 'win' as const, games: 5, unscored: 0, lobby: 'Private', lobbyKind: 'private' as const, theirFaces: [lux], theirNames: [], myFaces: [thresh], swap: false, line: 'wlwlw' };
  const whole: PublicProfile = {
    riotId: 'Kairo#DEMO',
    mainTeam: { faces: [lux, thresh], fuse: null, totals: { ...totals, sets: '52-29' } },
    overall: totals,
    characters: [{ face: lux, games: '412', share: 100 }],
    sets: { rows: [row], nextBefore: null },
  };

  it('PUB-search: a whole profile, on a computer and on a phone', () => {
    for (const small of [false, true]) {
      phone.current = small;
      const { en } = page(whole);
      phone.current = false;
      const order = ['52-29', 'Overall', '71-44', 'Characters', '412 games', 'Recent sets', '3-2'];
      expect(en).toMatch(new RegExp(order.join('[^]*')));
    }
  });

  it('PUB-search: what isn’t shared leaves nothing behind', () => {
    expect(page({ riotId: 'Kairo#DEMO' }).en).toBe('◂ Back\nKairo#DEMO\nNothing to show yet.');
    const { en } = page({ ...whole, overall: undefined, characters: undefined, sets: undefined, mainTeam: { ...whole.mainTeam!, totals: undefined } });
    expect(en).toMatch(/Lux\+Thresh$/);
  });

  it('PUB-search: scrolling on adds only sets that are older', () => {
    const at = (startedAtMs: number) => ({ ...row, startedAtMs });
    expect(follow([at(20), at(10)], 30)).toBe(true);
    expect(follow([at(40), at(30), at(20)], 30)).toBe(false);
    expect(follow([], 30)).toBe(true);
  });

  const asRow = (change = {}) => ({ ...row, seriesId: row.id, live: false, theirIds: [], duoPartner: null, ...change });
  const roomy = (small: boolean, change = {}) => {
    phone.current = small;
    const text = words(HistoryRow, { row: asRow(change), showMine: true, roomy: true, dated: true, onopen: none });
    phone.current = false;
    return text.replace(/\s+/g, ' ');
  };
  const busy = { theirNames: ['SixteenLettersAB', 'SixteenLettersCD'], swap: true, duoPartner: 'Nopal', unscored: 1 };

  it('ROW-names: on a phone the name is first, then both teams, then everything a row has', () => {
    expect(roomy(true, busy)).toBe('3-2+1? WIN SixteenLettersAB + SixteenLettersCD VS Private · Today · ⇄ swap · duo · Nopal');
    expect(roomy(true), 'most opponents have no name: no line for it').toBe('3-2 WIN VS Private · Today');
    expect(roomy(true, { theirFaces: [], score: null }), 'no stats').toMatch(/^– WIN no stats saved Private · Today$/i);
  });

  it('ROW-names: on a computer it keeps the tags, the lobby and the day', () => {
    expect(roomy(false, busy)).toMatch(/^3-2\+1\? WIN VS SixteenLettersAB \+ SixteenLettersCD ⇄ Swap Duo · Nopal Private Today/i);
  });

  it('ROW-names: the other lists’ rows are as they were', () => {
    for (const compact of [false, true]) {
      const { body } = render(HistoryRow, { props: { row: asRow(busy), showMine: true, compact, onopen: none } });
      expect(body).not.toMatch(/roomy|stacked/);
      expect(body).toContain(`--px: ${compact ? 26 : 42}px`);
    }
  });

  it('PUB-set: an opponent with no name is a row of characters, lobby and day', () => {
    const row_ = (compact: boolean) => words(HistoryRow, { row: asRow(), showMine: false, compact, dated: true, onopen: none });
    expect(row_(true)).toMatch(/^3-2 WIN +Private · Today$/);
    expect(row_(false)).toMatch(/^3-2 WIN\s+Private Today/);
  });

  it('PUB-set: an opponent with no name still has a fuse', () => {
    const player = (name: string) => ({ name, id: null, fuse: 'Juggernaut', faces: [lux] });
    const board = { score: [3, 2], meta: 'Private', lobbyKind: 'private', me: [player('Kairo')], them: [player('')], myTotalLabel: '', theirTotalLabel: '', left: [], right: [], rows: [] };
    const text = words(VersusHeader, { board, fallback: { myFaces: [], theirFaces: [] }, scope: 0 });
    expect(text.match(/Juggernaut/g)).toHaveLength(2);
    expect(text).not.toContain('undefined');
  });
});

describe('HOME: the main team', () => {
  const team = { faces: [{ slug: 'lux', name: 'Lux' }, { slug: 'thresh', name: 'Thresh' }], fuse: '2X Assist' };
  const totals = { sets: '218-216', setsPct: '50%', setsWin: 50, gamesRecord: '878-872', gamesPct: '50%', gamesWin: 50, played: '71h 47m' };
  const card = (large: boolean, faces = team.faces) =>
    render(TeamCard, { props: { team: { ...team, faces }, totals, lab: '24h 24m', share: '1,750 of your 5,004 games', large } }).body.replace(/<!--.*?-->/g, '');
  const says = (body: string) => body.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim();

  it('HOME-card: the art, and every word and number the small card has', () => {
    const big = card(true);
    expect(big.match(/busts\/\w+\.webp" alt="\w+"/g)).toEqual(['busts/lux.webp" alt="Lux"', 'busts/thresh.webp" alt="Thresh"']);
    expect(big).not.toContain('faces/');
    for (const body of [big, card(false)]) {
      for (const part of ['★ Main team', 'Lux + Thresh', '1,750 of your 5,004 games', '2X Assist', '218 - 216', '878 - 872', '71h 47m', '24h 24m']) expect(says(body)).toContain(part);
    }
  });

  it('HOME-card: a team of one has one picture and no plus', () => {
    const big = card(true, [{ slug: 'warwick', name: 'Warwick' }]);
    expect(big.match(/busts\//g)).toHaveLength(1);
    expect(says(big)).toContain('Warwick 1,750');
  });

  it('HOME-card: numbers too long for one line leave room under the art', () => {
    const rows = (lab: string | null, gamesRecord: string) =>
      /class="big[^"]* rows/.test(render(TeamCard, { props: { team, totals: { ...totals, gamesRecord }, lab, large: true } }).body);
    expect([rows(null, '878-872'), rows('24h 24m', '878-872'), rows('24h 24m', '1,878-1,872')]).toEqual([false, false, true]);
  });

  it('HOME-live: the small card while a set is running, with no art', () => {
    expect(homeSource).toContain('large={!view.live}');
    expect(card(false)).not.toContain('busts/');
    expect(card(false).match(/faces\//g)).toHaveLength(2);
  });

  it('ART-missing: a picture that fails has the first letter in its place', () => {
    expect(artSource).toMatch(/<img [^>]*onerror=\{\(\) => missing\.push\(face\.slug\)\}/);
    expect(artSource).toMatch(/missing\.includes\(face\.slug\)\}\s*<span class="letter" role="img" aria-label=\{face\.name\}>\{face\.name\.charAt\(0\)\}/);
  });
});

describe('NAME-all: a shared set with players who don’t share', () => {
  const LABELS = ['Damage', 'Hits'];
  const character = (slug: string, player: string, numbers: string[]) => ({
    face: { slug, name: slug }, player, games: null, cells: numbers.map((text) => ({ text, best: false })), special: numbers.length ? [['Orbs', '9']] : [],
  });
  // Ana and Bo against Cy and Di; a player's numbers are there when they share.
  function view(sharing: { bo: boolean; cy: boolean; di: boolean }, small: boolean) {
    const of = (shares: boolean, numbers: string[]) => (shares ? numbers : []);
    const [left, right] = [
      [character('lux', 'Ana', ['11k', '12']), character('ekko', 'Bo', of(sharing.bo, ['21k', '22']))],
      [character('vi', 'Cy', of(sharing.cy, ['31k', '32'])), character('ahri', 'Di', of(sharing.di, ['41k', '42']))],
    ];
    const rows = LABELS.map((label, i) => ({
      label, lead: 'none', ...(sharing.bo && { mine: ['51k', '52'][i] }), ...(sharing.cy && sharing.di && { theirs: ['61k', '62'][i] }),
    }));
    const side = (names: string[]) => names.map((name) => ({ name, fuse: 'Freestyle', faces: [] }));
    const set = {
      riotId: 'Ana#LAN', id: '1', tiles: [], notes: [null],
      boards: [{ score: [2, 1], meta: 'Casual', lobbyKind: 'casual', me: side(['Ana', 'Bo']), them: side(['Cy', 'Di']), myTotalLabel: 'Team', theirTotalLabel: 'Team', left, right, rows }],
    } as unknown as PublicSet;
    phone.current = small;
    const { body } = render(SetView, { props: { set: wholeSet(set), scope: 0, onscope: none, hidden: t().web.statsHidden } });
    phone.current = false;
    return { text: body.replace(/<!--.*?-->/g, '').replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' '), body };
  }
  const SAID = /Stats only show for players who share their profile\./g;

  it('NAME-all: everyone’s name shows, and one line stands where numbers would', () => {
    for (const small of [false, true]) {
      const { text, body } = view({ bo: true, cy: false, di: false }, small);
      for (const name of ['Ana', 'Bo', 'Cy', 'Di']) expect(text.match(new RegExp(`\\b${name}\\b`, 'g')), 'the header and the card').toHaveLength(2);
      for (const number of ['11k', '21k', '51k']) expect(text).toContain(number);
      expect(text.match(SAID)).toHaveLength(1);
      expect(text).not.toContain('undefined');
      if (!small) expect(body).toMatch(/grid-column: ?span 2; ?grid-row: ?span 3/);
    }
  });

  it('NAME-all: a side that hides one of two has no total, and the other’s numbers stay', () => {
    const computer = view({ bo: false, cy: true, di: false }, false);
    expect(computer.text.match(SAID)).toHaveLength(2);
    expect(computer.text).not.toContain('Team');
    const small = view({ bo: false, cy: true, di: false }, true);
    expect(small.text.match(SAID)).toHaveLength(1);
    for (const { text } of [computer, small]) for (const number of ['11k', '12', '31k', '32']) expect(text).toContain(number);
  });

  it('NAME-all: nothing is said when everyone shares', () => {
    for (const small of [false, true]) expect(view({ bo: true, cy: true, di: true }, small).text).not.toMatch(SAID);
  });

  it('LONG-public-ui: the match-ups of a shared set are filled in like its boards, and an older answer has none', () => {
    const board = { score: [2, 1], meta: '', lobbyKind: null, me: [{ fuse: null, faces: [] }], them: [], left: [{ cells: [], special: [] }], right: [], rows: [{ label: 'Hits', lead: 'none' }] };
    const set = { riotId: 'Ana#LAN', id: '1', tiles: [], notes: [], boards: [board] } as unknown as PublicSet;
    const filled = wholeSet(set).boards[0];
    expect(filled).toMatchObject({ me: [{ name: '', id: null }], left: [{ player: null }], rows: [{ mine: '', theirs: '' }] });
    expect(wholeSet({ ...set, matchUps: [{ from: 1, to: 3, board: set.boards[0] }, { from: 4, to: 12, board: null }] }).matchUps)
      .toEqual([{ from: 1, to: 3, board: filled }, { from: 4, to: 12, board: null }]);
    expect(wholeSet(set).matchUps).toBeUndefined();
  });

  it('NAME-all: the page of a shared set says it', () => {
    expect(publicSetSource).toContain('hidden={t().web.statsHidden}');
  });
});

describe('LONG: a set of 12 games or more', () => {
  const sets = samples.sets as unknown as Record<string, SetDetail>;
  // 22 games, with a team change at the fourth; 16 without one.
  const [changed, same] = [sets.ed8451e9, sets.f4a02d68];
  const page = (set: SetDetail, scope = 0) => render(SetView, { props: { set, scope, onscope: none } }).body.replace(/<!--.*?-->/g, '');
  const rows = (body: string) => [...body.matchAll(/<div class="row .*?<div class="games.*?<\/div>/gs)].map((m) => m[0]);
  const labels = (body: string) => [...body.matchAll(/<small[^>]*>(G\d+)<\/small>/g)].map((m) => m[1]);
  const upTo = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => `G${from + i}`);
  const said = (body: string) => body.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
  const header = (body: string) => [/class="scope[^>]*>([^<]*)/.exec(body)![1], ...[...body.matchAll(/<b class="[mt] [^>]*>(\d+)/g)].map((m) => Number(m[1]))];
  const picked = (body: string) => [...body.matchAll(/<button[^>]*aria-pressed="true"[^>]*>(.*?)<\/button>/gs)].map((m) => said(m[1]).trim());

  it('LONG-view: match-ups there give the rows, and a shorter set keeps its strip', () => {
    const short = Object.values(sets).find((set) => !set.matchUps && set.tiles.length > 1)!;
    expect([/<div class="long /.test(page(changed)), /<div class="wrap /.test(page(changed))], 'LONG-view: a long set').toEqual([true, false]);
    expect([/<div class="long /.test(page(short)), /<div class="wrap /.test(page(short))], 'LONG-view: a short set').toEqual([false, true]);
  });

  it('LONG-rows: each match-up has its teams, its score and its games', () => {
    const [first, second, ...more] = rows(page(changed));
    expect(more).toEqual([]);
    expect([labels(first), labels(second)]).toEqual([upTo(1, 3), upTo(4, 22)]);
    expect([said(first), said(second)], 'LONG-rows: the score').toEqual([expect.stringMatching(/VS 1 - 2 /), expect.stringMatching(/VS 8 - 11 /)]);
    const faces = (row: string) => [...row.matchAll(/faces\/([\w-]+)\.png/g)].map((m) => m[1]);
    expect([faces(first), faces(second)]).toEqual([['sett', 'teemo', 'jinx', 'senna'], ['sett', 'teemo', 'thresh', 'lux']]);
    expect(page(changed)).not.toContain('⇄');
  });

  it('LONG-rows: without a team change there is one block, and its button is the whole set', () => {
    const [block, ...more] = rows(page(same));
    expect(more).toEqual([]);
    expect(labels(block)).toEqual(upTo(1, 16));
    expect(block).not.toMatch(/faces\//);
    expect(page(same).match(/WHOLE SET<\/button>/g)).toHaveLength(1);
    expect(picked(page(same))).toEqual(['WHOLE SET']);
  });

  it('LONG-rows: a game without a score has a sign, and says why', () => {
    const tiles = same.tiles.map((tile, i) => (i < 14 ? tile : { ...tile, state: i === 14 ? 'logonly' : 'running', won: null, rounds: null }) as typeof tile);
    const notes = same.notes.map((note, i) => (i === 15 ? 'No stats.' : i === 16 ? 'Being played.' : note));
    const body = page({ ...same, tiles, notes });
    expect(body).toMatch(/aria-label="G15: No stats\."[^>]*>\s*<small[^>]*>G15<\/small><b[^>]*>–</);
    expect(body).toMatch(/aria-label="G16: Being played\."[^>]*>\s*<small[^>]*>G16<\/small><b[^>]*>●</);
    expect(body.match(/aria-label="G/g)).toHaveLength(2);
  });

  it('LONG-fuse: a row with the same characters as the one above, in any order, names both fuses', () => {
    const [first, second] = changed.matchUps!;
    const again = structuredClone(first.board!);
    again.me[0].fuse = 'Juggernaut';
    again.me[0].faces.reverse();
    again.them[0].faces.reverse();
    const fuses = (row: string) => [...row.matchAll(/<span class="fuse[ "].*?<\/span>/gs)].map((m) => said(m[0]).trim());
    const drawn = rows(page({ ...changed, matchUps: [first, { ...second, board: again }] })).map(fuses);
    expect(drawn, 'LONG-fuse').toEqual([[], ['Juggernaut', first.board!.them[0].fuse]]);
    expect(rows(page(changed)).map(fuses)).toEqual([[], []]);
  });

  it('LONG-pick: a picked match-up has the header and the stats of its games', () => {
    const body = page(changed, -4);
    expect(header(body), 'LONG-pick: the header').toEqual(['GAMES 4-22', 8, 11]);
    expect(said(body)).toContain('19 games');
    for (const row of changed.matchUps![1].board!.rows) expect(said(body)).toContain(row.mine);
    expect(picked(body)).toEqual([expect.stringMatching(/^VS 8 - 11$/)]);
    expect(rows(body).map((row) => /^<div class="row [^"]*sel"/.test(row))).toEqual([false, true]);
    const one = { ...changed, matchUps: [{ ...changed.matchUps![0], to: 1 }, { ...changed.matchUps![1], from: 2 }] };
    expect(header(page(one, -1))[0]).toBe('GAME 1');
    language.current = 'es';
    expect(header(page(changed, -4))[0]).toBe('PARTIDAS 4-22');
  });

  it('LONG-pick: a game of a long set is picked as before', () => {
    const body = page(changed, 5);
    expect(header(body)).toEqual(['GAME 5', ...changed.boards[5]!.score]);
    expect(picked(body)).toEqual([`G5 ${changed.tiles[4].rounds}`]);
  });

  it('LONG-gone: a match-up that is gone gives way to the whole set, on the page and for the arrows', () => {
    const body = page(changed, -5);
    expect(header(body), 'LONG-gone: the header').toEqual(['WHOLE SET', 9, 13]);
    expect(picked(body)).toEqual(['WHOLE SET']);
    // One match-up left: it is the whole set.
    expect(header(page(same, -1))[0]).toBe('WHOLE SET');
    expect([-1, -4, -5, 0, 7].map((scope) => scopeIn(changed, scope)), 'LONG-gone: the scope').toEqual([-1, -4, 0, 0, 7]);
    expect([scopeIn(same, -1), scopeIn({}, -1), matchUpAt(changed, 0)]).toEqual([0, 0, undefined]);
    expect(setSource, 'LONG-gone: the page tells the app').toContain('onscope(scopeIn(d, scope), d.tiles.length)');
  });
});

describe('TRN: a set from a tournament', () => {
  const mark = (bracketSet: number, name: string, series: string, round: string) => ({ bracketSet, name, series, seriesKey: series.toLowerCase(), round, url: `https://www.start.gg/tournament/x/event/y/set/${bracketSet}` });
  const tuco = mark(5, 'Cup #7', 'Cup', 'Losers Round 3');
  const open = mark(6, 'Open #52', 'Open', 'Grand Final');
  const row = (tourneys: object[], change = {}) => ({
    seriesId: 's', startedAtMs: at(12, 19), score: [2, 1], outcome: 'win', live: false, games: 3, unscored: 0, lobby: 'Tournament', lobbyKind: 'tournament', tourneys,
    theirFaces: [], theirNames: ['Bo'], theirIds: ['b'], myFaces: [], duoPartner: null, swap: false, line: 'wlw', ...change,
  });
  const rows = (props: object) => render(HistoryRow, { props: { showMine: false, onopen: none, compact: true, ...props } as never }).body;

  it('TRN-kind: every kind of row says it in gold with its trophy, and a casual one as before', () => {
    const trophy = 'M4 1h8v2h3';
    const wide = rows({ row: row([tuco]), compact: false });
    expect(wide).toContain(trophy);
    expect(wide).toMatch(/class="mode[^"]* tn[ "]/);
    expect(wide).toContain('Tournament');
    expect(rows({ row: row([], { lobby: 'Casual', lobbyKind: 'casual', tourneys: undefined }), compact: false })).not.toContain(trophy);
    expect(words(HistoryRow, { row: row([tuco]), showMine: false, onopen: none, compact: true, dated: true })).toMatch(/Cup · /);
    expect(render(VersusHeader, { props: { board: { score: [2, 1], meta: 'Tournament · 3 games', lobbyKind: 'tournament', me: [], them: [] }, fallback: { myFaces: [], theirFaces: [] } } as never }).body).toContain(trophy);
  });

  it('TRN-list: under its title a row says the round; in turns also whose, and neither chart nor time', () => {
    const titled = rows({ row: row([tuco]), place: 'titled' });
    expect(titled).toContain('Losers Round 3');
    expect(titled).toMatch(/class="ln/);
    const turns = rows({ row: row([tuco]), place: 'turns' });
    expect(turns.replace(/<[^>]+>/g, '')).toContain('Cup · Losers R3');
    expect(turns).not.toMatch(/class="ln|12:00/);
  });

  const home = (tourneys?: object[], change = {}) => rows({ row: row(tourneys ?? [], change), tight: true, compact: false, tag: 'Last set' });

  it('HOM-tourney: Home says the series and the round under the name, and keeps the line, the tag and the time', () => {
    const said = (body: string) => body.match(/<small class="tourney[^>]*>(.*?)<\/small>/s)?.[1].replace(/<[^>]+>/g, '');
    const won = mark(5, 'Cup #7', 'Cup', 'Winners Round 2');
    const body = home([won]);
    expect(said(body)).toBe('Cup · Winners R2');
    expect(body.indexOf('Bo')).toBeLessThan(body.indexOf('tourney'));
    for (const stays of [/class="ln/, /Last set/, /class="when/]) expect(body).toMatch(stays);
    expect(said(home([won, open]))).toBe('Cup + Open');
    expect(said(home([won, mark(7, 'Cup #7', 'Cup', 'Grand Final')]))).toBe('Cup · Winners R2 + Grand Final');
    expect(said(home([mark(5, 'Cup #7', 'Cup', '')]))).toBe('Cup');
    expect(said(home([won], { theirNames: [], theirIds: [] }))).toBe('Cup · Winners R2');
  });

  it('HOM-plain: any other set on Home, and any other list, is as it was', () => {
    expect(home()).not.toMatch(/tourney|class="who/);
    expect(rows({ row: row([tuco]), compact: false })).not.toMatch(/tourney|class="who/);
    const phoneRow = { row: row([tuco]), tight: true, compact: true, dated: true };
    expect(rows(phoneRow)).toBe(rows({ ...phoneRow, tight: false }));
  });

  it('TRN-set: each bracket set has its line, its link and its way out', () => {
    const lines = (removed: number[]) => both(SetTourneys, { tourneys: [tuco, open], removed, onremove: none, onundo: none });
    expect(lines([])).toEqual({
      en: 'Cup #7 · Losers Round 3\u00a0↗\nNot this one\nOpen #52 · Grand Final\u00a0↗\nNot this one',
      es: 'Cup #7 · Losers Round 3\u00a0↗\nNo es este\nOpen #52 · Grand Final\u00a0↗\nNo es este',
    });
    expect(lines([5])).toEqual({
      en: 'Removed Undo\nOpen #52 · Grand Final\u00a0↗\nNot this one',
      es: 'Quitado Deshacer\nOpen #52 · Grand Final\u00a0↗\nNo es este',
    });
    const { body } = render(SetTourneys, { props: { tourneys: [tuco], removed: [], onremove: none, onundo: none } });
    expect(body).toMatch(/<a href="https:\/\/www\.start\.gg\/tournament\/x\/event\/y\/set\/5" target="_blank" rel="noopener"/);
  });

  it('MRG-offer: Merge with the set before or after, and Split on a merged set, under the bracket lines', () => {
    const lines = (props: object) => both(SetTourneys, { tourneys: [], removed: [], onremove: none, onundo: none, ...props });
    const before = { seriesId: 'a', score: [2, 1] };
    const after = { seriesId: 'c', score: [0, 2] };
    expect(lines({ mergeBefore: before, mergeAfter: after })).toEqual({
      en: 'Merge with the 2-1 before\nMerge with the 0-2 after',
      es: 'Unir con el 2-1 de antes\nUnir con el 0-2 de después',
    });
    expect(lines({ playedAs: 2 })).toEqual({ en: 'Played as 2 sets Split', es: 'Jugado como 2 sets Separar' });
    expect(lines({})).toEqual({ en: '', es: '' });
  });

  it('TRN-filter: the menu, with and without tournaments, beside My team on a phone', () => {
    const filters = (props = {}) => render(HistoryFilters, { props: { filter: {}, onfilter: none, showMine: false, onshowmine: none, roster: [], total: 3, ...props } }).body;
    const options = (body: string) => [...body.matchAll(/<option[^>]*value="([^"]*)"[^>]*>([^<]*)/g)].map((m) => `${m[1]}=${m[2].trim()}`).filter((option) => !/^=(Character|Personaje)$/.test(option));
    expect(options(filters())).toEqual(['=All modes', 'casual=Casual', 'private=Private']);
    const series = [{ key: 'cup', name: 'The Cup' }];
    expect(options(filters({ series }))).toEqual(['=All modes', 'casual=Casual', 'private=Private', 'tournament=Tournament', 'series:cup=The Cup']);
    language.current = 'es';
    expect(options(filters({ series }))).toEqual(['=Todos los modos', 'casual=Casual', 'private=Privada', 'tournament=Torneo', 'series:cup=The Cup']);
    const before = (body: string) => body.indexOf('casual') < body.indexOf('Victorias');
    expect(before(filters())).toBe(false);
    phone.current = true;
    expect(before(filters())).toBe(true);
    phone.current = false;
  });

  it('TOUR-line: the box says whose record it is, the sets, the win rate and the games', () => {
    const total = { sets: 35, won: 12, lost: 22, gamesWon: 38, gamesLost: 1051 };
    expect(both(TourneyTotal, { name: 'The Cup', total })).toEqual({ en: 'The Cup\n12-22Sets\n35%Win rate\n38-1,051Games', es: 'The Cup\n12-22Sets\n35%% victorias\n38-1,051Partidas' });
  });

  it('TOUR-all: the number beside All is the list’s own total, and every set until there is one', () => {
    expect(words(HistoryFilters, { filter: {}, onfilter: none, showMine: false, onshowmine: none, roster: [], total: 1034 })).toMatch(/All\s1,034\nWins/);
    expect(historySource, 'TOUR-all: All N does not follow the filters').toContain('total={list.total?.sets ?? shell?.sets ?? null}');
  });

  it('WSG-box: the menu ends in Connect start.gg where there is a profile to connect', () => {
    const last = (props: object) => {
      const { body } = render(ModeMenu, { props: { onmode: none, ...props } });
      return body.match(/<option[^>]*value="([^"]*)"[^>]*>([^<]*)<\/option>(?!.*<option)/s)!.slice(1);
    };
    expect(last({})).toEqual(['private', 'Private']);
    expect(last({ onconnect: none })).toEqual(['connect', 'Connect start.gg…']);
    expect(last({ onconnect: none, series: [{ key: 'cup', name: 'The Cup' }] })).toEqual(['connect', 'Connect start.gg…']);
    language.current = 'es';
    expect(last({ onconnect: none })).toEqual(['connect', 'Conectar start.gg…']);
  });
});

describe('TOUR: the Tournaments tab', () => {
  const total = (won: number, lost: number) => ({ sets: won + lost, won, lost, gamesWon: 2 * won, gamesLost: 2 * lost });
  const entry = (key: string | null, tournaments: number) => ({ key, name: key && 'The Cup', icon: null, tournaments, lastAtMs: at(12, 17), total: total(12, 22) });
  const tile = { seriesId: 's', names: ['Bo', 'Cy'], faces: [], score: [2, 1], outcome: 'win', rounds: ['Grand Final', 'Grand Final Reset'] };
  const main = { id: '1', seriesKey: 'cup', series: 'The Cup', tourney: 'The Cup #59', side: false, label: { kind: 'main' }, atMs: at(12, 17), icon: null, placement: 33, entrants: 58, finished: true, total: total(0, 2), sets: [tile] };
  const side = { ...main, id: '2', side: true, label: { kind: 'side' }, placement: 2, entrants: 8, total: total(3, 1), sets: [] };
  const page = (change: object = {}) => ({ detail: { rebuilding: false, key: 'cup', name: 'The Cup', icon: null, faces: [], total: total(3, 3), split: null, best: null, cards: [main], ...change }, bracket: null, onbracket: none, onopen: none });
  const cards = (change: object, detail: object = {}) => {
    const said = both(TourneyPage, page({ cards: [{ ...main, sets: [], label: null, ...change }], ...detail }));
    return [said.en, said.es].map((text) => text.split('start.gg.')[1].replace(/\s+/g, ' '));
  };

  it('TOUR-list: all of them first, then each series with its tournaments, last day, record and rate', () => {
    const view = { rebuilding: false, all: entry(null, 51), series: [entry('cup', 9), entry('one', 1)] };
    const said = both(TourneyList, { view, sort: 'recent', picked: '', onsort: none, onpick: none });
    expect(said.en).toBe('Your series Recent\nSets\nWin %\nAll tournaments51 tournaments · 2 series 12-22 35%\nThe Cup9 tournaments · Dec 17 12-22 35%\nThe Cup1 tournament · Dec 17 12-22 35%');
    expect(said.es).toBe('Tus series Recientes\nSets\n% victorias\nTodos los torneos51 torneos · 2 series 12-22 35%\nThe Cup9 torneos · 17 dic 12-22 35%\nThe Cup1 torneo · 17 dic 12-22 35%');
  });

  it('TOUR-split TOUR-page: the record, the best result and the three parts, shorter on a phone', () => {
    const split = { all: total(3, 3), main: total(0, 2), side: total(3, 1) };
    const said = () => both(TourneyPage, page({ split, best: 33, cards: [] }));
    const { en, es } = said();
    expect(en.replace(/\s+/g, ' ')).toBe('The Cup 3-3Sets 50%Win rate 6-6Games 33rdBest result All3-350% Main bracket0-20% Redemption bracket3-175% Counts the sets JournalKO has. Results from start.gg.');
    expect(es.replace(/\s+/g, ' ')).toBe('The Cup 3-3Sets 50%% victorias 6-6Partidas 33ºMejor resultado Todo3-350% Bracket principal0-20% Redemption bracket3-175% Cuenta los sets que tiene JournalKO. Resultados de start.gg.');
    phone.current = true;
    const small = said();
    phone.current = false;
    expect(small.en).toMatch(/Main0-2[^]*Redemption3-1/);
    expect(small.es).toMatch(/Principal0-2[^]*Redemption3-1/);
    expect(both(TourneyPage, page()).en).not.toMatch(/Main bracket3|Best result/);
  });

  it('TOUR-sofar: where they finished of how many, or so far, or only the record', () => {
    const words = { en: '', es: '' };
    [words.en, words.es] = cards({});
    expect(words).toEqual({ en: expect.stringMatching(/33rdof 58/), es: expect.stringMatching(/33ºde 58/) });
    const [soFar, porAhora] = cards({ finished: false, placement: 9 });
    expect([soFar, porAhora], 'TOUR-sofar: an entrants count for a place that is not final').toEqual([expect.stringMatching(/9thso far/), expect.stringMatching(/9ºpor ahora/)]);
    expect(soFar).not.toContain('58');
    expect(cards({ entrants: null })[0]).not.toMatch(/of|so far/);
    expect(cards({ placement: null, finished: false })[0]).not.toMatch(/th|so far|58/);
    expect([1, 2, 3, 4, 11, 12, 13, 21, 112].map(en.placeOf)).toEqual(['1st', '2nd', '3rd', '4th', '11th', '12th', '13th', '21st', '112th']);
  });

  it('TOUR-card: gold and the names a card says', () => {
    const { body } = render(TourneyPage, { props: page({ cards: [side, { ...main, placement: 3 }] }) as never });
    expect(body.match(/<article class="card[^"]*"/g)!.map((tag) => / gold/.test(tag))).toEqual([false, true]);
    expect(body.replace(/<[^>]+>/g, ' ')).toMatch(/#59\s+Redemption bracket[^]*#59\s+Main bracket[^]*2-1\s+Bo \+ Cy\s+Grand Final \+ Reset/);
    const mixed = cards({ label: { kind: 'event', name: 'Oct 9' } }, { key: null })[0];
    expect(mixed).toMatch(/The Cup ?#59 ?Oct 9/);
    expect(cards({ tourney: 'The Cup' }, { key: null })[0].match(/The Cup/g)).toHaveLength(1);
  });

  it('TOUR-nav: the box leads to its page while there is a tab, and a tile to its set with the series picked', () => {
    const box = (props: object) => words(TourneyTotal, { name: 'The Cup', total: total(1, 0), ...props });
    expect(box({ onsee: none })).toContain('See each one ›');
    expect(box({})).not.toContain('See each one');
    expect(historySource).toContain("onsee(series?.key ?? '', $state.snapshot(filter))");
    expect(appSource).toContain('onsee={tournaments.there ? seeTourneys : undefined}');
    expect(tournamentsSource, 'TOUR-nav: a set without its series').toContain('onhistory({ filter: { lobby: modeOf({ key }) }, seriesId })');
  });

  it('TOUR-icon: start.gg is not told where the picture is shown', () => {
    const icon = (src: string | null) => render(TourneyIcon, { props: { src, px: 46 } }).body;
    expect(icon('https://images.start.gg/a.png')).toMatch(/<img (?=[^>]*src="https:\/\/images\.start\.gg\/a-optimized\.png")(?=[^>]*referrerpolicy="no-referrer")(?=[^>]*loading="lazy")(?=[^>]*alt="")/);
    expect(icon(null)).not.toContain('<img');
    expect(icon(null)).toContain('<svg');
  });

  it('TOUR-empty: a page that cannot be read says so in the words the window gate looks for', () => {
    expect([en.tourneysUnreadable, es.tourneysUnreadable]).toEqual([expect.stringContaining('could not be read'), expect.stringContaining('No se pudo leer')]);
  });
});

describe('SGG: start.gg in Profile', () => {
  const button = createRawSnippet((label: () => string) => ({ render: () => `<button>${label()}</button>` }));
  const box = (startgg: object | null, failed = false, more: object = {}) => {
    const { en, es } = both(StartggBox, { startgg, failed, button, onconnect: none, onleave: none, ...more });
    return { en: en.replace(/ +/g, ' '), es: es.replace(/ +/g, ' ') };
  };
  const found = { profile: 'start.gg/user/0a1b2c3d', sets: 38, tourneys: 9, looking: false, trouble: false };

  it('SGG-link: what connecting does, and a link that is no profile', () => {
    expect(box(null)).toEqual({
      en: 'Your tournament sets get marked with the tournament and the round.\nConnect\nTournament data from start.gg',
      es: 'Tus sets de torneo se marcan con el torneo y la ronda.\nConectar\nDatos de torneos de start.gg',
    });
    expect(render(StartggBox, { props: { startgg: null, failed: false, button, onconnect: none, onleave: none } }).body).toContain('placeholder="Link de tu perfil de start.gg"');
    expect(box(null, true).en).toContain('\nThat isn’t a start.gg profile. Open yours on start.gg and copy its link.\n');
    expect(box(null, true).es).toContain('\nEse no es un perfil de start.gg. Abre el tuyo en start.gg y copia el link.\n');
    const unknown = { profile: 'start.gg/user/', sets: 0, tourneys: 0, looking: false, trouble: false, unknown: true };
    expect(box(unknown)).toEqual(box(null, true));
  });

  it('WSG-box: the app says what goes online, where a profile is asked for', () => {
    const { en, es } = box(null, false, { app: true });
    expect(en).toContain('\nConnect\nIt sends your profile link to journalko.com, which asks start.gg for your tournament sets. The Tournaments tab loads pictures from start.gg, which can see your IP address. Your journal stays on this PC.\n');
    expect(es).toContain('\nConectar\nManda el link de tu perfil a journalko.com, que le pide a start.gg tus sets de torneo. La pestaña Torneos carga imágenes desde start.gg, que puede ver tu dirección IP. Tu diario se queda en esta PC.\n');
    expect(box(found, false, { app: true })).toEqual(box(found));
  });

  it('WSG-both: the app and the web say that they have one connection', () => {
    expect(box(found, false, { app: true, shared: true }).en).toContain('\nConnected here and on journalko.com.\n');
    expect(box(found, false, { app: true, shared: true }).es).toContain('\nConectado aquí y en journalko.com.\n');
    expect(box(found, false, { shared: true }).en).toContain('\nConnected here and in your Windows app.\n');
    expect(box(found, false, { shared: true }).es).toContain('\nConectado aquí y en tu app de Windows.\n');
    expect(box(null, false, { shared: true })).toEqual(box(null));
  });

  it('SGG-first SGG-other SGG-down: what it found, and what it is doing', () => {
    expect(box(found)).toEqual({
      en: 'start.gg/user/0a1b2c3d\n38 sets in 9 tournaments Disconnect\nTournament data from start.gg',
      es: 'start.gg/user/0a1b2c3d\n38 sets en 9 torneos Desconectar\nDatos de torneos de start.gg',
    });
    const says = (change: object) => {
      const { en, es } = box({ ...found, ...change });
      return [en, es].map((text) => text.split('\n')[1].replace(/ (Disconnect|Desconectar)$/, ''));
    };
    expect(says({ sets: 1, tourneys: 1 })).toEqual(['1 set in 1 tournament', '1 set en 1 torneo']);
    expect(says({ sets: 0 })).toEqual(['No sets matched yet.', 'Ningún set coincide todavía.']);
    expect(says({ sets: 0, looking: true })).toEqual(['Looking…', 'Buscando…']);
    expect(says({ sets: 0, trouble: true })).toEqual(['Can’t reach start.gg. Trying again later.', 'No se puede conectar con start.gg. Se intentará más tarde.']);
    expect(says({ trouble: true })[0]).toMatch(/^38 sets in 9 tournaments ?Can’t reach/);
  });

  it('SGG-link: where the site has no key there is no box', () => {
    const me = { state: 'ready', email: '', riotId: 'A#B', connectedAtMs: NOW, shell: null, rebuilding: false, profile: sharing, import: null, checkedAtMs: null, pcs: [], training: false, rev: 1 };
    const profile = (change: object) => words(Profile, { me: { ...me, ...change }, nowMs: NOW, busy: false, onpress: none, onchoose: none, onshare: none, onopen: none, onabout: none, linkFailed: false, onunlink: none });
    expect(profile({})).not.toContain('start.gg');
    expect(profile({ startgg: null })).toContain('\nstart.gg\n');
    const pc = { id: '1', name: 'PC', seenAtMs: NOW };
    const shared = 'Connected here and in your Windows app.';
    expect(profile({ startgg: { ...found, shared: true }, pcs: [pc] })).toContain(shared);
    expect(profile({ startgg: { ...found, shared: false }, pcs: [pc] })).not.toContain(shared);
    expect(profile({ startgg: { ...found, shared: true }, pcs: [] }), 'unlinked since').not.toContain(shared);
  });
});

describe('TRN-rivals: Rivals by mode', () => {
  const menu = (() => {}) as never;
  const listProps = { rivals: [], under: 0, sort: 'games' as const, search: '', picked: null, all: false, onsort: none, onsearch: none, onpick: none, onall: none, everyone: false, emptyMode: null, menu };
  const list = (props: object) => both(RivalList, { ...listProps, ...props });

  it('RIV-search: a list made again shows the search it is filtered by', () => {
    const box = (search: string) => /<input class="search[^>]*>/.exec(render(RivalList, { props: { ...listProps, search } }).body)![0];
    expect(box('tuco')).toContain('value="tuco"');
    expect(box('')).toContain('value=""');
    expect(rivalsSource).toMatch(/<RivalList\s[^]*?\{search\}/);
  });

  it('TRN-rivals: tournaments show everyone, with no switch', () => {
    expect(list({})).toMatchObject({ en: expect.stringContaining('5+ games'), es: expect.stringContaining('5+') });
    const tourneys = list({ everyone: true, all: true, emptyMode: 'No sets in this mode.' });
    expect(tourneys.en).toContain('everyone you met');
    expect(tourneys.es).toContain('todos tus rivales');
    expect(tourneys.en).not.toContain('5+');
    expect(tourneys.en).toContain('No sets in this mode.');
    expect(list({ under: 3, emptyMode: 'No sets in this mode.' }).en).toContain('No opponent with 5 games yet.');
  });

  it('TRN-rivals: the line over the name says the mode', () => {
    const detail = { id: 'b', name: 'Bo', faces: [], firstAtMs: at(9, 8), lastAtMs: at(12, 1), sets: '0-0', setsPct: null, setsWin: null, games: '0-0', gamesPct: null, gamesWin: null, setsPlayed: '0', gamesPlayed: '0', steps: [], stepsTotal: 0, theirTeams: [], myTeams: [], setsRows: [], setsTotal: 0, empty: true };
    const panel = (props: object) => both(RivalPanel, { detail, range: 'all', onrange: none, onopen: none, onall: none, modeName: 'Cup', ...props });
    expect(panel({}).en).toContain('Rival · first met Sep 8 · last Dec 1');
    expect(panel({ mode: 'series:cup' }).en).toContain('Cup · First met Sep 8 · last Dec 1');
    expect(panel({ mode: 'series:cup' }).es).toContain('Cup · Primer set 8 sep · último 1 dic');
    expect(panel({ mode: 'series:cup' }).en).toContain('No sets in this mode.');
    expect(panel({ mode: 'series:cup', range: '7d' }).en).toContain('No sets against Bo in the last 7 days.');
  });
});

describe('DEMO-start: the demo’s own words', () => {
  // The demo is a build mode: its components are loaded again, in it.
  async function demo() {
    vi.stubEnv('MODE', 'demo');
    vi.resetModules();
    const [outside, importBox, lang, server] = await Promise.all([
      import('./Outside.svelte'), import('./ImportBox.svelte'), import('../lib/i18n/lang.svelte'), import('svelte/server'),
    ]);
    vi.unstubAllEnvs();
    const both = (component: Component<any>, props: Record<string, unknown>) => {
      lang.language.current = 'en';
      const en = words(component, props, server.render);
      lang.language.current = 'es';
      return { en, es: words(component, props, server.render) };
    };
    return { both, Outside: outside.default, ImportBox: importBox.default };
  }
  const connect: Me = { state: 'connect', email: '', riotId: 'YourName#DEMO' };

  it('DEMO-start: the Connect card says it is a demo, and how the real one signs in', async () => {
    const { both, Outside } = await demo();
    expect(both(Outside, { me: connect, left: false, notConnected: null, busy: false, onconnect: none })).toEqual({
      en: `Connect your games\nThis is a demo with made-up games. Nothing you do here is saved.\nOnce this is open to everyone, you’ll sign in here with your Riot account. JournalKO doesn’t save any games until you connect.\nIf you share, other players can see your main team, stats, characters and last 20 sets. You can change this later in Profile.\nIf you keep it private, your name and the score can still show on sets other players share, but not your stats.\nConnect and share\nKeep it private\nBy connecting, you accept the Terms\n.\nWhat’s kept and how to delete it\n${NOTICES.en}`,
      es: `Conecta tus partidas\nEsto es una demo con partidas inventadas. Nada de lo que hagas aquí se guarda.\nCuando esto abra para todos, aquí vas a entrar con tu cuenta de Riot. JournalKO no guarda ninguna partida hasta que te conectas.\nSi compartes, otros jugadores pueden ver tu equipo main, tus stats, tus personajes y tus últimos 20 sets. Puedes cambiarlo después en Perfil.\nSi lo dejas privado, tu nombre y el marcador pueden salir en sets que otros jugadores comparten, pero no tus stats.\nConectar y compartir\nDejarlo privado\nAl conectar, aceptas los Términos\n.\nQué se guarda y cómo borrarlo\n${NOTICES.es}`,
    });
  });

  it('DEMO-start: its import says it takes seconds', async () => {
    const { both, ImportBox } = await demo();
    const props = (progress: Import | null) => ({ progress, nowMs: NOW, busy: false, onpress: none });
    expect(both(ImportBox, props(null)).en).toContain('keeps going if you close this page. In this demo it takes a few seconds.');
    expect(both(ImportBox, props({ ...running, minutesLeft: 0 }))).toEqual({
      en: '312 of 1,000 games\nFrom Sep 18 up to Oct 2. In this demo it takes a few seconds.\nPause',
      es: '312 de 1,000 partidas\nDel 18 sep al 2 oct. En esta demo tarda unos segundos.\nPausar',
    });
  });

  it('DEMO-start: the top bar says the games are made up', () => {
    expect(webSource).toContain("import.meta.env.MODE === 'demo' ? t().web.demoNote : checkedLabel(");
  });
});
