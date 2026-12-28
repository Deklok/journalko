import { latest } from './latest';
import type { Banner, HistoryFilter, HistoryPage, HistoryRow, SetTotal } from './types';

export type ListState = {
  rows: HistoryRow[];
  nextBefore: number | null;
  banner: Banner | null;
  rebuilding: boolean;
  loaded: boolean;
  failed: boolean;
  // The last first page's, and the mode it was read in. It stays while another filter's is asked for.
  total: SetTotal | null;
  mode?: string;
};

type Fetch = (before: number | undefined, filter: HistoryFilter) => Promise<HistoryPage>;

export function isFiltered(f: HistoryFilter): boolean {
  return Boolean(f.opponent?.trim() || f.opponentId || f.result || f.lobby || f.character);
}

// `lang`: the language the rows are worded in. A switch restarts the list at its first page, so no
// row stays in the old words. `anyPage`: every change can be in a row of any page, not only other marks.
export function historyList(fetch: Fetch, publish: (s: ListState) => void, lang = 'en', anyPage = false) {
  let s: ListState = { rows: [], nextBefore: null, banner: null, rebuilding: false, loaded: false, failed: false, total: null };
  let filter: HistoryFilter = {};
  let loadingMore = false;
  let marks: number | null = null;
  // The bracket sets are others than when the rows were read: one can be in a row of any page.
  let whole = false;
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
      whole = false;
      set({ rows: page.rows, nextBefore: page.nextBefore, banner: page.banner, rebuilding: page.rebuilding, loaded: true, total: page.total, mode: filter.lobby });
    } catch {
      if (wanted()) set({ failed: true, total: null });
    }
  }

  // A new first page replaces the rows it covers; rows from later pages stay where they are.
  async function reload() {
    const wanted = firsts.start();
    mores.stop();
    loadingMore = false;
    try {
      const page = { ...(await fetch(undefined, filter)) };
      const oldest = s.rows.at(-1)?.startedAtMs;
      while ((whole || anyPage) && wanted() && oldest !== undefined && page.nextBefore !== null && oldest < page.nextBefore) {
        const next = await fetch(page.nextBefore, filter);
        page.rows = [...page.rows, ...next.rows];
        page.nextBefore = next.nextBefore;
      }
      if (!wanted()) return;
      whole = false;
      const limit = page.nextBefore;
      const older = limit === null ? [] : s.rows.filter((r) => r.startedAtMs < limit);
      set({
        rows: [...page.rows, ...older],
        nextBefore: older.length === 0 ? page.nextBefore : s.nextBefore,
        banner: page.banner,
        rebuilding: page.rebuilding,
        total: page.total,
        mode: filter.lobby,
        failed: false,
        loaded: true,
      });
    } catch {
      if (wanted() && !s.loaded) set({ failed: true });
    }
  }

  // What the journal's marks are now: with others, every page on screen is read again.
  function marked(now: number) {
    if (marks !== null && marks !== now) {
      whole = true;
      reload();
    }
    marks = now;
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

  return { first, reload, marked, more, setFilter, switched, stop, filter: () => filter };
}
