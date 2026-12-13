import { tick } from 'svelte';

// A list and the page of one of its rows, on a phone: opening one starts at its top, and going back
// puts the list where it was.
export function oneAtATime() {
  let opened = $state(false);
  let listAt = 0;

  async function show(page: boolean, scroll: number) {
    opened = page;
    await tick();
    window.scrollTo(0, scroll);
  }

  const open = (fromList = true) => {
    if (!opened) listAt = fromList ? window.scrollY : 0;
    return show(true, 0);
  };
  const back = () => show(false, listAt);
  const leave = () => show(false, 0);

  return {
    get opened() {
      return opened;
    },
    // `fromList` is false when it was opened from another screen: its list was not scrolled yet.
    open,
    back,
    // To another screen.
    leave,
    // As it was. `reloaded`: its screen was left meanwhile, so the list is not where it was.
    undo(page: boolean, reloaded: boolean) {
      if (page === opened) return;
      if (page) open(false);
      else if (reloaded) leave();
      else back();
    },
  };
}
