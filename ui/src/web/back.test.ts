import { describe, expect, it } from 'vitest';
import { standing, stepsOf } from './back';
import type { Me } from './server';

// A browser tab: `went` is the page before the site.
function tab(entries: { state: unknown; address: string }[] = [{ state: null, address: '/app/' }]) {
  let at = entries.length - 1;
  let heard: (ev: { state: unknown }) => void = () => {};
  const asked: number[] = [];
  const t = {
    left: false,
    get address() {
      return entries[at].address;
    },
    get length() {
      return entries.length;
    },
    page: {
      history: {
        scrollRestoration: 'auto' as ScrollRestoration,
        pushState(state: unknown, _: string, address?: string | URL | null) {
          entries.splice(++at, entries.length, { state, address: String(address) });
        },
        replaceState(state: unknown, _: string, address?: string | URL | null) {
          entries[at] = { state, address: String(address) };
        },
        go: (by?: number) => void asked.push(by ?? 0),
      },
      location: {
        get pathname() {
          return entries[at].address;
        },
        search: '',
        hash: '',
      },
      addEventListener: (_: 'popstate', on: typeof heard) => void (heard = on),
    },
    // The browser gets round to what it was asked.
    settle() {
      for (let by = asked.shift(); by !== undefined; by = asked.shift()) {
        if (at + by < 0) t.left = true;
        else if (entries[at + by]) {
          at += by;
          heard({ state: entries[at].state });
        }
      }
    },
    press(by = -1) {
      asked.push(by);
      t.settle();
    },
  };
  return t;
}

// The screens: what is on screen, and everything that was.
function site(t = tab()) {
  let screen = 'home';
  const steps = stepsOf(t.page, 'this load', (address) => (screen = `shows ${address}`));
  return {
    t,
    steps,
    get screen() {
      return screen;
    },
    open(next: string, address?: string) {
      const was = screen;
      screen = next;
      steps.add(() => (screen = was), address);
    },
  };
}

describe('back', () => {
  it('BACK-steps: each thing opened is one entry, with the address it has', () => {
    const s = site();
    s.open('a set');
    s.open('a profile', '/u/Bo-LAN');
    expect(s.t.length).toBe(3);
    expect(s.t.address).toBe('/u/Bo-LAN');
  });

  it('BACK-undo: Back undoes the last thing opened, then the one before', () => {
    const s = site();
    s.open('a set');
    s.open('characters');
    s.t.press();
    expect(s.screen).toBe('a set');
    s.t.press();
    expect(s.screen).toBe('home');
    expect(s.t.left).toBe(false);
  });

  it('BACK-undo: two at once, from the browser’s own list', () => {
    const s = site();
    s.open('a set');
    s.open('characters');
    s.t.press(-2);
    expect(s.screen).toBe('home');
  });

  it('BACK-undo: Forward does nothing, and the next Back still works', () => {
    const s = site();
    s.open('a set');
    s.open('characters');
    s.t.press();
    s.t.press(1);
    expect(s.screen).toBe('a set');
    s.t.press();
    expect(s.screen).toBe('home');
  });

  it('BACK-leave: with nothing left to undo, Back leaves the site', () => {
    const s = site();
    s.open('a set');
    s.t.press();
    s.t.press();
    expect(s.t.left).toBe(true);
  });

  it('BACK-leave: what was opened before a reload is skipped, unless it has an address of its own', () => {
    const before = (address: string, depth: number) => ({ state: { run: 'an earlier load', depth }, address });
    const same = site(tab([before('/app/', 0), before('/app/', 1), before('/app/', 2)]));
    same.t.press();
    expect(same.t.left).toBe(true);

    const other = site(tab([before('/app/', 0), before('/u/Bo-LAN', 1), before('/app/', 2)]));
    other.open('a set');
    other.t.press();
    expect(other.screen).toBe('home');
    other.t.press();
    expect(other.screen).toBe('shows /u/Bo-LAN');
    expect(other.t.left).toBe(false);
    other.t.press();
    expect(other.screen).toBe('shows /app/');
  });

  it('BACK-leave: Back and Forward between an address opened before a reload and the one after it', () => {
    const before = (address: string, depth: number) => ({ state: { run: 'an earlier load', depth }, address });
    const s = site(tab([before('/app/', 0), before('/u/Bo-LAN', 1)]));
    s.t.press();
    expect(s.screen).toBe('shows /app/');
    s.t.press(1);
    expect(s.screen).toBe('shows /u/Bo-LAN');
    s.t.press();
    expect(s.screen).toBe('shows /app/');
  });

  it('BACK-button: the page’s own Back does the same, once however fast it is pressed', () => {
    const s = site();
    s.open('a set');
    s.open('characters');
    s.steps.back(() => {});
    s.steps.back(() => {});
    s.t.settle();
    expect(s.screen).toBe('a set');
    s.steps.back(() => {});
    s.t.settle();
    expect(s.screen).toBe('home');
  });

  it('BACK-button: with no step to undo, it closes what is open', () => {
    const s = site();
    let closed = false;
    s.steps.back(() => (closed = true));
    s.t.settle();
    expect([closed, s.t.left]).toEqual([true, false]);
  });

  it('BACK-clear: what is on screen stays, and the next Back leaves', () => {
    const s = site();
    s.open('a set');
    s.open('a profile', '/u/Bo-LAN');
    s.steps.clear();
    s.t.settle();
    expect([s.screen, s.t.address, s.t.left]).toEqual(['a profile', '/u/Bo-LAN', false]);
    s.t.press();
    expect([s.screen, s.t.left]).toEqual(['a profile', true]);
  });

  it('BACK-clear: something opened before the browser got round to it still goes back', () => {
    const s = site();
    s.open('a set');
    s.steps.clear();
    s.open('characters');
    s.t.settle();
    s.t.press();
    expect([s.screen, s.t.left]).toEqual(['a set', false]);
  });

  it('BACK-clear: someone who disconnected or was signed out has nothing to go back to', () => {
    const ready = { state: 'ready' } as Me;
    expect(standing(ready, null)).toBe(true);
    expect(standing(ready, 'unreachable')).toBe(true);
    expect(standing(ready, 'signed-out')).toBe(false);
    expect(standing({ state: 'connect', email: '', riotId: '' }, null)).toBe(false);
    expect(standing(null, null)).toBe(false);
  });
});
