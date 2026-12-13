// The browser's Back undoes what was last opened here. Every step is one entry of the browser's history
// and a way to undo it; with none left, Back leaves the site.

import type { Me, Trouble } from './server';

type Page = {
  history: Pick<History, 'pushState' | 'replaceState' | 'go' | 'scrollRestoration'>;
  location: Pick<Location, 'pathname' | 'search' | 'hash'>;
  addEventListener(type: 'popstate', heard: (ev: { state: unknown }) => void): void;
};
type Mark = { run: string; depth: number };

export type Steps = ReturnType<typeof stepsOf>;

// `run` is new at every load. `show` is told the address when Back reaches one that isn't on screen.
export function stepsOf(page: Page, run: string, show: (address: string) => void = () => {}) {
  let steps: { undo: () => void; address: string }[] = [];
  // Asked of the browser, which answers later. A second press meanwhile would undo two.
  let going = false;
  // The address to keep while the browser walks back over steps that were cleared.
  let clearing: string | null = null;

  const here = () => page.location.pathname + page.location.search + page.location.hash;
  let bottom = here();
  const mark = (depth: number): Mark => ({ run, depth });
  const push = (depth: number, address: string) => page.history.pushState(mark(depth), '', address);

  function settle(address: string) {
    bottom = address;
    page.history.replaceState(mark(0), '', address);
  }

  // The screens put their own scroll back.
  page.history.scrollRestoration = 'manual';
  settle(bottom);

  page.addEventListener('popstate', ({ state }) => {
    going = false;
    if (clearing !== null) {
      settle(clearing);
      clearing = null;
      steps.forEach((step, i) => push(i + 1, step.address));
      return;
    }
    const at = state as Mark | null;
    const depth = at?.run === run ? at.depth : 0;
    if (depth > steps.length) {
      // Forward: what was undone isn't kept, so it stays where it is.
      page.history.go(steps.length - depth);
      return;
    }
    while (steps.length > depth) steps.pop()!.undo();
    if (at?.run === run && (depth > 0 || here() === bottom)) return;
    // An entry from before a reload, or reached from one. With the same address there is nothing to see at it.
    const address = here();
    const seen = address === bottom;
    settle(address);
    if (seen) page.history.go(-1);
    else show(address);
  });

  return {
    // What is on screen has another address now.
    settle,
    add(undo: () => void, address: string = here()) {
      steps.push({ undo, address });
      if (clearing === null) push(steps.length, address);
    },
    // For the page's own Back: `otherwise` when no step brought them here.
    back(otherwise: () => void) {
      if (steps.length === 0) otherwise();
      else if (!going) {
        going = true;
        page.history.go(-1);
      }
    },
    // What is on screen stays; the way back to it goes.
    clear() {
      if (steps.length === 0) return;
      clearing = here();
      page.history.go(-steps.length);
      steps = [];
    },
  };
}

// Whether the screens the steps lead back to are still theirs to see.
export function standing(me: Me | null, trouble: Trouble | null): boolean {
  return me?.state === 'ready' && trouble !== 'signed-out';
}
