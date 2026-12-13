// The language the UI is worded in: one reactive value every word reads, so a switch repaints at once
// (no remount: filters and scroll stay). A switch made in this window wins (it outlives a reload,
// while the app's injected language is the one the window was opened in); then the app's injected
// language; the dev preview takes `#lang=es`; otherwise English.
import { WEB } from '../transport';
import { en, type Words } from './en';
import { es } from './es';

export type Lang = 'en' | 'es';

function initial(): Lang {
  if (typeof window === 'undefined') return 'en';
  const switched = sessionLang();
  if (switched) return switched;
  const injected = (window as { __JOURNALKO_LANG__?: unknown }).__JOURNALKO_LANG__;
  if (injected === 'en' || injected === 'es') return injected;
  if (WEB && window.navigator.language.startsWith('es')) return 'es';
  return new URLSearchParams(window.location.hash.slice(1)).get('lang') === 'es' ? 'es' : 'en';
}

const SESSION_KEY = 'journalko-lang';

// A browser keeps the choice for the next visit; the app stores it on its own side.
const storage = () => (WEB ? window.localStorage : window.sessionStorage);

function sessionLang(): Lang | null {
  try {
    const kept = storage()?.getItem(SESSION_KEY);
    return kept === 'en' || kept === 'es' ? kept : null;
  } catch {
    // Storage refused: the injected language stands, as it did before any switch.
    return null;
  }
}

export const language = $state({ current: initial() });

// Also marks the page (`<html lang>`) for the browser and screen readers.
export function setLanguage(lang: Lang) {
  language.current = lang;
  if (typeof document !== 'undefined') document.documentElement.lang = lang;
  try {
    if (typeof window !== 'undefined') storage()?.setItem(SESSION_KEY, lang);
  } catch {
    // Storage refused: this run keeps the switch; only a reload of the page would lose it.
  }
}

if (typeof document !== 'undefined') document.documentElement.lang = language.current;

// A switch: the app is told first (its words and the tray follow at once), then the window's own
// words. The app switches even when it cannot store the choice, so a failed call still switches here.
export async function switchLanguage(lang: Lang, tell: (lang: Lang) => Promise<void>) {
  if (lang === language.current) return;
  try {
    await tell(lang);
  } catch {
    // The app logs why; the window follows the choice for this run.
  }
  setLanguage(lang);
}

export function t(): Words {
  return language.current === 'es' ? es : en;
}
