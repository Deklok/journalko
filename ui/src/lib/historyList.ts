// The history list's pages under a filter, without the screen: what is loaded, what is still being
// asked for, and which answers are too late to count. History.svelte draws what it publishes.
import { latest } from './latest';
import type { Banner, HistoryFilter, HistoryPage, HistoryRow } from './types';

export type ListState = {
  rows: HistoryRow[];
  nextBefore: number | null;
  banner: Banner | null;
  rebuilding: boolean;
  loaded: boolean;
  failed: boolean;
};

type Fetch = (before: number | undefined, filter: HistoryFilter) => Promise<HistoryPage>;

// A blank search is no filter.
export function isFiltered(f: HistoryFilter): boolean {
  return Boolean(f.opponent?.trim() || f.opponentId || f.result || f.lobby || f.character);
}

// `lang`: the language the rows are worded in. A switch restarts the list at its first page, so no
// row stays in the old words.
export function historyList(fetch: Fetch, publish: (s: ListState) => void, lang = 'en') {
  let s: ListState = { rows: [], nextBefore: null, banner: null, rebuilding: false, loaded: false, failed: false };
  let filter: HistoryFilter = {};
  let loadingMore = false;
  // Answers can arrive out of order: only the newest first-page read counts, and a read of an
  // older page is dropped once a first page has been asked for after it (a filter change too).
  const firsts = latest();
  const mores = latest();

  const set = (patch: Partial<ListState>) => {
    s = { ...s, ...patch };
    publish(s);
  };

  async function first() {
    const wanted = firsts.start();
    mores.stop();
    loadingMore = false;
    set({ failed: false });
    try {
      const page = await fetch(undefined, filter);
      if (!wanted()) return;
      set({ rows: page.rows, nextBefore: page.nextBefore, banner: page.banner, rebuilding: page.rebuilding, loaded: true });
    } catch {
      if (wanted()) set({ failed: true });
    }
  }

  // A new first page replaces the rows it covers; rows from later pages stay where they are.
  async function reload() {
    const wanted = firsts.start();
    mores.stop();
    loadingMore = false;
    try {
      const page = await fetch(undefined, filter);
      if (!wanted()) return;
      const limit = page.nextBefore;
      const older = limit === null ? [] : s.rows.filter((r) => r.startedAtMs < limit);
      set({
        rows: [...page.rows, ...older],
        nextBefore: older.length === 0 ? page.nextBefore : s.nextBefore,
        banner: page.banner,
        rebuilding: page.rebuilding,
        failed: false,
        loaded: true,
      });
    } catch {
      if (wanted() && !s.loaded) set({ failed: true });
    }
  }

  async function more() {
    if (loadingMore || s.nextBefore === null) return;
    loadingMore = true;
    const wanted = mores.start();
    try {
      const page = await fetch(s.nextBefore, filter);
      if (!wanted()) return;
      const have = new Set(s.rows.map((r) => r.seriesId));
      set({ rows: [...s.rows, ...page.rows.filter((r) => !have.has(r.seriesId))], nextBefore: page.nextBefore });
    } catch {
      // The sentinel asks again the next time it scrolls into view.
    } finally {
      if (wanted()) loadingMore = false;
    }
  }

  // Empties the list and reads from the newest set under the new filter.
  function setFilter(f: HistoryFilter) {
    filter = f;
    set({ rows: [], nextBefore: null, loaded: false, failed: false });
    return first();
  }

  // Emptied first, like a filter change: a reload that overtakes this read (the app's own
  // journal-changed on a switch) then has no old-language rows to keep.
  function switched(to: string) {
    if (to === lang) return;
    lang = to;
    set({ rows: [], nextBefore: null, loaded: false, failed: false });
    return first();
  }

  function stop() {
    firsts.stop();
    mores.stop();
  }

  return { first, reload, more, setFilter, switched, stop, filter: () => filter };
}
