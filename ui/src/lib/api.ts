import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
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

function noApp(): never {
  throw new Error('The journal is only available inside the app.');
}

export async function historyPage(before?: number, filter?: HistoryFilter): Promise<HistoryPage> {
  if (inApp()) return invoke<HistoryPage>('history_page', { before: before ?? null, filter: filter ?? null });
  // Outside the app (plain browser, dev server only) the answers come from sample data.
  if (import.meta.env.DEV) return (await import('../dev/mock')).historyPage(before, filter);
  return noApp();
}

export async function shellView(): Promise<ShellView> {
  if (inApp()) return invoke<ShellView>('shell_view');
  if (import.meta.env.DEV) return (await import('../dev/mock')).shellView();
  return noApp();
}

// The first-start notice's `Got it`. A failure is thrown; the window closes the notice anyway.
export async function dismissFirstStartNotice(): Promise<void> {
  if (inApp()) return invoke<void>('dismiss_first_start_notice');
  if (import.meta.env.DEV) return (await import('../dev/mock')).dismissFirstStartNotice();
  return noApp();
}

export async function setDetail(seriesId: string): Promise<SetDetail | null> {
  if (inApp()) return invoke<SetDetail | null>('set_detail', { seriesId });
  if (import.meta.env.DEV) return (await import('../dev/mock')).setDetail(seriesId);
  return noApp();
}

// Home as of now, with today and this week in the PC's own time zone.
export async function homeView(now: Date = new Date()): Promise<HomeView> {
  const window = localDays(now);
  if (inApp()) return invoke<HomeView>('home_view', { window });
  if (import.meta.env.DEV) return (await import('../dev/mock')).homeView();
  return noApp();
}

export async function teamList(): Promise<TeamRow[]> {
  if (inApp()) return invoke<TeamRow[]>('team_list');
  if (import.meta.env.DEV) return (await import('../dev/mock')).teamList();
  return noApp();
}

export async function setMainTeam(team: string): Promise<void> {
  if (inApp()) return invoke<void>('set_main_team', { team });
  if (import.meta.env.DEV) return (await import('../dev/mock')).setMainTeam(team);
  return noApp();
}

export async function charactersView(sort: CharSort): Promise<CharactersView> {
  if (inApp()) return invoke<CharactersView>('characters_view', { sort });
  if (import.meta.env.DEV) return (await import('../dev/mock')).charactersView(sort);
  return noApp();
}

export async function characterDetail(slug: string, range: Range): Promise<CharacterDetail | null> {
  if (inApp()) return invoke<CharacterDetail | null>('character_detail', { slug, range });
  if (import.meta.env.DEV) return (await import('../dev/mock')).characterDetail(slug, range);
  return noApp();
}

export async function rivalsView(sort: RivalSort, all: boolean, search?: string): Promise<RivalsView> {
  if (inApp()) return invoke<RivalsView>('rivals_view', { sort, all, search: search ?? null });
  if (import.meta.env.DEV) return (await import('../dev/mock')).rivalsView(sort, all, search);
  return noApp();
}

export async function rivalDetail(id: string, range: Range): Promise<RivalDetail | null> {
  if (inApp()) return invoke<RivalDetail | null>('rival_detail', { id, range });
  if (import.meta.env.DEV) return (await import('../dev/mock')).rivalDetail(id, range);
  return noApp();
}

// Training in a range, with this week and the shown month (`month` 0-based) in the PC's time zone.
export async function trainingView(range: Range, year: number, month: number, now: Date = new Date()): Promise<TrainingView> {
  const window = trainingWindow(now, year, month);
  if (inApp()) return invoke<TrainingView>('training_view', { range, window });
  if (import.meta.env.DEV) return (await import('../dev/mock')).trainingView(range, window);
  return noApp();
}

// "All N sessions", 50 at a time, newest first.
export async function labSessionsPage(before?: number): Promise<LabSessionsPage> {
  if (inApp()) return invoke<LabSessionsPage>('lab_sessions_page', { before: before ?? null });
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

export function onJournalChanged(cb: () => void): () => void {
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
