<script lang="ts">
  import { language, t } from '../lib/i18n/lang.svelte';
  import { onMount, untrack, type Snippet } from 'svelte';
  import { dismissStartupNotice, historyPage, onJournalChanged, onStartupChanged, setStartup, startupView } from '../lib/api';
  import { groupByDay } from '../lib/days';
  import { historyList, isFiltered, type ListState } from '../lib/historyList';
  import { latest } from '../lib/latest';
  import { boxOf, stillThere, titled } from '../lib/tourneys';
  import { caps, WEB } from '../lib/transport';
  import { showNotice, turnOff } from '../lib/startup';
  import type { HistoryFilter, ShellView, StartupView } from '../lib/types';
  import { whenSeen } from '../lib/whenSeen';
  import Banner from '../components/Banner.svelte';
  import HistoryFilters from '../components/HistoryFilters.svelte';
  import HistoryRow from '../components/HistoryRow.svelte';
  import Mode from '../components/Mode.svelte';
  import Notice from '../components/Notice.svelte';
  import TourneyTotal from '../components/TourneyTotal.svelte';

  // `onnewest`: the newest set of the list, after every first read (the wide layout opens it when
  // nothing is picked). `preset`: a filter another tab sent (Home's "All N sets", a character's sets);
  // it is applied when it arrives and every filter change after it works as usual.
  let {
    onopen,
    onrival,
    onready,
    onnewest,
    onconnect,
    onsee,
    compact = false,
    picked = null,
    shell,
    preset = null,
    pastGames,
  }: {
    onopen: (seriesId: string) => void;
    onrival: (id: string) => void;
    onready: () => void;
    onnewest: (seriesId: string | null) => void;
    onconnect?: () => void;
    // From the box over the list to that series' page (`''`: all of them), with the filter to come back to.
    onsee?: (series: string, filter: HistoryFilter) => void;
    compact?: boolean;
    picked?: string | null;
    shell: ShellView | null;
    preset?: { filter: HistoryFilter; n: number } | null;
    pastGames: Snippet;
  } = $props();

  const KEY = 'journal.showMine';

  let list: ListState = $state({ rows: [], nextBefore: null, banner: null, rebuilding: false, loaded: false, failed: false, total: null });
  let filter: HistoryFilter = $state(untrack(() => ({ ...(preset?.filter ?? {}) })));
  let presetSeen = untrack(() => preset?.n ?? 0);
  let startup: StartupView | null = $state(null);
  let sentinel: HTMLElement | undefined = $state();
  let section: HTMLElement | undefined = $state();

  const pages = historyList(
    (before, f) => historyPage(before, f),
    (s) => {
      const newestBefore = list.rows[0]?.seriesId ?? null;
      list = s;
      const newest = s.rows[0]?.seriesId ?? null;
      if (s.loaded && newest !== newestBefore) onnewest(newest);
    },
    untrack(() => language.current),
    // There the players' names come in after their sets.
    WEB,
  );
  $effect(() => {
    if (shell) pages.marked(shell.marks ?? 0);
  });
  $effect(() => {
    const lang = language.current;
    untrack(() => pages.switched(lang));
  });

  let groups = $derived(groupByDay(list.rows, list.nextBefore === null, new Date()));
  let filtered = $derived(isFiltered(filter));
  let box = $derived(boxOf(list.total, list.mode, shell?.series));

  export function focusRow(seriesId: string) {
    section
      ?.querySelector<HTMLElement>(`[data-series="${CSS.escape(seriesId)}"]`)
      ?.focus({ preventScroll: true });
  }

  function readShowMine(): boolean {
    try {
      // Opponent only unless the player turned my team on.
      return localStorage.getItem(KEY) === 'true';
    } catch {
      return false;
    }
  }
  let showMine = $state(readShowMine());

  function setShowMine(on: boolean) {
    showMine = on;
    try {
      localStorage.setItem(KEY, String(on));
    } catch {
      // Private mode or no storage: the choice just lasts until the window closes.
    }
  }

  function setFilter(f: HistoryFilter) {
    filter = f;
    pages.setFilter($state.snapshot(f));
  }

  $effect(() => {
    if (shell && !stillThere(filter.lobby, shell.series)) untrack(() => setFilter({ ...filter, lobby: undefined }));
  });

  // Only the newest answer counts: a read started before a switch must not overwrite its result.
  const startups = latest();

  // A failed read hides the notice; the tray switch still works.
  async function loadStartup() {
    const wanted = startups.start();
    try {
      const view = await startupView();
      if (wanted()) startup = view;
    } catch {
      if (wanted()) startup = null;
    }
  }

  // A failed call leaves the notice as it is.
  async function turnOffStartup() {
    const wanted = startups.start();
    try {
      const view = await turnOff(setStartup, dismissStartupNotice);
      if (wanted()) startup = view;
    } catch {
      // The notice stays; the tray shows the switch as it really is.
    }
  }

  async function dismissNotice() {
    const wanted = startups.start();
    try {
      const view = await dismissStartupNotice();
      if (wanted()) startup = view;
    } catch {
      if (wanted()) startup = null;
    }
  }

  $effect(() => {
    list.rows.length;
    return whenSeen(sentinel, () => pages.more());
  });

  $effect(() => {
    const p = preset;
    if (p && p.n !== presetSeen) {
      presetSeen = p.n;
      untrack(() => setFilter({ ...p.filter }));
    }
  });

  onMount(() => {
    const start = isFiltered(filter) ? pages.setFilter($state.snapshot(filter)) : pages.first();
    start.then(() => {
      // Two frames: the first schedules the paint, the second runs after it.
      requestAnimationFrame(() => requestAnimationFrame(() => onready()));
    });
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(pages.reload, 250);
    });
    // Also the first read: the listener reads once as soon as it is registered.
    const offStartup = onStartupChanged(loadStartup);
    return () => {
      pages.stop();
      startups.stop();
      clearTimeout(timer);
      off();
      offStartup();
    };
  });

  const fmt = new Intl.NumberFormat('en-US');
</script>

<section bind:this={section} class:compact>
  {@render pastGames()}
  {#if showNotice(startup)}<Notice text={t().startupText} button={t().turnOff} onbutton={turnOffStartup} onclose={dismissNotice} />{/if}
  <HistoryFilters
    {filter}
    onfilter={setFilter}
    {showMine}
    onshowmine={setShowMine}
    roster={shell?.roster ?? []}
    series={shell?.series}
    {onconnect}
    total={list.total?.sets ?? shell?.sets ?? null}
  />
  {#if box}
    {@const series = box.series}
    <TourneyTotal name={series?.name ?? t().allTourneys} total={box.total} onsee={onsee && (() => onsee(series?.key ?? '', $state.snapshot(filter)))} />
  {/if}
  {#if list.failed}
    <div class="note">
      <p>{t().journalUnreadable}</p>
      <button class="retry" onclick={pages.first}>{t().tryAgain}</button>
    </div>
  {:else if list.loaded}
    {#if list.banner}<Banner text={list.banner.text} />{/if}
    {#if list.rebuilding}
      <p class="note">{t().rebuilding}</p>
    {:else if list.rows.length === 0}
      {#if filtered}
        <p class="note">{isFiltered({ ...filter, lobby: undefined }) ? t().noSetsMatch : t().noSetsInMode}</p>
      {:else}
        {#if caps().desktop}
          <p class="note">{t().noSetsYet}</p>
        {:else}
          <p class="note">{t().web.noSets}<br />{t().web.noSetsHow}</p>
        {/if}
      {/if}
    {:else}
      {#each groups as g (g.key)}
        <div class="day">
          <b>{g.label}</b>
          {#if g.complete}
            <span>{fmt.format(g.sets)} {g.sets === 1 ? 'set' : 'sets'}</span>
            <span class="rec"><i class="w">{g.wins}</i>-<i class="l">{g.losses}</i></span>
          {/if}
        </div>
        {#each titled(g.rows, filter.lobby) as { row, title, place } (row.seriesId)}
          {#if title}<div class="title"><Mode text={title} kind="tournament" /></div>{/if}
          <HistoryRow {row} {showMine} {onopen} {onrival} {compact} {place} mode={filter.lobby} picked={row.seriesId === picked} />
        {/each}
      {/each}
      {#if list.nextBefore !== null}<div class="sentinel" bind:this={sentinel}></div>{/if}
    {/if}
  {/if}
</section>

<style>
  section {
    max-width: 1000px;
    margin: 0 auto;
    padding: 6px 16px 30px;
    box-sizing: border-box;
  }
  section.compact {
    max-width: none;
    padding: 6px 10px 24px 16px;
  }
  .day {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin: 12px 0 6px;
    font: italic 700 11px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--dim);
    white-space: nowrap;
  }
  .day b {
    color: var(--txt);
    font-weight: inherit;
  }
  .day .rec {
    margin-left: auto;
    padding-right: 4px;
    font-variant-numeric: tabular-nums;
  }
  .day .rec i {
    font-style: inherit;
  }
  .day .w {
    color: var(--me);
  }
  .day .l {
    color: var(--them);
  }
  .title {
    margin: 8px 0 5px;
  }
  .title :global(.mode) {
    font-size: 12px;
    letter-spacing: 0.06em;
  }
  :global(html.phone) .title {
    margin: 10px 0 6px;
  }
  :global(html.phone) .title :global(.mode) {
    font-size: 14px;
  }
  .note {
    color: var(--dim);
    text-align: center;
    margin: 48px 0;
  }
  .retry {
    background: var(--panel2);
    color: var(--txt);
    border: 1px solid var(--line);
    padding: 6px 14px;
    font: italic 700 12px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
  }
  .sentinel {
    height: 1px;
  }
</style>
