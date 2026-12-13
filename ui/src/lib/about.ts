import type { Words } from './i18n/en';
import type { AboutInfo, LinkInfo } from './types';

// Shown as selectable text: the app has no way to open a browser.
export const SOURCE_ADDRESS = 'github.com/Deklok/journalko';
export const PAGE_ADDRESS = 'journalko.pages.dev';

// Not shown to everyone while the web version is invite-only.
const CLICKS_FOR_LINK = 5;

// A link there is, or was asked for, shows always.
export function showsLink(link: LinkInfo, versionClicks: number): boolean {
  return link.canLink && (versionClicks >= CLICKS_FOR_LINK || link.state !== 'none' || link.failed !== null);
}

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
