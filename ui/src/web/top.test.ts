import { describe, expect, it } from 'vitest';
import { render } from 'svelte/server';
import type { Outcome } from '../lib/types';
import type { PublicProfile, PublicRow } from './public';
import PublicPage from './PublicPage.svelte';
import { lastSets, layout, type Layout } from './top';

const totals = (sets: string, gamesRecord: string) => ({ sets, setsPct: '50%', setsWin: 50, gamesRecord, gamesPct: '50%', gamesWin: 50, played: '9h' });
const TEAM = totals('52-29', '300-200');
const OVERALL = totals('71-44', '389-318');
const face = (slug: string, name: string) => ({ slug, name });
const ekko = face('ekko', 'Ekko');
const row = (outcome: Outcome, i = 0): PublicRow => ({
  id: String(i), startedAtMs: 1_760_000_000_000 - i, score: [2, 1], outcome, games: 3, unscored: 0, lobby: 'Private', lobbyKind: 'private',
  theirFaces: [ekko], theirNames: ['Vexa'], myFaces: [ekko], swap: false, line: 'wlw',
});
const team = { faces: [face('lux', 'Lux'), face('thresh', 'Thresh')], fuse: '2X Assist' };
const characters = [{ face: face('vi', 'Vi'), games: '790', share: 100 }, { face: face('jinx', 'Jinx'), games: '741', share: 94 }];

// `T`/`t`: the main team with and without its numbers; `o`verall, `c`haracters, `s`ets.
function shared(parts: string): PublicProfile {
  const has = (part: string) => parts.includes(part);
  return {
    riotId: 'Kairo#DEMO',
    mainTeam: has('T') ? { ...team, totals: TEAM } : has('t') ? team : undefined,
    overall: has('o') ? OVERALL : undefined,
    characters: has('c') ? characters : undefined,
    sets: has('s') ? { rows: [row('win'), row('loss', 1), row('win', 2)], nextBefore: null } : undefined,
  };
}

// Every combination but nothing at all: lead, numbers, the bar of overall ones, characters; `!` marked, `^` nothing under the top.
const EVERY: Record<string, string> = {
  Tocs: 'team team bar tiles', Toc: 'team team bar cards', Tos: 'team team bar none', To: 'team team bar none',
  Tcs: 'team team - tiles', Tc: 'team team - cards', Ts: 'team team - none', T: 'team team - none ^',
  tocs: 'team overall! - tiles', toc: 'team overall! - cards', tos: 'team overall! - none', to: 'team overall! - none ^',
  tcs: 'team last - tiles', tc: 'team none - cards', ts: 'team last - none', t: 'team none - none ^',
  ocs: 'most overall! - tiles', oc: 'most overall! - cards', os: 'none overall - none', o: 'none overall - none ^',
  cs: 'most last - tiles', c: 'most none - cards', s: 'none last - none',
};
const said = (l: Layout) => `${l.lead} ${l.nums}${l.marked ? '!' : ''} ${l.overallBar ? 'bar' : '-'} ${l.chars}${l.tall ? ' ^' : ''}`;

function page(profile: PublicProfile): string {
  return render(PublicPage, { props: { riotId: profile.riotId, start: profile, onback: () => {}, onset: () => {} } }).body.replace(/<!--.*?-->/g, '');
}
const count = (body: string, what: string) => body.split(what).length - 1;

describe('TOP: what goes where on a shared profile', () => {
  it('TOP-all: the 23 combinations', () => {
    expect(Object.keys(EVERY)).toHaveLength(23);
    expect(Object.fromEntries(Object.keys(EVERY).map((parts) => [parts, said(layout(shared(parts)))]))).toEqual(EVERY);
    for (const parts of Object.keys(EVERY)) expect(layout(shared(parts)).empty, parts).toBe(false);
  });

  it('TOP-all: each shared part is there once, and one that isn’t leaves nothing', () => {
    for (const parts of Object.keys(EVERY)) {
      const body = page(shared(parts));
      const has = (part: string) => Number(parts.includes(part));
      const numbers = (won: string, lost: string) => new RegExp(`>${won}</span>-<span[^>]*>${lost}<`, 'g');
      expect({
        team: count(body, '★ Main team'), teamNumbers: (body.match(numbers('52', '29')) ?? []).length,
        overall: (body.match(numbers('71', '44')) ?? []).length, characters: count(body, '790 games'), sets: count(body, 'data-series='),
        nothing: count(body, 'Nothing to show yet.'),
      }, parts).toEqual({ team: has('T') || has('t'), teamNumbers: has('T'), overall: has('o'), characters: has('c'), sets: 3 * has('s'), nothing: 0 });
    }
  });

  it('TOP-who: the main team, else the most played character, else nobody', () => {
    const art = (parts: string) => [...page(shared(parts)).split('</header>')[0].matchAll(/busts\/(\w+)\.webp/g)].map((m) => m[1]);
    expect([art('Tocs'), art('tc'), art('ocs'), art('c'), art('os'), art('s')]).toEqual([['lux', 'thresh'], ['lux', 'thresh'], ['vi'], ['vi'], [], []]);
    const most = page(shared('ocs')).split('</header>')[0];
    expect([count(most, 'Most played'), count(most, '790')]).toEqual([1, 0]);
  });

  it('JUG-main: a team of one has one picture and no plus', () => {
    const body = page({ ...shared('T'), mainTeam: { faces: [face('warwick', 'Warwick')], fuse: 'Juggernaut', totals: TEAM } });
    expect(count(body, 'busts/')).toBe(1);
    expect(body).toMatch(/<h3[^>]*>Warwick<\/h3>/);
  });

  it('TOP-numbers: overall numbers under someone’s picture say so', () => {
    const top = (parts: string) => count(page(shared(parts)).split('</header>')[0], 'Overall');
    expect([top('tocs'), top('oc'), top('os'), top('Tocs')]).toEqual([1, 1, 0, 0]);
  });

  it('TOP-numbers: the last sets count wins and losses, twenty at most, a draw for neither', () => {
    const outcomes: Outcome[] = ['win', 'loss', 'even', 'none', 'win'];
    expect(lastSets(outcomes.map(row))).toEqual({ won: '2', lost: '1', results: outcomes });
    expect(lastSets(Array.from({ length: 100 }, (_, i) => row(i < 20 ? 'win' : 'loss', i)))).toMatchObject({ won: '20', lost: '0' });
    const body = (n: number) => page({ riotId: 'Kairo#DEMO', sets: { rows: Array.from({ length: n }, (_, i) => row('win', i)), nextBefore: null } });
    expect([body(5).includes('Last 5 sets'), body(1).includes('Last set<'), body(30).includes('Last 20 sets')]).toEqual([true, true, true]);
  });

  it('TOP-chars: big cards for six when no set is shown, tiles for the rest and beside sets', () => {
    const many = { ...shared('c'), characters: Array.from({ length: 8 }, (_, i) => ({ ...characters[0], share: 100 - i, games: i === 7 ? '1' : '1,750' })) };
    const under = (profile: PublicProfile) => page(profile).split('</header>')[1];
    expect([count(under(many), 'busts/'), count(under(many), 'faces/')]).toEqual([6, 2]);
    const beside = under({ ...many, sets: shared('s').sets });
    expect([count(beside, 'busts/'), count(beside, 'faces/vi')]).toEqual([0, 8]);
    expect([count(beside, '1,750 games'), count(beside, '>1 game<'), count(beside, '--share: 93%')]).toEqual([7, 1, 1]);
  });

  it('TOP-empty: nothing in what is shared is not a claim about the player', () => {
    const none = { riotId: 'Kairo#DEMO' };
    for (const profile of [none, { ...none, characters: [], sets: { rows: [], nextBefore: null } }, { ...none, overall: totals('0-0', '0-0'), characters: [] }]) {
      expect(layout(profile)).toMatchObject({ lead: 'none', nums: 'none', chars: 'none', empty: true });
      expect(page(profile)).toContain('Nothing to show yet.');
    }
    expect(layout({ ...none, overall: totals('0-0', '1-1') }), 'only draws').toMatchObject({ nums: 'overall', empty: false });
  });
});
