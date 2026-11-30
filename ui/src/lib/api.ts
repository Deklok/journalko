import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Lang } from './i18n/lang.svelte';
import { localDays, trainingWindow } from './when';
import type {
  CharacterDetail,
  CharactersView,
  CharSort,
  HistoryFilter,
  HistoryPage,
  HomeView,
  LabSessionsPage,
  Range,
  RivalDetail,
  RivalSort,
  RivalsView,
  SetDetail,
  ShellView,
  StartupView,
  TeamRow,
  TrainingView,
} from './types';

const inApp = () => '__TAURI_INTERNALS__' in window;

// The account every data call is for. `null` means "the one that played last": what the first shell
// call asks for, before the window has pinned an account (see account.ts).
let account: string | null = null;

export function useAccount(id: string | null): void {
  account = id;
}

function noApp(): never {
  throw new Error('The journal is only available inside the app.');
}

export async function historyPage(before?: number, filter?: HistoryFilter): Promise<HistoryPage> {
  if (inApp()) return invoke<HistoryPage>('history_page', { account, before: before ?? null, filter: filter ?? null });
  // Outside the app (plain browser, dev server only) the answers come from sample data.
  if (import.meta.env.DEV) return (await import('../dev/mock')).historyPage(before, filter);
  return noApp();
}

export async function shellView(): Promise<ShellView> {
  if (inApp()) return invoke<ShellView>('shell_view', { account });
  if (import.meta.env.DEV) return (await import('../dev/mock')).shellView(account);
  return noApp();
}

// The first-start notice's `Got it`. A failure is thrown; the window closes the notice anyway.
export async function dismissFirstStartNotice(): Promise<void> {
  if (inApp()) return invoke<void>('dismiss_first_start_notice');
  if (import.meta.env.DEV) return (await import('../dev/mock')).dismissFirstStartNotice();
  return noApp();
}

// Sends a bug report. A failure is thrown as the app's FeedbackError.
export async function sendFeedback(message: string): Promise<void> {
  if (inApp()) return invoke<void>('send_feedback', { message });
  if (import.meta.env.DEV) return (await import('../dev/mock')).sendFeedback(message);
  return noApp();
}

// The strip's ×: the app keeps that reason (by its id) hidden for the rest of its run.
export async function dismissTrouble(id: string): Promise<void> {
  if (inApp()) return invoke<void>('dismiss_trouble', { id });
  if (import.meta.env.DEV) return (await import('../dev/mock')).dismissTrouble(id);
  return noApp();
}

// The update strip's `Install and restart`: the app installs through the same path as the tray.
export async function installUpdate(): Promise<void> {
  if (inApp()) return invoke<void>('install_update');
  if (import.meta.env.DEV) return (await import('../dev/mock')).installUpdate();
  return noApp();
}

// The update strip's ×: the app keeps the offer hidden for a day.
export async function dismissUpdate(): Promise<void> {
  if (inApp()) return invoke<void>('dismiss_update');
  if (import.meta.env.DEV) return (await import('../dev/mock')).dismissUpdate();
  return noApp();
}

// The update offer changed (found, moved to a newer version, installing, gone).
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

export async function setDetail(seriesId: string): Promise<SetDetail | null> {
  if (inApp()) return invoke<SetDetail | null>('set_detail', { seriesId });
  if (import.meta.env.DEV) return (await import('../dev/mock')).setDetail(seriesId);
  return noApp();
}

// Home as of now, with today and this week in the PC's own time zone.
export async function homeView(now: Date = new Date()): Promise<HomeView> {
  const window = localDays(now);
  if (inApp()) return invoke<HomeView>('home_view', { account, window });
  if (import.meta.env.DEV) return (await import('../dev/mock')).homeView();
  return noApp();
}

export async function teamList(): Promise<TeamRow[]> {
  if (inApp()) return invoke<TeamRow[]>('team_list', { account });
  if (import.meta.env.DEV) return (await import('../dev/mock')).teamList();
  return noApp();
}

export async function setMainTeam(team: string): Promise<void> {
  if (inApp()) return invoke<void>('set_main_team', { account, team });
  if (import.meta.env.DEV) return (await import('../dev/mock')).setMainTeam(team);
  return noApp();
}

export async function charactersView(sort: CharSort): Promise<CharactersView> {
  if (inApp()) return invoke<CharactersView>('characters_view', { account, sort });
  if (import.meta.env.DEV) return (await import('../dev/mock')).charactersView(sort);
  return noApp();
}

export async function characterDetail(slug: string, range: Range): Promise<CharacterDetail | null> {
  if (inApp()) return invoke<CharacterDetail | null>('character_detail', { account, slug, range });
  if (import.meta.env.DEV) return (await import('../dev/mock')).characterDetail(slug, range);
  return noApp();
}

export async function rivalsView(sort: RivalSort, all: boolean, search?: string): Promise<RivalsView> {
  if (inApp()) return invoke<RivalsView>('rivals_view', { account, sort, all, search: search ?? null });
  if (import.meta.env.DEV) return (await import('../dev/mock')).rivalsView(sort, all, search);
  return noApp();
}

export async function rivalDetail(id: string, range: Range): Promise<RivalDetail | null> {
  if (inApp()) return invoke<RivalDetail | null>('rival_detail', { account, id, range });
  if (import.meta.env.DEV) return (await import('../dev/mock')).rivalDetail(id, range);
  return noApp();
}

// Training in a range, with this week and the shown month (`month` 0-based) in the PC's time zone.
export async function trainingView(range: Range, year: number, month: number, now: Date = new Date()): Promise<TrainingView> {
  const window = trainingWindow(now, year, month);
  if (inApp()) return invoke<TrainingView>('training_view', { account, range, window });
  if (import.meta.env.DEV) return (await import('../dev/mock')).trainingView(range, window);
  return noApp();
}

// "All N sessions", 50 at a time, newest first.
export async function labSessionsPage(before?: number): Promise<LabSessionsPage> {
  if (inApp()) return invoke<LabSessionsPage>('lab_sessions_page', { account, before: before ?? null });
  if (import.meta.env.DEV) return (await import('../dev/mock')).labSessionsPage(before);
  return noApp();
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

export async function dismissStartupNotice(): Promise<StartupView> {
  if (inApp()) return invoke<StartupView>('dismiss_startup_notice');
  if (import.meta.env.DEV) return (await import('../dev/mock')).startupView();
  return noApp();
}

// Outside the app nothing emits events; a language switch in the preview stands in for the app's
// `journal-changed`, so the screens read their words again.
const previewChanged = new Set<() => void>();

// The language switch: the app switches this run (tray included) and stores it for the next start.
export async function setLanguage(lang: Lang): Promise<void> {
  if (inApp()) return invoke<void>('set_language', { lang });
  if (import.meta.env.DEV) {
    // After the window has switched its own words, as the app's event arrives after the answer.
    setTimeout(() => previewChanged.forEach((cb) => cb()), 0);
    return;
  }
  return noApp();
}

export function onJournalChanged(cb: () => void): () => void {
  if (!inApp() && import.meta.env.DEV) {
    previewChanged.add(cb);
    return () => previewChanged.delete(cb);
  }
  return onEvent('journal-changed', cb);
}

// The tray status text changed (Watching, Game running, Fetching results, Problem: ...).
export function onStatusChanged(cb: () => void): () => void {
  return onEvent('status-changed', cb);
}

// The start-with-Windows switch changed: the start-up check finished, or the tray or the window
// moved the switch.
export function onStartupChanged(cb: () => void): () => void {
  return onEvent('startup-changed', cb);
}

function onEvent(name: string, cb: () => void): () => void {
  if (!inApp()) return () => {};
  let off: (() => void) | null = null;
  let stopped = false;
  listen(name, cb)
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
