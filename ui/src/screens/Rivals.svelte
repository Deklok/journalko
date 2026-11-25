<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { onJournalChanged, rivalDetail, rivalsView } from '../lib/api';
  import { latest } from '../lib/latest';
  import type { HistoryFilter, Range, RivalDetail, RivalSort, RivalsView } from '../lib/types';
  import RivalList from '../components/RivalList.svelte';
  import RivalPanel from '../components/RivalPanel.svelte';

  // Rivals: the list on the left, always all time; the picked rival's page on the right,
  // over the range. `rival` is the screen's picked rival; with none, the top row of the list is picked.
  let {
    rival,
    onrival,
    onhistory,
    onready,
  }: {
    rival: string | null;
    onrival: (id: string) => void;
    onhistory: (to: { filter?: HistoryFilter; seriesId?: string }) => void;
    onready: () => void;
  } = $props();

  // Preview only: the hash can pick the sort, the range and whether the under-5 opponents show.
  const dev = import.meta.env.DEV ? new URLSearchParams(window.location.hash.slice(1)) : null;
  let sort = $state<RivalSort>((dev?.get('sort') as RivalSort | null) ?? 'games');
  let range = $state<Range>((dev?.get('range') as Range | null) ?? 'all');
  let all = $state(dev?.get('under') === 'all');
  let search = $state('');
  let view = $state<RivalsView | null>(null);
  let detail = $state<RivalDetail | null>(null);
  // The picked rival is not in the journal (any more).
  let missing = $state(false);
  let failed = $state(false);
  let detailFailed = $state(false);
  // The rival and range last asked for, so a pick made here is not asked for twice when it comes back as `rival`.
  let asked = '';

  const lists = latest();
  const details = latest();

  async function loadList() {
    const wanted = lists.start();
    try {
      const v = await rivalsView(sort, all, search || undefined);
      if (!wanted()) return;
      view = v;
      failed = false;
      const id = untrack(() => rival);
      if (id === null && v.rivals.length > 0) {
        const first = v.rivals[0].id;
        onrival(first);
        await loadDetail(first);
      } else if (id !== null && detail === null) await loadDetail(id);
    } catch {
      if (wanted() && view === null) failed = true;
    }
  }

  async function loadDetail(id: string | null) {
    if (id === null) return;
    asked = `${id}|${range}`;
    const wanted = details.start();
    try {
      const d = await rivalDetail(id, range);
      if (!wanted()) return;
      detail = d;
      missing = d === null;
      detailFailed = false;
    } catch {
      // Not the rival the list lights: show that, and let a click on the row ask again.
      if (wanted()) {
        asked = '';
        detail = null;
        missing = false;
        detailFailed = true;
      }
    }
  }

  // Another rival (a row here, or a name elsewhere once names are links) or another range.
  $effect(() => {
    const key = `${rival}|${range}`;
    const id = rival;
    untrack(() => {
      if (id !== null && key !== asked && view !== null) loadDetail(id);
    });
  });

  onMount(() => {
    loadList().then(() => requestAnimationFrame(() => requestAnimationFrame(() => onready())));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        loadList();
        loadDetail(untrack(() => rival));
      }, 250);
    });
    return () => {
      lists.stop();
      details.stop();
      clearTimeout(timer);
      off();
    };
  });
</script>

<div class="rivals">
  {#if failed}
    <p class="note wide">The journal could not be read.</p>
  {:else}
    <aside class="side">
      {#if view}
        <RivalList
          rivals={view.rivals}
          under={view.under}
          {sort}
          {all}
          picked={rival}
          onsort={(s) => {
            sort = s;
            loadList();
          }}
          onsearch={(text) => {
            search = text;
            loadList();
          }}
          onall={(on) => {
            all = on;
            loadList();
          }}
          onpick={(id) => onrival(id)}
        />
      {/if}
    </aside>
    <div class="page">
      {#if detail && !missing}
        <RivalPanel
          {detail}
          {range}
          onrange={(r) => (range = r)}
          onopen={(seriesId) => onhistory({ seriesId })}
          onall={() => detail && onhistory({ filter: { opponentId: detail.id, opponentName: detail.name } })}
        />
      {:else if detailFailed}
        <p class="note">This rival could not be read.</p>
      {:else if missing}
        <p class="note">No sets against this player in the journal.</p>
      {:else if view && rival === null && view.rivals.length === 0}
        <p class="note">Opponents you have played 5 games against show up here.</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .rivals {
    display: grid;
    grid-template-columns: 300px minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    gap: 18px;
    height: 100%;
    box-sizing: border-box;
    padding: 6px 16px 0;
  }
  .side {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding-bottom: 16px;
  }
  .side > :global(.rl) {
    flex: 1 1 auto;
  }
  .page {
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: 30px;
  }
  .note {
    color: var(--dim);
    margin: 14px 0;
  }
  .note.wide {
    grid-column: 1 / -1;
    text-align: center;
    margin: 48px 0;
  }
  /* Narrow window: the list above the page, everything in the window's own scroll. */
  @media (max-width: 1099px) {
    .rivals {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: none;
      height: auto;
      padding-bottom: 30px;
    }
    .side,
    .page {
      overflow: visible;
      padding-bottom: 0;
    }
  }
</style>
