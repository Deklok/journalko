import { describe, expect, it } from 'vitest';
import { en } from './i18n/en';
import { es } from './i18n/es';
import { PAGE_ADDRESS, SOURCE_ADDRESS, checkButton, checkResult } from './about';
import type { AboutInfo } from './types';
import card from '../components/DialogCard.svelte?raw';
import dialog from '../components/AboutDialog.svelte?raw';
import topBar from '../components/TopBar.svelte?raw';
import app from '../App.svelte?raw';

const info = (over: Partial<AboutInfo> = {}): AboutInfo => ({
  version: '1.0.0',
  canUpdate: true,
  checking: false,
  lastResult: 'none',
  found: null,
  ...over,
});

describe('About', () => {
  it('ABOUT-words: the panel says the agreed words', () => {
    expect([en.aboutTitle, en.aboutVersion('1.0.0'), en.checkForUpdates, en.license]).toEqual([
      'About JournalKO',
      'Version 1.0.0',
      'Check for updates',
      'License: GPL-3.0',
    ]);
    expect(es.aboutTitle).toBe('Acerca de JournalKO');
    expect([SOURCE_ADDRESS, PAGE_ADDRESS]).toEqual(['github.com/Deklok/journalko', 'journalko.pages.dev']);
  });

  // The README holds the same texts; a test outside ui/ compares them, because the README is not under ui/.
  it("ABOUT-words: the English About shows Riot's two notices word for word", () => {
    expect(en.aboutNotices.map((n) => n.text.slice(0, 40))).toEqual([
      "JournalKO isn't endorsed by Riot Games a",
      "JournalKO was created under Riot Games' ",
    ]);
    for (const notice of en.aboutNotices) expect(notice.original).toBeNull();
  });

  it("ABOUT-words: the Spanish About shows both notices translated and then Riot's English", () => {
    expect(es.aboutNotices).toHaveLength(2);
    expect(es.aboutNotices.map((n) => n.original), "the Spanish About must keep Riot's English").toEqual(en.aboutNotices.map((n) => n.text));
    expect(dialog).toContain('{notice.original}');
  });

  it('ABOUT-check: the button asks, waits while checking and is hidden on a copy that cannot update', () => {
    expect(checkButton(info(), false, en)).toEqual({ label: 'Check for updates', disabled: false });
    expect(checkButton(info({ checking: true }), false, en)).toEqual({ label: 'Checking for updates...', disabled: true });
    expect(checkButton(info(), true, en), 'waits while the ask is on its way').toEqual({ label: 'Checking for updates...', disabled: true });
    expect(checkButton(info({ canUpdate: false }), false, en), 'hidden on a copy that cannot update').toBeNull();
    expect(dialog).toContain('onclick={check}');
  });

  it('ABOUT-check: the result line says up to date, found or failed', () => {
    expect(checkResult(info(), false, en)).toBeNull();
    expect(checkResult(info({ lastResult: 'newest' }), false, en)).toBe('You have the newest version.');
    expect(checkResult(info({ found: '1.0.1' }), false, en)).toBe('JournalKO 1.0.1 is ready.');
    expect(checkResult(info({ lastResult: 'failed' }), false, en)).toBe("Couldn't check. Try again later.");
    expect(checkResult(info(), true, en), 'an ask that failed says so').toBe("Couldn't check. Try again later.");
    expect(checkResult(info({ lastResult: 'newest' }), false, es)).toBe('Tienes la versión más nueva.');
  });

  it('ABOUT-open: the top bar button and the tray request open the panel', () => {
    expect(topBar).toContain('onclick={onabout}><span>{t().about}</span>');
    expect(app).toContain('onabout={() => (aboutOpen = true)}');
    expect(app).toContain('onAboutRequested(trayAbout)');
    expect(app).toMatch(/\{:else if aboutOpen\}<AboutDialog/);
  });

  it('ABOUT-open: Escape in a dialog does not reach the screen behind it', () => {
    expect(card).toContain("if (ev.key === 'Escape') ev.stopPropagation();");
    expect(card).toContain('onkeydown={keydown}');
  });
});
