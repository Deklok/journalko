// How this build reaches its data. The screens never know: they call the typed functions in `api.ts`.
import { invoke } from '@tauri-apps/api/core';

// This is the build for the browser: its data comes over HTTP. A constant, so the app's own build drops it.
// The demo is a browser build too, whose site is in the page (`demo/site.ts`).
export const DEMO = import.meta.env.MODE === 'demo';
export const WEB = import.meta.env.MODE === 'web' || DEMO;

export const inApp = () => '__TAURI_INTERNALS__' in window;

export function noApp(): never {
  throw new Error('The journal is only available inside the app.');
}

// One read view, by the name `views::dispatch` (crates/store) knows it by.
export async function view<T>(name: string, args: Record<string, unknown>): Promise<T> {
  if (inApp()) return invoke<T>('view', { name, args });
  if (WEB) return (await import('../web/session.svelte')).view<T>(name, args);
  // Outside the app (plain browser, dev server only) the answers come from sample data.
  if (import.meta.env.DEV) return (await import('../dev/mock')).view<T>(name, args);
  return noApp();
}

// What this build has besides the views. `desktop`: what only a program on the PC knows, such as whether
// the game is running.
export type Caps = { training: boolean; tournaments: boolean; updater: boolean; profile: boolean; desktop: boolean };

export function caps(web = WEB, training = !web, tournaments = false): Caps {
  return { training, tournaments, updater: !web, profile: web, desktop: !web };
}
