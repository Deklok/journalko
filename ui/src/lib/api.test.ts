import { beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from './api';
import source from './api.ts?raw';
import * as mock from '../dev/mock';
import { view } from './transport';
import { localDays, trainingWindow } from './when';

vi.mock('./transport', async (original) => ({ ...(await original<object>()), view: vi.fn() }));

const NOW = new Date(2026, 10, 8, 12);
const account = 'me';

// Every typed read function, and the one call it must become.
const READS: [call: () => Promise<unknown>, name: string, args: Record<string, unknown>][] = [
  [() => api.historyPage(5), 'history_page', { account, before: 5, filter: null }],
  [() => api.historyPage(undefined, { result: 'win' }), 'history_page', { account, before: null, filter: { result: 'win' } }],
  [() => api.setDetail('s1'), 'set_detail', { seriesId: 's1' }],
  [() => api.homeView(NOW), 'home_view', { account, window: localDays(NOW) }],
  [() => api.teamList(), 'team_list', { account }],
  [() => api.charactersView('games'), 'characters_view', { account, sort: 'games' }],
  [() => api.characterDetail('lux', '7d'), 'character_detail', { account, slug: 'lux', range: '7d' }],
  [() => api.trainingView('all', 2026, 10, NOW), 'training_view', { account, range: 'all', window: trainingWindow(NOW, 2026, 10) }],
  [() => api.labSessionsPage(), 'lab_sessions_page', { account, before: null }],
  [() => api.rivalsView('sets', true), 'rivals_view', { account, sort: 'sets', all: true, search: null }],
  [() => api.tournamentsView('sets'), 'tournaments_view', { account, sort: 'sets' }],
  [() => api.tournamentDetail(null, 'side'), 'tournament_detail', { account, series: null, bracket: 'side' }],
  [() => api.rivalDetail('r1', '30d'), 'rival_detail', { account, id: 'r1', range: '30d' }],
];

// What only this shell has: each reaches the app by its own command.
const SHELL = [
  'about_info', 'cancel_link', 'check_for_updates', 'connect_startgg', 'dismiss_first_start_notice', 'dismiss_past_games', 'dismiss_startup_notice', 'dismiss_trouble', 'dismiss_update',
  'install_update', 'leave_startgg', 'link_info', 'link_pc', 'mark_startgg', 'merge_sets', 'send_feedback', 'set_language', 'set_main_team', 'set_startup', 'shell_view',
  'startgg_info', 'startup_view', 'take_about_request', 'take_feedback_request', 'unlink_pc',
];

const called = (what: string) => [...source.matchAll(new RegExp(`\\b${what}(?:<[^(]*>)?\\(\\s*'(\\w+)'`, 'g'))].map((m) => m[1]).sort();

describe('ONE-seam: the typed functions and the transport', () => {
  beforeEach(() => {
    vi.mocked(view).mockReset();
    api.useAccount(account);
  });

  for (const [call, name, args] of READS) {
    it(`ONE-seam: ${name} ${JSON.stringify(args)} goes through the transport`, async () => {
      const answer = {};
      vi.mocked(view).mockResolvedValue(answer);
      expect(await call()).toBe(answer);
      expect(vi.mocked(view).mock.calls).toEqual([[name, args]]);
    });
  }

  it('ONE-seam: every read is in the list above, and only shell commands skip the transport', () => {
    expect(called('view')).toEqual([...new Set(READS.map(([, name]) => name))].sort());
    expect(called('invoke')).toEqual(SHELL);
  });

  it('ONE-seam: the preview answers every view the app does', async () => {
    vi.stubGlobal('window', { location: { hash: '' } });
    for (const [, name, args] of READS) expect(await mock.view(name, args), name).toBeDefined();
    await expect(mock.view('nothing', {})).rejects.toThrow('unknown view nothing');
    vi.unstubAllGlobals();
  });
});
