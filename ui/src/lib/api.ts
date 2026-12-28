import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Lang } from './i18n/lang.svelte';
import { WEB, inApp, noApp, view } from './transport';
import { localDays, trainingWindow } from './when';
import type {
  AboutInfo,
  Bracket,
  CharacterDetail,
  CharactersView,
  CharSort,
  HistoryFilter,
  HistoryPage,
  HomeView,
  LabSessionsPage,
  LinkInfo,
  PastGames,
  Range,
  RivalDetail,
  RivalSort,
  RivalsView,
  SetDetail,
  ShellView,
  StartggInfo,
  StartupView,
  TeamRow,
  TournamentDetail,
  TournamentsView,
  TourneySort,
  TrainingView,
} from './types';

// The account every data call is for. `null` means "the one that played last": what the first shell
// call asks for, before the window has pinned an account (see account.ts).
let account: string | null = null;

export function useAccount(id: string | null): void {
  account = id;
}

export function historyPage(before?: number, filter?: HistoryFilter): Promise<HistoryPage> {
  return view('history_page', { account, before: before ?? null, filter: filter ?? null });
}

export async function shellView(): Promise<ShellView> {
  if (inApp()) return invoke<ShellView>('shell_view', { account });
  if (WEB) return (await import('../web/session.svelte')).shellView();
  if (import.meta.env.DEV) return (await import('../dev/mock')).shellView(account);
  return noApp();
}

export async function dismissFirstStartNotice(): Promise<void> {
  if (inApp()) return invoke<void>('dismiss_first_start_notice');
  if (import.meta.env.DEV) return (await import('../dev/mock')).dismissFirstStartNotice();
  return noApp();
}

export async function sendFeedback(message: string): Promise<void> {
  if (inApp()) return invoke<void>('send_feedback', { message });
  if (import.meta.env.DEV) return (await import('../dev/mock')).sendFeedback(message);
  return noApp();
}

export async function dismissTrouble(id: string): Promise<void> {
  if (inApp()) return invoke<void>('dismiss_trouble', { id });
  if (import.meta.env.DEV) return (await import('../dev/mock')).dismissTrouble(id);
  return noApp();
}

export async function installUpdate(): Promise<void> {
  if (inApp()) return invoke<void>('install_update');
  if (import.meta.env.DEV) return (await import('../dev/mock')).installUpdate();
  return noApp();
}

export async function dismissUpdate(): Promise<void> {
  if (inApp()) return invoke<void>('dismiss_update');
  if (import.meta.env.DEV) return (await import('../dev/mock')).dismissUpdate();
  return noApp();
}

// The answer arrives as `update-changed`.
export async function checkForUpdates(): Promise<void> {
  if (inApp()) return invoke<void>('check_for_updates');
  if (import.meta.env.DEV) return (await import('../dev/mock')).checkForUpdates();
  return noApp();
}

export async function aboutInfo(): Promise<AboutInfo> {
  if (inApp()) return invoke<AboutInfo>('about_info');
  if (import.meta.env.DEV) return (await import('../dev/mock')).aboutInfo();
  return noApp();
}

export async function linkInfo(): Promise<LinkInfo> {
  if (inApp()) return invoke<LinkInfo>('link_info');
  if (import.meta.env.DEV) return (await import('../dev/mock')).linkInfo();
  return noApp();
}

// Opens the browser on the question. `onLinkChanged` hears how it goes on.
export async function linkPc(): Promise<LinkInfo> {
  if (inApp()) return invoke<LinkInfo>('link_pc');
  if (import.meta.env.DEV) return (await import('../dev/mock')).linkPc();
  return noApp();
}

export async function cancelLink(): Promise<LinkInfo> {
  if (inApp()) return invoke<LinkInfo>('cancel_link');
  if (import.meta.env.DEV) return (await import('../dev/mock')).cancelLink();
  return noApp();
}

export async function unlinkPc(): Promise<LinkInfo> {
  if (inApp()) return invoke<LinkInfo>('unlink_pc');
  if (import.meta.env.DEV) return (await import('../dev/mock')).unlinkPc();
  return noApp();
}

export async function startggInfo(): Promise<StartggInfo> {
  if (inApp()) return invoke<StartggInfo>('startgg_info');
  if (import.meta.env.DEV) return (await import('../dev/mock')).startggInfo();
  return noApp();
}

// Refused with `not a profile` when the link leads to none.
export async function connectStartgg(link: string): Promise<StartggInfo> {
  if (inApp()) return invoke<StartggInfo>('connect_startgg', { link });
  if (import.meta.env.DEV) return (await import('../dev/mock')).connectStartgg(link);
  return noApp();
}

export async function leaveStartgg(): Promise<StartggInfo> {
  if (inApp()) return invoke<StartggInfo>('leave_startgg');
  if (import.meta.env.DEV) return (await import('../dev/mock')).leaveStartgg();
  return noApp();
}

export function onStartggChanged(cb: () => void): () => void {
  return onEvent('startgg-changed', cb);
}

export function onLinkChanged(cb: () => void): () => void {
  return onEvent('link-changed', cb);
}

export function onPastGames(cb: (past?: PastGames) => void): () => void {
  return onEvent('past-games', cb);
}

export function onUpdateChanged(cb: () => void): () => void {
  return onEvent('update-changed', cb);
}

// The tray's Report a bug… was clicked: on a request (and once at start, for a window the click
// created), `cb` hears whether to open the dialog. True once per click.
export function onFeedbackRequested(cb: () => void): () => void {
  return onEvent('feedback-requested', cb);
}

export async function takeFeedbackRequest(): Promise<boolean> {
  if (inApp()) return invoke<boolean>('take_feedback_request');
  return false;
}

export function onAboutRequested(cb: () => void): () => void {
  return onEvent('about-requested', cb);
}

export async function takeAboutRequest(): Promise<boolean> {
  if (inApp()) return invoke<boolean>('take_about_request');
  return false;
}

export function setDetail(seriesId: string): Promise<SetDetail | null> {
  return view('set_detail', { seriesId });
}

// Whether it was done.
export async function notThisOne(bracketSet: number, undo = false): Promise<boolean> {
  if (inApp()) return invoke('mark_startgg', { bracketSet, undo }).then(() => true, () => false);
  return WEB && (await import('../web/session.svelte')).press('startgg', undo ? { undo: bracketSet } : { remove: bracketSet });
}

// Merge pressed on a set with the one before or after it, or Split on a merged set (`withId` left out). Whether it was done.
export async function mergeSets(seriesId: string, withId?: string): Promise<boolean> {
  if (inApp()) return invoke('merge_sets', { seriesId, with: withId ?? null }).then(() => true, () => false);
  return WEB && (await import('../web/session.svelte')).press('merge', withId ? { series: seriesId, with: withId } : { series: seriesId });
}

export function homeView(now: Date = new Date()): Promise<HomeView> {
  return view('home_view', { account, window: localDays(now) });
}

export function teamList(): Promise<TeamRow[]> {
  return view('team_list', { account });
}

export async function setMainTeam(team: string): Promise<void> {
  if (inApp()) return invoke<void>('set_main_team', { account, team });
  if (WEB) return (await import('../web/session.svelte')).setMainTeam(team);
  if (import.meta.env.DEV) return (await import('../dev/mock')).setMainTeam(team);
  return noApp();
}

export function charactersView(sort: CharSort, mode?: string): Promise<CharactersView> {
  return view('characters_view', { account, sort, mode });
}

export function characterDetail(slug: string, range: Range, mode?: string): Promise<CharacterDetail | null> {
  return view('character_detail', { account, slug, range, mode });
}

export function rivalsView(sort: RivalSort, all: boolean, search?: string, mode?: string): Promise<RivalsView> {
  return view('rivals_view', { account, sort, all, search: search ?? null, mode });
}

export function rivalDetail(id: string, range: Range, mode?: string): Promise<RivalDetail | null> {
  return view('rival_detail', { account, id, range, mode });
}

export function trainingView(range: Range, year: number, month: number, now: Date = new Date()): Promise<TrainingView> {
  return view('training_view', { account, range, window: trainingWindow(now, year, month) });
}

export function labSessionsPage(before?: number): Promise<LabSessionsPage> {
  return view('lab_sessions_page', { account, before: before ?? null });
}

export async function startupView(): Promise<StartupView> {
  if (inApp()) return invoke<StartupView>('startup_view');
  if (import.meta.env.DEV) return (await import('../dev/mock')).startupView();
  return noApp();
}

export async function setStartup(on: boolean): Promise<StartupView> {
  if (inApp()) return invoke<StartupView>('set_startup', { on });
  if (import.meta.env.DEV) return (await import('../dev/mock')).startupView();
  return noApp();
}

export async function dismissPastGames(): Promise<void> {
  if (inApp()) return invoke<void>('dismiss_past_games', { account });
  if (import.meta.env.DEV) return (await import('../dev/mock')).dismissPastGames();
  return noApp();
}

export async function dismissStartupNotice(): Promise<StartupView> {
  if (inApp()) return invoke<StartupView>('dismiss_startup_notice');
  if (import.meta.env.DEV) return (await import('../dev/mock')).startupView();
  return noApp();
}

// Outside the app nothing emits events: in a browser these are told here that the journal changed.
const browserChanged = new Set<() => void>();

export function journalChanged(): void {
  browserChanged.forEach((cb) => cb());
}

export async function setLanguage(lang: Lang): Promise<void> {
  if (inApp()) return invoke<void>('set_language', { lang });
  if (WEB || import.meta.env.DEV) {
    // The screens read their words again, once the window has switched its own.
    setTimeout(journalChanged, 0);
    return;
  }
  return noApp();
}

export function onJournalChanged(cb: () => void): () => void {
  if (!inApp() && (WEB || import.meta.env.DEV)) {
    browserChanged.add(cb);
    return () => browserChanged.delete(cb);
  }
  return onEvent('journal-changed', cb);
}

export function onStatusChanged(cb: () => void): () => void {
  return onEvent('status-changed', cb);
}

export function onStartupChanged(cb: () => void): () => void {
  return onEvent('startup-changed', cb);
}

function onEvent<T>(name: string, cb: (payload?: T) => void): () => void {
  if (!inApp()) return () => {};
  let off: (() => void) | null = null;
  let stopped = false;
  listen<T>(name, (event) => cb(event.payload))
    .then((un) => {
      if (stopped) {
        un();
        return;
      }
      off = un;
      // A change made before the listener existed is never announced: read once now.
      cb();
    })
    .catch(() => {});
  return () => {
    stopped = true;
    off?.();
  };
}

export function tournamentsView(sort: TourneySort): Promise<TournamentsView> {
  return view('tournaments_view', { account, sort });
}

// `series`: null for all of them.
export function tournamentDetail(series: string | null, bracket: Bracket | null): Promise<TournamentDetail | null> {
  return view('tournament_detail', { account, series, bracket });
}
