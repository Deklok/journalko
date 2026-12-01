import type { Words } from './i18n/en';
import type { AboutInfo } from './types';

// Shown as selectable text: the app has no way to open a browser.
export const SOURCE_ADDRESS = 'github.com/Deklok/journalko';
export const PAGE_ADDRESS = 'journalko.pages.dev';

export function checkButton(info: AboutInfo, asking: boolean, w: Words): { label: string; disabled: boolean } | null {
  if (!info.canUpdate) return null;
  const busy = asking || info.checking;
  return { label: busy ? w.checkingForUpdates : w.checkForUpdates, disabled: busy };
}

export function checkResult(info: AboutInfo, askFailed: boolean, w: Words): string | null {
  if (info.found) return w.updateReady(info.found);
  if (askFailed || info.lastResult === 'failed') return w.aboutFailed;
  if (info.lastResult === 'newest') return w.aboutNewest;
  return null;
}
