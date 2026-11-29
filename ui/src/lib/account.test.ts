import { describe, expect, it } from 'vitest';
import { initialAccount, lastPlayed, showPicker, step, type AccountState } from './account';
import type { AccountRow } from './types';
import { setLanguage } from './i18n/lang.svelte';

const row = (id: string): AccountRow => ({ id, label: id, name: id, tag: 'NA', lastPlayedMs: 0 });
const on = (current: string, switches = 0): AccountState => ({ current, switches });

describe('account machine', () => {
  it('pins the account of the first shell answer', () => {
    expect(step(initialAccount, { t: 'shell', account: 'a', ids: ['a', 'b'] })).toEqual(on('a'));
  });

  it('never jumps by itself: the other account played meanwhile', () => {
    expect(step(on('a'), { t: 'shell', account: 'b', ids: ['b', 'a'] })).toEqual(on('a'));
  });

  it('a pick moves to that account and counts a switch', () => {
    expect(step(on('a'), { t: 'pick', id: 'b' })).toEqual(on('b', 1));
  });

  it('picking the account on screen changes nothing', () => {
    const a = on('a', 3);
    expect(step(a, { t: 'pick', id: 'a' })).toBe(a);
  });

  it('a vanished account falls back to the one the shell answered for', () => {
    expect(step(on('a'), { t: 'shell', account: 'b', ids: ['b'] })).toEqual(on('b', 1));
  });

  it('the account with no id becoming a real one is the same data: no switch', () => {
    // The journal learned whose it is. Nothing on screen belongs to anyone else, so nothing is rebuilt.
    expect(step(on(''), { t: 'shell', account: 'x', ids: ['x'] })).toEqual(on('x'));
    expect(step(on('', 2), { t: 'shell', account: 'x', ids: ['x', 'y'] })).toEqual(on('x', 2));
  });

  it('an answer that lists no accounts changes nothing: the journal is being rebuilt', () => {
    const a = on('a', 1);
    expect(step(a, { t: 'shell', account: '', ids: [] })).toBe(a);
  });

  it('an empty journal stays where it is', () => {
    const empty = on('');
    expect(step(empty, { t: 'shell', account: '', ids: [] })).toBe(empty);
    expect(step(initialAccount, { t: 'shell', account: '', ids: [] })).toEqual(on(''));
  });
});

describe('the picker', () => {
  it('shows only with two or more accounts', () => {
    expect(showPicker([])).toBe(false);
    expect(showPicker([row('a')])).toBe(false);
    expect(showPicker([row('a'), row('b')])).toBe(true);
  });

  it('says when an account last played', () => {
    const now = Date.UTC(2026, 10, 25, 18, 0);
    expect(lastPlayed(Date.UTC(2026, 10, 25, 3, 0), now, 'UTC')).toBe('Today');
    expect(lastPlayed(Date.UTC(2026, 10, 24, 23, 0), now, 'UTC')).toBe('Nov 24');
    expect(lastPlayed(Date.UTC(2025, 11, 31, 12, 0), now, 'UTC')).toBe('Dec 31 2025');
  });
});

describe('I18N-dates: lastPlayed in Spanish', () => {
  it('I18N-dates: today reads Hoy, another day its date', () => {
    const now = Date.UTC(2026, 10, 25, 12, 0);
    setLanguage('es');
    try {
      expect(lastPlayed(Date.UTC(2026, 10, 25, 3, 0), now, 'UTC')).toBe('Hoy');
      expect(lastPlayed(Date.UTC(2026, 10, 24, 23, 0), now, 'UTC')).toBe('24 nov');
    } finally {
      setLanguage('en');
    }
  });
});
